use crate::db::{Database, SessionRecord};
use crate::error::{AgentFlightError, Result};
use crate::profiles::BuiltinProfile;
use crate::secret::mask_secrets;
use crate::snapshot::{capture_snapshot, compute_file_changes};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunOptions {
    pub profile: String,
    pub command: Vec<String>,
    pub cwd: PathBuf,
    pub echo_to_stdio: bool,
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

fn looks_like_error(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("error:")
        || lower.contains("fatal:")
        || lower.contains("exception")
        || lower.contains("traceback")
        || lower.contains("panic")
        || lower.contains("failed")
}

/// Bir CLI komutunu kara kutu sarmalayici icinde calistirir.
pub fn run_wrapped_command(db_path: &Path, opts: RunOptions) -> Result<RunResult> {
    if opts.command.is_empty() {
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

    let raw_cmd = opts.command.join(" ");
    let masked_cmd = mask_secrets(&raw_cmd);
    let session_id = Uuid::new_v4().to_string();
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

    db.append_event(
        &session_id,
        1,
        &started_at,
        "command",
        &masked_cmd.text,
        false,
    )?;

    // Baslamadan once calisma dizini anlik goruntusunu al
    let before_snapshot = capture_snapshot(&cwd)?;

    // Alt sureci baslat (Windows'ta .cmd/.bat ve yerlesik komutlar icin cmd /C destegi)
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.arg("/C");
        c.args(&opts.command);
        c
    } else {
        let mut c = Command::new(&opts.command[0]);
        c.args(&opts.command[1..]);
        c
    };

    cmd.current_dir(&cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let ended_at = Utc::now().to_rfc3339();
            let err_msg = format!("Komut baslatilamadi: {}", e);
            db.append_event(&session_id, 2, &ended_at, "error", &err_msg, true)?;
            db.finish_session(
                &session_id,
                &ended_at,
                Some(-1),
                "failed",
                masked_cmd.count as i64,
            )?;
            return Err(AgentFlightError::Io(e));
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let db_arc = Arc::new(Mutex::new(db));
    let seq_counter = Arc::new(AtomicI64::new(2));
    let masked_counter = Arc::new(AtomicUsize::new(masked_cmd.count));
    let error_counter = Arc::new(AtomicUsize::new(0));

    let out_handle = stdout.map(|out| {
        let db_clone = Arc::clone(&db_arc);
        let seq_clone = Arc::clone(&seq_counter);
        let mask_clone = Arc::clone(&masked_counter);
        let err_clone = Arc::clone(&error_counter);
        let sid = session_id.clone();
        let echo = opts.echo_to_stdio;

        thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(std::result::Result::ok) {
                if echo {
                    println!("{}", line);
                }
                let masked = mask_secrets(&line);
                if masked.count > 0 {
                    mask_clone.fetch_add(masked.count, Ordering::Relaxed);
                }
                let is_err = looks_like_error(&masked.text);
                if is_err {
                    err_clone.fetch_add(1, Ordering::Relaxed);
                }
                let seq = seq_clone.fetch_add(1, Ordering::SeqCst);
                if let Ok(guard) = db_clone.lock() {
                    let _ = guard.append_event(
                        &sid,
                        seq,
                        &Utc::now().to_rfc3339(),
                        "stdout",
                        &masked.text,
                        is_err,
                    );
                }
            }
        })
    });

    let err_handle = stderr.map(|err| {
        let db_clone = Arc::clone(&db_arc);
        let seq_clone = Arc::clone(&seq_counter);
        let mask_clone = Arc::clone(&masked_counter);
        let err_clone = Arc::clone(&error_counter);
        let sid = session_id.clone();
        let echo = opts.echo_to_stdio;

        thread::spawn(move || {
            let reader = BufReader::new(err);
            for line in reader.lines().map_while(std::result::Result::ok) {
                if echo {
                    eprintln!("{}", line);
                }
                let masked = mask_secrets(&line);
                if masked.count > 0 {
                    mask_clone.fetch_add(masked.count, Ordering::Relaxed);
                }
                err_clone.fetch_add(1, Ordering::Relaxed);
                let seq = seq_clone.fetch_add(1, Ordering::SeqCst);
                if let Ok(guard) = db_clone.lock() {
                    let _ = guard.append_event(
                        &sid,
                        seq,
                        &Utc::now().to_rfc3339(),
                        "stderr",
                        &masked.text,
                        true,
                    );
                }
            }
        })
    });

    let exit_status = child.wait()?;
    if let Some(h) = out_handle {
        let _ = h.join();
    }
    if let Some(h) = err_handle {
        let _ = h.join();
    }

    // Bitince calisma dizini farklarini hesapla
    let after_snapshot = capture_snapshot(&cwd)?;
    let (file_changes, diff_masked) =
        compute_file_changes(&session_id, &before_snapshot, &after_snapshot);
    let total_masked = masked_counter.load(Ordering::Relaxed) + diff_masked;
    let total_errors = error_counter.load(Ordering::Relaxed);

    let exit_code = exit_status.code();
    let status = if exit_status.success() {
        "completed"
    } else {
        "failed"
    };
    let ended_at = Utc::now().to_rfc3339();

    if let Ok(guard) = db_arc.lock() {
        for fc in &file_changes {
            let _ = guard.insert_file_change(fc);
            let seq = seq_counter.fetch_add(1, Ordering::SeqCst);
            let _ = guard.append_event(
                &session_id,
                seq,
                &fc.timestamp,
                "file_change",
                &format!("[{}] {}", fc.change_type.to_uppercase(), fc.rel_path),
                false,
            );
        }
        let _ = guard.finish_session(
            &session_id,
            &ended_at,
            exit_code,
            status,
            total_masked as i64,
        );
    }

    Ok(RunResult {
        session_id,
        exit_code,
        status: status.to_string(),
        file_change_count: file_changes.len(),
        error_count: total_errors,
        masked_secret_count: total_masked,
    })
}
