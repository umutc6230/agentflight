use crate::db::{Database, EventRecord, SessionRecord};
use crate::decode::decode_output_line;
use crate::error::{AgentFlightError, Result};
use crate::profiles::BuiltinProfile;
use crate::secret::{mask_secrets, LineMasker};
use crate::snapshot::{capture_snapshot, compute_file_changes, store_backups};
use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Kaydedilen her olay icin cagrilir (canli akis). Okuyucu thread'lerden cagrilabilir.
pub type EventSink = Arc<dyn Fn(&EventRecord) + Send + Sync>;

#[derive(Clone, Default)]
pub struct RunOptions {
    pub profile: String,
    pub command: Vec<String>,
    pub cwd: PathBuf,
    /// Ciktiyi ayni zamanda kendi stdout/stderr'ine yaz (CLI)
    pub echo_to_stdio: bool,
    /// stdin/stdout/stderr dogrudan devralinir (TUI ajanlar icin); cikti kaydedilmez,
    /// komut + dosya farklari + cikis kodu kaydedilir
    pub interactive: bool,
    /// Windows'ta alt surec icin konsol penceresi acma (GUI)
    pub hide_console: bool,
    /// Onceden belirlenmis oturum kimligi (GUI canli akis icin)
    pub session_id: Option<String>,
    /// `true` olunca alt surec durdurulur ve oturum `interrupted` olur
    pub cancel: Option<Arc<AtomicBool>>,
    pub on_event: Option<EventSink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunResult {
    pub session_id: String,
    pub exit_code: Option<i32>,
    pub status: String,
    pub file_change_count: usize,
    pub error_count: usize,
    pub masked_secret_count: usize,
}

const HEARTBEAT_EVERY: Duration = Duration::from_secs(5);
const READER_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
/// Ctrl+C'yi alan alt surece kapanmasi icin taninan sure
const CANCEL_GRACE: Duration = Duration::from_secs(3);
/// Windows STATUS_CONTROL_C_EXIT
const WINDOWS_CTRL_C_EXIT: i32 = 0xC000013Au32 as i32;

/// Satirin hata bildirdigini tahmin eder; "0 failed", "no errors" gibi basari ozetlerini disarida tutar.
pub fn looks_like_error(line: &str) -> bool {
    static ERR: OnceLock<Regex> = OnceLock::new();
    static OK: OnceLock<Regex> = OnceLock::new();
    let err = ERR.get_or_init(|| {
        Regex::new(r"(?i)\b(error|errors|fatal|panic|panicked|exception|traceback|failed|failure)\b")
            .expect("gecerli regex")
    });
    let ok = OK.get_or_init(|| {
        Regex::new(r"(?i)\b0\s+(errors?|failed|failures?)\b|\bno\s+errors?\b|\berrors?:\s*0\b")
            .expect("gecerli regex")
    });
    err.is_match(line) && !ok.is_match(line)
}

/// Dusurulunce bayragi kaldirir; arka plan thread'lerini her donus yolunda durdurur.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Olaylari DB'ye yazan ve canli akisa ileten ortak yazici.
struct EventWriter {
    db: Mutex<Database>,
    session_id: String,
    seq: AtomicI64,
    write_failures: AtomicUsize,
    closed: AtomicBool,
    sink: Option<EventSink>,
    custom: crate::secret::CustomRules,
}

impl EventWriter {
    fn emit(&self, kind: &str, content: &str, is_error: bool) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let seq = self.seq.fetch_add(1, Ordering::SeqCst);
        let timestamp = Utc::now().to_rfc3339();
        let inserted = match self.db.lock() {
            Ok(db) => db.append_event(&self.session_id, seq, &timestamp, kind, content, is_error),
            Err(_) => Err(AgentFlightError::InvalidInput("DB kilidi zehirlendi".into())),
        };
        match inserted {
            Ok(id) => {
                if let Some(sink) = &self.sink {
                    sink(&EventRecord {
                        id,
                        session_id: self.session_id.clone(),
                        seq,
                        timestamp,
                        kind: kind.to_string(),
                        content: content.to_string(),
                        is_error,
                    });
                }
            }
            Err(_) => {
                self.write_failures.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    stream: R,
    kind: &'static str,
    writer: Arc<EventWriter>,
    masked: Arc<AtomicUsize>,
    errors: Arc<AtomicUsize>,
    echo: bool,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut masker = LineMasker::new();
        let mut buf = Vec::new();
        loop {
            buf.clear();
            // Bayt bazli okuma: gecersiz UTF-8 okumayi asla durdurmaz, boru hep bosaltilir
            const MAX_LINE: usize = 1024 * 1024;
            match Read::by_ref(&mut reader).take((MAX_LINE + 1) as u64).read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let echo_bytes = |data: &[u8]| {
                if echo {
                    let _ = if kind == "stderr" {
                        std::io::stderr().write_all(data)
                    } else {
                        std::io::stdout().write_all(data)
                    };
                }
            };
            echo_bytes(&buf);
            if buf.len() > MAX_LINE {
                // Scan boundaries even in omitted lines so a following PEM body stays masked.
                let mut tail = Vec::new();
                loop {
                    tail.extend_from_slice(&buf);
                    masker.observe_pem_boundaries(&String::from_utf8_lossy(&tail));
                    let keep_from = tail.len().saturating_sub(100);
                    tail.drain(..keep_from);
                    if buf.ends_with(b"\n") { break; }
                    buf.clear();
                    match Read::by_ref(&mut reader).take(65536).read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => echo_bytes(&buf),
                    }
                }
                writer.emit("system", "Output line exceeded 1 MiB and was omitted.", true);
                writer.write_failures.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let line = decode_output_line(&buf);
            let mut m = masker.mask_line(&line);
            writer.custom.apply(&mut m);
            masked.fetch_add(m.count, Ordering::Relaxed);
            let is_err = looks_like_error(&m.text);
            if is_err {
                errors.fetch_add(1, Ordering::Relaxed);
            }
            writer.emit(kind, &m.text, is_err);
        }
    })
}

fn build_command(opts: &RunOptions, cwd: &Path) -> Command {
    #[cfg(windows)]
    let mut cmd = match crate::cmdline::resolve_program(&opts.command[0], cwd) {
        Some(program) => {
            let mut c = Command::new(program);
            c.args(&opts.command[1..]);
            c
        }
        // Yerlesik komutlar (echo, dir...) icin kabuk
        None => {
            let mut c = Command::new("cmd");
            c.arg("/C").args(&opts.command);
            c
        }
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new(&opts.command[0]);
        c.args(&opts.command[1..]);
        c
    };

    #[cfg(unix)]
    if separate_process_group(opts) {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.current_dir(cwd);
    if opts.interactive {
        cmd.stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
    } else {
        cmd.stdin(if opts.echo_to_stdio {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    }

    #[cfg(windows)]
    if opts.hide_console {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Alt sureci ve (Windows'ta) tum alt agacini sonlandirir.
#[cfg(unix)]
fn separate_process_group(opts: &RunOptions) -> bool {
    use std::io::IsTerminal;
    !opts.interactive && (!opts.echo_to_stdio || !std::io::stdin().is_terminal())
}

fn kill_tree(child: &mut Child, _opts: &RunOptions) {
    #[cfg(unix)]
    if separate_process_group(_opts) {
        // Only non-interactive children are assigned their own process group.
        let _ = Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .status();
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    let _ = child.kill();
}

/// Bir CLI komutunu kara kutu sarmalayici icinde calistirir.
pub fn run_wrapped_command(db_path: &Path, opts: RunOptions) -> Result<RunResult> {
    if opts.command.is_empty() || opts.command[0].trim().is_empty() {
        return Err(AgentFlightError::InvalidInput(
            "Calistirilacak komut bos olamaz".into(),
        ));
    }

    let profile = BuiltinProfile::from_str_lossy(&opts.profile);
    let cwd = if opts.cwd.as_os_str().is_empty() {
        std::env::current_dir()?
    } else {
        opts.cwd.clone()
    };
    if !cwd.is_dir() {
        return Err(AgentFlightError::InvalidInput(format!(
            "Calisma dizini bulunamadi: {}",
            cwd.display()
        )));
    }

    let cwd = std::fs::canonicalize(cwd)?;
    let custom = crate::secret::CustomRules::load(&db_path.with_file_name("masking-rules.json"))?;
    let mut masked_cmd = mask_secrets(&opts.command.join(" "));
    custom.apply(&mut masked_cmd);
    let session_id = opts
        .session_id
        .clone()
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let started_at = Utc::now().to_rfc3339();

    let db = Database::open(db_path)?;
    db.create_session(&SessionRecord {
        id: session_id.clone(),
        agent_profile: profile.as_str().to_string(),
        command: masked_cmd.text.clone(),
        cwd: cwd.to_string_lossy().into_owned(),
        started_at: started_at.clone(),
        ended_at: None,
        exit_code: None,
        status: "running".to_string(),
        masked_secret_count: masked_cmd.count as i64,
    })?;

    // AgentFlight'in kendi dosyalari (DB, WAL, yedekler) calisma dizinindeyse izlenmez
    let mut exclude: Vec<PathBuf> = ["", "-wal", "-shm", "-journal"]
        .iter()
        .map(|suffix| {
            let mut os = db_path.as_os_str().to_owned();
            os.push(suffix);
            PathBuf::from(os)
        })
        .collect();
    if let Some(blobs) = db.blob_dir() {
        exclude.push(blobs.to_path_buf());
    }

    let writer = Arc::new(EventWriter {
        db: Mutex::new(db),
        session_id: session_id.clone(),
        seq: AtomicI64::new(1),
        write_failures: AtomicUsize::new(0),
        closed: AtomicBool::new(false),
        sink: opts.on_event.clone(),
        custom,
    });
    writer.emit("command", &masked_cmd.text, false);

    // Heartbeat ayri thread'de: uzun snapshot'lar (buyuk klasor) sirasinda da oturum "canli" gorunur
    let heartbeat_stop = Arc::new(AtomicBool::new(false));
    let heartbeat = {
        let writer = Arc::clone(&writer);
        let stop = Arc::clone(&heartbeat_stop);
        let sid = session_id.clone();
        thread::spawn(move || {
            let mut last = Instant::now();
            while !stop.load(Ordering::SeqCst) {
                if last.elapsed() >= HEARTBEAT_EVERY {
                    if let Ok(db) = writer.db.lock() {
                        let _ = db.touch_heartbeat(&sid);
                    }
                    last = Instant::now();
                }
                thread::sleep(Duration::from_millis(200));
            }
        })
    };
    // Erken donuslerde (`?`) de thread durur
    let heartbeat_guard = StopOnDrop(Arc::clone(&heartbeat_stop));
    if opts.interactive {
        writer.emit(
            "system",
            "Etkilesimli mod: ajan ciktisi terminale gider ve kaydedilmez; dosya farklari kaydedilir.",
            false,
        );
    }

    let before = capture_snapshot(&cwd, &exclude, None)?;
    for w in before.warnings() {
        writer.emit("system", &w, true);
    }

    let finish = |exit_code: Option<i32>, status: &str, masked: i64| -> Result<()> {
        let ended_at = Utc::now().to_rfc3339();
        let db = writer
            .db
            .lock()
            .map_err(|_| AgentFlightError::InvalidInput("DB kilidi zehirlendi".into()))?;
        db.finish_session(&session_id, &ended_at, exit_code, status, masked)
    };

    let mut child = match build_command(&opts, &cwd).spawn() {
        Ok(c) => c,
        Err(e) => {
            writer.emit("error", &format!("Komut baslatilamadi: {}", e), true);
            drop(heartbeat_guard);
            finish(Some(-1), "failed", masked_cmd.count as i64)?;
            return Err(AgentFlightError::Io(e));
        }
    };

    let masked_counter = Arc::new(AtomicUsize::new(masked_cmd.count));
    let error_counter = Arc::new(AtomicUsize::new(0));
    let mut readers = Vec::new();
    if let Some(out) = child.stdout.take() {
        readers.push(spawn_reader(
            out,
            "stdout",
            Arc::clone(&writer),
            Arc::clone(&masked_counter),
            Arc::clone(&error_counter),
            opts.echo_to_stdio,
        ));
    }
    if let Some(err) = child.stderr.take() {
        readers.push(spawn_reader(
            err,
            "stderr",
            Arc::clone(&writer),
            Arc::clone(&masked_counter),
            Arc::clone(&error_counter),
            opts.echo_to_stdio,
        ));
    }

    // Bekleme dongusu: iptal ve cikis
    let mut cancel_seen: Option<Instant> = None;
    let mut killed = false;
    let grace = if opts.hide_console {
        Duration::ZERO
    } else {
        CANCEL_GRACE
    };
    let exit_status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let cancelled = opts
            .cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst));
        if cancelled {
            let since = *cancel_seen.get_or_insert_with(|| {
                #[cfg(unix)]
                if separate_process_group(&opts) && !opts.hide_console {
                    let _ = Command::new("/bin/kill").args(["-INT", "--", &format!("-{}", child.id())]).status();
                }
                writer.emit("system", "Durdurma istegi alindi.", false);
                Instant::now()
            });
            if !killed && since.elapsed() >= grace {
                kill_tree(&mut child, &opts);
                killed = true;
            }
        }
        thread::sleep(Duration::from_millis(100));
    };

    // Torun surecler boruyu tutuyorsa sonsuza kadar bekleme
    let drain_deadline = Instant::now() + READER_DRAIN_TIMEOUT;
    while readers.iter().any(|h| !h.is_finished()) && Instant::now() < drain_deadline {
        thread::sleep(Duration::from_millis(50));
    }
    if readers.iter().any(|h| !h.is_finished()) {
        writer.emit(
            "system",
            "Alt surecin baslattigi arka plan islemleri ciktiyi acik tutuyor; kalan cikti kaydedilmedi.",
            false,
        );
    }

    let exit_code = exit_status.code();
    let status = if cancel_seen.is_some() || exit_code.is_none() || exit_code == Some(WINDOWS_CTRL_C_EXIT) {
        "interrupted"
    } else if exit_status.success() {
        "completed"
    } else {
        "failed"
    };

    let after = capture_snapshot(&cwd, &exclude, Some(&before))?;
    for warning in after.warnings() { writer.emit("system", &warning, true); }
    let incomplete_scan = before.truncated || after.truncated || before.unreadable + after.unreadable > 0;
    let (mut file_changes, mut diff_masked) = compute_file_changes(&session_id, &before, &after);
    for change in &mut file_changes {
        for text in [&mut change.before_content, &mut change.after_content].into_iter().flatten() {
            let mut result = crate::MaskResult { text: std::mem::take(text), count: 0 };
            writer.custom.apply(&mut result);
            *text = result.text;
            diff_masked += result.count;
            change.has_masked_secrets |= result.count > 0;
        }
    }
    let total_masked = masked_counter.load(Ordering::Relaxed) + diff_masked;

    {
        let db = writer
            .db
            .lock()
            .map_err(|_| AgentFlightError::InvalidInput("DB kilidi zehirlendi".into()))?;
        for fc in &file_changes {
            if db.insert_file_change(fc).is_err() {
                writer.write_failures.fetch_add(1, Ordering::Relaxed);
            }
        }
        // Kayitlar once yazilir ki eszamanli bir temizlik (gc) yeni yedekleri silmesin
        let missing = store_backups(&db, &before, &file_changes);
        drop(db);
        for fc in &file_changes {
            writer.emit(
                "file_change",
                &format!("[{}] {}", fc.change_type.to_uppercase(), fc.rel_path),
                false,
            );
        }
        if missing > 0 {
            writer.emit(
                "system",
                &format!("{missing} dosyanin ham yedegi yok; bu dosyalar otomatik geri alinamaz."),
                true,
            );
        }
    }

    let failures = writer.write_failures.load(Ordering::Relaxed);
    if failures > 0 {
        writer.emit(
            "system",
            &format!("{failures} kayit eksik (satir siniri veya yazma hatasi)."),
            true,
        );
        if opts.echo_to_stdio {
            eprintln!("[AgentFlight] Uyari: {failures} kayit veritabanina yazilamadi.");
        }
    }

    drop(heartbeat_guard);
    let _ = heartbeat.join();
    let status = if status == "completed" && (failures > 0 || incomplete_scan) { "incomplete" } else { status };
    finish(exit_code, status, total_masked as i64)?;
    writer.closed.store(true, Ordering::SeqCst);

    Ok(RunResult {
        session_id,
        exit_code,
        status: status.to_string(),
        file_change_count: file_changes.len(),
        error_count: error_counter.load(Ordering::Relaxed),
        masked_secret_count: total_masked,
    })
}

#[cfg(test)]
mod tests {
    use super::looks_like_error;

    #[test]
    fn error_heuristic_skips_success_summaries() {
        assert!(looks_like_error("error: could not compile"));
        assert!(looks_like_error("Traceback (most recent call last):"));
        assert!(looks_like_error("test foo ... FAILED"));
        assert!(!looks_like_error("Testler gecti: 14 passed, 0 failed."));
        assert!(!looks_like_error("Compiled with no errors"));
        assert!(!looks_like_error("errorHandler.ts guncellendi"));
        assert!(!looks_like_error("   Compiling serde v1.0"));
    }
}
