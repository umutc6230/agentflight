use crate::db::{Database, SessionRecord};
use crate::error::{AgentFlightError, Result};
use crate::secret::mask_secrets;
use crate::security::{assess_command_risk, snapshot_process_connections, NetworkConnection};
use crate::snapshot::{capture_snapshot, compute_file_changes, rollback_session, Snapshot};
use chrono::Utc;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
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
    pub last_scan_at: Option<String>,
}

struct TrackedAgent {
    pid: u32,
    profile: String,
    cwd: PathBuf,
    session_id: String,
    started_at: String,
    started_sys_time: SystemTime,
    before_snapshot: Snapshot,
    masked_count: usize,
    transcript_lines_seen: usize,
    seen_child_pids: HashSet<u32>,
    seen_connections: HashSet<NetworkConnection>,
    alert_count: usize,
    _fs_watcher: Option<RecommendedWatcher>,
}

/// Bir surecin izlenecek AI kodlama ajani olup olmadigini belirler.
pub fn detect_agent_profile(name: &str, cmdline: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    let c = cmdline.to_ascii_lowercase();

    if n.contains("agentflight") || c.contains("agentflight") {
        return None;
    }
    if c.contains("\\windowsapps\\claude_") || c.contains("claude desktop") {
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
        || (n.starts_with("node")
            && (c.contains("@openai\\codex")
                || c.contains("@openai/codex")
                || c.contains("\\codex\\")))
    {
        return Some("codex");
    }

    if n == "opencode.exe"
        || n == "opencode"
        || (n.starts_with("node") && c.contains("opencode"))
    {
        return Some("opencode");
    }

    None
}

fn is_valid_workspace(path: &Path) -> bool {
    if !path.exists() || !path.is_dir() {
        return false;
    }
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("\\windows\\system32")
        || lower.contains("\\windows\\syswow64")
        || lower == "c:\\"
        || lower == "c:\\windows"
    {
        return false;
    }
    true
}

fn should_ignore_live_path(path: &Path) -> bool {
    let s = path.to_string_lossy().to_ascii_lowercase();
    s.contains("\\.git\\")
        || s.contains("/.git/")
        || s.contains("\\node_modules\\")
        || s.contains("\\target\\")
        || s.contains("\\.venv\\")
        || s.contains("agentflight.db")
        || s.contains(".agentflight.tmp")
}

/// Verilen klasor icin gercek zamanli dosya izleyici baslatir.
fn spawn_live_fs_watcher(
    cwd: PathBuf,
    db_path: PathBuf,
    session_id: String,
) -> Option<RecommendedWatcher> {
    let cwd_for_cb = cwd.clone();
    let mut watcher = notify::recommended_watcher(move |res: std::result::Result<Event, notify::Error>| {
        let Ok(event) = res else { return };
        let label = match event.kind {
            EventKind::Create(_) => "CREATE",
            EventKind::Modify(_) => "MODIFY",
            EventKind::Remove(_) => "DELETE",
            _ => return,
        };
        for p in event.paths {
            if should_ignore_live_path(&p) {
                continue;
            }
            let rel = p
                .strip_prefix(&cwd_for_cb)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| p.to_string_lossy().into_owned());
            if let Ok(db) = Database::open(&db_path) {
                if let Ok(seq) = db.next_event_seq(&session_id) {
                    let _ = db.append_event(
                        &session_id,
                        seq,
                        &Utc::now().to_rfc3339(),
                        "file_live",
                        &format!("[LIVE:{}] {}", label, rel),
                        false,
                    );
                }
            }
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
            by_parent
                .entry(ppid.as_u32())
                .or_default()
                .push(pid.as_u32());
        }
    }

    let mut result = Vec::new();
    let mut stack = vec![root_pid];
    let mut visited = HashSet::new();
    visited.insert(root_pid);

    while let Some(curr) = stack.pop() {
        if let Some(children) = by_parent.get(&curr) {
            for &child_pid in children {
                if visited.insert(child_pid) {
                    stack.push(child_pid);
                    if let Some(p) = sys.process(sysinfo::Pid::from_u32(child_pid)) {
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
    }

    result
}

/// Claude Code yerel oturum (.jsonl) dosyalarindan son arac/hata satirlarini ceker.
fn harvest_claude_transcript(
    started_sys_time: SystemTime,
    already_seen: &mut usize,
) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    let home = match std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        Ok(h) => PathBuf::from(h),
        Err(_) => return out,
    };
    let projects_dir = home.join(".claude").join("projects");
    if !projects_dir.exists() {
        return out;
    }

    let mut latest_file: Option<(SystemTime, PathBuf)> = None;
    if let Ok(entries) = fs::read_dir(&projects_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Ok(sub) = fs::read_dir(&p) {
                    for f in sub.flatten() {
                        let fp = f.path();
                        if fp.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                            if let Ok(meta) = f.metadata() {
                                if let Ok(mtime) = meta.modified() {
                                    if mtime >= started_sys_time {
                                        if latest_file.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
                                            latest_file = Some((mtime, fp));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let Some((_, file_path)) = latest_file else {
        return out;
    };

    let Ok(content) = fs::read_to_string(&file_path) else {
        return out;
    };
    let lines: Vec<&str> = content.lines().collect();
    if lines.len() <= *already_seen {
        return out;
    }

    for line in &lines[*already_seen..] {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(line) {
            if let Some(msg) = val.get("message").and_then(|m| m.get("content")) {
                if let Some(arr) = msg.as_array() {
                    for item in arr {
                        let kind = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if kind == "tool_use" {
                            let tool_name = item.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                            let input_preview = item
                                .get("input")
                                .map(|v| {
                                    let s = v.to_string();
                                    if s.len() > 180 {
                                        format!("{}...", &s[..180])
                                    } else {
                                        s
                                    }
                                })
                                .unwrap_or_default();
                            out.push((
                                "command".to_string(),
                                format!("[Claude Tool: {}] {}", tool_name, input_preview),
                                false,
                            ));
                        } else if kind == "tool_result"
                            && item.get("is_error").and_then(|v| v.as_bool()) == Some(true)
                        {
                            let err_text = item
                                .get("content")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Tool hatasi");
                            let short = if err_text.len() > 240 {
                                format!("{}...", &err_text[..240])
                            } else {
                                err_text.to_string()
                            };
                            out.push(("error".to_string(), short, true));
                        }
                    }
                }
            }
        }
    }

    *already_seen = lines.len();
    out
}

pub struct AutoWatcher {
    db_path: PathBuf,
    enabled: Arc<AtomicBool>,
    status: Arc<Mutex<WatcherStatus>>,
}

impl AutoWatcher {
    pub fn start(db_path: PathBuf, initial_enabled: bool) -> Self {
        let enabled = Arc::new(AtomicBool::new(initial_enabled));
        let status = Arc::new(Mutex::new(WatcherStatus {
            enabled: initial_enabled,
            active_agents: Vec::new(),
            last_scan_at: None,
        }));

        let enabled_bg = Arc::clone(&enabled);
        let status_bg = Arc::clone(&status);
        let db_bg = db_path.clone();

        thread::spawn(move || {
            let mut sys = System::new();
            let mut tracked: HashMap<u32, TrackedAgent> = HashMap::new();
            let refresh_kind = ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::OnlyIfNotSet);

            loop {
                let is_on = enabled_bg.load(Ordering::Relaxed);
                if is_on {
                    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind);

                    let mut seen_pids: HashSet<u32> = HashSet::new();

                    for (pid, proc_info) in sys.processes() {
                        let pid_u32 = pid.as_u32();
                        let name = proc_info.name().to_string_lossy();
                        let cmdline = proc_info
                            .cmd()
                            .iter()
                            .map(|s| s.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join(" ");

                        let Some(profile) = detect_agent_profile(&name, &cmdline) else {
                            continue;
                        };
                        seen_pids.insert(pid_u32);

                        if !tracked.contains_key(&pid_u32) {
                            if let Some(cwd) = proc_info.cwd() {
                                if is_valid_workspace(cwd) {
                                    if let Ok(before_snap) = capture_snapshot(cwd, &[], None) {
                                        let session_id = Uuid::new_v4().to_string();
                                        let started_at = Utc::now().to_rfc3339();
                                        let masked_cmd = mask_secrets(if cmdline.trim().is_empty() {
                                            &name
                                        } else {
                                            &cmdline
                                        });
                                        let display_cmd = format!("[AUTO] {}", masked_cmd.text);

                                        let mut alert_count = 0usize;
                                        if let Ok(db) = Database::open(&db_bg) {
                                            let _ = db.create_session(&SessionRecord {
                                                id: session_id.clone(),
                                                agent_profile: profile.to_string(),
                                                command: display_cmd.clone(),
                                                cwd: cwd.to_string_lossy().into_owned(),
                                                started_at: started_at.clone(),
                                                ended_at: None,
                                                exit_code: None,
                                                status: "running".to_string(),
                                                masked_secret_count: masked_cmd.count as i64,
                                            });
                                            let _ = db.append_event(
                                                &session_id,
                                                1,
                                                &started_at,
                                                "system",
                                                &format!(
                                                    "[AUTO] Ajan tespit edildi: {} (PID: {}) | Klasor: {}",
                                                    profile,
                                                    pid_u32,
                                                    cwd.to_string_lossy()
                                                ),
                                                false,
                                            );
                                            for alert in assess_command_risk(&masked_cmd.text) {
                                                alert_count += 1;
                                                if let Ok(seq) = db.next_event_seq(&session_id) {
                                                    let _ = db.append_event(
                                                        &session_id,
                                                        seq,
                                                        &started_at,
                                                        "security_alert",
                                                        &format!("[RISK:{}] {}", alert.category, alert.message),
                                                        true,
                                                    );
                                                }
                                            }
                                        }

                                        let fs_watcher = spawn_live_fs_watcher(
                                            cwd.to_path_buf(),
                                            db_bg.clone(),
                                            session_id.clone(),
                                        );

                                        tracked.insert(
                                            pid_u32,
                                            TrackedAgent {
                                                pid: pid_u32,
                                                profile: profile.to_string(),
                                                cwd: cwd.to_path_buf(),
                                                session_id,
                                                started_at,
                                                started_sys_time: SystemTime::now(),
                                                before_snapshot: before_snap,
                                                masked_count: masked_cmd.count,
                                                transcript_lines_seen: 0,
                                                seen_child_pids: HashSet::new(),
                                                seen_connections: HashSet::new(),
                                                alert_count,
                                                _fs_watcher: fs_watcher,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }

                    // Aktif ajanlar: alt surec agaci, risk taramasi, ag baglantisi ve Claude transcript
                    for agent in tracked.values_mut() {
                        let descendants = collect_descendants(&sys, agent.pid);
                        let mut family_pids = HashSet::new();
                        family_pids.insert(agent.pid);

                        if let Ok(db) = Database::open(&db_bg) {
                            for (cpid, cname, ccmd) in &descendants {
                                family_pids.insert(*cpid);
                                if agent.seen_child_pids.insert(*cpid) {
                                    let masked = mask_secrets(if ccmd.trim().is_empty() {
                                        cname
                                    } else {
                                        ccmd
                                    });
                                    agent.masked_count += masked.count;
                                    if let Ok(seq) = db.next_event_seq(&agent.session_id) {
                                        let _ = db.append_event(
                                            &agent.session_id,
                                            seq,
                                            &Utc::now().to_rfc3339(),
                                            "child_process",
                                            &format!("[PID:{}] {} -> {}", cpid, cname, masked.text),
                                            false,
                                        );
                                    }
                                    for alert in assess_command_risk(&masked.text) {
                                        agent.alert_count += 1;
                                        if let Ok(seq) = db.next_event_seq(&agent.session_id) {
                                            let _ = db.append_event(
                                                &agent.session_id,
                                                seq,
                                                &Utc::now().to_rfc3339(),
                                                "security_alert",
                                                &format!(
                                                    "[RISK:{}] {} (PID: {})",
                                                    alert.category, alert.message, cpid
                                                ),
                                                true,
                                            );
                                        }
                                    }
                                }
                            }

                            // Dis ag baglantilari
                            for conn in snapshot_process_connections(&family_pids) {
                                if agent.seen_connections.insert(conn.clone()) {
                                    if let Ok(seq) = db.next_event_seq(&agent.session_id) {
                                        let _ = db.append_event(
                                            &agent.session_id,
                                            seq,
                                            &Utc::now().to_rfc3339(),
                                            "network",
                                            &format!(
                                                "[NET:{}] {}:{} (PID: {})",
                                                conn.state, conn.remote_addr, conn.remote_port, conn.pid
                                            ),
                                            false,
                                        );
                                    }
                                }
                            }

                            // Claude Code transcript
                            if agent.profile == "claude" {
                                let events = harvest_claude_transcript(
                                    agent.started_sys_time,
                                    &mut agent.transcript_lines_seen,
                                );
                                for (kind, raw_text, is_err) in events {
                                    let masked = mask_secrets(&raw_text);
                                    agent.masked_count += masked.count;
                                    if let Ok(seq) = db.next_event_seq(&agent.session_id) {
                                        let _ = db.append_event(
                                            &agent.session_id,
                                            seq,
                                            &Utc::now().to_rfc3339(),
                                            &kind,
                                            &masked.text,
                                            is_err,
                                        );
                                    }
                                }
                            }
                        }
                    }

                    // Kapanan ajanlari sonlandir ve dosya farklarini kaydet
                    let finished_pids: Vec<u32> = tracked
                        .keys()
                        .copied()
                        .filter(|p| !seen_pids.contains(p))
                        .collect();

                    for pid_u32 in finished_pids {
                        if let Some(agent) = tracked.remove(&pid_u32) {
                            let after_snap =
                                capture_snapshot(&agent.cwd, &[], Some(&agent.before_snapshot))
                                    .unwrap_or_default();
                            let (changes, diff_masked) = compute_file_changes(
                                &agent.session_id,
                                &agent.before_snapshot,
                                &after_snap,
                            );
                            let total_masked = agent.masked_count + diff_masked;
                            let ended_at = Utc::now().to_rfc3339();

                            if let Ok(db) = Database::open(&db_bg) {
                                for fc in &changes {
                                    let _ = db.insert_file_change(fc);
                                    if let Ok(seq) = db.next_event_seq(&agent.session_id) {
                                        let _ = db.append_event(
                                            &agent.session_id,
                                            seq,
                                            &fc.timestamp,
                                            "file_change",
                                            &format!(
                                                "[{}] {}",
                                                fc.change_type.to_uppercase(),
                                                fc.rel_path
                                            ),
                                            false,
                                        );
                                    }
                                }
                                if let Ok(seq) = db.next_event_seq(&agent.session_id) {
                                    let _ = db.append_event(
                                        &agent.session_id,
                                        seq,
                                        &ended_at,
                                        "system",
                                        &format!(
                                            "[AUTO] Oturum tamamlandi (PID: {}) | {} dosya | {} alt surec | {} uyari",
                                            agent.pid,
                                            changes.len(),
                                            agent.seen_child_pids.len(),
                                            agent.alert_count
                                        ),
                                        false,
                                    );
                                }
                                let _ = db.finish_session(
                                    &agent.session_id,
                                    &ended_at,
                                    Some(0),
                                    "completed",
                                    total_masked as i64,
                                );
                            }
                        }
                    }

                    if let Ok(mut st) = status_bg.lock() {
                        st.enabled = true;
                        st.last_scan_at = Some(Utc::now().to_rfc3339());
                        st.active_agents = tracked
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
                            .collect();
                    }
                } else if let Ok(mut st) = status_bg.lock() {
                    st.enabled = false;
                }

                thread::sleep(Duration::from_secs(3));
            }
        });

        Self {
            db_path,
            enabled,
            status,
        }
    }

    pub fn set_enabled(&self, value: bool) {
        self.enabled.store(value, Ordering::Relaxed);
        if let Ok(mut st) = self.status.lock() {
            st.enabled = value;
        }
    }

    pub fn status(&self) -> WatcherStatus {
        self.status
            .lock()
            .map(|s| s.clone())
            .unwrap_or(WatcherStatus {
                enabled: self.enabled.load(Ordering::Relaxed),
                active_agents: Vec::new(),
                last_scan_at: None,
            })
    }

    /// Acil Durdur + Aninda Geri Al (Kill Switch): ajanin surec agacini sonlandirir ve dosyalari geri alir.
    pub fn kill_and_rollback(&self, session_id: &str, force: bool) -> Result<usize> {
        let target_pid = self
            .status()
            .active_agents
            .into_iter()
            .find(|a| a.session_id == session_id)
            .map(|a| a.pid);

        if let Some(pid) = target_pid {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &pid.to_string()])
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
            }
            thread::sleep(Duration::from_millis(600));
        }

        let db = Database::open(&self.db_path)?;
        if let Ok(seq) = db.next_event_seq(session_id) {
            let _ = db.append_event(
                session_id,
                seq,
                &Utc::now().to_rfc3339(),
                "security_alert",
                "[KILL SWITCH] Ajan surec agaci acil olarak sonlandirildi.",
                true,
            );
        }

        let rolled = rollback_session(&db, session_id, force).unwrap_or(0);
        let _ = db.finish_session(
            session_id,
            &Utc::now().to_rfc3339(),
            Some(-1),
            "killed",
            0,
        );
        if target_pid.is_none() && rolled == 0 {
            return Err(AgentFlightError::NotFound(format!(
                "Aktif ajan veya geri alinacak degisiklik bulunamadi: {}",
                session_id
            )));
        }
        Ok(rolled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cli_agents_and_ignores_self() {
        assert_eq!(detect_agent_profile("claude.exe", "claude -p test"), Some("claude"));
        assert_eq!(
            detect_agent_profile("node.exe", "node C:\\npm\\@openai\\codex\\bin\\codex.js"),
            Some("codex")
        );
        assert_eq!(detect_agent_profile("opencode.exe", "opencode"), Some("opencode"));
        assert_eq!(detect_agent_profile("AgentFlight.exe", "AgentFlight.exe"), None);
        assert_eq!(
            detect_agent_profile(
                "claude.exe",
                "C:\\Program Files\\WindowsApps\\Claude_1.0\\claude.exe"
            ),
            None
        );
    }
}
