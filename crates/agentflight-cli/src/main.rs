use agentflight_core::{
    default_db_path, rollback_session, run_wrapped_command, Database, RunOptions,
};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

const ABOUT_TEXT: &str = "AgentFlight - AI kodlama ajanlari icin kara kutu (black-box flight recorder)\n\
Urun sahibi: Umut Celik | X: https://x.com/umutc6230 | GitHub: https://github.com/umutc6230";

#[derive(Parser, Debug)]
#[command(
    name = "agentflight",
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

    /// Bir oturumdaki tum dosya degisikliklerini guvenle geri al
    Rollback {
        /// Geri alinacak oturum ID'si
        session_id: String,

        /// Cakisma veya maskeli sir olsa bile zorla geri al
        #[arg(long, default_value_t = false)]
        force: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let db_path = cli.db.unwrap_or_else(default_db_path);

    match cli.command {
        Commands::Run { profile, cwd, cmd } => {
            let workdir = cwd.unwrap_or_else(|| {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
            });
            let opts = RunOptions {
                profile,
                command: cmd,
                cwd: workdir,
                echo_to_stdio: true,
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
                    let code = res.exit_code.unwrap_or(0);
                    if code == 0 {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from((code & 0xFF) as u8)
                    }
                }
                Err(err) => {
                    eprintln!("[AgentFlight Hata] {}", err);
                    ExitCode::FAILURE
                }
            }
        }
        Commands::List { limit } => match Database::open(&db_path).and_then(|db| db.list_sessions(limit)) {
            Ok(sessions) => {
                if sessions.is_empty() {
                    println!("Henuz kayitli ucus oturumu yok.");
                } else {
                    for s in sessions {
                        println!(
                            "{} | {:<8} | {:<9} | dosya:{} hata:{} sir:{} | {}",
                            &s.session.id[..8],
                            s.session.agent_profile,
                            s.session.status,
                            s.file_change_count,
                            s.error_count,
                            s.session.masked_secret_count,
                            s.session.command
                        );
                    }
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("[AgentFlight Hata] {}", err);
                ExitCode::FAILURE
            }
        },
        Commands::Rollback { session_id, force } => {
            match Database::open(&db_path).and_then(|db| rollback_session(&db, &session_id, force)) {
                Ok(count) => {
                    println!(
                        "[AgentFlight] {} dosya degisikligi guvenle geri alindi.",
                        count
                    );
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("[AgentFlight Geri Alma Hatasi] {}", err);
                    ExitCode::FAILURE
                }
            }
        }
    }
}
