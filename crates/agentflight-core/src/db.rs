use crate::error::{AgentFlightError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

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
    pub before_content: Option<String>,
    pub after_content: Option<String>,
    pub before_hash: Option<String>,
    pub after_hash: Option<String>,
    pub is_binary: bool,
    pub has_masked_secrets: bool,
    pub size_bytes: i64,
    pub rolled_back: bool,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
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
        Ok(())
    }

    pub fn create_session(&self, session: &SessionRecord) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sessions (id, agent_profile, command, cwd, started_at, ended_at, exit_code, status, masked_secret_count)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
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
             SET ended_at = ?2, exit_code = ?3, status = ?4, masked_secret_count = ?5
             WHERE id = ?1",
            params![session_id, ended_at, exit_code, status, masked_secret_count],
        )?;
        Ok(())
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
        self.conn.execute(
            "INSERT INTO events (session_id, seq, timestamp, kind, content, is_error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![session_id, seq, timestamp, kind, content, is_error as i32],
        )?;
        Ok(self.conn.last_insert_rowid())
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

    pub fn mark_file_change_rolled_back(&self, change_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE file_changes SET rolled_back = 1 WHERE id = ?1",
            params![change_id],
        )?;
        Ok(())
    }

    pub fn get_session(&self, session_id: &str) -> Result<SessionRecord> {
        self.conn
            .query_row(
                "SELECT id, agent_profile, command, cwd, started_at, ended_at, exit_code, status, masked_secret_count
                 FROM sessions WHERE id = ?1",
                params![session_id],
                |row| {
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
                },
            )
            .optional()?
            .ok_or_else(|| AgentFlightError::NotFound(format!("Oturum: {}", session_id)))
    }

    pub fn list_sessions(&self, limit: i64) -> Result<Vec<SessionSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT
                s.id, s.agent_profile, s.command, s.cwd, s.started_at, s.ended_at,
                s.exit_code, s.status, s.masked_secret_count,
                (SELECT COUNT(*) FROM events e WHERE e.session_id = s.id) AS event_count,
                (SELECT COUNT(*) FROM events e WHERE e.session_id = s.id AND e.is_error = 1) AS error_count,
                (SELECT COUNT(*) FROM file_changes f WHERE f.session_id = s.id) AS file_change_count
             FROM sessions s
             ORDER BY s.started_at DESC
             LIMIT ?1",
        )?;

        let rows = stmt.query_map(params![limit], |row| {
            Ok(SessionSummary {
                session: SessionRecord {
                    id: row.get(0)?,
                    agent_profile: row.get(1)?,
                    command: row.get(2)?,
                    cwd: row.get(3)?,
                    started_at: row.get(4)?,
                    ended_at: row.get(5)?,
                    exit_code: row.get(6)?,
                    status: row.get(7)?,
                    masked_secret_count: row.get(8)?,
                },
                event_count: row.get(9)?,
                error_count: row.get(10)?,
                file_change_count: row.get(11)?,
            })
        })?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_events(&self, session_id: &str) -> Result<Vec<EventRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, seq, timestamp, kind, content, is_error
             FROM events WHERE session_id = ?1 ORDER BY seq ASC, id ASC",
        )?;

        let rows = stmt.query_map(params![session_id], |row| {
            Ok(EventRecord {
                id: row.get(0)?,
                session_id: row.get(1)?,
                seq: row.get(2)?,
                timestamp: row.get(3)?,
                kind: row.get(4)?,
                content: row.get(5)?,
                is_error: row.get::<_, i32>(6)? != 0,
            })
        })?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_file_changes(&self, session_id: &str) -> Result<Vec<FileChangeRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, timestamp, rel_path, change_type,
                    before_content, after_content, before_hash, after_hash,
                    is_binary, has_masked_secrets, size_bytes, rolled_back
             FROM file_changes WHERE session_id = ?1 ORDER BY rel_path ASC",
        )?;

        let rows = stmt.query_map(params![session_id], |row| {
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
            })
        })?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_file_change(&self, change_id: i64) -> Result<FileChangeRecord> {
        self.conn
            .query_row(
                "SELECT id, session_id, timestamp, rel_path, change_type,
                        before_content, after_content, before_hash, after_hash,
                        is_binary, has_masked_secrets, size_bytes, rolled_back
                 FROM file_changes WHERE id = ?1",
                params![change_id],
                |row| {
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
                    })
                },
            )
            .optional()?
            .ok_or_else(|| AgentFlightError::NotFound(format!("Dosya degisikligi: {}", change_id)))
    }

    pub fn delete_session(&self, session_id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM sessions WHERE id = ?1", params![session_id])?;
        Ok(())
    }
}
