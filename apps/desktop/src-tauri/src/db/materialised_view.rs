//! Rebuild relational transcript tables from a `TranscriptJson` document (brief 0015 phase 3).
//!
//! Bulk-writes `transcript_segment` / `speaker` after live finalize or batch enhance.
//! Per-row `sync_state` enqueue for those tables is avoided; callers purge stale queue rows
//! for this meeting scope before inserting.

use std::ops::Deref;

use rusqlite::{params, Connection, Transaction};

use super::{
    long_text_codec, refresh_meeting_search_row, transcript_document::TranscriptJson, DbError,
};

/// Drops `sync_state` rows for transcript tables tied to `meeting_id` without touching
/// `meeting`, `recording`, summaries, or notes (unlike [`super::DbHandle::sync_purge_meeting_scope`]).
pub(crate) fn purge_transcript_scope_sync_state(
    conn: &Connection,
    meeting_id: &str,
) -> Result<(), DbError> {
    conn.execute(
        "DELETE FROM sync_state WHERE table_name = 'transcript_segment'
           AND row_id IN (SELECT id FROM transcript_segment WHERE meeting_id = ?1)",
        params![meeting_id],
    )?;
    conn.execute(
        "DELETE FROM sync_state WHERE table_name = 'speaker'
           AND row_id IN (SELECT id FROM speaker WHERE meeting_id = ?1)",
        params![meeting_id],
    )?;
    Ok(())
}

/// Local `speaker.pending_speechmatics_identifiers` for `meeting_id`, keyed by speaker id.
///
/// Only non-empty values are returned, so the caller can treat a missing key as "nothing to
/// preserve". See the call site for why this survives the rebuild's `DELETE FROM speaker`.
fn existing_vendor_speaker_prints(
    conn: &Connection,
    meeting_id: &str,
) -> Result<std::collections::HashMap<String, String>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT id, pending_speechmatics_identifiers FROM speaker
         WHERE meeting_id = ?1
           AND pending_speechmatics_identifiers IS NOT NULL
           AND pending_speechmatics_identifiers NOT IN ('', '[]')",
    )?;
    let rows = stmt.query_map(params![meeting_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = std::collections::HashMap::new();
    for row in rows {
        let (id, json) = row?;
        out.insert(id, json);
    }
    Ok(out)
}

/// Inside an open transaction: replace transcript tables from `doc` and upsert `transcript_document`.
pub(crate) fn apply_transcript_document_in_transaction(
    tx: &Transaction<'_>,
    meeting_id: &str,
    doc: &TranscriptJson,
) -> Result<(), DbError> {
    let mut checked_document = doc.clone();
    let presentation = super::transcript_document::validated_document_presentations(&doc.segments);
    for (segment, lineage) in checked_document.segments.iter_mut().zip(presentation) {
        segment.presentation = lineage;
    }
    let doc = &checked_document;
    purge_transcript_scope_sync_state(tx.deref(), meeting_id)?;

    // LUM-0159. The document no longer carries Speechmatics speaker prints — they are stripped
    // at the serialisation choke point in `transcript_document::upsert_transcript_document_row`
    // because that same blob is the cloud sync payload. The prints still live in this local,
    // never-synced `speaker` column, and this rebuild DELETEs every speaker row for the meeting
    // before re-inserting from `doc`. Without carrying the column forward, the first rebuild
    // after a snapshot (or any pull from another device) would silently destroy the local
    // next-session enrolment state. Preserve it: the document is authoritative for everything
    // it actually contains, and local-only for what it deliberately omits.
    let preserved_prints = existing_vendor_speaker_prints(tx.deref(), meeting_id)?;

    tx.execute(
        "UPDATE private_note SET transcript_segment_id = NULL WHERE meeting_id = ?1",
        params![meeting_id],
    )?;
    tx.execute(
        "DELETE FROM transcript_segment WHERE meeting_id = ?1",
        params![meeting_id],
    )?;
    tx.execute(
        "DELETE FROM speaker WHERE meeting_id = ?1",
        params![meeting_id],
    )?;

    if doc.segments.is_empty() && doc.speakers.is_empty() {
        super::transcript_document::upsert_transcript_document_row(tx.deref(), meeting_id, doc)?;
        refresh_meeting_search_row(tx.deref(), meeting_id)?;
        return Ok(());
    }

    let now = super::now_ms();

    for sp in &doc.speakers {
        // Document value wins when present (a legacy pre-LUM-0159 blob may still carry one);
        // otherwise fall back to the local column we snapshotted above.
        let pending_json = if sp.pending_speechmatics_identifiers.is_empty() {
            preserved_prints
                .get(&sp.id)
                .cloned()
                .unwrap_or_else(|| "[]".to_string())
        } else {
            serde_json::to_string(&sp.pending_speechmatics_identifiers)
                .unwrap_or_else(|_| "[]".to_string())
        };
        let aliases_json = serde_json::to_string(&sp.aliases).unwrap_or_else(|_| "[]".to_string());
        tx.execute(
            "INSERT INTO speaker (
                id, meeting_id, label, name, voice_profile_id, match_source,
                pending_speechmatics_identifiers, aliases, created_at, user_id,
                updated_at, deleted_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, NULL)",
            params![
                sp.id,
                meeting_id,
                sp.label,
                sp.name,
                sp.voice_profile_id,
                sp.match_source,
                pending_json,
                aliases_json,
                sp.created_at,
                sp.updated_at,
            ],
        )?;
    }

    let mut seg_rows: Vec<_> = doc.segments.iter().collect();
    seg_rows.sort_by(|a, b| a.start_ms.cmp(&b.start_ms).then_with(|| a.id.cmp(&b.id)));

    for seg in seg_rows {
        let stored_text = long_text_codec::encode_for_sqlite_if_beneficial(&seg.text);
        let created_at = seg.created_at.unwrap_or(now);
        let speaker_updated_at = seg.speaker_updated_at;
        tx.execute(
            "INSERT INTO transcript_segment
             (id, meeting_id, start_ms, end_ms, text, language, confidence, speaker_id, turn_key, speaker_updated_at, speaker_update_reason, created_at, presentation, user_id, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL, NULL, NULL)",
            params![
                seg.id,
                meeting_id,
                seg.start_ms,
                seg.end_ms,
                stored_text,
                seg.language,
                seg.confidence,
                seg.speaker_id,
                super::transcript_document::validated_turn_key(seg.turn_key.clone()),
                speaker_updated_at,
                seg.speaker_update_reason,
                created_at,
                seg.presentation.as_ref().map(serde_json::to_string).transpose()?,
            ],
        )?;
    }

    super::transcript_document::upsert_transcript_document_row(tx.deref(), meeting_id, doc)?;

    refresh_meeting_search_row(tx.deref(), meeting_id)?;
    Ok(())
}
