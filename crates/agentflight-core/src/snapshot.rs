use crate::db::{Database, FileChangeRecord};
use crate::error::{AgentFlightError, Result};
use crate::secret::mask_secrets;
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const MAX_TEXT_BYTES: u64 = 1_500_000; // 1.5 MB
const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".turbo",
    ".cache",
];

#[derive(Debug, Clone)]
pub struct FileSnapshot {
    pub hash: String,
    pub size_bytes: i64,
    pub is_binary: bool,
    pub content: Option<String>,
}

fn should_ignore_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IGNORED_DIRS.iter().any(|d| *d == lower)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{:02x}", b)).collect()
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(8192)];
    sample.contains(&0)
}

/// Calisma dizinindeki tum izlenen dosyalarin anlik goruntusunu alir.
pub fn capture_snapshot(root: &Path) -> Result<BTreeMap<String, FileSnapshot>> {
    let mut map = BTreeMap::new();
    if !root.exists() {
        return Ok(map);
    }

    let walker = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    return !should_ignore_dir(name);
                }
            }
            true
        });

    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let rel = match path.strip_prefix(root) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };

        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let size = meta.len();

        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(_) => continue,
        };
        let hash = sha256_hex(&bytes);
        let is_binary = size > MAX_TEXT_BYTES || looks_binary(&bytes);
        let content = if is_binary {
            None
        } else {
            Some(String::from_utf8_lossy(&bytes).into_owned())
        };

        map.insert(
            rel,
            FileSnapshot {
                hash,
                size_bytes: size as i64,
                is_binary,
                content,
            },
        );
    }

    Ok(map)
}

/// Iki snapshot arasindaki farklari hesaplar ve sir maskeleme uygular.
/// Donus: (degisiklik listesi, maskelenen toplam sir sayisi)
pub fn compute_file_changes(
    session_id: &str,
    before: &BTreeMap<String, FileSnapshot>,
    after: &BTreeMap<String, FileSnapshot>,
) -> (Vec<FileChangeRecord>, usize) {
    let now = Utc::now().to_rfc3339();
    let mut changes = Vec::new();
    let mut total_masked = 0usize;

    // Olusturulan veya degistirilen dosyalar
    for (rel_path, after_snap) in after {
        match before.get(rel_path) {
            None => {
                let (masked_after, count) = match &after_snap.content {
                    Some(c) => {
                        let m = mask_secrets(c);
                        (Some(m.text), m.count)
                    }
                    None => (None, 0),
                };
                total_masked += count;
                changes.push(FileChangeRecord {
                    id: 0,
                    session_id: session_id.to_string(),
                    timestamp: now.clone(),
                    rel_path: rel_path.clone(),
                    change_type: "created".to_string(),
                    before_content: None,
                    after_content: masked_after,
                    before_hash: None,
                    after_hash: Some(after_snap.hash.clone()),
                    is_binary: after_snap.is_binary,
                    has_masked_secrets: count > 0,
                    size_bytes: after_snap.size_bytes,
                    rolled_back: false,
                });
            }
            Some(before_snap) if before_snap.hash != after_snap.hash => {
                let (masked_before, c1) = match &before_snap.content {
                    Some(c) => {
                        let m = mask_secrets(c);
                        (Some(m.text), m.count)
                    }
                    None => (None, 0),
                };
                let (masked_after, c2) = match &after_snap.content {
                    Some(c) => {
                        let m = mask_secrets(c);
                        (Some(m.text), m.count)
                    }
                    None => (None, 0),
                };
                total_masked += c1 + c2;
                changes.push(FileChangeRecord {
                    id: 0,
                    session_id: session_id.to_string(),
                    timestamp: now.clone(),
                    rel_path: rel_path.clone(),
                    change_type: "modified".to_string(),
                    before_content: masked_before,
                    after_content: masked_after,
                    before_hash: Some(before_snap.hash.clone()),
                    after_hash: Some(after_snap.hash.clone()),
                    is_binary: before_snap.is_binary || after_snap.is_binary,
                    has_masked_secrets: (c1 + c2) > 0,
                    size_bytes: after_snap.size_bytes,
                    rolled_back: false,
                });
            }
            _ => {}
        }
    }

    // Silinen dosyalar
    for (rel_path, before_snap) in before {
        if !after.contains_key(rel_path) {
            let (masked_before, count) = match &before_snap.content {
                Some(c) => {
                    let m = mask_secrets(c);
                    (Some(m.text), m.count)
                }
                None => (None, 0),
            };
            total_masked += count;
            changes.push(FileChangeRecord {
                id: 0,
                session_id: session_id.to_string(),
                timestamp: now.clone(),
                rel_path: rel_path.clone(),
                change_type: "deleted".to_string(),
                before_content: masked_before,
                after_content: None,
                before_hash: Some(before_snap.hash.clone()),
                after_hash: None,
                is_binary: before_snap.is_binary,
                has_masked_secrets: count > 0,
                size_bytes: before_snap.size_bytes,
                rolled_back: false,
            });
        }
    }

    (changes, total_masked)
}

fn safe_join(root: &Path, rel_path: &str) -> Result<PathBuf> {
    if rel_path.contains("..") || rel_path.starts_with('/') || rel_path.starts_with('\\') {
        return Err(AgentFlightError::InvalidInput(format!(
            "Guvenli olmayan dosya yolu: {}",
            rel_path
        )));
    }
    Ok(root.join(rel_path.replace('/', std::path::MAIN_SEPARATOR_STR)))
}

fn atomic_write(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("agentflight.tmp");
    fs::write(&tmp, content.as_bytes())?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Tek bir dosya degisikligini guvenli bicimde geri alir.
pub fn rollback_file_change(db: &Database, change_id: i64, force: bool) -> Result<FileChangeRecord> {
    let change = db.get_file_change(change_id)?;
    if change.rolled_back {
        return Ok(change);
    }
    if change.is_binary {
        return Err(AgentFlightError::RollbackConflict(format!(
            "Ikili (binary) dosya otomatik geri alinamaz: {}",
            change.rel_path
        )));
    }
    if change.has_masked_secrets && !force {
        return Err(AgentFlightError::RollbackConflict(format!(
            "Dosya maskelenmis sir iceriyor; veri kaybini onlemek icin zorla geri alma gerekir: {}",
            change.rel_path
        )));
    }

    let session = db.get_session(&change.session_id)?;
    let root = Path::new(&session.cwd);
    let target = safe_join(root, &change.rel_path)?;

    // Cakisma kontrolu: dosya oturum sonrasinda baska bir islemle degistirildi mi?
    if !force {
        if let Some(expected_after_hash) = &change.after_hash {
            if target.exists() {
                let current_bytes = fs::read(&target)?;
                let current_hash = sha256_hex(&current_bytes);
                if &current_hash != expected_after_hash {
                    return Err(AgentFlightError::RollbackConflict(format!(
                        "Dosya oturumdan sonra degistirilmis ({}). Ustune yazmamak icin islem durduruldu.",
                        change.rel_path
                    )));
                }
            }
        }
    }

    match change.change_type.as_str() {
        "created" => {
            if target.exists() {
                fs::remove_file(&target)?;
            }
        }
        "modified" | "deleted" => {
            let before = change.before_content.as_deref().ok_or_else(|| {
                AgentFlightError::RollbackConflict(format!(
                    "Onceki icerik bulunamadi: {}",
                    change.rel_path
                ))
            })?;
            atomic_write(&target, before)?;
        }
        other => {
            return Err(AgentFlightError::InvalidInput(format!(
                "Bilinmeyen degisiklik turu: {}",
                other
            )));
        }
    }

    db.mark_file_change_rolled_back(change.id)?;
    let seq = db.next_event_seq(&change.session_id)?;
    db.append_event(
        &change.session_id,
        seq,
        &Utc::now().to_rfc3339(),
        "system",
        &format!("Guvenli geri alma tamamlandi: {}", change.rel_path),
        false,
    )?;

    db.get_file_change(change.id)
}

/// Bir oturumdaki tum geri alinmamis dosya degisikliklerini geri alir.
pub fn rollback_session(db: &Database, session_id: &str, force: bool) -> Result<usize> {
    let changes = db.list_file_changes(session_id)?;
    let mut rolled = 0usize;
    for ch in changes {
        if ch.rolled_back {
            continue;
        }
        rollback_file_change(db, ch.id, force)?;
        rolled += 1;
    }
    Ok(rolled)
}
