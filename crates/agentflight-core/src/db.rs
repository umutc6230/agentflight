use crate::error::{AgentFlightError, Result};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Bu sureden uzun heartbeat almayan `running` oturum, sarmalayici olmus sayilir.
pub const STALE_AFTER_SECS: i64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub agent_profile: String,
    pub command: String,
    pub cwd: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub exit_code: Option<i32>,
    pub status: String,
    pub masked_secret_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSummary {
    pub session: SessionRecord,
    pub event_count: i64,
    pub error_count: i64,
    pub file_change_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventRecord {
    pub id: i64,
    pub session_id: String,
    pub seq: i64,
    pub timestamp: String,
    pub kind: String,
    pub content: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileChangeRecord {
    pub id: i64,
    pub session_id: String,
    pub timestamp: String,
    pub rel_path: String,
    pub change_type: String,
    /// Goruntuleme icin maskelenmis metin (ikili/buyuk dosyada `None`)
    pub before_content: Option<String>,
    pub after_content: Option<String>,
    /// Ham baytlarin SHA-256'si; `before_hash` ayni zamanda blob yedeginin anahtari
    pub before_hash: Option<String>,
    pub after_hash: Option<String>,
    pub is_binary: bool,
    pub has_masked_secrets: bool,
    pub size_bytes: i64,
    pub rolled_back: bool,
    /// Sorgu aninda hesaplanir: bu degisiklik birebir geri alinabilir mi
    #[serde(default)]
    pub restorable: bool,
}

pub struct Database {
    conn: Connection,
    blob_dir: Option<PathBuf>,
}

const SESSION_COLS: &str =
    "s.id, s.agent_profile, s.command, s.cwd, s.started_at, s.ended_at, s.exit_code, s.status, s.masked_secret_count";
const SUMMARY_COUNTS: &str = "(SELECT COUNT(*) FROM events e WHERE e.session_id = s.id),
     (SELECT COUNT(*) FROM events e WHERE e.session_id = s.id AND e.is_error = 1),
     (SELECT COUNT(*) FROM file_changes f WHERE f.session_id = s.id)";
const FILE_CHANGE_COLS: &str = "id, session_id, timestamp, rel_path, change_type,
     before_content, after_content, before_hash, after_hash,
     is_binary, has_masked_secrets, size_bytes, rolled_back";

fn session_from_row(row: &Row) -> rusqlite::Result<SessionRecord> {
    Ok(SessionRecord {
        id: row.get(0)?,
        agent_profile: row.get(1)?,
        command: row.get(2)?,
        cwd: row.get(3)?,
        started_at: row.get(4)?,
        ended_at: row.get(5)?,
        exit_code: row.get(6)?,
        status: row.get(7)?,
        masked_secret_count: row.get(8)?,
    })
}

fn summary_from_row(row: &Row) -> rusqlite::Result<SessionSummary> {
    Ok(SessionSummary {
        session: session_from_row(row)?,
        event_count: row.get(9)?,
        error_count: row.get(10)?,
        file_change_count: row.get(11)?,
    })
}

fn file_change_from_row(row: &Row) -> rusqlite::Result<FileChangeRecord> {
    Ok(FileChangeRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        timestamp: row.get(2)?,
        rel_path: row.get(3)?,
        change_type: row.get(4)?,
        before_content: row.get(5)?,
        after_content: row.get(6)?,
        before_hash: row.get(7)?,
        after_hash: row.get(8)?,
        is_binary: row.get::<_, i32>(9)? != 0,
        has_masked_secrets: row.get::<_, i32>(10)? != 0,
        size_bytes: row.get(11)?,
        rolled_back: row.get::<_, i32>(12)? != 0,
        restorable: false,
    })
}

/// Yedekler ham (maskesiz) icerik tasir: yalniz sahibi okuyabilsin.
/// Windows'ta portable klasor kullanici profilinde oldugundan ACL miras olarak kullaniciya ozeldir.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)
    }
}

pub(crate) fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(bytes)
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn event_from_row(row: &Row) -> rusqlite::Result<EventRecord> {
            Ok(EventRecord {
                id: row.get(0)?,
                session_id: row.get(1)?,
                seq: row.get(2)?,
                timestamp: row.get(3)?,
                kind: row.get(4)?,
                content: row.get(5)?,
                is_error: row.get::<_, i32>(6)? != 0,
            })
}

impl Database {
    /// Veritabanini acar; ham bayt yedekleri `<db klasoru>/blobs` altinda tutulur.
    pub fn open(path: &Path) -> Result<Self> {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
        if let Some(parent) = parent {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let blob_dir = parent
            .map(|p| p.join("blobs"))
            .unwrap_or_else(|| PathBuf::from("blobs"));
        let db = Self {
            conn,
            blob_dir: Some(blob_dir),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn,
            blob_dir: None,
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn blob_dir(&self) -> Option<&Path> {
        self.blob_dir.as_deref()
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.create_scalar_function("af_lower", 1,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8 | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(ctx.get::<String>(0)?.to_lowercase()))?;
        // GUI ve CLI ayni dosyaya ayni anda yazabilir: kilitte hemen hata vermek yerine bekle
        self.conn.busy_timeout(std::time::Duration::from_secs(10))?;
        self.conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                agent_profile TEXT NOT NULL,
                command TEXT NOT NULL,
                cwd TEXT NOT NULL,
                started_at TEXT NOT NULL,
                ended_at TEXT,
                exit_code INTEGER,
                status TEXT NOT NULL,
                masked_secret_count INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id TEXT NOT NULL,
                seq INTEGER NOT NULL,
                timestamp TEXT NOT NULL,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                is_error INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_events_session_seq ON events(session_id, seq);

            CREATE TABLE IF NOT EXISTS file_changes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id TEXT NOT NULL,
                timestamp TEXT NOT NULL,
                rel_path TEXT NOT NULL,
                change_type TEXT NOT NULL,
                before_content TEXT,
                after_content TEXT,
                before_hash TEXT,
                after_hash TEXT,
                is_binary INTEGER NOT NULL DEFAULT 0,
                has_masked_secrets INTEGER NOT NULL DEFAULT 0,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                rolled_back INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_file_changes_session ON file_changes(session_id);
            "#,
        )?;

        // v0.2 gocu: sarmalayicinin hayatta oldugunu gosteren heartbeat kolonu
        let has_heartbeat: bool = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'heartbeat_at'")?
            .exists([])?;
        if !has_heartbeat {
            self.conn
                .execute("ALTER TABLE sessions ADD COLUMN heartbeat_at TEXT", [])?;
        }

        // v0.3 gocu: SHA-256 olay hash zinciri (bozulma/eksik kayit tespiti; anahtarsiz, kasitli yeniden hesaplamayi engellemez)
        let has_event_hash: bool = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('events') WHERE name = 'event_hash'")?
            .exists([])?;
        if !has_event_hash {
            self.conn
                .execute("ALTER TABLE events ADD COLUMN prev_hash TEXT", [])?;
            self.conn
                .execute("ALTER TABLE events ADD COLUMN event_hash TEXT", [])?;
        }
        Ok(())
    }

    pub fn create_session(&self, session: &SessionRecord) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sessions (id, agent_profile, command, cwd, started_at, ended_at, exit_code, status, masked_secret_count, heartbeat_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?5)",
            params![
                session.id,
                session.agent_profile,
                session.command,
                session.cwd,
                session.started_at,
                session.ended_at,
                session.exit_code,
                session.status,
                session.masked_secret_count,
            ],
        )?;
        Ok(())
    }

    pub fn touch_heartbeat(&self, session_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET heartbeat_at = ?2 WHERE id = ?1",
            params![session_id, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn finish_session(
        &self,
        session_id: &str,
        ended_at: &str,
        exit_code: Option<i32>,
        status: &str,
        masked_secret_count: i64,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions
             SET ended_at = ?2, exit_code = ?3, status = ?4, masked_secret_count = ?5, heartbeat_at = ?2
             WHERE id = ?1",
            params![session_id, ended_at, exit_code, status, masked_secret_count],
        )?;
        Ok(())
    }

    /// Sarmalayicisi oldurulmus (heartbeat'i kesilmis) `running` oturumlari `aborted` yapar.
    pub fn mark_stale_sessions(&self) -> Result<usize> {
        let mut stmt = self.conn.prepare(
            "SELECT id, COALESCE(heartbeat_at, started_at) FROM sessions WHERE status = 'running'",
        )?;
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let cutoff = Utc::now() - Duration::seconds(STALE_AFTER_SECS);
        let mut marked = 0;
        for (id, beat) in rows {
            let stale = DateTime::parse_from_rfc3339(&beat)
                .map(|t| t.with_timezone(&Utc) < cutoff)
                .unwrap_or(true);
            if stale {
                let now = Utc::now().to_rfc3339();
                self.conn.execute(
                    "UPDATE sessions SET status = 'aborted', ended_at = COALESCE(ended_at, ?2) WHERE id = ?1 AND status = 'running'",
                    params![id, now],
                )?;
                self.append_event_next(
                    &id,
                    &now,
                    "system",
                    "Sarmalayici beklenmedik sekilde sonlandi (kapatildi veya olduruldu); dosya farklari kaydedilemedi.",
                    true,
                )?;
                marked += 1;
            }
        }
        Ok(marked)
    }

    pub fn append_event(
        &self,
        session_id: &str,
        seq: i64,
        timestamp: &str,
        kind: &str,
        content: &str,
        is_error: bool,
    ) -> Result<i64> {
        let prev_hash: String = self
            .conn
            .query_row(
                "SELECT event_hash FROM events WHERE session_id = ?1 AND event_hash IS NOT NULL ORDER BY seq DESC, id DESC LIMIT 1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| "GENESIS".to_string());

        let event_hash =
            crate::security::compute_event_hash(&prev_hash, session_id, seq, kind, content);

        self.conn.execute(
            "INSERT INTO events (session_id, seq, timestamp, kind, content, is_error, prev_hash, event_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                session_id,
                seq,
                timestamp,
                kind,
                content,
                is_error as i32,
                prev_hash,
                event_hash
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Oturumdaki olaylarin SHA-256 hash zincirini dogrular.
    pub fn verify_session_integrity(
        &self,
        session_id: &str,
    ) -> Result<crate::security::ChainVerification> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, kind, content, prev_hash, event_hash
             FROM events WHERE session_id = ?1 ORDER BY seq ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?;

        let mut expected_prev = "GENESIS".to_string();
        let mut checked = 0usize;

        for row in rows {
            let (seq, kind, content, prev_hash, event_hash) = row?;
            let (Some(ph), Some(eh)) = (prev_hash, event_hash) else {
                // Eski surumden kalan hash'siz kayitlari atla
                continue;
            };
            checked += 1;
            if ph != expected_prev {
                return Ok(crate::security::ChainVerification {
                    valid: false,
                    checked_count: checked,
                    broken_at_seq: Some(seq),
                });
            }
            let recomputed =
                crate::security::compute_event_hash(&ph, session_id, seq, &kind, &content);
            if recomputed != eh {
                return Ok(crate::security::ChainVerification {
                    valid: false,
                    checked_count: checked,
                    broken_at_seq: Some(seq),
                });
            }
            expected_prev = eh;
        }

        Ok(crate::security::ChainVerification {
            valid: true,
            checked_count: checked,
            broken_at_seq: None,
        })
    }

    /// Seq ve hash zinciri halkasini tek yazma kilidi icinde atar; ayni oturuma birden cok
    /// baglanti (canli dosya izleyici + tarayici) yazsa da zincir catallanmaz.
    pub fn append_event_next(
        &self,
        session_id: &str,
        timestamp: &str,
        kind: &str,
        content: &str,
        is_error: bool,
    ) -> Result<i64> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let res = self.next_event_seq(session_id).and_then(|seq| {
            self.append_event(session_id, seq, timestamp, kind, content, is_error)
                .map(|_| seq)
        });
        match res {
            Ok(seq) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(seq)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    pub fn next_event_seq(&self, session_id: &str) -> Result<i64> {
        let max_seq: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM events WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;
        Ok(max_seq + 1)
    }

    pub fn insert_file_change(&self, fc: &FileChangeRecord) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO file_changes (
                session_id, timestamp, rel_path, change_type,
                before_content, after_content, before_hash, after_hash,
                is_binary, has_masked_secrets, size_bytes, rolled_back
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                fc.session_id,
                fc.timestamp,
                fc.rel_path,
                fc.change_type,
                fc.before_content,
                fc.after_content,
                fc.before_hash,
                fc.after_hash,
                fc.is_binary as i32,
                fc.has_masked_secrets as i32,
                fc.size_bytes,
                fc.rolled_back as i32,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub(crate) fn scope_uncertain(&self, session: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM file_changes WHERE session_id=?1 AND
             (rel_path='.gitignore' OR rel_path LIKE '%/.gitignore'))",
            [session], |row| row.get(0))?)
    }

    // Keep status flags and audit events in one transaction, including on commit failure.
    pub(crate) fn commit_rollback(&self, changes: &[&FileChangeRecord], apply: impl FnOnce() -> Result<()>) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, rusqlite::TransactionBehavior::Immediate)?;
        for change in changes {
            if tx.execute("UPDATE file_changes SET rolled_back=1 WHERE id=?1 AND rolled_back=0", [change.id])? != 1 {
                return Err(AgentFlightError::RollbackConflict("Session changed, refresh before retrying".into()));
            }
            self.append_event(&change.session_id, self.next_event_seq(&change.session_id)?,
                &Utc::now().to_rfc3339(), "system",
                &format!("Guvenli geri alma tamamlandi: {}", change.rel_path), false)?;
        }
        apply()?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_session(&self, session_id: &str) -> Result<SessionRecord> {
        self.conn
            .query_row(
                &format!("SELECT {SESSION_COLS} FROM sessions s WHERE s.id = ?1"),
                params![session_id],
                session_from_row,
            )
            .optional()?
            .ok_or_else(|| AgentFlightError::NotFound(format!("Oturum: {}", session_id)))
    }

    pub fn get_session_summary(&self, session_id: &str) -> Result<SessionSummary> {
        self.conn
            .query_row(
                &format!("SELECT {SESSION_COLS}, {SUMMARY_COUNTS} FROM sessions s WHERE s.id = ?1"),
                params![session_id],
                summary_from_row,
            )
            .optional()?
            .ok_or_else(|| AgentFlightError::NotFound(format!("Oturum: {}", session_id)))
    }

    pub fn list_sessions(&self, limit: i64) -> Result<Vec<SessionSummary>> {
        self.mark_stale_sessions()?;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SESSION_COLS}, {SUMMARY_COUNTS} FROM sessions s ORDER BY s.started_at DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit], summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn list_events(&self, session_id: &str) -> Result<Vec<EventRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, seq, timestamp, kind, content, is_error
             FROM events WHERE session_id = ?1 ORDER BY seq ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![session_id], event_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn event_page(&self, session: &str, before: Option<(i64, i64)>, query: &str, errors: bool) -> Result<Vec<EventRecord>> {
        let (seq, id) = before.unwrap_or((i64::MAX, i64::MAX));
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, seq, timestamp, kind, content, is_error
             FROM events WHERE session_id=?1 AND (seq,id)<(?2,?3)
             AND (?4=0 OR is_error=1)
             AND (?5='' OR instr(af_lower(content),?5)>0 OR instr(af_lower(kind),?5)>0)
             ORDER BY seq DESC,id DESC LIMIT 301",
        )?;
        let rows = stmt.query_map(params![session, seq, id, errors, query.trim().to_lowercase()], event_from_row)?;
        let mut page = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        page.reverse();
        Ok(page)
    }

    pub fn list_file_changes(&self, session_id: &str) -> Result<Vec<FileChangeRecord>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {FILE_CHANGE_COLS} FROM file_changes WHERE session_id = ?1 ORDER BY rel_path ASC"
        ))?;
        let rows = stmt.query_map(params![session_id], file_change_from_row)?;
        let mut out: Vec<FileChangeRecord> = rows.collect::<rusqlite::Result<_>>()?;
        for fc in &mut out {
            fc.restorable = self.is_restorable(fc);
        }
        Ok(out)
    }

    pub fn get_file_change(&self, change_id: i64) -> Result<FileChangeRecord> {
        let mut fc = self
            .conn
            .query_row(
                &format!("SELECT {FILE_CHANGE_COLS} FROM file_changes WHERE id = ?1"),
                params![change_id],
                file_change_from_row,
            )
            .optional()?
            .ok_or_else(|| AgentFlightError::NotFound(format!("Dosya degisikligi: {}", change_id)))?;
        fc.restorable = self.is_restorable(&fc);
        Ok(fc)
    }

    /// Geri alma birebir yapilabilir mi: olusturulan dosya silinebilir; digerleri icin
    /// ham bayt yedegi ya da (eski kayitlarda) maskesiz metin gerekir.
    pub fn is_restorable(&self, fc: &FileChangeRecord) -> bool {
        match fc.change_type.as_str() {
            "created" => true,
            _ => {
                let has_blob = fc.before_hash.as_deref().is_some_and(|h| self.has_blob(h));
                has_blob
                    || (!fc.is_binary && !fc.has_masked_secrets && fc.before_content.as_ref().is_some_and(|text|
                        fc.before_hash.as_ref() == Some(&crate::snapshot::sha256_hex(text.as_bytes()))))
            }
        }
    }

    pub fn delete_session(&self, session_id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM sessions WHERE id = ?1", params![session_id])?;
        self.gc_blobs()?;
        Ok(())
    }

    /// `cutoff`'tan once baslamis, calismayan oturumlari siler. Silinen oturum sayisini dondurur.
    pub fn prune_sessions_before(&self, cutoff: DateTime<Utc>) -> Result<usize> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, started_at FROM sessions WHERE status != 'running'")?;
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut removed = 0;
        for (id, started) in rows {
            let old = DateTime::parse_from_rfc3339(&started)
                .map(|t| t.with_timezone(&Utc) < cutoff)
                .unwrap_or(false);
            if old {
                self.conn
                    .execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
                removed += 1;
            }
        }
        if removed > 0 {
            self.gc_blobs()?;
            self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        }
        Ok(removed)
    }

    // ---- Ham bayt yedekleri (rollback icin, SQLite disinda) ----

    fn blob_path(&self, hash: &str) -> Option<PathBuf> {
        if !is_sha256_hex(hash) {
            return None;
        }
        self.blob_dir
            .as_ref()
            .map(|d| d.join(&hash[..2]).join(hash))
    }

    pub fn has_blob(&self, hash: &str) -> bool {
        self.blob_path(hash).is_some_and(|p| p.is_file())
    }

    /// Icerik adresli yedek yazar; ayni icerik bir kez saklanir.
    pub fn store_blob(&self, hash: &str, bytes: &[u8]) -> Result<bool> {
        let Some(path) = self.blob_path(hash) else {
            return Ok(false);
        };
        if path.is_file() {
            let existing = fs::read(&path)?;
            if existing != bytes {
                return Ok(self.read_blob(hash)?.as_deref() == Some(bytes));
            }
        }
        if let Some(parent) = path.parent() {
            create_private_dir(parent)?;
        }
        let tmp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
        let data = path.ancestors().nth(3).expect("blob data directory");
        let sealed = crate::backup::seal(data, hash, bytes)?;
        write_private_file(&tmp, &sealed)?;
        fs::rename(&tmp, &path)?;
        Ok(true)
    }

    pub fn read_blob(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        match self.blob_path(hash) {
            Some(p) if p.is_file() => {
                let data = p.ancestors().nth(3).expect("blob data directory");
                crate::backup::open(data, hash, fs::read(&p)?).map(Some)
            },
            _ => Ok(None),
        }
    }

    /// Hicbir kaydin referans vermedigi yedekleri siler.
    pub fn gc_blobs(&self) -> Result<usize> {
        let Some(dir) = self.blob_dir.as_ref().filter(|d| d.is_dir()) else {
            return Ok(0);
        };
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT before_hash FROM file_changes WHERE before_hash IS NOT NULL")?;
        let referenced: HashSet<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?;

        let mut removed = 0;
        for shard in fs::read_dir(dir)?.flatten() {
            if !shard.path().is_dir() {
                continue;
            }
            for blob in fs::read_dir(shard.path())?.flatten() {
                let name = blob.file_name().to_string_lossy().into_owned();
                if !referenced.contains(&name) && fs::remove_file(blob.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, started_at: &str, status: &str) -> SessionRecord {
        SessionRecord {
            id: id.into(),
            agent_profile: "custom".into(),
            command: "x".into(),
            cwd: ".".into(),
            started_at: started_at.into(),
            ended_at: None,
            exit_code: None,
            status: status.into(),
            masked_secret_count: 0,
        }
    }

    #[test]
    fn paged_events_filter_before_limiting_and_use_stable_cursor() {
        let db = Database::open_in_memory().unwrap();
        db.create_session(&session("s", "now", "completed")).unwrap();
        for i in 0..310 {
            db.append_event("s", i, "now", "stdout", if i < 2 { "Örnek" } else { "x" }, i == 1).unwrap();
        }
        let page = db.event_page("s", None, "", false).unwrap();
        assert_eq!(page.len(), 301);
        let older = db.event_page("s", Some((page[1].seq, page[1].id)), "", false).unwrap();
        assert_eq!(older.len(), 10);
        assert_eq!(db.event_page("s", None, "örnek", true).unwrap()[0].seq, 1);
    }

    #[test]
    fn concurrent_writers_keep_hash_chain_valid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("af.db");
        Database::open(&path)
            .unwrap()
            .create_session(&session("s", &Utc::now().to_rfc3339(), "running"))
            .unwrap();
        let writers: Vec<_> = (0..2)
            .map(|w| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let db = Database::open(&path).unwrap();
                    for i in 0..40 {
                        let now = Utc::now().to_rfc3339();
                        db.append_event_next("s", &now, "stdout", &format!("{w}-{i}"), false)
                            .unwrap();
                    }
                })
            })
            .collect();
        writers.into_iter().for_each(|t| t.join().unwrap());

        let db = Database::open(&path).unwrap();
        let v = db.verify_session_integrity("s").unwrap();
        assert!(v.valid, "{v:?}");
        assert_eq!(v.checked_count, 80);
    }

    #[test]
    fn stale_running_sessions_become_aborted() {
        let db = Database::open_in_memory().unwrap();
        let old = (Utc::now() - Duration::seconds(120)).to_rfc3339();
        db.create_session(&session("eski", &old, "running")).unwrap();
        db.create_session(&session("taze", &Utc::now().to_rfc3339(), "running"))
            .unwrap();

        let list = db.list_sessions(10).unwrap();
        let status = |id: &str| {
            list.iter()
                .find(|s| s.session.id == id)
                .unwrap()
                .session
                .status
                .clone()
        };
        assert_eq!(status("eski"), "aborted");
        assert_eq!(status("taze"), "running");
    }

    #[test]
    fn summary_works_for_any_session_and_prune_keeps_recent() {
        let db = Database::open_in_memory().unwrap();
        let old = (Utc::now() - Duration::days(40)).to_rfc3339();
        db.create_session(&session("eski", &old, "completed")).unwrap();
        db.create_session(&session("yeni", &Utc::now().to_rfc3339(), "completed"))
            .unwrap();
        assert_eq!(db.get_session_summary("eski").unwrap().session.id, "eski");

        let removed = db.prune_sessions_before(Utc::now() - Duration::days(30)).unwrap();
        assert_eq!(removed, 1);
        assert!(db.get_session("eski").is_err());
        assert!(db.get_session("yeni").is_ok());
    }

    #[test]
    fn blobs_reject_non_hash_keys_and_gc_unreferenced() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("a.db")).unwrap();
        assert!(!db.store_blob("../../kotu", b"x").unwrap());

        let h = "a".repeat(64);
        assert!(db.store_blob(&h, b"ham").unwrap());
        assert_eq!(db.read_blob(&h).unwrap().as_deref(), Some(&b"ham"[..]));
        let path = db.blob_path(&h).unwrap();
        let mut stored = fs::read(&path).unwrap();
        assert_ne!(stored, b"ham");
        *stored.last_mut().unwrap() ^= 1;
        fs::write(path, stored).unwrap();
        assert!(db.read_blob(&h).is_err());
        assert_eq!(db.gc_blobs().unwrap(), 1);
        assert!(!db.has_blob(&h));
    }
}
