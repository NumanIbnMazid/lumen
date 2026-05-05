use std::{path::PathBuf, sync::Mutex};

use rusqlite::{Connection, params};
use serde::Serialize;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("rusqlite: {0}")]
    Rusqlite(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

// ---------------------------------------------------------------------------
// Phase 2 schema — minimal tables; full migration system added in Phase 4.
// ---------------------------------------------------------------------------
const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS meeting (
    id         TEXT PRIMARY KEY,
    title      TEXT,
    status     TEXT NOT NULL DEFAULT 'recording',
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS recording (
    id             TEXT PRIMARY KEY,
    meeting_id     TEXT NOT NULL REFERENCES meeting(id),
    status         TEXT NOT NULL DEFAULT 'recording',
    encrypted_path TEXT,
    duration_ms    INTEGER,
    created_at     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS transcript_segment (
    id         TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meeting(id),
    start_ms   INTEGER NOT NULL,
    end_ms     INTEGER NOT NULL,
    text       TEXT NOT NULL,
    language   TEXT,
    confidence REAL,
    created_at INTEGER NOT NULL
);
";

// ---------------------------------------------------------------------------
// Row types returned to the IPC layer
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Clone)]
pub struct TranscriptSegmentRow {
    pub id: String,
    pub meeting_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub language: Option<String>,
    pub confidence: Option<f64>,
    pub created_at: i64,
}

// ---------------------------------------------------------------------------
// Handle
// ---------------------------------------------------------------------------

pub struct DbHandle {
    conn: Mutex<Connection>,
}

impl DbHandle {
    pub fn open() -> Result<Self, DbError> {
        let path = db_path()?;
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let conn = Connection::open(&path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    #[allow(dead_code)]
    pub fn insert_meeting(&self, meeting_id: &str) -> Result<(), DbError> {
        let now = now_ms();
        self.conn.lock().unwrap().execute(
            "INSERT OR IGNORE INTO meeting (id, title, status, created_at) VALUES (?1, NULL, 'recording', ?2)",
            params![meeting_id, now],
        )?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn insert_recording(&self, recording_id: &str, meeting_id: &str) -> Result<(), DbError> {
        let now = now_ms();
        self.conn.lock().unwrap().execute(
            "INSERT OR IGNORE INTO recording (id, meeting_id, status, created_at) VALUES (?1, ?2, 'recording', ?3)",
            params![recording_id, meeting_id, now],
        )?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn finish_recording(
        &self,
        recording_id: &str,
        encrypted_path: &str,
        duration_ms: i64,
    ) -> Result<(), DbError> {
        self.conn.lock().unwrap().execute(
            "UPDATE recording SET status = 'done', encrypted_path = ?1, duration_ms = ?2 WHERE id = ?3",
            params![encrypted_path, duration_ms, recording_id],
        )?;
        self.conn.lock().unwrap().execute(
            "UPDATE meeting SET status = 'done' WHERE id = (SELECT meeting_id FROM recording WHERE id = ?1)",
            params![recording_id],
        )?;
        Ok(())
    }

    pub fn insert_transcript_segment(
        &self,
        meeting_id: &str,
        start_ms: i64,
        end_ms: i64,
        text: &str,
        language: Option<&str>,
        confidence: Option<f64>,
    ) -> Result<TranscriptSegmentRow, DbError> {
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        self.conn.lock().unwrap().execute(
            "INSERT INTO transcript_segment
             (id, meeting_id, start_ms, end_ms, text, language, confidence, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, meeting_id, start_ms, end_ms, text, language, confidence, now],
        )?;
        Ok(TranscriptSegmentRow {
            id,
            meeting_id: meeting_id.to_string(),
            start_ms,
            end_ms,
            text: text.to_string(),
            language: language.map(|s| s.to_string()),
            confidence,
            created_at: now,
        })
    }

    pub fn get_transcript_segments(
        &self,
        meeting_id: &str,
    ) -> Result<Vec<TranscriptSegmentRow>, DbError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, meeting_id, start_ms, end_ms, text, language, confidence, created_at
             FROM transcript_segment WHERE meeting_id = ?1 ORDER BY start_ms",
        )?;
        let rows = stmt.query_map(params![meeting_id], |row| {
            Ok(TranscriptSegmentRow {
                id: row.get(0)?,
                meeting_id: row.get(1)?,
                start_ms: row.get(2)?,
                end_ms: row.get(3)?,
                text: row.get(4)?,
                language: row.get(5)?,
                confidence: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }
}

fn db_path() -> Result<PathBuf, DbError> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    Ok(PathBuf::from(home).join(".lumen").join("lumen.db"))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
