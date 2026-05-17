//! Device-local OCC conflict records (brief 0015 §4.3; cloud-sync audit WI 1).

use rusqlite::{params, Connection};

use crate::db::DbError;

/// Records a transcript-document conflict after remote OCC rejects a push.
pub(crate) fn record_transcript_conflict(
    conn: &Connection,
    meeting_id: &str,
    local_version: i64,
    remote_version: i64,
    local_blob: &[u8],
    remote_blob: &[u8],
    observed_at: i64,
) -> Result<(), DbError> {
    const MAX_BLOB: usize = 5 * 1024 * 1024;
    if local_blob.len() > MAX_BLOB || remote_blob.len() > MAX_BLOB {
        return Err(DbError::PullApply(
            "transcript conflict blob too large to record".into(),
        ));
    }
    conn.execute(
        "INSERT INTO sync_conflict (
            meeting_id, table_name, local_version, remote_version,
            local_blob, remote_blob, observed_at
         ) VALUES (?1, 'transcript_document', ?2, ?3, ?4, ?5, ?6)",
        params![
            meeting_id,
            local_version,
            remote_version,
            local_blob,
            remote_blob,
            observed_at,
        ],
    )?;
    Ok(())
}

pub fn count_unresolved_conflicts(conn: &Connection) -> Result<i64, DbError> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sync_conflict WHERE resolved_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    Ok(n)
}

pub fn count_unresolved_conflicts_for_meeting(
    conn: &Connection,
    meeting_id: &str,
) -> Result<i64, DbError> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sync_conflict
         WHERE meeting_id = ?1 AND resolved_at IS NULL",
        params![meeting_id],
        |r| r.get(0),
    )?;
    Ok(n)
}

pub fn purge_resolved_older_than(conn: &Connection, cutoff_ms: i64) -> Result<u64, DbError> {
    let n = conn.execute(
        "DELETE FROM sync_conflict
         WHERE resolved_at IS NOT NULL AND resolved_at < ?1",
        params![cutoff_ms],
    )?;
    Ok(n as u64)
}
