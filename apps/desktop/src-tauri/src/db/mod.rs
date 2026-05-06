use std::{path::PathBuf, sync::Mutex};

use rusqlite::{params, Connection};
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
    speaker_id TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS speaker (
    id               TEXT PRIMARY KEY,
    meeting_id       TEXT NOT NULL REFERENCES meeting(id),
    label            TEXT NOT NULL,
    name             TEXT,
    voice_profile_id TEXT,
    created_at       INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS voice_profile (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS voice_embedding (
    id               TEXT PRIMARY KEY,
    voice_profile_id TEXT NOT NULL REFERENCES voice_profile(id),
    embedding        BLOB NOT NULL,
    created_at       INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS summary (
    id         TEXT PRIMARY KEY,
    meeting_id TEXT NOT NULL REFERENCES meeting(id),
    title      TEXT NOT NULL,
    template   TEXT NOT NULL,
    provider   TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS summary_section (
    id         TEXT PRIMARY KEY,
    summary_id TEXT NOT NULL REFERENCES summary(id),
    position   INTEGER NOT NULL,
    title      TEXT NOT NULL,
    content    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS summary_action_item (
    id         TEXT PRIMARY KEY,
    summary_id TEXT NOT NULL REFERENCES summary(id),
    position   INTEGER NOT NULL,
    text       TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS summary_timestamp (
    id         TEXT PRIMARY KEY,
    summary_id TEXT NOT NULL REFERENCES summary(id),
    label      TEXT NOT NULL,
    time_s     REAL NOT NULL
);";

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
    pub speaker_id: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct SpeakerRow {
    pub id: String,
    pub meeting_id: String,
    pub label: String,
    pub name: Option<String>,
    pub voice_profile_id: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct SummaryRow {
    pub id: String,
    pub meeting_id: String,
    pub title: String,
    pub template: String,
    pub provider: String,
    pub sections: Vec<SummarySectionRow>,
    pub action_items: Vec<String>,
    pub key_timestamps: Vec<SummaryTimestampRow>,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct SummarySectionRow {
    pub title: String,
    pub content: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct SummaryTimestampRow {
    pub label: String,
    pub time_s: f64,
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
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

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
             (id, meeting_id, start_ms, end_ms, text, language, confidence, speaker_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8)",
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
            speaker_id: None,
            created_at: now,
        })
    }

    pub fn get_transcript_segments(
        &self,
        meeting_id: &str,
    ) -> Result<Vec<TranscriptSegmentRow>, DbError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, meeting_id, start_ms, end_ms, text, language, confidence, speaker_id,
                    created_at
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
                speaker_id: row.get(7)?,
                created_at: row.get(8)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    // -------------------------------------------------------------------------
    // Phase 3 — speaker helpers
    // -------------------------------------------------------------------------

    pub fn insert_speaker(&self, meeting_id: &str, label: &str) -> Result<SpeakerRow, DbError> {
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        self.conn.lock().unwrap().execute(
            "INSERT OR IGNORE INTO speaker (id, meeting_id, label, name, voice_profile_id, created_at)
             VALUES (?1, ?2, ?3, NULL, NULL, ?4)",
            params![id, meeting_id, label, now],
        )?;
        Ok(SpeakerRow {
            id,
            meeting_id: meeting_id.to_string(),
            label: label.to_string(),
            name: None,
            voice_profile_id: None,
            created_at: now,
        })
    }

    pub fn get_speakers(&self, meeting_id: &str) -> Result<Vec<SpeakerRow>, DbError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, meeting_id, label, name, voice_profile_id, created_at
             FROM speaker WHERE meeting_id = ?1 ORDER BY label",
        )?;
        let rows = stmt.query_map(params![meeting_id], |row| {
            Ok(SpeakerRow {
                id: row.get(0)?,
                meeting_id: row.get(1)?,
                label: row.get(2)?,
                name: row.get(3)?,
                voice_profile_id: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    pub fn update_speaker_name(&self, speaker_id: &str, name: &str) -> Result<(), DbError> {
        self.conn.lock().unwrap().execute(
            "UPDATE speaker SET name = ?1 WHERE id = ?2",
            params![name, speaker_id],
        )?;
        Ok(())
    }

    pub fn assign_speaker_to_segment(
        &self,
        segment_id: &str,
        speaker_id: &str,
    ) -> Result<(), DbError> {
        self.conn.lock().unwrap().execute(
            "UPDATE transcript_segment SET speaker_id = ?1 WHERE id = ?2",
            params![speaker_id, segment_id],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Phase 3 — summary helpers
    // -------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn insert_summary(
        &self,
        meeting_id: &str,
        title: &str,
        template: &str,
        provider: &str,
        sections: &[(String, String)],
        action_items: &[String],
        key_timestamps: &[(String, f64)],
    ) -> Result<SummaryRow, DbError> {
        let summary_id = Uuid::new_v4().to_string();
        let now = now_ms();
        {
            let conn = self.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO summary (id, meeting_id, title, template, provider, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![summary_id, meeting_id, title, template, provider, now],
            )?;
            for (pos, (sec_title, sec_content)) in sections.iter().enumerate() {
                let sec_id = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO summary_section (id, summary_id, position, title, content)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![sec_id, summary_id, pos as i64, sec_title, sec_content],
                )?;
            }
            for (pos, text) in action_items.iter().enumerate() {
                let item_id = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO summary_action_item (id, summary_id, position, text)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![item_id, summary_id, pos as i64, text],
                )?;
            }
            for (label, time_s) in key_timestamps.iter() {
                let ts_id = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO summary_timestamp (id, summary_id, label, time_s)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![ts_id, summary_id, label, time_s],
                )?;
            }
        }
        Ok(SummaryRow {
            id: summary_id,
            meeting_id: meeting_id.to_string(),
            title: title.to_string(),
            template: template.to_string(),
            provider: provider.to_string(),
            sections: sections
                .iter()
                .map(|(t, c)| SummarySectionRow {
                    title: t.clone(),
                    content: c.clone(),
                })
                .collect(),
            action_items: action_items.to_vec(),
            key_timestamps: key_timestamps
                .iter()
                .map(|(l, t)| SummaryTimestampRow {
                    label: l.clone(),
                    time_s: *t,
                })
                .collect(),
            created_at: now,
        })
    }

    pub fn get_summary(&self, meeting_id: &str) -> Result<Option<SummaryRow>, DbError> {
        let conn = self.conn.lock().unwrap();
        let summary_opt = {
            let mut stmt = conn.prepare(
                "SELECT id, meeting_id, title, template, provider, created_at
                 FROM summary WHERE meeting_id = ?1 ORDER BY created_at DESC LIMIT 1",
            )?;
            let mut rows = stmt.query_map(params![meeting_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })?;
            rows.next().transpose()?
        };

        let Some((sid, mid, title, template, provider, created_at)) = summary_opt else {
            return Ok(None);
        };

        let sections = {
            let mut stmt = conn.prepare(
                "SELECT title, content FROM summary_section WHERE summary_id = ?1 ORDER BY position",
            )?;
            let v = stmt
                .query_map(params![sid], |row| {
                    Ok(SummarySectionRow {
                        title: row.get(0)?,
                        content: row.get(1)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            v
        };

        let action_items = {
            let mut stmt = conn.prepare(
                "SELECT text FROM summary_action_item WHERE summary_id = ?1 ORDER BY position",
            )?;
            let v = stmt
                .query_map(params![sid], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            v
        };

        let key_timestamps = {
            let mut stmt =
                conn.prepare("SELECT label, time_s FROM summary_timestamp WHERE summary_id = ?1")?;
            let v = stmt
                .query_map(params![sid], |row| {
                    Ok(SummaryTimestampRow {
                        label: row.get(0)?,
                        time_s: row.get(1)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            v
        };

        Ok(Some(SummaryRow {
            id: sid,
            meeting_id: mid,
            title,
            template,
            provider,
            sections,
            action_items,
            key_timestamps,
            created_at,
        }))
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
