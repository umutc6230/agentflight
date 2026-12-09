//! Inceleme (2026-12-08) sirasinda dogrulanan hatalarin regresyon testleri.
use agentflight_core::{
    export_session, rollback_file_change, rollback_session, run_wrapped_command, Database,
    RunOptions, RunResult,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::{tempdir, TempDir};

struct Env {
    _tmp: TempDir,
    work: PathBuf,
    db: PathBuf,
}

fn env() -> Env {
    let tmp = tempdir().unwrap();
    let work = tmp.path().join("w");
    fs::create_dir_all(&work).unwrap();
    let db = tmp.path().join("data").join("agentflight.db");
    Env { _tmp: tmp, work, db }
}

/// Platforma uygun kabukta script calistirir.
fn shell(win: &str, unix: &str) -> Vec<String> {
    if cfg!(windows) {
        vec!["powershell".into(), "-NoProfile".into(), "-Command".into(), win.into()]
    } else {
        vec!["sh".into(), "-c".into(), unix.into()]
    }
}

fn run(e: &Env, command: Vec<String>) -> RunResult {
    run_wrapped_command(
        &e.db,
        RunOptions {
            profile: "custom".into(),
            command,
            cwd: e.work.clone(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn stdout_lines(db: &Path, sid: &str) -> Vec<String> {
    Database::open(db)
        .unwrap()
        .list_events(sid)
        .unwrap()
        .into_iter()
        .filter(|e| e.kind == "stdout")
        .map(|e| e.content)
        .collect()
}

#[test]
fn force_rollback_restores_real_secret_not_mask() {
    let e = env();
    fs::write(e.work.join(".env"), "API_KEY=realsecretvalue123\n").unwrap();
    let r = run(&e, shell("Add-Content -Path .env -Value 'X=1'", "echo X=1 >> .env"));

    let db = Database::open(&e.db).unwrap();
    let changes = db.list_file_changes(&r.session_id).unwrap();
    assert!(changes[0].has_masked_secrets && changes[0].restorable);
    assert!(!changes[0].before_content.as_deref().unwrap().contains("realsecret"));

    rollback_session(&db, &r.session_id, true).unwrap();
    assert_eq!(
        fs::read_to_string(e.work.join(".env")).unwrap(),
        "API_KEY=realsecretvalue123\n"
    );
}

#[test]
fn non_utf8_and_binary_files_roll_back_byte_for_byte() {
    let e = env();
    let legacy = [0x67u8, 0xFE, 0x6C, 0x0A]; // windows-1254 "gsl"
    let binary = [0u8, 1, 2, 3, 255];
    fs::write(e.work.join("tr.txt"), legacy).unwrap();
    fs::write(e.work.join("a.bin"), binary).unwrap();
    let r = run(
        &e,
        shell(
            "[IO.File]::AppendAllText('tr.txt','z'); [IO.File]::WriteAllBytes('a.bin',[byte[]](9,9))",
            "printf z >> tr.txt; printf '\\011\\011' > a.bin",
        ),
    );

    let db = Database::open(&e.db).unwrap();
    assert_eq!(rollback_session(&db, &r.session_id, false).unwrap(), 2);
    assert_eq!(fs::read(e.work.join("tr.txt")).unwrap(), legacy);
    assert_eq!(fs::read(e.work.join("a.bin")).unwrap(), binary);
}

#[test]
fn session_rollback_is_all_or_nothing_and_checks_deleted_files() {
    let e = env();
    fs::write(e.work.join("a.txt"), "a eski\n").unwrap();
    fs::write(e.work.join("b.txt"), "b eski\n").unwrap();
    let r = run(
        &e,
        shell(
            "Set-Content a.txt 'a yeni'; Remove-Item b.txt",
            "echo 'a yeni' > a.txt; rm b.txt",
        ),
    );
    // Silinen dosya disaridan yeniden olusturuldu: cakisma
    fs::write(e.work.join("b.txt"), "kullanici yeniden yazdi\n").unwrap();
    let a_after = fs::read(e.work.join("a.txt")).unwrap();

    let db = Database::open(&e.db).unwrap();
    let err = rollback_session(&db, &r.session_id, false).unwrap_err().to_string();
    assert!(err.contains("b.txt"), "{err}");
    assert!(err.contains("hicbir dosyaya dokunulmadi"), "{err}");
    // a.txt'ye dokunulmamis olmali (yarim geri alma yok)
    assert_eq!(fs::read(e.work.join("a.txt")).unwrap(), a_after);
    assert_eq!(
        fs::read_to_string(e.work.join("b.txt")).unwrap(),
        "kullanici yeniden yazdi\n"
    );

    // Tekil geri alma ayni kontrolu yapar
    let b = db
        .list_file_changes(&r.session_id)
        .unwrap()
        .into_iter()
        .find(|c| c.rel_path == "b.txt")
        .unwrap();
    assert!(rollback_file_change(&db, b.id, false).is_err());
}

#[test]
fn invalid_utf8_line_does_not_stop_logging() {
    let e = env();
    let r = run(
        &e,
        shell(
            "$o=[Console]::OpenStandardOutput(); $b=[byte[]](0x61,0x0A,0xFE,0x0A,0x63,0x0A); $o.Write($b,0,$b.Length)",
            "printf 'a\\n\\376\\nc\\n'",
        ),
    );
    let lines = stdout_lines(&e.db, &r.session_id);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], "a");
    assert_eq!(lines[2], "c");
}

#[cfg(windows)]
#[test]
fn cmd_builtin_turkish_output_is_recorded() {
    let e = env();
    let r = run(&e, vec!["echo".into(), "şğü".into()]);
    let lines = stdout_lines(&e.db, &r.session_id);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("ğ") || lines[0].contains("ş"), "{lines:?}");
}

#[test]
fn multiline_private_key_in_output_is_masked() {
    let e = env();
    let r = run(
        &e,
        shell(
            "Write-Output '-----BEGIN PRIVATE KEY-----'; Write-Output 'MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7'; Write-Output '-----END PRIVATE KEY-----'; Write-Output 'apiKey: \"abcd1234efgh5678\"'",
            "echo '-----BEGIN PRIVATE KEY-----'; echo 'MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7'; echo '-----END PRIVATE KEY-----'; echo 'apiKey: \"abcd1234efgh5678\"'",
        ),
    );
    let joined = stdout_lines(&e.db, &r.session_id).join("\n");
    assert!(!joined.contains("MIIEvQIBADAN"), "{joined}");
    assert!(!joined.contains("abcd1234efgh"), "{joined}");
    assert!(r.masked_secret_count >= 2);
}

#[test]
fn cancel_flag_stops_child_and_marks_interrupted() {
    let e = env();
    fs::write(e.work.join("x.txt"), "x").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = Arc::clone(&cancel);
    let changed = e.work.join("x.txt");
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !fs::read(&changed).is_ok_and(|data| data.windows(7).any(|s| s == b"degisti"))
            && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        c2.store(true, Ordering::SeqCst);
    });
    let started = std::time::Instant::now();
    let r = run_wrapped_command(
        &e.db,
        RunOptions {
            profile: "custom".into(),
            command: shell(
                "Set-Content x.txt degisti; Start-Sleep -Seconds 60",
                "echo degisti > x.txt; sleep 60",
            ),
            cwd: e.work.clone(),
            hide_console: true,
            cancel: Some(cancel),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(started.elapsed().as_secs() < 30, "iptal calismadi");
    assert_eq!(r.status, "interrupted");
    // Durdurulsa bile dosya farki kaydedilir
    assert_eq!(r.file_change_count, 1);
}

#[test]
fn live_events_and_preassigned_session_id() {
    let e = env();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = Arc::clone(&seen);
    let r = run_wrapped_command(
        &e.db,
        RunOptions {
            profile: "codex".into(),
            command: shell("Write-Output canli", "echo canli"),
            cwd: e.work.clone(),
            session_id: Some("onceden-verilen".into()),
            on_event: Some(Arc::new(move |ev| s2.lock().unwrap().push(ev.content.clone()))),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.session_id, "onceden-verilen");
    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|c| c == "canli"), "{seen:?}");
}

#[test]
fn db_inside_workspace_is_not_recorded_as_change() {
    let e = env();
    let db_in_work = e.work.join("data").join("agentflight.db");
    let r = run_wrapped_command(
        &db_in_work,
        RunOptions {
            profile: "custom".into(),
            command: shell("Write-Output hi", "echo hi"),
            cwd: e.work.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.file_change_count, 0);
}

#[test]
fn export_markdown_and_json_stay_masked() {
    let e = env();
    let r = run(
        &e,
        shell(
            "Write-Output 'TOKEN=supersecret99'; Set-Content yeni.txt merhaba",
            "echo 'TOKEN=supersecret99'; echo merhaba > yeni.txt",
        ),
    );
    let db = Database::open(&e.db).unwrap();
    let md = export_session(&db, &r.session_id, "md").unwrap();
    assert!(md.contains("# AgentFlight oturumu"));
    assert!(md.contains("yeni.txt"));
    assert!(md.contains("+merhaba"));
    assert!(!md.contains("supersecret99"));
    let json = export_session(&db, &r.session_id, "json").unwrap();
    assert!(json.contains("\"file_changes\""));
    assert!(!json.contains("supersecret99"));
    assert!(export_session(&db, &r.session_id, "pdf").is_err());
}

#[test]
fn missing_cwd_is_rejected_before_session_is_created() {
    let e = env();
    let err = run_wrapped_command(
        &e.db,
        RunOptions {
            profile: "custom".into(),
            command: vec!["echo".into()],
            cwd: e.work.join("yok"),
            ..Default::default()
        },
    );
    assert!(err.is_err());
}

#[test]
fn custom_mask_applies_to_command_output_and_file_diff() {
    let e = env();
    fs::create_dir_all(e.db.parent().unwrap()).unwrap();
    fs::write(e.db.with_file_name("masking-rules.json"), r#"["ACME-[0-9]+"]"#).unwrap();
    let r = run(&e, shell(
        "Write-Output ACME-123; Set-Content note.txt ACME-456",
        "echo ACME-123; echo ACME-456 > note.txt",
    ));
    let db = Database::open(&e.db).unwrap();
    let session = db.get_session(&r.session_id).unwrap();
    assert!(!session.command.contains("ACME-"));
    assert!(stdout_lines(&e.db, &r.session_id).join("").contains("[MASKED:CUSTOM]"));
    let changes = db.list_file_changes(&r.session_id).unwrap();
    assert!(changes[0].after_content.as_ref().unwrap().contains("[MASKED:CUSTOM]"));
    agentflight_core::snapshot::preview_rollback(&db, &changes[0], false).unwrap();
    assert!(e.work.join("note.txt").exists());
}

#[test]
fn oversized_output_is_omitted_and_marks_recording_incomplete() {
    let e = env();
    let r = run(&e, shell(
        "Write-Output ('x' * 1050000); Write-Output finished",
        "head -c 1050000 /dev/zero | tr '\\\\0' x; echo; echo finished",
    ));
    assert_eq!(r.status, "incomplete");
    assert_eq!(stdout_lines(&e.db, &r.session_id), vec!["finished"]);
}
