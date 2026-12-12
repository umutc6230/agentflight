use crate::db::{Database, SessionRecord};
use crate::error::{AgentFlightError, Result};
use crate::runner::own_files;
use crate::secret::{mask_secrets, CustomRules};
use crate::security::{assess_command_risk, snapshot_process_connections, NetworkConnection};
use crate::snapshot::{
    capture_snapshot, compute_file_changes, rollback_session, store_backups, Snapshot,
};
use chrono::Utc;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveAgentInfo {
    pub pid: u32,
    pub profile: String,
    pub cwd: String,
    pub session_id: String,
    pub started_at: String,
    pub child_count: usize,
    pub alert_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatcherStatus {
    pub enabled: bool,
    pub active_agents: Vec<ActiveAgentInfo>,
    pub masking_error: Option<String>,
    pub last_scan_at: Option<String>,
}

/// Claude Code transcript dosyasinda nerede kaldigimiz.
#[derive(Default)]
struct TranscriptCursor {
    path: Option<PathBuf>,
    offset: u64,
}

struct TrackedAgent {
    process_start: u64,
    pid: u32,
    profile: String,
    cwd: PathBuf,
    session_id: String,
    started_at: String,
    started_sys_time: SystemTime,
    before_snapshot: Snapshot,
    masked_count: usize,
    custom: CustomRules,
    transcript: TranscriptCursor,
    seen_child_pids: HashSet<u32>,
    seen_connections: HashSet<NetworkConnection>,
    alert_count: usize,
    _fs_watcher: Option<RecommendedWatcher>,
}

impl TrackedAgent {
    fn mask(&mut self, text: &str) -> String {
        let mut m = mask_secrets(text);
        self.custom.apply(&mut m);
        self.masked_count += m.count;
        m.text
    }
}

/// Izlenen ajanlar arka plan taramasi ile Kill Switch arasinda paylasilir.
#[derive(Default)]
struct Shared {
    tracked: HashMap<u32, TrackedAgent>,
    /// Kill Switch ile sonlandirilan, henuz surec listesinden dusmemis PID'ler
    killed: HashSet<u32>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Bir surecin izlenecek AI kodlama ajani olup olmadigini belirler.
pub fn detect_agent_profile(name: &str, cmdline: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    let c = cmdline.to_ascii_lowercase();

    if n.contains("agentflight") || c.contains("agentflight") {
        return None;
    }
    // Paketli masaustu uygulamalari (Claude, ChatGPT/Codex uygulamasi) CLI ajani degildir
    if c.contains("\\windowsapps\\") || c.contains("claude desktop") {
        return None;
    }

    if n == "claude.exe"
        || n == "claude"
        || (n.starts_with("node")
            && (c.contains("claude-code")
                || c.contains("@anthropic-ai\\claude-code")
                || c.contains("@anthropic-ai/claude-code")))
    {
        return Some("claude");
    }

    if n == "codex.exe"
        || n == "codex"
        || (n.starts_with("node") && (c.contains("@openai\\codex") || c.contains("@openai/codex")))
    {
        return Some("codex");
    }

    if n == "opencode.exe"
        || n == "opencode"
        || (n.starts_with("node") && (c.contains("opencode-ai") || c.contains("\\opencode\\bin")))
    {
        return Some("opencode");
    }

    None
}

/// Ev klasoru, surucu koku ve sistem klasorleri izlenmez: tum profili belleğe almamak icin.
fn is_valid_workspace(path: &Path) -> bool {
    if !path.is_dir() || path.parent().is_none() {
        return false;
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    if home.is_some_and(|h| same_path(Path::new(&h), path)) {
        return false;
    }
    let lower = path.to_string_lossy().to_ascii_lowercase();
    !(lower.contains("\\windows\\system32")
        || lower.contains("\\windows\\syswow64")
        || lower.ends_with(":\\windows"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Ajan bir AgentFlight ucusu icinden baslatildiysa zaten kaydediliyordur.
fn has_agentflight_ancestor(sys: &System, pid: u32) -> bool {
    let mut current = sys.process(Pid::from_u32(pid)).and_then(|p| p.parent());
    for _ in 0..32 {
        let Some(ppid) = current else { return false };
        let Some(p) = sys.process(ppid) else { return false };
        if p.name().to_string_lossy().to_ascii_lowercase().contains("agentflight") {
            return true;
        }
        current = p.parent();
    }
    false
}

fn should_ignore_live_path(path: &Path, own: &[PathBuf]) -> bool {
    if own.iter().any(|o| path.starts_with(o)) {
        return true;
    }
    path.components().any(|c| {
        matches!(c, Component::Normal(n) if matches!(
            n.to_string_lossy().as_ref(),
            ".git" | "node_modules" | "target" | ".venv"
        ))
    }) || path.to_string_lossy().contains(".agentflight.tmp")
}

/// Verilen klasor icin gercek zamanli dosya izleyici baslatir (tek DB baglantisi).
fn spawn_live_fs_watcher(
    cwd: PathBuf,
    db_path: PathBuf,
    session_id: String,
) -> Option<RecommendedWatcher> {
    let root = cwd.clone();
    let own = own_files(&db_path);
    let mut db: Option<Database> = None;
    let mut last: Option<String> = None;
    let mut watcher =
        notify::recommended_watcher(move |res: std::result::Result<Event, notify::Error>| {
            let Ok(event) = res else { return };
            let label = match event.kind {
                EventKind::Create(_) => "CREATE",
                EventKind::Modify(_) => "MODIFY",
                EventKind::Remove(_) => "DELETE",
                _ => return,
            };
            for p in event.paths {
                if should_ignore_live_path(&p, &own) {
                    continue;
                }
                let rel = p
                    .strip_prefix(&root)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| p.to_string_lossy().into_owned());
                let line = format!("[LIVE:{label}] {rel}");
                // Kaydetme sirasinda ayni dosya icin art arda gelen olaylari tek satira indir
                if last.as_deref() == Some(line.as_str()) {
                    continue;
                }
                if db.is_none() {
                    db = Database::open(&db_path).ok();
                }
                if let Some(db) = &db {
                    let now = Utc::now().to_rfc3339();
                    let _ = db.append_event_next(&session_id, &now, "file_live", &line, false);
                }
                last = Some(line);
            }
        })
        .ok()?;

    watcher.watch(&cwd, RecursiveMode::Recursive).ok()?;
    Some(watcher)
}

/// Kok PID'in tum alt sureclerini ozyinelemeli bulur.
fn collect_descendants(sys: &System, root_pid: u32) -> Vec<(u32, String, String)> {
    let mut by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, proc_info) in sys.processes() {
        if let Some(ppid) = proc_info.parent() {
            by_parent.entry(ppid.as_u32()).or_default().push(pid.as_u32());
        }
    }

    let mut result = Vec::new();
    let mut stack = vec![root_pid];
    let mut visited = HashSet::from([root_pid]);
    while let Some(curr) = stack.pop() {
        for &child_pid in by_parent.get(&curr).into_iter().flatten() {
            if visited.insert(child_pid) {
                stack.push(child_pid);
                if let Some(p) = sys.process(Pid::from_u32(child_pid)) {
                    let name = p.name().to_string_lossy().into_owned();
                    let cmd = p
                        .cmd()
                        .iter()
                        .map(|s| s.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join(" ");
                    result.push((child_pid, name, cmd));
                }
            }
        }
    }
    result
}

/// Ajanin ve tum alt agacinin surecini sonlandirir (Windows, Linux, macOS).
fn kill_process_tree(root_pid: u32, expected_start: u64) -> Result<()> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let root = Pid::from_u32(root_pid);
    let Some(process) = sys.process(root) else {
        return Err(AgentFlightError::InvalidInput("Agent no longer running. Check session before rollback.".into()));
    };
    if process.start_time() != expected_start {
        return Err(AgentFlightError::InvalidInput("Agent identity changed. Rollback stopped.".into()));
    }
    let mut targets = vec![root];
    targets.extend(collect_descendants(&sys, root_pid).iter().map(|(id, _, _)| Pid::from_u32(*id)));
    for pid in &targets {
        if let Some(p) = sys.process(*pid) {
            let _ = p.kill();
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        sys.refresh_processes(ProcessesToUpdate::Some(&targets), true);
        if targets.iter().all(|pid| sys.process(*pid).is_none()) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(AgentFlightError::InvalidInput("Process tree still running. Rollback stopped.".into()));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// UTF-8 karakter sinirinda keser (bayt diliminde Turkce karakter panic'e yol acar).
fn truncate_chars(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => format!("{}...", &s[..idx]),
        None => s.to_string(),
    }
}

/// Claude Code transcript klasoru: calisma dizininin harf/rakam disi karakterleri `-` olur.
fn claude_project_dir(projects_root: &Path, cwd: &Path) -> PathBuf {
    let encoded: String = cwd
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    projects_root.join(encoded)
}

fn claude_projects_root() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".claude").join("projects"))
}

fn tool_result_text(item: &serde_json::Value) -> String {
    match item.get("content") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join(" "),
        _ => "Tool hatasi".to_string(),
    }
}

/// Bu ajanin calisma dizinine ait en yeni Claude Code transcript'inden yeni arac/hata satirlarini ceker.
fn harvest_claude_transcript(
    project_dir: &Path,
    started: SystemTime,
    cursor: &mut TranscriptCursor,
) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    let newest = fs::read_dir(project_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let mtime = meta.modified().ok()?;
            (mtime >= started).then(|| (mtime, e.path(), meta))
        })
        .max_by_key(|(mtime, _, _)| *mtime);
    let Some((_, path, meta)) = newest else {
        return out;
    };
    if cursor.path.as_ref() != Some(&path) {
        // Devam ettirilen (--resume) oturumun eski gecmisi bu ucusa yazilmaz
        let created_before = meta.created().is_ok_and(|c| c < started);
        cursor.offset = if created_before { meta.len() } else { 0 };
        cursor.path = Some(path.clone());
    }

    let Ok(mut file) = fs::File::open(&path) else {
        return out;
    };
    if file.seek(SeekFrom::Start(cursor.offset)).is_err() {
        return out;
    }
    let mut buf = Vec::new();
    // shortcut: tarama basina en fazla 8 MiB; kalan bir sonraki taramada okunur
    if file.take(8 * 1024 * 1024).read_to_end(&mut buf).is_err() {
        return out;
    }
    let Some(end) = buf.iter().rposition(|b| *b == b'\n') else {
        return out;
    };
    cursor.offset += (end + 1) as u64;

    for line in String::from_utf8_lossy(&buf[..=end]).lines() {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(items) = val
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_array())
        else {
            continue;
        };
        for item in items {
            match item.get("type").and_then(|v| v.as_str()) {
                Some("tool_use") => {
                    let tool = item.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                    let input = item.get("input").map(|v| v.to_string()).unwrap_or_default();
                    out.push((
                        "command".to_string(),
                        format!("[Claude Tool: {tool}] {}", truncate_chars(&input, 180)),
                        false,
                    ));
                }
                Some("tool_result")
                    if item.get("is_error").and_then(|v| v.as_bool()) == Some(true) =>
                {
                    out.push((
                        "error".to_string(),
                        truncate_chars(&tool_result_text(item), 240),
                        true,
                    ));
                }
                _ => {}
            }
        }
    }
    out
}

fn emit(db: &Database, session_id: &str, kind: &str, content: &str, is_error: bool) {
    let _ = db.append_event_next(session_id, &Utc::now().to_rfc3339(), kind, content, is_error);
}

/// Yeni bulunan ajan icin oturum acar ve "once" goruntusunu alir.
fn start_tracking(
    db_path: &Path,
    pid: u32,
    profile: &str,
    name: &str,
    cmdline: &str,
    cwd: &Path,
    identity: (u64, CustomRules),
) -> Option<TrackedAgent> {
    // macOS temporary workspaces often start under /var -> /private/var.
    // Resolve once at capture time, never reinterpret a link during rollback.
    #[cfg(unix)]
    let resolved = fs::canonicalize(cwd).ok()?;
    #[cfg(unix)]
    let cwd = resolved.as_path();
    let before = capture_snapshot(cwd, &own_files(db_path), None).ok()?;
    let db = Database::open(db_path).ok()?;
    let (process_start, custom) = identity;
    let session_id = Uuid::new_v4().to_string();
    let started_at = Utc::now().to_rfc3339();
    let mut agent = TrackedAgent {
        process_start,
        pid,
        profile: profile.to_string(),
        cwd: cwd.to_path_buf(),
        session_id: session_id.clone(),
        started_at: started_at.clone(),
        started_sys_time: SystemTime::now(),
        before_snapshot: before,
        masked_count: 0,
        custom,
        transcript: TranscriptCursor::default(),
        seen_child_pids: HashSet::new(),
        seen_connections: HashSet::new(),
        alert_count: 0,
        _fs_watcher: None,
    };
    let shown = agent.mask(if cmdline.trim().is_empty() { name } else { cmdline });
    db.create_session(&SessionRecord {
        id: session_id.clone(),
        agent_profile: profile.to_string(),
        command: format!("[AUTO] {shown}"),
        cwd: cwd.to_string_lossy().into_owned(),
        started_at,
        ended_at: None,
        exit_code: None,
        status: "running".to_string(),
        masked_secret_count: agent.masked_count as i64,
    })
    .ok()?;
    emit(
        &db,
        &session_id,
        "system",
        &format!(
            "[AUTO] Ajan tespit edildi: {profile} (PID: {pid}) | Klasor: {}",
            cwd.to_string_lossy()
        ),
        false,
    );
    for warning in agent.before_snapshot.warnings() {
        emit(&db, &session_id, "system", &warning, true);
    }
    for alert in assess_command_risk(&shown) {
        agent.alert_count += 1;
        emit(
            &db,
            &session_id,
            "security_alert",
            &format!("[RISK:{}] {}", alert.category, alert.message),
            true,
        );
    }
    agent._fs_watcher = spawn_live_fs_watcher(cwd.to_path_buf(), db_path.to_path_buf(), session_id);
    Some(agent)
}

/// Calisan ajanin alt sureclerini, ag baglantilarini ve Claude transcript'ini kaydeder.
fn monitor_agent(db: &Database, sys: &System, agent: &mut TrackedAgent) {
    let _ = db.touch_heartbeat(&agent.session_id);
    let mut family = HashSet::from([agent.pid]);
    for (cpid, cname, ccmd) in collect_descendants(sys, agent.pid) {
        family.insert(cpid);
        if !agent.seen_child_pids.insert(cpid) {
            continue;
        }
        let shown = agent.mask(if ccmd.trim().is_empty() { &cname } else { &ccmd });
        emit(
            db,
            &agent.session_id,
            "child_process",
            &format!("[PID:{cpid}] {cname} -> {shown}"),
            false,
        );
        for alert in assess_command_risk(&shown) {
            agent.alert_count += 1;
            emit(
                db,
                &agent.session_id,
                "security_alert",
                &format!("[RISK:{}] {} (PID: {cpid})", alert.category, alert.message),
                true,
            );
        }
    }

    for conn in snapshot_process_connections(&family) {
        if agent.seen_connections.insert(conn.clone()) {
            emit(
                db,
                &agent.session_id,
                "network",
                &format!(
                    "[NET:{}] {}:{} (PID: {})",
                    conn.state, conn.remote_addr, conn.remote_port, conn.pid
                ),
                false,
            );
        }
    }

    if agent.profile == "claude" {
        if let Some(root) = claude_projects_root() {
            let dir = claude_project_dir(&root, &agent.cwd);
            let started = agent.started_sys_time;
            let mut cursor = std::mem::take(&mut agent.transcript);
            for (kind, raw, is_err) in harvest_claude_transcript(&dir, started, &mut cursor) {
                let shown = agent.mask(&raw);
                emit(db, &agent.session_id, &kind, &shown, is_err);
            }
            agent.transcript = cursor;
        }
    }
}

/// Ajan bittiginde ya da durduruldugunda dosya farklarini ve ham yedekleri kaydeder.
fn finalize_agent(
    db_path: &Path,
    agent: TrackedAgent,
    status: &str,
    exit_code: Option<i32>,
) -> Result<usize> {
    drop(agent._fs_watcher);
    let after = capture_snapshot(&agent.cwd, &own_files(db_path), Some(&agent.before_snapshot))?;
    let (mut changes, mut masked) =
        compute_file_changes(&agent.session_id, &agent.before_snapshot, &after);
    masked += agent.custom.apply_to_changes(&mut changes);
    let db = Database::open(db_path)?;
    for fc in &changes {
        db.insert_file_change(fc)?;
        emit(
            &db,
            &agent.session_id,
            "file_change",
            &format!("[{}] {}", fc.change_type.to_uppercase(), fc.rel_path),
            false,
        );
    }
    // Ham yedek olmadan maskeli (.env) ya da ikili dosya geri alinamaz
    let missing = store_backups(&db, &agent.before_snapshot, &changes);
    if missing > 0 {
        emit(
            &db,
            &agent.session_id,
            "system",
            &format!("{missing} dosyanin ham yedegi saklanamadi; bu dosyalar otomatik geri alinamaz."),
            true,
        );
    }
    for warning in after.warnings() {
        emit(&db, &agent.session_id, "system", &warning, true);
    }
    let incomplete = missing > 0 || after.scope_changed || agent.before_snapshot.truncated
        || after.truncated
        || agent.before_snapshot.unreadable + after.unreadable > 0;
    let status = if status == "completed" && incomplete { "incomplete" } else { status };
    let ended_at = Utc::now().to_rfc3339();
    emit(
        &db,
        &agent.session_id,
        "system",
        &format!(
            "[AUTO] Oturum bitti: {status} (PID: {}) | {} dosya | {} alt surec | {} uyari",
            agent.pid,
            changes.len(),
            agent.seen_child_pids.len(),
            agent.alert_count
        ),
        status != "completed",
    );
    db.finish_session(
        &agent.session_id,
        &ended_at,
        exit_code,
        status,
        (agent.masked_count + masked) as i64,
    )?;
    Ok(changes.len())
}

fn agent_infos(shared: &Shared) -> Vec<ActiveAgentInfo> {
    shared
        .tracked
        .values()
        .map(|a| ActiveAgentInfo {
            pid: a.pid,
            profile: a.profile.clone(),
            cwd: a.cwd.to_string_lossy().into_owned(),
            session_id: a.session_id.clone(),
            started_at: a.started_at.clone(),
            child_count: a.seen_child_pids.len(),
            alert_count: a.alert_count,
        })
        .collect()
}

pub struct AutoWatcher {
    db_path: PathBuf,
    enabled: Arc<AtomicBool>,
    status: Arc<Mutex<WatcherStatus>>,
    shared: Arc<Mutex<Shared>>,
}

impl AutoWatcher {
    pub fn start(db_path: PathBuf, initial_enabled: bool) -> Self {
        let enabled = Arc::new(AtomicBool::new(initial_enabled));
        let status = Arc::new(Mutex::new(WatcherStatus {
            enabled: initial_enabled,
            active_agents: Vec::new(),
            masking_error: None, last_scan_at: None,
        }));
        let shared = Arc::new(Mutex::new(Shared::default()));

        let (enabled_bg, status_bg, shared_bg, db_bg) = (
            Arc::clone(&enabled),
            Arc::clone(&status),
            Arc::clone(&shared),
            db_path.clone(),
        );
        thread::spawn(move || {
            let mut sys = System::new();
            let refresh_kind = ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::OnlyIfNotSet);
            loop {
                if enabled_bg.load(Ordering::Relaxed) {
                    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind);
                    let error = scan_once(&sys, &db_bg, &shared_bg);
                    let mut st = lock(&status_bg);
                    st.enabled = true;
                    st.masking_error = error;
                    st.last_scan_at = Some(Utc::now().to_rfc3339());
                    st.active_agents = agent_infos(&lock(&shared_bg));
                } else {
                    // Izleme kapatilinca acik oturumlar yarim birakilmaz, eldeki farkla kapatilir
                    let drained: Vec<TrackedAgent> =
                        lock(&shared_bg).tracked.drain().map(|(_, a)| a).collect();
                    for agent in drained {
                        let _ = finalize_agent(&db_bg, agent, "incomplete", None);
                    }
                    let mut st = lock(&status_bg);
                    st.enabled = false;
                    st.masking_error = None;
                    st.active_agents.clear();
                }
                thread::sleep(Duration::from_secs(3));
            }
        });

        Self { db_path, enabled, status, shared }
    }

    pub fn set_enabled(&self, value: bool) {
        self.enabled.store(value, Ordering::Relaxed);
        lock(&self.status).enabled = value;
    }

    pub fn status(&self) -> WatcherStatus {
        lock(&self.status).clone()
    }

    /// Acil Durdur + Geri Al: ajanin surec agacini sonlandirir, yaptigi degisiklikleri
    /// ham yedekleriyle kaydeder ve sonra hepsini geri alir.
    pub fn kill_and_rollback(&self, session_id: &str, force: bool) -> Result<usize> {
        let agent = {
            let mut sh = lock(&self.shared);
            let pid = sh
                .tracked
                .iter()
                .find(|(_, a)| a.session_id == session_id)
                .map(|(pid, _)| *pid);
            pid.and_then(|pid| {
                sh.killed.insert(pid);
                sh.tracked.remove(&pid)
            })
        }
        .ok_or_else(|| {
            AgentFlightError::NotFound(format!("Bu oturum su an izlenen bir ajan degil: {session_id}"))
        })?;

        if let Err(error) = kill_process_tree(agent.pid, agent.process_start) {
            let mut state = lock(&self.shared);
            state.killed.remove(&agent.pid);
            state.tracked.insert(agent.pid, agent);
            return Err(error);
        }
        let db = Database::open(&self.db_path)?;
        emit(
            &db,
            session_id,
            "security_alert",
            "[KILL SWITCH] Ajan surec agaci acil olarak sonlandirildi.",
            true,
        );
        finalize_agent(&self.db_path, agent, "killed", None)?;
        let rolled = rollback_session(&db, session_id, force)?;
        lock(&self.status).active_agents = agent_infos(&lock(&self.shared));
        Ok(rolled)
    }
}

/// Tek tarama: yeni ajanlari baslat, aktifleri izle, kapananlari sonlandir.
fn scan_once(sys: &System, db_path: &Path, shared: &Mutex<Shared>) -> Option<String> {
    let rules = CustomRules::load(&db_path.with_file_name("masking-rules.json"));
    let mut seen: HashSet<u32> = HashSet::new();
    let mut candidates = Vec::new();
    {
        let sh = lock(shared);
        for (pid, p) in sys.processes() {
            let pid = pid.as_u32();
            let name = p.name().to_string_lossy().into_owned();
            let cmdline = p
                .cmd()
                .iter()
                .map(|s| s.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ");
            let Some(profile) = detect_agent_profile(&name, &cmdline) else {
                continue;
            };
            seen.insert(pid);
            if sh.tracked.contains_key(&pid)
                || sh.killed.contains(&pid)
                || has_agentflight_ancestor(sys, pid)
            {
                continue;
            }
            if let Some(cwd) = p.cwd().filter(|c| is_valid_workspace(c)) {
                candidates.push((pid, profile, name, cmdline, cwd.to_path_buf(), p.start_time()));
            }
        }
    }

    // Anlik goruntu uzun surebilir: kilidi tutmadan alinir, Kill Switch beklemez
    for (pid, profile, name, cmdline, cwd, start) in candidates {
        let Ok(custom) = &rules else { break };
        if let Some(agent) = start_tracking(db_path, pid, profile, &name, &cmdline, &cwd, (start, custom.clone())) {
            lock(shared).tracked.insert(pid, agent);
        }
    }

    if let Ok(db) = Database::open(db_path) {
        let mut sh = lock(shared);
        for agent in sh.tracked.values_mut() {
            monitor_agent(&db, sys, agent);
        }
    }

    let finished: Vec<TrackedAgent> = {
        let mut sh = lock(shared);
        sh.killed.retain(|pid| seen.contains(pid));
        let gone: Vec<u32> = sh.tracked.keys().copied().filter(|p| !seen.contains(p)).collect();
        gone.into_iter().filter_map(|p| sh.tracked.remove(&p)).collect()
    };
    for agent in finished {
        let _ = finalize_agent(db_path, agent, "completed", None);
    }
    rules.err().map(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cli_agents_and_ignores_self_and_packaged_apps() {
        assert_eq!(detect_agent_profile("claude.exe", "claude -p test"), Some("claude"));
        assert_eq!(
            detect_agent_profile("node.exe", "node C:\\npm\\@openai\\codex\\bin\\codex.js"),
            Some("codex")
        );
        assert_eq!(detect_agent_profile("opencode.exe", "opencode"), Some("opencode"));
        assert_eq!(detect_agent_profile("AgentFlight.exe", "AgentFlight.exe"), None);
        assert_eq!(
            detect_agent_profile("claude.exe", "C:\\Program Files\\WindowsApps\\Claude_1.0\\claude.exe"),
            None
        );
        assert_eq!(
            detect_agent_profile(
                "codex.exe",
                "C:\\Program Files\\WindowsApps\\OpenAI.Codex_1.0\\app\\codex.exe app-server"
            ),
            None
        );
        // Proje klasorunun adi "codex" diye her node sureci ajan sayilmaz
        assert_eq!(detect_agent_profile("node.exe", "node D:\\work\\codex\\server.js"), None);
    }

    #[test]
    fn truncates_on_char_boundary() {
        let s = format!("a{}", "ğ".repeat(300));
        let t = truncate_chars(&s, 180);
        assert!(t.ends_with("..."));
        assert_eq!(t.chars().count(), 183);
        assert_eq!(truncate_chars("kisa", 180), "kisa");
    }

    #[test]
    fn home_and_drive_root_are_not_workspaces() {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap();
        assert!(!is_valid_workspace(Path::new(&home)));
        let root = std::env::current_dir().unwrap().ancestors().last().unwrap().to_path_buf();
        assert!(!is_valid_workspace(&root));
        assert!(is_valid_workspace(tempfile::tempdir().unwrap().path()));
    }

    #[test]
    fn transcript_reads_only_this_workspace_incrementally_and_survives_turkish() {
        let root = tempfile::tempdir().unwrap();
        let cwd = Path::new("C:\\Users\\u\\Projects\\app");
        let dir = claude_project_dir(root.path(), cwd);
        assert!(dir.ends_with("C--Users-u-Projects-app"));
        fs::create_dir_all(&dir).unwrap();
        let other = claude_project_dir(root.path(), Path::new("C:\\other"));
        fs::create_dir_all(&other).unwrap();

        let started = SystemTime::now() - Duration::from_secs(60);
        let tool = |cmd: &str| {
            format!(
                "{}\n",
                serde_json::json!({"message": {"content": [
                    {"type": "tool_use", "name": "Bash", "input": {"command": cmd}}
                ]}})
            )
        };
        fs::write(dir.join("s.jsonl"), tool(&format!("a{}", "ğ".repeat(150)))).unwrap();
        fs::write(other.join("x.jsonl"), tool("baska oturum")).unwrap();

        let mut cursor = TranscriptCursor::default();
        let first = harvest_claude_transcript(&dir, started, &mut cursor);
        assert_eq!(first.len(), 1);
        assert!(first[0].1.contains("[Claude Tool: Bash]"));

        // Yarim satir okunmaz, tamamlaninca bir kez okunur
        let mut f = fs::OpenOptions::new().append(true).open(dir.join("s.jsonl")).unwrap();
        use std::io::Write;
        let next = tool("cargo test");
        f.write_all(&next.as_bytes()[..10]).unwrap();
        assert!(harvest_claude_transcript(&dir, started, &mut cursor).is_empty());
        f.write_all(&next.as_bytes()[10..]).unwrap();
        let second = harvest_claude_transcript(&dir, started, &mut cursor);
        assert_eq!(second.len(), 1);
        assert!(second[0].1.contains("cargo test"));
        assert!(harvest_claude_transcript(&dir, started, &mut cursor).is_empty());
    }

    fn tracked_for(db_path: &Path, ws: &Path) -> TrackedAgent {
        start_tracking(db_path, 999_999, "claude", "claude", "claude -p test", ws, (0, CustomRules::default())).unwrap()
    }

    #[test]
    fn finished_auto_session_keeps_raw_backups_and_restores_env() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("ws");
        fs::create_dir_all(&ws).unwrap();
        let secret = "OPENAI_API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz123456\n";
        fs::write(ws.join(".env"), secret).unwrap();
        let db_path = dir.path().join("data").join("agentflight.db");

        let agent = tracked_for(&db_path, &ws);
        let sid = agent.session_id.clone();
        fs::write(ws.join(".env"), "OPENAI_API_KEY=changed-by-agent-000000000000\n").unwrap();
        assert_eq!(finalize_agent(&db_path, agent, "completed", None).unwrap(), 1);

        let db = Database::open(&db_path).unwrap();
        assert_eq!(db.get_session(&sid).unwrap().status, "completed");
        assert_eq!(rollback_session(&db, &sid, false).unwrap(), 1);
        assert_eq!(fs::read_to_string(ws.join(".env")).unwrap(), secret);
    }

    #[test]
    fn invalid_custom_rules_block_new_watch_sessions() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("masking-rules.json"), r#"["("]"#).unwrap();
        let state = Mutex::new(Shared::default());
        let err = scan_once(&System::new(), &dir.path().join("test.db"), &state);
        assert!(err.unwrap().contains("Invalid masking rule"));
        assert!(lock(&state).tracked.is_empty());
    }

    #[test]
    fn unverified_process_blocks_rollback_and_retains_session() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("ws");
        fs::create_dir_all(&ws).unwrap();
        fs::write(ws.join("app.txt"), "eski").unwrap();
        let db_path = dir.path().join("data").join("agentflight.db");

        // Arka plan thread'i olmadan izleyici; ajan elle eklenir
        let watcher = AutoWatcher {
            db_path: db_path.clone(),
            enabled: Arc::new(AtomicBool::new(true)),
            status: Arc::new(Mutex::new(WatcherStatus {
                enabled: true,
                active_agents: Vec::new(),
                masking_error: None, last_scan_at: None,
            })),
            shared: Arc::new(Mutex::new(Shared::default())),
        };
        let agent = tracked_for(&db_path, &ws);
        let sid = agent.session_id.clone();
        lock(&watcher.shared).tracked.insert(agent.pid, agent);
        fs::write(ws.join("app.txt"), "ajan bozdu").unwrap();
        fs::write(ws.join("yeni.txt"), "x").unwrap();

        assert!(watcher.kill_and_rollback(&sid, false).is_err());
        assert_eq!(fs::read_to_string(ws.join("app.txt")).unwrap(), "ajan bozdu");
        assert!(ws.join("yeni.txt").exists());
        assert_eq!(lock(&watcher.shared).tracked.len(), 1);

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut child = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 20"])
                .creation_flags(0x08000000).spawn().unwrap();
            let mut sys = System::new();
            sys.refresh_processes(ProcessesToUpdate::All, true);
            let mut agent = lock(&watcher.shared).tracked.remove(&999_999).unwrap();
            agent.pid = child.id();
            agent.process_start = sys.process(Pid::from_u32(child.id())).unwrap().start_time();
            lock(&watcher.shared).tracked.insert(agent.pid, agent);
            let outcome = watcher.kill_and_rollback(&sid, false);
            let _ = child.kill();
            child.wait().unwrap();
            assert_eq!(outcome.unwrap(), 2);
            assert_eq!(fs::read_to_string(ws.join("app.txt")).unwrap(), "eski");
            assert!(!ws.join("yeni.txt").exists());
            assert_eq!(Database::open(&db_path).unwrap().get_session(&sid).unwrap().status, "killed");
        }
    }
}
