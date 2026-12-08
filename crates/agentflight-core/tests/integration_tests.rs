use agentflight_core::{
    compute_line_diff, rollback_file_change, rollback_session, run_wrapped_command, Database,
    DiffLineKind, RunOptions,
};
use std::fs;
use tempfile::tempdir;

#[test]
fn end_to_end_wrap_mask_diff_and_safe_rollback() {
    let tmp = tempdir().expect("gecici klasor");
    let db_path = tmp.path().join("data").join("agentflight.db");
    let workdir = tmp.path().join("workspace");
    fs::create_dir_all(&workdir).unwrap();

    // Baslangic dosyasi
    let existing = workdir.join("app.txt");
    fs::write(&existing, "satir 1\nsatir 2\n").unwrap();

    // Windows ve Unix uyumlu komut: dosyayi degistir, yeni dosya olustur ve sir iceren cikti bas
    let cmd = if cfg!(target_os = "windows") {
        vec![
            "powershell".to_string(),
            "-NoProfile".to_string(),
            "-Command".to_string(),
            "Set-Content -Path app.txt -Value \"satir 1`nsatir 2 guncellendi\"; Set-Content -Path yeni.txt -Value 'merhaba'; Write-Output 'API_KEY=sk-proj-1234567890abcdef1234567890'".to_string(),
        ]
    } else {
        vec![
            "sh".to_string(),
            "-c".to_string(),
            "printf 'satir 1\\nsatir 2 guncellendi\\n' > app.txt; printf 'merhaba\\n' > yeni.txt; echo 'API_KEY=sk-proj-1234567890abcdef1234567890'".to_string(),
        ]
    };

    let result = run_wrapped_command(
        &db_path,
        RunOptions {
            profile: "claude".to_string(),
            command: cmd,
            cwd: workdir.clone(),
            echo_to_stdio: false,
        },
    )
    .expect("komut calismali");

    assert_eq!(result.status, "completed");
    assert_eq!(result.file_change_count, 2);
    assert!(
        result.masked_secret_count >= 1,
        "sir maskelenmis olmali"
    );

    let db = Database::open(&db_path).unwrap();
    let events = db.list_events(&result.session_id).unwrap();
    assert!(
        events.iter().all(|e| !e.content.contains("1234567890abcdef")),
        "ham sir veritabanina yazilmamali"
    );

    let changes = db.list_file_changes(&result.session_id).unwrap();
    assert_eq!(changes.len(), 2);

    let app_change = changes.iter().find(|c| c.rel_path == "app.txt").unwrap();
    assert_eq!(app_change.change_type, "modified");

    let diff = compute_line_diff(
        app_change.before_content.as_deref().unwrap_or(""),
        app_change.after_content.as_deref().unwrap_or(""),
    );
    assert!(diff.iter().any(|l| l.kind == DiffLineKind::Insert));
    assert!(diff.iter().any(|l| l.kind == DiffLineKind::Delete));

    // Cakisma testi: dosyayi disaridan degistir, force=false rollback reddedilmeli
    fs::write(&existing, "disaridan degistirildi\n").unwrap();
    let conflict = rollback_file_change(&db, app_change.id, false);
    assert!(conflict.is_err(), "dis degisiklikte cakisma hatasi donmeli");

    // force=true ile tum oturumu geri al
    let rolled = rollback_session(&db, &result.session_id, true).unwrap();
    assert_eq!(rolled, 2);
    assert_eq!(fs::read_to_string(&existing).unwrap(), "satir 1\nsatir 2\n");
    assert!(!workdir.join("yeni.txt").exists());
}
