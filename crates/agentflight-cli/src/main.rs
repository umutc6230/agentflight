use agentflight_core::{
    default_db_path, export_session, rollback_file_change, rollback_session, run_wrapped_command,
    Database, RunOptions, RunResult,
};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const ABOUT_TEXT: &str = "AgentFlight - AI kodlama ajanlari icin kara kutu (black-box flight recorder)\n\
Urun sahibi: Umut Celik | X: https://x.com/umutc6230 | GitHub: https://github.com/umutc6230";

#[derive(Parser, Debug)]
#[command(
    name = "agentflight-cli",
    version,
    about = ABOUT_TEXT,
    long_about = ABOUT_TEXT
)]
struct Cli {
    /// SQLite veritabani yolu (varsayilan: portable data/agentflight.db)
    #[arg(long, global = true)]
    db: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Bir CLI ajanini veya komutu kara kutu icinde calistir
    Run {
        /// Ajan profili: claude, codex, opencode, custom
        #[arg(short, long, default_value = "custom")]
        profile: String,

        /// Calisma dizini (varsayilan: mevcut dizin)
        #[arg(short, long)]
        cwd: Option<PathBuf>,

        /// Etkilesimli (TUI) ajanlar icin: terminal dogrudan ajana verilir,
        /// cikti kaydedilmez; komut, dosya farklari ve cikis kodu kaydedilir
        #[arg(short, long, default_value_t = false)]
        interactive: bool,

        /// Calistirilacak komut ve argumanlari
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        cmd: Vec<String>,
    },

    /// Kayitli ucus oturumlarini listele
    List {
        /// Gosterilecek maksimum kayit sayisi
        #[arg(short, long, default_value_t = 20)]
        limit: i64,
    },

    /// Bir oturumdaki (veya tek bir dosyadaki) degisiklikleri guvenle geri al
    Rollback {
        /// Geri alinacak oturum ID'si
        session_id: String,

        /// Yalnizca bu dosya degisikligini geri al (ID: `export` ciktisinda)
        #[arg(long)]
        change: Option<i64>,

        /// Check rollback targets and backups without writing files
        #[arg(long)]
        dry_run: bool,

        /// Dosya oturumdan sonra degistirilmis olsa bile geri al (maskeli icerik asla yazilmaz)
        #[arg(long, default_value_t = false)]
        force: bool,
    },

    /// Oturumu Markdown veya JSON olarak disari aktar (icerik maskelidir)
    Export {
        session_id: String,

        /// Bicim: md veya json
        #[arg(short, long, default_value = "md")]
        format: String,

        /// Cikti dosyasi (verilmezse ekrana yazar)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Belirtilen gunden eski oturumlari ve kullanilmayan yedekleri sil
    Prune {
        #[arg(long, default_value_t = 30)]
        older_than_days: i64,
    },
}

/// Ajan cikis kodunu kendi cikis kodumuza tasir; sifirdan farkli kod hicbir zaman 0'a dusmez.
fn exit_code_for(res: &RunResult) -> ExitCode {
    match (res.status.as_str(), res.exit_code) {
        ("completed", _) => ExitCode::SUCCESS,
        (_, Some(code)) => {
            let low = (code & 0xFF) as u8;
            ExitCode::from(if low == 0 { 1 } else { low })
        }
        (_, None) => ExitCode::from(130),
    }
}

/// Oturum ID'sinin ilk birkac karakteriyle de calisabilmek icin tam ID'yi bulur.
fn resolve_session_id(db: &Database, prefix: &str) -> Result<String, String> {
    if db.get_session(prefix).is_ok() {
        return Ok(prefix.to_string());
    }
    let matches: Vec<String> = db
        .list_sessions(10_000)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| s.session.id)
        .filter(|id| id.starts_with(prefix))
        .collect();
    match matches.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!("Oturum bulunamadi: {prefix}")),
        _ => Err(format!("'{prefix}' birden fazla oturumla eslesiyor; daha uzun ID verin.")),
    }
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("[AgentFlight Hata] {msg}");
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let db_path = cli.db.unwrap_or_else(default_db_path);

    match cli.command {
        Commands::Run {
            profile,
            cwd,
            interactive,
            cmd,
        } => {
            let workdir = cwd.unwrap_or_else(|| {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
            });

            // Ctrl+C ajana gider; sarmalayici olmez ki dosya farklarini kaydedip oturumu kapatabilsin.
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&cancel);
            let _ = ctrlc::set_handler(move || {
                // Etkilesimli ajanlar Ctrl+C'yi kendileri yorumlar (or. turu iptal); durdurma yalniz ciktisi kaydedilen modda
                if !interactive {
                    flag.store(true, Ordering::SeqCst);
                }
            });

            let opts = RunOptions {
                profile,
                command: cmd,
                cwd: workdir,
                echo_to_stdio: true,
                interactive,
                cancel: Some(cancel),
                ..Default::default()
            };

            match run_wrapped_command(&db_path, opts) {
                Ok(res) => {
                    eprintln!(
                        "\n[AgentFlight] Oturum: {} | Durum: {} | Degisen dosya: {} | Hata: {} | Maskelenen sir: {}",
                        res.session_id,
                        res.status,
                        res.file_change_count,
                        res.error_count,
                        res.masked_secret_count
                    );
                    exit_code_for(&res)
                }
                Err(err) => fail(err),
            }
        }
        Commands::List { limit } => {
            match Database::open(&db_path).and_then(|db| db.list_sessions(limit)) {
                Ok(sessions) if sessions.is_empty() => {
                    println!("Henuz kayitli ucus oturumu yok.");
                    ExitCode::SUCCESS
                }
                Ok(sessions) => {
                    for s in sessions {
                        println!(
                            "{} | {:<8} | {:<11} | dosya:{} hata:{} sir:{} | {}",
                            s.session.id.chars().take(8).collect::<String>(),
                            s.session.agent_profile,
                            s.session.status,
                            s.file_change_count,
                            s.error_count,
                            s.session.masked_secret_count,
                            s.session.command
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(err) => fail(err),
            }
        }
        Commands::Rollback {
            session_id,
            change,
            dry_run,
            force,
        } => {
            let db = match Database::open(&db_path) {
                Ok(db) => db,
                Err(e) => return fail(e),
            };
            let sid = match resolve_session_id(&db, &session_id) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            let changes = match db.list_file_changes(&sid) {
                Ok(rows) => rows,
                Err(e) => return fail(e),
            };
            if change.is_some_and(|id| !changes.iter().any(|fc| fc.id == id)) {
                return fail("Change does not belong to this session");
            }
            if dry_run {
                let mut blocked = false;
                for fc in changes.iter().filter(|fc| !fc.rolled_back && change.is_none_or(|id| fc.id == id)) {
                    match agentflight_core::snapshot::preview_rollback(&db, fc, force) {
                        Ok(()) => println!("OK  {}  {}", fc.change_type, fc.rel_path),
                        Err(e) => { eprintln!("BLOCKED  {}  {}", fc.rel_path, e); blocked = true; }
                    }
                }
                return if blocked { ExitCode::FAILURE } else { ExitCode::SUCCESS };
            }
            if let Some(change_id) = change {
                return match rollback_file_change(&db, change_id, force) {
                    Ok(fc) => {
                        println!("[AgentFlight] Geri alindi: {}", fc.rel_path);
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(e),
                };
            }
            match rollback_session(&db, &sid, force) {
                Ok(count) => {
                    println!("[AgentFlight] {count} dosya degisikligi guvenle geri alindi.");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        Commands::Export {
            session_id,
            format,
            output,
        } => {
            let result = Database::open(&db_path).map_err(|e| e.to_string()).and_then(|db| {
                let sid = resolve_session_id(&db, &session_id)?;
                export_session(&db, &sid, &format).map_err(|e| e.to_string())
            });
            match (result, output) {
                (Ok(text), Some(path)) => match std::fs::write(&path, text) {
                    Ok(()) => {
                        println!("[AgentFlight] Disari aktarildi: {}", path.display());
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(e),
                },
                (Ok(text), None) => {
                    println!("{text}");
                    ExitCode::SUCCESS
                }
                (Err(e), _) => fail(e),
            }
        }
        Commands::Prune { older_than_days } => {
            if older_than_days < 0 {
                return fail("--older-than-days negatif olamaz");
            }
            let cutoff = chrono::Utc::now() - chrono::Duration::days(older_than_days);
            match Database::open(&db_path).and_then(|db| db.prune_sessions_before(cutoff)) {
                Ok(n) => {
                    println!("[AgentFlight] {n} eski oturum silindi.");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res(status: &str, code: Option<i32>) -> RunResult {
        RunResult {
            session_id: "x".into(),
            exit_code: code,
            status: status.into(),
            file_change_count: 0,
            error_count: 0,
            masked_secret_count: 0,
        }
    }

    #[test]
    fn nonzero_exit_never_maps_to_success() {
        assert_eq!(exit_code_for(&res("completed", Some(0))), ExitCode::SUCCESS);
        assert_eq!(exit_code_for(&res("failed", Some(256))), ExitCode::from(1));
        assert_eq!(exit_code_for(&res("failed", Some(2))), ExitCode::from(2));
        assert_eq!(exit_code_for(&res("interrupted", None)), ExitCode::from(130));
        assert_eq!(exit_code_for(&res("interrupted", Some(0))), ExitCode::from(1));
    }

    #[test]
    fn session_prefix_resolution() {
        let db = Database::open_in_memory().unwrap();
        for id in ["abc123", "abd456"] {
            db.create_session(&agentflight_core::SessionRecord {
                id: id.into(),
                agent_profile: "custom".into(),
                command: "x".into(),
                cwd: ".".into(),
                started_at: chrono::Utc::now().to_rfc3339(),
                ended_at: None,
                exit_code: Some(0),
                status: "completed".into(),
                masked_secret_count: 0,
            })
            .unwrap();
        }
        assert_eq!(resolve_session_id(&db, "abc").unwrap(), "abc123");
        assert!(resolve_session_id(&db, "ab").is_err());
        assert!(resolve_session_id(&db, "zzz").is_err());
    }
}
