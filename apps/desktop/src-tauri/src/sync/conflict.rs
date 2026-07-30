//! Device-local OCC conflict records (brief 0015 §4.3; cloud-sync audit WI 1).

use rusqlite::{params, Connection, OptionalExtension};

use crate::db::DbError;

const RESOLUTION_LEDGER_PREFIX: &str = "sync_transcript_resolved:";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct TranscriptResolutionLedger {
    resolution: String,
    local_fp: String,
    remote_fp: String,
    remote_version: i64,
    resolved_at: i64,
}

fn resolution_ledger_meta_key(meeting_id: &str) -> String {
    format!("{RESOLUTION_LEDGER_PREFIX}{meeting_id}")
}

/// Persists the user's conflict choice so identical divergence is not re-surfaced every sync tick.
pub(crate) fn save_transcript_resolution_ledger_conn(
    conn: &Connection,
    meeting_id: &str,
    resolution: &str,
    local_fp: &str,
    remote_fp: &str,
    remote_version: i64,
    resolved_at: i64,
) -> Result<(), DbError> {
    let ledger = TranscriptResolutionLedger {
        resolution: resolution.to_string(),
        local_fp: local_fp.to_string(),
        remote_fp: remote_fp.to_string(),
        remote_version,
        resolved_at,
    };
    let json = serde_json::to_string(&ledger)
        .map_err(|e| DbError::PullApply(format!("resolution ledger encode: {e}")))?;
    conn.execute(
        "INSERT OR REPLACE INTO app_meta (key, value) VALUES (?1, ?2)",
        params![resolution_ledger_meta_key(meeting_id), json],
    )?;
    Ok(())
}

fn read_transcript_resolution_ledger_conn(
    conn: &Connection,
    meeting_id: &str,
) -> Result<Option<TranscriptResolutionLedger>, DbError> {
    let row: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 LIMIT 1",
            params![resolution_ledger_meta_key(meeting_id)],
            |r| r.get(0),
        )
        .optional()?;
    let Some(json) = row else {
        return Ok(None);
    };
    serde_json::from_str(&json)
        .map(Some)
        .map_err(|e| DbError::PullApply(format!("resolution ledger decode: {e}")))
}

fn divergence_matches_ledger(
    ledger: &TranscriptResolutionLedger,
    local_fp: &str,
    remote_fp: &str,
) -> bool {
    // Fingerprints identify the divergence the user already resolved. `remote_version` moves
    // after a successful force push, so requiring an exact version match re-opens the same
    // conflict on every sync tick.
    ledger.local_fp == local_fp && ledger.remote_fp == remote_fp
}

/// Marks stale unresolved rows as handled when ledger auto-heal succeeds.
/// Marks every unresolved `sync_conflict` row for one `(table_name, row_key)` resolved.
/// Generic over the table (LUM-0084); `record_sync_conflict_row` is the paired writer.
pub(crate) fn auto_resolve_unresolved_conflicts_conn(
    conn: &Connection,
    table_name: &str,
    row_key: &str,
    resolution: &str,
    resolved_at: i64,
) -> Result<(), DbError> {
    conn.execute(
        "UPDATE sync_conflict SET resolved_at = ?1, resolution = ?2
         WHERE table_name = ?3 AND row_key = ?4 AND resolved_at IS NULL",
        params![resolved_at, resolution, table_name, row_key],
    )?;
    Ok(())
}

/// Transcript-scoped auto-resolve. `row_key == meeting_id` for `transcript_document`,
/// so this is byte-equivalent to the pre-LUM-0084 `meeting_id`-keyed query.
pub(crate) fn auto_resolve_unresolved_transcript_conflicts_conn(
    conn: &Connection,
    meeting_id: &str,
    resolution: &str,
    resolved_at: i64,
) -> Result<(), DbError> {
    auto_resolve_unresolved_conflicts_conn(
        conn,
        "transcript_document",
        meeting_id,
        resolution,
        resolved_at,
    )
}

/// When the user already resolved this exact `(local, remote)` divergence, auto-heal instead of
/// inserting another `sync_conflict` row (fixes conflicts reappearing on every app open).
pub(crate) fn try_suppress_recurring_transcript_conflict_conn(
    conn: &Connection,
    meeting_id: &str,
    local_version: i64,
    local_blob: &[u8],
    remote_version: i64,
    remote_blob: &[u8],
) -> Result<bool, DbError> {
    let Some(ledger) = read_transcript_resolution_ledger_conn(conn, meeting_id)? else {
        return Ok(false);
    };
    let Some(local_fp) = crate::db::transcript_content_fingerprint(local_blob) else {
        return Ok(false);
    };
    let Some(remote_fp) = crate::db::transcript_content_fingerprint(remote_blob) else {
        return Ok(false);
    };
    if !divergence_matches_ledger(&ledger, &local_fp, &remote_fp) {
        return Ok(false);
    }

    let now = crate::db::now_ms();
    match ledger.resolution.as_str() {
        "keep_local" => {
            log::info!(
                "transcript_document: suppressing recurring conflict for {meeting_id} \
                 (prior keep_local; force-publishing local v{local_version})"
            );
            crate::db::transcript_document::align_transcript_document_bytes_conn(
                conn,
                meeting_id,
                local_blob,
                occ_push_version_after_resolve(local_version, remote_version),
            )?;
            crate::db::DbHandle::set_transcript_force_cloud_push_conn(conn, meeting_id)?;
            crate::db::DbHandle::sync_enqueue_meeting_cloud_push_scope_conn(conn, meeting_id)?;
            auto_resolve_unresolved_transcript_conflicts_conn(conn, meeting_id, "keep_local", now)?;
            Ok(true)
        }
        "keep_remote" => {
            log::info!(
                "transcript_document: suppressing recurring conflict for {meeting_id} \
                 (prior keep_remote; aligning local bytes to remote v{remote_version})"
            );
            crate::db::transcript_document::align_transcript_document_bytes_conn(
                conn,
                meeting_id,
                remote_blob,
                remote_version,
            )?;
            conn.execute(
                "DELETE FROM sync_state
                 WHERE row_id = ?1
                   AND table_name IN ('transcript_document', 'meeting')
                   AND state IN (?2, ?3)",
                params![
                    meeting_id,
                    crate::sync::STATE_PENDING_PUSH,
                    crate::sync::STATE_IN_FLIGHT,
                ],
            )?;
            crate::db::DbHandle::clear_transcript_force_cloud_push_conn(conn, meeting_id)?;
            auto_resolve_unresolved_transcript_conflicts_conn(
                conn,
                meeting_id,
                "keep_remote",
                now,
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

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
    if crate::db::DbHandle::transcript_force_cloud_push_conn(conn, meeting_id) {
        return Ok(());
    }
    if try_suppress_recurring_transcript_conflict_conn(
        conn,
        meeting_id,
        local_version,
        local_blob,
        remote_version,
        remote_blob,
    )? {
        return Ok(());
    }
    if crate::db::transcript_blobs_semantically_equal(local_blob, remote_blob) {
        log::info!(
            "transcript_document: skipping conflict for {meeting_id} — local and remote content match"
        );
        let now = observed_at;
        auto_resolve_unresolved_transcript_conflicts_conn(
            conn,
            meeting_id,
            "auto_semantic_match",
            now,
        )?;
        return Ok(());
    }
    record_sync_conflict_row(
        conn,
        "transcript_document",
        Some(meeting_id),
        meeting_id,
        local_version,
        remote_version,
        local_blob,
        remote_blob,
        observed_at,
    )
}

/// Table-agnostic writer for the `sync_conflict` ledger (LUM-0084). Upserts the single
/// unresolved conflict row for one `(table_name, row_key)`: refreshes an existing
/// unresolved row, else inserts. `meeting_id` remains the FK-scoped owner for
/// meeting-bound tables (`transcript_document`, where it equals `row_key`); once the
/// slice-2 recreation makes `meeting_id` nullable, non-meeting tables pass their own
/// `row_key` with `meeting_id` unused. Transcript-specific pre-processing
/// (semantic-equal skip, recurrence suppression, byte alignment) stays in
/// `record_transcript_conflict`; this only performs the storage write. `meeting_id` is
/// `Some` for meeting-bound tables (FK-scoped + cascade cleanup) and `None` for tables
/// not keyed by a meeting (`voice_profile`), which scope only via `row_key`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_sync_conflict_row(
    conn: &Connection,
    table_name: &str,
    meeting_id: Option<&str>,
    row_key: &str,
    local_version: i64,
    remote_version: i64,
    local_blob: &[u8],
    remote_blob: &[u8],
    observed_at: i64,
) -> Result<(), DbError> {
    const MAX_BLOB: usize = 5 * 1024 * 1024;
    if local_blob.len() > MAX_BLOB || remote_blob.len() > MAX_BLOB {
        return Err(DbError::PullApply(
            "sync conflict blob too large to record".into(),
        ));
    }
    let updated = conn.execute(
        "UPDATE sync_conflict SET
            local_version = ?3,
            remote_version = ?4,
            local_blob = ?5,
            remote_blob = ?6,
            observed_at = ?7
         WHERE table_name = ?1 AND row_key = ?2 AND resolved_at IS NULL",
        params![
            table_name,
            row_key,
            local_version,
            remote_version,
            local_blob,
            remote_blob,
            observed_at,
        ],
    )?;
    if updated == 0 {
        conn.execute(
            "INSERT INTO sync_conflict (
                meeting_id, table_name, row_key, local_version, remote_version,
                local_blob, remote_blob, observed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                meeting_id,
                table_name,
                row_key,
                local_version,
                remote_version,
                local_blob,
                remote_blob,
                observed_at,
            ],
        )?;
    }
    Ok(())
}

/// Serializes a `voice_profile`'s synced fields into the JSON snapshot stored as a
/// `sync_conflict` blob (LUM-0084 slice 2B). Unlike `transcript_document` (a real blob),
/// voice_profile's "content" is a narrow row, so the conflict ledger keeps a small JSON
/// picture of the synced fields for the resolution UI (LUM-0085) to render. Deterministic
/// key order (serde_json sorts object keys), so two equal rows serialize byte-identically.
pub(crate) fn voice_profile_conflict_snapshot(row: &super::VoiceProfilePushRow) -> Vec<u8> {
    serde_json::json!({
        "name": row.name,
        "user_id": row.user_id,
        "deleted_at": row.deleted_at,
        "row_version": row.row_version,
    })
    .to_string()
    .into_bytes()
}

/// True when two `voice_profile` rows agree on every SYNCED field (name / user_id /
/// deleted_at) — i.e. the rows have already converged and a push `Conflict` is spurious
/// (clear pending instead of looping). Ignores `row_version` (a version bump alone isn't a
/// content difference) and the device-local acoustic columns (never synced).
/// JSON snapshot of a `summary_custom_template`'s synced fields for the
/// `sync_conflict` ledger (LUM-0083/0084 generalization). Deterministic key
/// order (serde_json sorts), so equal rows serialize byte-identically.
pub(crate) fn summary_custom_template_conflict_snapshot(
    row: &super::SummaryCustomTemplatePushRow,
) -> Vec<u8> {
    serde_json::json!({
        "user_id": row.user_id,
        "name": row.name,
        "icon": row.icon,
        "created_by": row.created_by,
        "session_context": row.session_context,
        "instructions": row.instructions,
        "sections_json": row.sections_json,
        "position": row.position,
        "deleted_at": row.deleted_at,
    })
    .to_string()
    .into_bytes()
}

/// True when two `summary_custom_template` rows agree on every SYNCED field —
/// a push `Conflict` between such rows is spurious (already converged) and is
/// acked instead of retried. Ignores `row_version` and `updated_at` (clock
/// skew alone is not a content difference).
pub(crate) fn summary_custom_template_synced_fields_equal(
    a: &super::SummaryCustomTemplatePushRow,
    b: &super::SummaryCustomTemplatePushRow,
) -> bool {
    a.user_id == b.user_id
        && a.name == b.name
        && a.icon == b.icon
        && a.created_by == b.created_by
        && a.session_context == b.session_context
        && a.instructions == b.instructions
        && a.sections_json == b.sections_json
        && a.position == b.position
        && a.deleted_at == b.deleted_at
}

pub(crate) fn voice_profile_synced_fields_equal(
    a: &super::VoiceProfilePushRow,
    b: &super::VoiceProfilePushRow,
) -> bool {
    a.name == b.name && a.user_id == b.user_id && a.deleted_at == b.deleted_at
}

/// JSON snapshot of a `voice_profile_identifier`'s synced fields for the conflict
/// ledger (LUM-0084 slice 2B, identifier variant). Deterministic key order.
pub(crate) fn voice_profile_identifier_conflict_snapshot(
    row: &super::VoiceProfileIdentifierPushRow,
) -> Vec<u8> {
    serde_json::json!({
        "voice_profile_id": row.voice_profile_id,
        "vendor": row.vendor,
        "identifier": row.identifier,
        "user_id": row.user_id,
        "deleted_at": row.deleted_at,
        "row_version": row.row_version,
    })
    .to_string()
    .into_bytes()
}

/// True when two `voice_profile_identifier` rows agree on every SYNCED field. Ignores
/// `row_version` (a bump alone isn't a content change).
pub(crate) fn voice_profile_identifier_synced_fields_equal(
    a: &super::VoiceProfileIdentifierPushRow,
    b: &super::VoiceProfileIdentifierPushRow,
) -> bool {
    a.voice_profile_id == b.voice_profile_id
        && a.vendor == b.vendor
        && a.identifier == b.identifier
        && a.user_id == b.user_id
        && a.deleted_at == b.deleted_at
}

/// Local `row_version` that wins Turso OCC after the user picks "keep this device".
/// Remote upsert uses `WHERE row_version < push_version - 1`, so we must push strictly
/// above `remote_version + 1`.
pub fn occ_winning_row_version(local_version: i64, remote_version: i64) -> i64 {
    remote_version
        .saturating_add(2)
        .max(local_version.saturating_add(1))
}

/// Row version to publish after the user picks "keep this device".
/// Uses the **current** local version (after applying the chosen document) and the
/// remote version recorded in the conflict — never a stale pre-apply snapshot.
pub fn occ_push_version_after_resolve(current_local_version: i64, remote_version: i64) -> i64 {
    occ_winning_row_version(current_local_version, remote_version)
}

pub fn count_unresolved_conflicts(conn: &Connection) -> Result<i64, DbError> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sync_conflict sc \
         JOIN meeting m ON m.id = sc.meeting_id \
         WHERE sc.resolved_at IS NULL AND m.deleted_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    Ok(n)
}

/// Marks all unresolved conflicts whose meeting has been deleted (soft or hard) as
/// auto-resolved so they stop appearing in the conflict badge and list.
pub fn auto_resolve_conflicts_for_deleted_meetings(
    conn: &Connection,
    now: i64,
) -> Result<u64, crate::db::DbError> {
    let n = conn.execute(
        "UPDATE sync_conflict SET resolved_at = ?1, resolution = 'auto_meeting_deleted' \
         WHERE resolved_at IS NULL \
           AND meeting_id NOT IN (SELECT id FROM meeting WHERE deleted_at IS NULL)",
        params![now],
    )?;
    Ok(n as u64)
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

    #[test]
    fn occ_winning_row_version_beats_remote_for_turso_guard() {
        assert_eq!(occ_winning_row_version(1, 38), 40);
        assert_eq!(occ_winning_row_version(30, 38), 40);
        assert_eq!(occ_winning_row_version(50, 38), 51);
    }

    #[test]
    fn occ_push_version_after_resolve_beats_remote_from_current_local() {
        assert_eq!(occ_push_version_after_resolve(2, 187), 189);
        assert_eq!(occ_push_version_after_resolve(188, 187), 189);
        assert_eq!(occ_push_version_after_resolve(5, 38), 40);
    }

    fn vp(
        name: &str,
        user_id: Option<&str>,
        deleted_at: Option<i64>,
        rv: i64,
    ) -> crate::sync::VoiceProfilePushRow {
        crate::sync::VoiceProfilePushRow {
            id: "p1".into(),
            name: name.into(),
            created_at: 1,
            user_id: user_id.map(str::to_string),
            updated_at: Some(10),
            deleted_at,
            row_version: rv,
            encrypted_acoustic_embedding: None,
            dek_key_id: None,
            acoustic_embedding_model: None,
        }
    }

    fn summary_custom_template_row(
        name: &str,
        version: i64,
    ) -> crate::sync::SummaryCustomTemplatePushRow {
        crate::sync::SummaryCustomTemplatePushRow {
            id: "t1".into(),
            user_id: "u1".into(),
            name: name.into(),
            icon: "✨".into(),
            created_by: "user".into(),
            session_context: "ctx".into(),
            instructions: "instr".into(),
            sections_json: "[]".into(),
            position: 0,
            updated_at: version * 10,
            deleted_at: None,
            row_version: version,
        }
    }

    #[test]
    fn summary_custom_template_equality_ignores_version_and_snapshot_is_deterministic() {
        let a = summary_custom_template_row("Standup", 3);
        let b = summary_custom_template_row("Standup", 9);
        assert!(super::summary_custom_template_synced_fields_equal(&a, &b));
        let c = summary_custom_template_row("Retro", 3);
        assert!(!super::summary_custom_template_synced_fields_equal(&a, &c));
        assert_eq!(
            super::summary_custom_template_conflict_snapshot(&a),
            super::summary_custom_template_conflict_snapshot(&b),
            "snapshots of converged rows are byte-identical"
        );
    }

    #[test]
    fn voice_profile_synced_fields_equal_ignores_version() {
        // Same synced fields, different row_version → still "equal" (converged).
        assert!(voice_profile_synced_fields_equal(
            &vp("Ada", Some("u1"), None, 3),
            &vp("Ada", Some("u1"), None, 9)
        ));
        // A differing synced field → not equal (genuine divergence).
        assert!(!voice_profile_synced_fields_equal(
            &vp("Ada", Some("u1"), None, 3),
            &vp("Ada Lovelace", Some("u1"), None, 3)
        ));
        assert!(!voice_profile_synced_fields_equal(
            &vp("Ada", Some("u1"), None, 3),
            &vp("Ada", Some("u1"), Some(999), 3) // one tombstoned
        ));
    }

    #[test]
    fn voice_profile_conflict_snapshot_is_deterministic_and_field_sensitive() {
        // Equal synced fields → byte-identical snapshot regardless of construction.
        assert_eq!(
            voice_profile_conflict_snapshot(&vp("Ada", Some("u1"), None, 3)),
            voice_profile_conflict_snapshot(&vp("Ada", Some("u1"), None, 3))
        );
        // A tombstone difference shows up in the snapshot.
        assert_ne!(
            voice_profile_conflict_snapshot(&vp("Ada", Some("u1"), None, 3)),
            voice_profile_conflict_snapshot(&vp("Ada", Some("u1"), Some(999), 3))
        );
    }

    fn vpi(
        vendor: &str,
        identifier: &str,
        deleted_at: Option<i64>,
        rv: i64,
    ) -> crate::sync::VoiceProfileIdentifierPushRow {
        crate::sync::VoiceProfileIdentifierPushRow {
            id: "i1".into(),
            voice_profile_id: "p1".into(),
            vendor: vendor.into(),
            identifier: identifier.into(),
            created_at: 1,
            user_id: Some("u1".into()),
            updated_at: Some(10),
            deleted_at,
            row_version: rv,
        }
    }

    #[test]
    fn voice_profile_identifier_equality_and_snapshot() {
        // Same synced fields, different row_version → equal (converged).
        assert!(voice_profile_identifier_synced_fields_equal(
            &vpi("speechmatics", "S1", None, 2),
            &vpi("speechmatics", "S1", None, 8)
        ));
        // A tombstone difference → not equal + shows in the snapshot.
        assert!(!voice_profile_identifier_synced_fields_equal(
            &vpi("speechmatics", "S1", None, 2),
            &vpi("speechmatics", "S1", Some(999), 2)
        ));
        assert_ne!(
            voice_profile_identifier_conflict_snapshot(&vpi("speechmatics", "S1", None, 2)),
            voice_profile_identifier_conflict_snapshot(&vpi("speechmatics", "S1", Some(999), 2))
        );
    }
}
