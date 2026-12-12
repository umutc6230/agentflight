mod backup;
pub mod cmdline;
pub mod db;
pub mod decode;
pub mod diff;
pub mod error;
pub mod export;
pub mod profiles;
pub mod runner;
pub mod secret;
pub mod security;
pub mod snapshot;
pub mod watcher;

pub use cmdline::split_command_line;
pub use db::{Database, EventRecord, FileChangeRecord, SessionRecord, SessionSummary};
pub use diff::{compute_line_diff, DiffLine, DiffLineKind};
pub use error::{AgentFlightError, Result};
pub use export::{export_session, SessionExport};
pub use profiles::{AgentProfile, BuiltinProfile};
pub use runner::{run_wrapped_command, EventSink, RunOptions, RunResult};
pub use secret::{mask_secrets, LineMasker, MaskResult};
pub use security::{
    assess_command_risk, compute_event_hash, snapshot_process_connections, ChainVerification,
    NetworkConnection, SecurityAlert,
};
pub use snapshot::{
    capture_snapshot, compute_file_changes, rollback_file_change, rollback_session, FileSnapshot,
    Snapshot,
};
pub use watcher::{ActiveAgentInfo, AutoWatcher, WatcherStatus};

use std::path::{Path, PathBuf};

/// Portable veri klasorunu ve SQLite veritabani yolunu cozer.
/// Oncelik:
/// 1. `AGENTFLIGHT_DB_PATH` ortam degiskeni
/// 2. Calistirilan binary'nin yanindaki `data/agentflight.db` (portable)
/// 3. Gelistirme derlemesinde (cargo `target/`) workspace kokundeki `data/agentflight.db`
pub fn default_db_path() -> PathBuf {
    if let Ok(custom) = std::env::var("AGENTFLIGHT_DB_PATH") {
        let trimmed = custom.trim().trim_matches('"');
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // target/debug veya target/release altindaysa: target'in ust klasoru (proje koku).
            // Gecerli dizine gore goreli yol, calisma dizinindeki projeye DB yazilmasina yol aciyordu.
            match dir.ancestors().find(|a| a.file_name().is_some_and(|n| n == "target")) {
                Some(target) => {
                    if let Some(root) = target.parent() {
                        return root.join("data").join("agentflight.db");
                    }
                }
                None => return dir.join("data").join("agentflight.db"),
            }
        }
    }

    Path::new("data").join("agentflight.db")
}
