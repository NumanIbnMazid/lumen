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

/// Outcome of comparing a locally-stored row against a freshly-pulled
/// remote row during multi-device merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullMergeDecision {
    /// Local doesn't exist — INSERT the remote row.
    Insert,
    /// Remote is newer (higher `row_version`, or equal version and a
    /// later `updated_at`) — REPLACE the local row with remote.
    AcceptRemote,
    /// Local is newer — keep local; the next push tick will publish it.
    KeepLocal,
    /// Same `row_version` but different content. Both sides edited
    /// concurrently and the caller should write a `sync_conflict`
    /// row instead of silently picking a winner.
    Conflict,
}

/// Pull-merge comparator: deterministic decision based on
/// `(row_version, updated_at)` priority and `(content_hash)` equality
/// tie-break. Pure function so it's straightforward to unit-test the
/// merge rules without hitting the database.
///
/// - `local_*` = `None` means "no local row exists" → caller should INSERT.
/// - `content_equal` is the caller's content-equality check. When the
///   two rows have the same `row_version` and same content, we accept
///   remote (no-op write that just bumps any timestamp) rather than
///   raising a conflict.
pub fn classify_pull_merge(
    local_version: Option<i64>,
    local_updated_at: Option<i64>,
    remote_version: i64,
    remote_updated_at: Option<i64>,
    content_equal: bool,
) -> PullMergeDecision {
    let Some(local_v) = local_version else {
        return PullMergeDecision::Insert;
    };
    if remote_version > local_v {
        return PullMergeDecision::AcceptRemote;
    }
    if remote_version < local_v {
        return PullMergeDecision::KeepLocal;
    }
    // Equal versions — fall back to updated_at, then content equality.
    let lu = local_updated_at.unwrap_or(0);
    let ru = remote_updated_at.unwrap_or(0);
    if content_equal {
        return PullMergeDecision::AcceptRemote;
    }
    if ru > lu {
        return PullMergeDecision::AcceptRemote;
    }
    if lu > ru {
        return PullMergeDecision::KeepLocal;
    }
    PullMergeDecision::Conflict
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_local_row_means_insert() {
        assert_eq!(
            classify_pull_merge(None, None, 1, Some(100), false),
            PullMergeDecision::Insert
        );
    }

    #[test]
    fn higher_remote_version_wins() {
        assert_eq!(
            classify_pull_merge(Some(1), Some(500), 2, Some(100), false),
            PullMergeDecision::AcceptRemote
        );
    }

    #[test]
    fn higher_local_version_wins() {
        assert_eq!(
            classify_pull_merge(Some(2), Some(100), 1, Some(500), false),
            PullMergeDecision::KeepLocal
        );
    }

    #[test]
    fn equal_versions_equal_content_accepts_remote() {
        assert_eq!(
            classify_pull_merge(Some(3), Some(500), 3, Some(400), true),
            PullMergeDecision::AcceptRemote
        );
    }

    #[test]
    fn equal_versions_remote_updated_at_wins() {
        assert_eq!(
            classify_pull_merge(Some(3), Some(400), 3, Some(500), false),
            PullMergeDecision::AcceptRemote
        );
    }

    #[test]
    fn equal_versions_local_updated_at_wins() {
        assert_eq!(
            classify_pull_merge(Some(3), Some(500), 3, Some(400), false),
            PullMergeDecision::KeepLocal
        );
    }

    #[test]
    fn equal_versions_equal_updated_at_different_content_is_conflict() {
        assert_eq!(
            classify_pull_merge(Some(3), Some(500), 3, Some(500), false),
            PullMergeDecision::Conflict
        );
    }
}
