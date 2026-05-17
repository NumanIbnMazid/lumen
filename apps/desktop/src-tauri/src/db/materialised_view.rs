//! Rebuild relational transcript tables from a `TranscriptJson` document (brief 0015 phase 3).
//!
//! This is the only path that bulk-writes `transcript_segment` / `speaker` / `speaker_embedding`
//! after live finalize or batch enhance. Per-row `sync_state` enqueue for those tables is avoided;
//! callers purge stale queue rows for this meeting scope before inserting.

use base64::{engine::general_purpose::STANDARD as B64, Engine};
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
    conn.execute(
        "DELETE FROM sync_state WHERE table_name = 'speaker_embedding'
           AND row_id IN (SELECT speaker_id FROM speaker_embedding
                           WHERE speaker_id IN (SELECT id FROM speaker WHERE meeting_id = ?1))",
        params![meeting_id],
    )?;
    Ok(())
}

/// Inside an open transaction: replace transcript tables from `doc` and upsert `transcript_document`.
pub(crate) fn apply_transcript_document_in_transaction(
    tx: &Transaction<'_>,
    meeting_id: &str,
    doc: &TranscriptJson,
) -> Result<(), DbError> {
    purge_transcript_scope_sync_state(tx.deref(), meeting_id)?;

    tx.execute(
        "UPDATE private_note SET transcript_segment_id = NULL WHERE meeting_id = ?1",
        params![meeting_id],
    )?;
    tx.execute(
        "DELETE FROM transcript_segment WHERE meeting_id = ?1",
        params![meeting_id],
    )?;
    tx.execute(
        "DELETE FROM speaker_embedding WHERE speaker_id IN (SELECT id FROM speaker WHERE meeting_id = ?1)",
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
        // Encode the per-speaker Speechmatics-identifier stash back onto the row so a
        // pull on a secondary device retains the cross-session enrollment data captured
        // by the recording device. Serialisation can only fail on programmer error
        // (Vec<String> is trivially JSON-serialisable); we fall back to `[]` so a
        // theoretical encode failure doesn't poison the entire document-apply tx.
        let pending_json = serde_json::to_string(&sp.pending_speechmatics_identifiers)
            .unwrap_or_else(|_| "[]".to_string());
        tx.execute(
            "INSERT INTO speaker (
                id, meeting_id, label, name, voice_profile_id, match_source,
                pending_speechmatics_identifiers, created_at, user_id, updated_at, deleted_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, NULL)",
            params![
                sp.id,
                meeting_id,
                sp.label,
                sp.name,
                sp.voice_profile_id,
                sp.match_source,
                pending_json,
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
             (id, meeting_id, start_ms, end_ms, text, language, confidence, speaker_id, speaker_updated_at, speaker_update_reason, created_at, user_id, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL, NULL, NULL)",
            params![
                seg.id,
                meeting_id,
                seg.start_ms,
                seg.end_ms,
                stored_text,
                seg.language,
                seg.confidence,
                seg.speaker_id,
                speaker_updated_at,
                seg.speaker_update_reason,
                created_at,
            ],
        )?;
    }

    for sp in &doc.speakers {
        let Some(ref b64) = sp.embedding_b64 else {
            continue;
        };
        let bytes = B64.decode(b64.trim()).map_err(|e| {
            DbError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                e.to_string(),
            ))
        })?;
        if bytes.is_empty() || bytes.len() % 4 != 0 {
            continue;
        }
        let emb = super::blob_to_f32(&bytes);
        if emb.is_empty() {
            log::warn!(
                "materialised_view: speaker {} embedding bytes decoded to empty f32 slice (audit F33)",
                sp.id
            );
            continue;
        }
        let blob = super::f32_to_blob(&emb);
        // F24: preserve any existing `server_version` on the row so a local rebuild
        // after a remote pull does not silently regress the cloud-sync version and
        // allow stale local data to win on the next conflict resolution.
        tx.execute(
            "INSERT INTO speaker_embedding (speaker_id, embedding, created_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(speaker_id) DO UPDATE SET
               embedding = excluded.embedding,
               created_at = excluded.created_at,
               server_version = COALESCE(speaker_embedding.server_version, excluded.server_version)",
            params![sp.id, blob, now],
        )?;

        if let Some(vp) = sp
            .voice_profile_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Err(e) = super::DbHandle::upsert_latest_voice_embedding_tx(tx, vp, &emb) {
                log::warn!(
                    "materialised_view: voice_embedding upsert for profile {}: {}",
                    vp,
                    e
                );
            }
        }
    }

    super::transcript_document::upsert_transcript_document_row(tx.deref(), meeting_id, doc)?;

    refresh_meeting_search_row(tx.deref(), meeting_id)?;
    Ok(())
}
