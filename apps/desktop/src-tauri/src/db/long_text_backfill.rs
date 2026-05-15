//! One-time migration: compress eligible legacy `TEXT` rows with [`super::long_text_codec`].

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};

use crate::sync::SyncPushTable;

use super::long_text_codec;
use super::refresh_meeting_search_row;
use super::DbError;
use super::DbHandle;

pub(crate) const META_KEY: &str = "long_text_lz1_backfill_v1";

const BATCH: i64 = 200;

/// Runs once per database (guarded by [`META_KEY`] in `app_meta`). Re-entrant if interrupted
/// before the flag is written: already-compressed rows are skipped; cloud rows are re-queued when
/// an update actually changes bytes.
///
/// Audit F29: acquire the DB mutex per batch round (not across the entire backfill) so a large
/// library does not freeze the UI for multi-second stretches.
pub(crate) fn run_if_needed(db: &DbHandle) -> Result<(), DbError> {
    let skip = {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT 1 FROM app_meta WHERE key = ?1 LIMIT 1",
            params![META_KEY],
            |_| Ok(1i64),
        )
        .optional()?
        .is_some()
    };
    if skip {
        return Ok(());
    }

    log::info!("LZ1 long-text backfill: starting");
    let mut fts_meetings: HashSet<String> = HashSet::new();
    let mut total: usize = 0;

    loop {
        let mut progressed = false;
        let n = {
            let conn = db.conn.lock().unwrap();
            let mut n = 0usize;
            let mut round_fts: HashSet<String> = HashSet::new();
            n += backfill_transcript_segments_one_batch(&conn, &mut round_fts)?;
            n += backfill_summary_section_content_one_batch(&conn, &mut round_fts)?;
            n += backfill_summary_section_transcript_context_one_batch(&conn, &mut round_fts)?;
            n += backfill_summary_section_original_content_one_batch(&conn, &mut round_fts)?;
            n += backfill_summary_action_items_one_batch(&conn, &mut round_fts)?;
            n += backfill_private_notes_one_batch(&conn, &mut round_fts)?;
            if n > 0 {
                progressed = true;
            }
            for m in &round_fts {
                refresh_meeting_search_row(&conn, m)?;
                fts_meetings.insert(m.clone());
            }
            n
        };
        total += n;
        if !progressed {
            break;
        }
    }

    for mid in &fts_meetings {
        let _ = db.sync_transcript_document_snapshot(mid, "lz1_backfill");
    }

    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO app_meta (key, value) VALUES (?1, '1')",
            params![META_KEY],
        )?;
    }

    log::info!(
        "LZ1 long-text backfill: done ({} cell updates; transcript_document snapshots refreshed)",
        total,
    );
    Ok(())
}

fn backfill_transcript_segments_one_batch(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    let mut stmt = conn.prepare(
        "SELECT id, meeting_id, text FROM transcript_segment \
         WHERE length(text) >= 1024 AND text NOT LIKE 'LZ1:%' LIMIT ?1",
    )?;
    let batch: Vec<(String, String, String)> = stmt
        .query_map(params![BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if batch.is_empty() {
        return Ok(0);
    }
    let mut n = 0usize;
    for (id, meeting_id, text) in batch {
        let enc = long_text_codec::encode_for_sqlite_if_beneficial(&text);
        if enc == text {
            continue;
        }
        conn.execute(
            "UPDATE transcript_segment SET text = ?1 WHERE id = ?2",
            params![enc, id],
        )?;
        DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::TranscriptDocument, &meeting_id)?;
        DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::Meeting, &meeting_id)?;
        fts.insert(meeting_id);
        n += 1;
    }
    Ok(n)
}

fn backfill_summary_section_content_one_batch(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    backfill_summary_section_text_column_one_batch(conn, "content", fts)
}

fn backfill_summary_section_transcript_context_one_batch(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    backfill_summary_section_text_column_one_batch(conn, "transcript_context", fts)
}

fn backfill_summary_section_original_content_one_batch(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    backfill_summary_section_text_column_one_batch(conn, "original_content", fts)
}

fn backfill_summary_section_text_column_one_batch(
    conn: &Connection,
    column: &'static str,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    assert!(
        matches!(
            column,
            "content" | "transcript_context" | "original_content"
        ),
        "unexpected column name interpolated into SQL: {column}"
    );
    let sql = format!(
        "SELECT ss.id, s.meeting_id, ss.{column} FROM summary_section ss \
         JOIN summary s ON s.id = ss.summary_id \
         WHERE ss.{column} IS NOT NULL AND length(ss.{column}) >= 1024 AND ss.{column} NOT LIKE 'LZ1:%' \
         LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let batch: Vec<(String, String, String)> = stmt
        .query_map(params![BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if batch.is_empty() {
        return Ok(0);
    }
    let update_sql = format!("UPDATE summary_section SET {column} = ?1 WHERE id = ?2");
    let mut n = 0usize;
    for (id, meeting_id, text) in batch {
        let enc = long_text_codec::encode_for_sqlite_if_beneficial(&text);
        if enc == text {
            continue;
        }
        conn.execute(&update_sql, params![enc, id])?;
        DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::SummarySection, &id)?;
        DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::Meeting, &meeting_id)?;
        fts.insert(meeting_id);
        n += 1;
    }
    Ok(n)
}

fn backfill_summary_action_items_one_batch(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    let mut stmt = conn.prepare(
        "SELECT sai.id, s.meeting_id, sai.text FROM summary_action_item sai \
         JOIN summary s ON s.id = sai.summary_id \
         WHERE length(sai.text) >= 1024 AND sai.text NOT LIKE 'LZ1:%' LIMIT ?1",
    )?;
    let batch: Vec<(String, String, String)> = stmt
        .query_map(params![BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if batch.is_empty() {
        return Ok(0);
    }
    let mut n = 0usize;
    for (id, meeting_id, text) in batch {
        let enc = long_text_codec::encode_for_sqlite_if_beneficial(&text);
        if enc == text {
            continue;
        }
        conn.execute(
            "UPDATE summary_action_item SET text = ?1 WHERE id = ?2",
            params![enc, id],
        )?;
        DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::SummaryActionItem, &id)?;
        DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::Meeting, &meeting_id)?;
        fts.insert(meeting_id);
        n += 1;
    }
    Ok(n)
}

fn backfill_private_notes_one_batch(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    let mut stmt = conn.prepare(
        "SELECT id, meeting_id, text FROM private_note \
         WHERE length(text) >= 1024 AND text NOT LIKE 'LZ1:%' LIMIT ?1",
    )?;
    let batch: Vec<(String, String, String)> = stmt
        .query_map(params![BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if batch.is_empty() {
        return Ok(0);
    }
    let mut n = 0usize;
    for (id, meeting_id, text) in batch {
        let enc = long_text_codec::encode_for_sqlite_if_beneficial(&text);
        if enc == text {
            continue;
        }
        conn.execute(
            "UPDATE private_note SET text = ?1 WHERE id = ?2",
            params![enc, id],
        )?;
        DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::PrivateNote, &id)?;
        DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::Meeting, &meeting_id)?;
        fts.insert(meeting_id);
        n += 1;
    }
    Ok(n)
}
