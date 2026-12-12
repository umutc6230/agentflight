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
    pub rules: BTreeMap<PathBuf, String>,
    pub scope_changed: bool,
}

impl Snapshot {
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.scope_changed {
            out.push("Ignore rules changed. Uncertain creations and deletions excluded from rollback.".into());
        }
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

fn record_rules(snap: &mut Snapshot, path: PathBuf) {
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => match hash_file_streaming(&path) {
            Ok(hash) => { snap.rules.insert(path, hash); }
            Err(_) => snap.unreadable += 1,
        },
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => (),
        _ => snap.unreadable += 1,
    }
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

    // A change in visibility is not proof of creation or deletion.
    for ancestor in root.ancestors() {
        record_rules(&mut snap, ancestor.join(".gitignore"));
        record_rules(&mut snap, ancestor.join(".git/info/exclude"));
    }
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
            if path != root {
                record_rules(&mut snap, path.join(".gitignore"));
                record_rules(&mut snap, path.join(".git/info/exclude"));
            }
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

    snap.scope_changed = baseline.is_some_and(|b| b.rules != snap.rules);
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
            None if before.rules == after.rules && !before.truncated && before.unreadable == 0 => {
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
        if before.rules == after.rules && !after.truncated && after.unreadable == 0 && !after.files.contains_key(rel_path) {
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
    if matches!(change.change_type.as_str(), "created" | "deleted") && db.scope_uncertain(&change.session_id)? {
        return Err(conflict("Ignore rules changed. Cannot verify file origin.".into()));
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

struct Undo {
    target: PathBuf,
    original: Option<PathBuf>,
    installed: Option<String>,
}

impl Undo {
    fn revert(&self, root: &Path) -> Result<()> {
        validate_target(root, &self.target)?;
        if let Some(expected) = &self.installed {
            if hash_file_streaming(&self.target)? != *expected {
                return Err(conflict("Concurrent edit detected".into()));
            }
            fs::remove_file(&self.target)?;
        }
        if let Some(original) = &self.original {
            if self.target.try_exists()? {
                return Err(conflict("Destination occupied".into()));
            }
            fs::rename(original, &self.target)?;
        }
        Ok(())
    }
}

fn apply_batch(db: &Database, plans: Vec<(&FileChangeRecord, RollbackAction)>, force: bool) -> Result<()> {
    let Some((first, _)) = plans.first() else { return Ok(()) };
    let root = PathBuf::from(db.get_session(&first.session_id)?.cwd);
    let changes: Vec<_> = plans.iter().map(|(c, _)| *c).collect();
    let mut undo = Vec::new();
    let result = db.commit_rollback(&changes, || {
        for (change, action) in plans {
            let (path, replacement) = match action {
                RollbackAction::Noop => continue,
                RollbackAction::Remove(p) => (p, None),
                RollbackAction::Write(p, bytes) => (p, Some(bytes)),
            };
            validate_target(&root, &path)?;
            let parent = path.parent().ok_or_else(|| conflict("Missing parent".into()))?;
            fs::create_dir_all(parent)?;
            validate_target(&root, &path)?;
            let original = if path.try_exists()? {
                if !force && change.change_type == "deleted" {
                    return Err(conflict(format!("{} reappeared", change.rel_path)));
                }
                let saved = parent.join(format!(".agentflight-{}.undo", uuid::Uuid::new_v4()));
                fs::rename(&path, &saved)?;
                Some(saved)
            } else {
                if !force && change.change_type != "deleted" {
                    return Err(conflict(format!("{} disappeared", change.rel_path)));
                }
                None
            };
            undo.push(Undo { target: path.clone(), original, installed: None });
            let entry = undo.last_mut().expect("just inserted");
            if let Some(saved) = &entry.original {
                validate_target(&root, saved)?;
                if !force && Some(hash_file_streaming(saved)?) != change.after_hash {
                    return Err(conflict(format!("{} changed during rollback", change.rel_path)));
                }
            }
            if let Some(bytes) = replacement {
                let tmp = parent.join(format!(".agentflight-{}.tmp", uuid::Uuid::new_v4()));
                let install = (|| -> Result<()> {
                    crate::db::write_private_file(&tmp, &bytes)?;
                    if let Some(saved) = &entry.original {
                        fs::set_permissions(&tmp, fs::metadata(saved)?.permissions())?;
                    }
                    // Publish without overwriting an intervening edit.
                    if fs::hard_link(&tmp, &path).is_err() {
                        // FAT/exFAT do not support hard links. Keep create-new semantics.
                        use std::io::Write;
                        let mut options = fs::OpenOptions::new();
                        options.create_new(true).write(true);
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::OpenOptionsExt;
                            options.mode(0o600);
                        }
                        let mut output = options.open(&path)?;
                        if let Err(error) = output.write_all(&bytes).and_then(|_| output.sync_all()) {
                            drop(output);
                            fs::remove_file(&path)?;
                            return Err(error.into());
                        }
                    }
                    entry.installed = Some(sha256_hex(&bytes));
                    Ok(())
                })();
                let cleanup = fs::remove_file(&tmp);
                install?;
                cleanup?;
            }
        }
        Ok(())
    });
    if let Err(error) = result {
        let mut failures = Vec::new();
        for entry in undo.iter().rev() {
            if let Err(e) = entry.revert(&root) {
                failures.push(format!("{} ({:?}): {e}", entry.target.display(), entry.original));
            }
        }
        if failures.is_empty() { return Err(error); }
        return Err(conflict(format!("{error}. Manual recovery required: {}", failures.join(", "))));
    }
    let mut leftovers = Vec::new();
    for path in undo.into_iter().filter_map(|u| u.original) {
        if fs::remove_file(&path).is_err() { leftovers.push(path.display().to_string()); }
    }
    if !leftovers.is_empty() {
        return Err(conflict(format!("Rollback committed. Remove temporary originals: {}", leftovers.join(", "))));
    }
    Ok(())
}

/// Tek bir dosya degisikligini guvenli bicimde geri alir.
pub fn rollback_file_change(db: &Database, change_id: i64, force: bool) -> Result<FileChangeRecord> {
    let change = db.get_file_change(change_id)?;
    if change.rolled_back {
        return Ok(change);
    }
    let action = plan_rollback(db, &change, force)?;
    apply_batch(db, vec![(&change, action)], force)?;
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

    apply_batch(db, plans, force)?;
    Ok(pending.len())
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
    fn late_conflict_restores_files_flags_and_audit_log() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ws");
        fs::create_dir(&root).unwrap();
        let db = Database::open(&dir.path().join("db")).unwrap();
        db.create_session(&crate::SessionRecord {
            id: "test".into(), agent_profile: "cli".into(), command: "run".into(),
            cwd: root.canonicalize().unwrap().to_string_lossy().into_owned(), started_at: "now".into(),
            ended_at: None, exit_code: None, status: "completed".into(), masked_secret_count: 0,
        }).unwrap();
        fs::write(root.join("a"), "before").unwrap();
        let before = capture_snapshot(&root, &[], None).unwrap();
        for name in ["a", "b"] { fs::write(root.join(name), "after").unwrap(); }
        let after = capture_snapshot(&root, &[], Some(&before)).unwrap();
        let changes = compute_file_changes("test", &before, &after).0;
        store_backups(&db, &before, &changes);
        for change in changes { db.insert_file_change(&change).unwrap(); }
        let changes = db.list_file_changes("test").unwrap();
        let plans = changes.iter().map(|c| (c, plan_rollback(&db, c, false).unwrap())).collect();
        fs::write(root.join("b"), "concurrent edit").unwrap();
        assert!(apply_batch(&db, plans, false).is_err());
        assert_eq!(fs::read_to_string(root.join("a")).unwrap(), "after");
        assert_eq!(fs::read_to_string(root.join("b")).unwrap(), "concurrent edit");
        assert!(db.list_file_changes("test").unwrap().iter().all(|c| !c.rolled_back));
        assert!(db.list_events("test").unwrap().is_empty());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    }

    #[test]
    fn visibility_change_is_never_creation_or_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("existing.txt"), "original").unwrap();
        fs::write(root.join(".gitignore"), "existing.txt").unwrap();
        let before = capture_snapshot(root, &[], None).unwrap();
        fs::write(root.join(".gitignore"), "").unwrap();
        let after = capture_snapshot(root, &[], Some(&before)).unwrap();
        assert!(after.scope_changed);
        for (a, b) in [(&before, &after), (&after, &before)] {
            let changes = compute_file_changes("test", a, b).0;
            assert_eq!(changes.len(), 1);
            assert_eq!(changes[0].rel_path, ".gitignore");
        }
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
