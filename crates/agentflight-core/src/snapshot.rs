use crate::db::{Database, FileChangeRecord};
use crate::error::{AgentFlightError, Result};
use crate::secret::mask_secrets;
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Bu boyuta kadar metin dosyalari diff icin gosterilir.
const MAX_DISPLAY_BYTES: u64 = 1_500_000;
/// Bu boyuta kadar dosyalarin ham baytlari geri alma yedegi icin bellekte tutulur.
const MAX_BACKUP_BYTES: u64 = 20 * 1024 * 1024;
/// Tum snapshot icin bellek butcesi; asilirsa kalan dosyalar yalniz hash ile izlenir.
const MEMORY_BUDGET_BYTES: u64 = 768 * 1024 * 1024;
/// Bundan fazla dosyali klasorlerde (or. ev dizini) tarama durdurulur.
const MAX_FILES: usize = 200_000;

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
    /// Ham baytlarin SHA-256'si
    pub hash: String,
    pub size_bytes: i64,
    /// Ikili ya da gosterim icin fazla buyuk
    pub is_binary: bool,
    /// Ham baytlar (yedek icin); butce/boyut asildiysa `None`
    pub bytes: Option<Vec<u8>>,
}

impl FileSnapshot {
    /// Diff gosterimi icin metin (maskelenmemis).
    pub fn display_text(&self) -> Option<String> {
        if self.is_binary {
            return None;
        }
        self.bytes
            .as_ref()
            .map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

#[derive(Debug, Default)]
pub struct Snapshot {
    pub files: BTreeMap<String, FileSnapshot>,
    /// Yedegi alinamayan (hash ile izlenen) dosya sayisi
    pub unbacked_files: usize,
    /// Dosya siniri asildi ve tarama yarim kaldi
    pub truncated: bool,
    pub unreadable: usize,
}

impl Snapshot {
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.unreadable > 0 {
            out.push(format!("{} entries could not be scanned; uncertain creations/deletions excluded.", self.unreadable));
        }
        if self.truncated {
            out.push(format!(
                "Calisma dizini {} dosya sinirini asti; tarama yarim kaldi. Daha dar bir klasor secin.",
                MAX_FILES
            ));
        }
        if self.unbacked_files > 0 {
            out.push(format!(
                "{} buyuk dosyanin ham yedegi alinmadi (boyut/bellek siniri); bu dosyalar degisirse geri alinamaz.",
                self.unbacked_files
            ));
        }
        out
    }
}

fn should_ignore_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IGNORED_DIRS.iter().any(|d| *d == lower)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{:02x}", b)).collect()
}

fn hash_file_streaming(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn looks_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(8192)].contains(&0)
}

fn rel_string(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root)
        .ok()
        .map(|r| r.to_string_lossy().replace('\\', "/"))
}

/// Mutlak/goreli dislama yollarini kok dizine gore goreli yollara cevirir.
fn excluded_rel_paths(root: &Path, exclude: &[PathBuf]) -> HashSet<String> {
    let canon = |p: &Path| -> Option<PathBuf> {
        fs::canonicalize(p).ok().or_else(|| {
            let parent = fs::canonicalize(p.parent()?).ok()?;
            Some(parent.join(p.file_name()?))
        })
    };
    let Some(root_c) = canon(root) else {
        return HashSet::new();
    };
    exclude
        .iter()
        .filter_map(|p| canon(p))
        .filter_map(|p| rel_string(&root_c, &p))
        .filter(|r| !r.is_empty())
        .collect()
}

fn is_excluded(rel: &str, excluded: &HashSet<String>) -> bool {
    excluded
        .iter()
        .any(|e| rel == e || rel.starts_with(&format!("{e}/")))
}

/// Calisma dizinindeki izlenen dosyalarin anlik goruntusunu alir.
/// `.gitignore` kurallarina uyar ama `.env*` dosyalarini her zaman izler (ajanlarin en riskli degisikligi).
/// `baseline` verilirse, ayni hash'e sahip dosyalarin baytlari bellekte tutulmaz.
pub fn capture_snapshot(
    root: &Path,
    exclude: &[PathBuf],
    baseline: Option<&Snapshot>,
) -> Result<Snapshot> {
    let mut snap = Snapshot::default();
    if !root.exists() {
        snap.unreadable += 1;
        return Ok(snap);
    }
    let excluded = excluded_rel_paths(root, exclude);

    let mut paths: BTreeSet<PathBuf> = BTreeSet::new();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(false)
        .ignore(false)
        .require_git(false)
        .parents(true)
        .follow_links(false)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
            !(is_dir && entry.file_name().to_str().is_some_and(should_ignore_dir))
        })
        .build();

    for entry in walker {
        let Ok(entry) = entry else { snap.unreadable += 1; continue };
        let Some(ft) = entry.file_type() else { snap.unreadable += 1; continue };
        let path = entry.path();
        if ft.is_dir() {
            // .gitignore'da olsa bile .env* dosyalarini ekle
            if let Ok(rd) = fs::read_dir(path) {
                for item in rd {
                    let Ok(f) = item else { snap.unreadable += 1; continue };
                    let is_env = f.file_name().to_string_lossy().starts_with(".env");
                    if is_env && f.file_type().is_ok_and(|t| t.is_file()) {
                        paths.insert(f.path());
                    }
                }
            } else { snap.unreadable += 1; }
        } else if ft.is_file() {
            paths.insert(path.to_path_buf());
        }
        if paths.len() >= MAX_FILES {
            snap.truncated = true;
            break;
        }
    }

    let mut budget = MEMORY_BUDGET_BYTES;
    for path in paths {
        let Some(rel) = rel_string(root, &path) else { snap.unreadable += 1; continue };
        if is_excluded(&rel, &excluded) {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else { snap.unreadable += 1; continue };
        let size = meta.len();

        let snapshot = if size <= MAX_BACKUP_BYTES && size <= budget {
            let Ok(bytes) = fs::read(&path) else { snap.unreadable += 1; continue };
            let hash = sha256_hex(&bytes);
            let is_binary = size > MAX_DISPLAY_BYTES || looks_binary(&bytes);
            let unchanged = baseline
                .and_then(|b| b.files.get(&rel))
                .is_some_and(|prev| prev.hash == hash);
            let keep = if unchanged { None } else { Some(bytes) };
            if keep.is_some() {
                budget -= size;
            }
            FileSnapshot {
                hash,
                size_bytes: size as i64,
                is_binary,
                bytes: keep,
            }
        } else {
            let Ok(hash) = hash_file_streaming(&path) else { snap.unreadable += 1; continue };
            snap.unbacked_files += 1;
            FileSnapshot {
                hash,
                size_bytes: size as i64,
                is_binary: true,
                bytes: None,
            }
        };
        snap.files.insert(rel, snapshot);
    }

    Ok(snap)
}

fn masked_text(snap: &FileSnapshot) -> (Option<String>, usize) {
    match snap.display_text() {
        Some(c) => {
            let m = mask_secrets(&c);
            (Some(m.text), m.count)
        }
        None => (None, 0),
    }
}

/// Iki snapshot arasindaki farklari hesaplar; gosterim metnine sir maskeleme uygular.
/// Donus: (degisiklik listesi, maskelenen toplam sir sayisi)
pub fn compute_file_changes(
    session_id: &str,
    before: &Snapshot,
    after: &Snapshot,
) -> (Vec<FileChangeRecord>, usize) {
    let now = Utc::now().to_rfc3339();
    let mut changes = Vec::new();
    let mut total_masked = 0usize;

    let record = |rel_path: &str, change_type: &str| FileChangeRecord {
        id: 0,
        session_id: session_id.to_string(),
        timestamp: now.clone(),
        rel_path: rel_path.to_string(),
        change_type: change_type.to_string(),
        before_content: None,
        after_content: None,
        before_hash: None,
        after_hash: None,
        is_binary: false,
        has_masked_secrets: false,
        size_bytes: 0,
        rolled_back: false,
        restorable: false,
    };

    for (rel_path, a) in &after.files {
        match before.files.get(rel_path) {
            None if !before.truncated && before.unreadable == 0 => {
                let (after_content, count) = masked_text(a);
                total_masked += count;
                changes.push(FileChangeRecord {
                    after_content,
                    after_hash: Some(a.hash.clone()),
                    is_binary: a.is_binary,
                    has_masked_secrets: count > 0,
                    size_bytes: a.size_bytes,
                    ..record(rel_path, "created")
                });
            }
            Some(b) if b.hash != a.hash => {
                let (before_content, c1) = masked_text(b);
                let (after_content, c2) = masked_text(a);
                total_masked += c1 + c2;
                changes.push(FileChangeRecord {
                    before_content,
                    after_content,
                    before_hash: Some(b.hash.clone()),
                    after_hash: Some(a.hash.clone()),
                    is_binary: b.is_binary || a.is_binary,
                    has_masked_secrets: (c1 + c2) > 0,
                    size_bytes: a.size_bytes,
                    ..record(rel_path, "modified")
                });
            }
            _ => {}
        }
    }

    for (rel_path, b) in &before.files {
        if !after.truncated && after.unreadable == 0 && !after.files.contains_key(rel_path) {
            let (before_content, count) = masked_text(b);
            total_masked += count;
            changes.push(FileChangeRecord {
                before_content,
                before_hash: Some(b.hash.clone()),
                is_binary: b.is_binary,
                has_masked_secrets: count > 0,
                size_bytes: b.size_bytes,
                ..record(rel_path, "deleted")
            });
        }
    }

    (changes, total_masked)
}

/// Degisen/silinen dosyalarin onceki ham baytlarini yedek deposuna yazar.
/// Yedegi alinamayan dosya sayisini dondurur.
pub fn store_backups(db: &Database, before: &Snapshot, changes: &[FileChangeRecord]) -> usize {
    let mut missing = 0;
    for fc in changes.iter().filter(|c| c.change_type != "created") {
        let stored = before
            .files
            .get(&fc.rel_path)
            .and_then(|s| s.bytes.as_ref().map(|b| (s, b)))
            .map(|(s, b)| db.store_blob(&s.hash, b).unwrap_or(false))
            .unwrap_or(false);
        if !stored {
            missing += 1;
        }
    }
    missing
}

fn safe_join(root: &Path, rel_path: &str) -> Result<PathBuf> {
    let rel = Path::new(rel_path);
    let safe = !rel_path.is_empty()
        && rel
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !safe {
        return Err(AgentFlightError::InvalidInput(format!(
            "Guvenli olmayan dosya yolu: {}",
            rel_path
        )));
    }
    Ok(root.join(rel_path.replace('/', std::path::MAIN_SEPARATOR_STR)))
}

fn validate_target(root: &Path, target: &Path) -> Result<()> {
    if !root.is_absolute() || !root.is_dir() {
        return Err(conflict("Original workspace unavailable or ambiguous".into()));
    }
    for path in target.ancestors() {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                #[cfg(windows)]
                let linked = {
                    use std::os::windows::fs::MetadataExt;
                    meta.file_attributes() & 0x400 != 0
                };
                #[cfg(not(windows))]
                let linked = meta.file_type().is_symlink();
                if linked || (path == target && !meta.is_file()) {
                    return Err(conflict(format!("Unsupported rollback target: {}", path.display())));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

pub fn preview_rollback(db: &Database, change: &FileChangeRecord, force: bool) -> Result<()> {
    plan_rollback(db, change, force).map(|_| ())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = parent.join(format!(".{name}.agentflight-{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp, bytes)?;
    if let Ok(meta) = fs::metadata(path) {
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

enum RollbackAction {
    Noop,
    Remove(PathBuf),
    Write(PathBuf, Vec<u8>),
}

fn conflict(msg: String) -> AgentFlightError {
    AgentFlightError::RollbackConflict(msg)
}

/// Geri almanin yapilabilirligini dosyaya dokunmadan kontrol eder.
/// `force` yalnizca "dosya oturumdan sonra degismis" cakismasini yok sayar;
/// maskeli icerik hicbir zaman diske yazilmaz.
fn plan_rollback(db: &Database, change: &FileChangeRecord, force: bool) -> Result<RollbackAction> {
    if change.rolled_back {
        return Ok(RollbackAction::Noop);
    }
    let session = db.get_session(&change.session_id)?;
    let target = safe_join(Path::new(&session.cwd), &change.rel_path)?;
    validate_target(Path::new(&session.cwd), &target)?;
    let current_hash = if target.is_file() {
        Some(hash_file_streaming(&target)?)
    } else {
        None
    };

    if !force {
        match (change.change_type.as_str(), &current_hash) {
            ("created" | "modified", Some(h)) if Some(h) != change.after_hash.as_ref() => {
                return Err(conflict(format!(
                    "{}: dosya oturumdan sonra degistirilmis",
                    change.rel_path
                )));
            }
            ("modified", None) => {
                return Err(conflict(format!(
                    "{}: dosya oturumdan sonra silinmis",
                    change.rel_path
                )));
            }
            ("deleted", Some(_)) => {
                return Err(conflict(format!(
                    "{}: silinen dosya sonradan yeniden olusturulmus",
                    change.rel_path
                )));
            }
            _ => {}
        }
    }

    match change.change_type.as_str() {
        "created" => Ok(if current_hash.is_some() {
            RollbackAction::Remove(target)
        } else {
            RollbackAction::Noop
        }),
        "modified" | "deleted" => {
            let before_hash = change.before_hash.as_deref().unwrap_or_default();
            if let Some(bytes) = db.read_blob(before_hash)? {
                if sha256_hex(&bytes) != before_hash {
                    return Err(conflict(format!(
                        "{}: yedek bozulmus (hash uyusmuyor)",
                        change.rel_path
                    )));
                }
                return Ok(RollbackAction::Write(target, bytes));
            }
            // Eski (v0.1) kayitlar: yalniz maskesiz metin varsa geri yazilabilir
            match (&change.before_content, change.is_binary, change.has_masked_secrets) {
                (Some(text), false, false) if sha256_hex(text.as_bytes()) == before_hash => Ok(RollbackAction::Write(target, text.clone().into_bytes())),
                (_, _, true) => Err(conflict(format!(
                    "{}: ham yedek yok ve kayitli icerik maskeli; geri yazmak gercek sirri silerdi",
                    change.rel_path
                ))),
                _ => Err(conflict(format!(
                    "{}: ham yedek yok (ikili veya cok buyuk dosya)",
                    change.rel_path
                ))),
            }
        }
        other => Err(AgentFlightError::InvalidInput(format!(
            "Bilinmeyen degisiklik turu: {}",
            other
        ))),
    }
}

fn apply_rollback(db: &Database, change: &FileChangeRecord, action: RollbackAction) -> Result<()> {
    let session = db.get_session(&change.session_id)?;
    let root = Path::new(&session.cwd);
    validate_target(root, &safe_join(root, &change.rel_path)?)?;
    match action {
        RollbackAction::Noop => {}
        RollbackAction::Remove(p) => fs::remove_file(p)?,
        RollbackAction::Write(p, bytes) => atomic_write(&p, &bytes)?,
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
    Ok(())
}

/// Tek bir dosya degisikligini guvenli bicimde geri alir.
pub fn rollback_file_change(db: &Database, change_id: i64, force: bool) -> Result<FileChangeRecord> {
    let change = db.get_file_change(change_id)?;
    if change.rolled_back {
        return Ok(change);
    }
    let action = plan_rollback(db, &change, force)?;
    apply_rollback(db, &change, action)?;
    db.get_file_change(change.id)
}

/// Bir oturumdaki tum geri alinmamis degisiklikleri geri alir.
/// Once hepsi kontrol edilir; tek bir sorun bile varsa hicbir dosyaya dokunulmaz.
pub fn rollback_session(db: &Database, session_id: &str, force: bool) -> Result<usize> {
    let pending: Vec<FileChangeRecord> = db
        .list_file_changes(session_id)?
        .into_iter()
        .filter(|c| !c.rolled_back)
        .collect();

    let mut plans = Vec::new();
    let mut problems = Vec::new();
    for ch in &pending {
        match plan_rollback(db, ch, force) {
            Ok(action) => plans.push((ch, action)),
            Err(e) => problems.push(e.to_string()),
        }
    }
    if !problems.is_empty() {
        return Err(conflict(format!(
            "{} dosya geri alinamiyor, hicbir dosyaya dokunulmadi:\n- {}",
            problems.len(),
            problems.join("\n- ")
        )));
    }

    let mut done = Vec::new();
    for (ch, action) in plans {
        if let Err(e) = apply_rollback(db, ch, action) {
            return Err(conflict(format!(
                "{} yazilirken hata: {}. Geri alinanlar: [{}]",
                ch.rel_path,
                e,
                done.join(", ")
            )));
        }
        done.push(ch.rel_path.clone());
    }
    Ok(done.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_join_rejects_traversal_but_allows_dots_in_names() {
        let root = Path::new("kok");
        assert!(safe_join(root, "../disari.txt").is_err());
        assert!(safe_join(root, "a/../../b").is_err());
        assert!(safe_join(root, "/etc/passwd").is_err());
        assert!(safe_join(root, "").is_err());
        assert!(safe_join(root, "surum..notlari.md").is_ok());
        assert!(safe_join(root, "src/main.rs").is_ok());
    }

    #[test]
    fn partial_scans_do_not_infer_creation_or_deletion() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("note"), "content").unwrap();
        let full = capture_snapshot(dir.path(), &[], None).unwrap();
        let partial = Snapshot { unreadable: 1, ..Default::default() };
        assert!(compute_file_changes("test", &partial, &full).0.is_empty());
        assert!(compute_file_changes("test", &full, &partial).0.is_empty());
    }

    #[test]
    fn snapshot_follows_gitignore_but_keeps_env_and_excludes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(".gitignore"), "gizli/\n*.log\n.env\n").unwrap();
        fs::create_dir_all(root.join("gizli")).unwrap();
        fs::write(root.join("gizli/a.txt"), "x").unwrap();
        fs::write(root.join("debug.log"), "x").unwrap();
        fs::write(root.join(".env"), "API_KEY=abcdef123456").unwrap();
        fs::write(root.join("main.rs"), "fn main() {}").unwrap();
        fs::create_dir_all(root.join("data")).unwrap();
        fs::write(root.join("data/agentflight.db"), "db").unwrap();

        let snap = capture_snapshot(root, &[root.join("data/agentflight.db")], None).unwrap();
        let keys: Vec<&str> = snap.files.keys().map(|k| k.as_str()).collect();
        assert_eq!(keys, vec![".env", ".gitignore", "main.rs"]);
    }
}
