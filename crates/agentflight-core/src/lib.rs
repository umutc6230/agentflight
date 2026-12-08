pub mod db;
pub mod diff;
pub mod error;
pub mod profiles;
pub mod runner;
pub mod secret;
pub mod snapshot;

pub use db::{Database, EventRecord, FileChangeRecord, SessionRecord, SessionSummary};
pub use diff::{compute_line_diff, DiffLine, DiffLineKind};
pub use error::{AgentFlightError, Result};
pub use profiles::{AgentProfile, BuiltinProfile};
pub use runner::{run_wrapped_command, RunOptions, RunResult};
pub use secret::{mask_secrets, MaskResult};
pub use snapshot::{capture_snapshot, compute_file_changes, rollback_file_change, rollback_session, FileSnapshot};

use std::path::{Path, PathBuf};

/// Portable veri klasorunu ve SQLite veritabani yolunu cozer.
/// Oncelik:
/// 1. `AGENTFLIGHT_DB_PATH` ortam degiskeni
/// 2. Calistirilan binary'nin yanindaki `data/agentflight.db` (portable)
/// 3. Gecerli calisma dizinindeki `data/agentflight.db`
pub fn default_db_path() -> PathBuf {
    if let Ok(custom) = std::env::var("AGENTFLIGHT_DB_PATH") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Gelistirme sirasinda target/debug veya target/release altindaysa proje kokunu tercih et
            let is_cargo_target = dir
                .components()
                .any(|c| c.as_os_str() == "target");
            if !is_cargo_target {
                return dir.join("data").join("agentflight.db");
            }
        }
    }

    Path::new("data").join("agentflight.db")
}
