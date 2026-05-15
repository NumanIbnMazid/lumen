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

    {
        let conn = db.conn.lock().unwrap();
        total += backfill_transcript_segments(&conn, &mut fts_meetings)?;
        total += backfill_summary_section_content(&conn, &mut fts_meetings)?;
        total += backfill_summary_section_transcript_context(&conn, &mut fts_meetings)?;
        total += backfill_summary_section_original_content(&conn, &mut fts_meetings)?;
        total += backfill_summary_action_items(&conn, &mut fts_meetings)?;
        total += backfill_private_notes(&conn, &mut fts_meetings)?;

        for mid in &fts_meetings {
            refresh_meeting_search_row(&conn, mid)?;
        }

        conn.execute(
            "INSERT OR REPLACE INTO app_meta (key, value) VALUES (?1, '1')",
            params![META_KEY],
        )?;
    }

    for mid in fts_meetings {
        let _ = db.sync_transcript_document_snapshot(&mid, "lz1_backfill");
    }

    log::info!(
        "LZ1 long-text backfill: done ({} cell updates; transcript_document snapshots refreshed)",
        total,
    );
    Ok(())
}

fn backfill_transcript_segments(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    let mut n = 0usize;
    loop {
        let mut stmt = conn.prepare(
            "SELECT id, meeting_id, text FROM transcript_segment \
             WHERE length(text) >= 1024 AND text NOT LIKE 'LZ1:%' LIMIT ?1",
        )?;
        let batch: Vec<(String, String, String)> = stmt
            .query_map(params![BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        if batch.is_empty() {
            break;
        }
        for (id, meeting_id, text) in batch {
            let enc = long_text_codec::encode_for_sqlite_if_beneficial(&text);
            if enc == text {
                continue;
            }
            conn.execute(
                "UPDATE transcript_segment SET text = ?1 WHERE id = ?2",
                params![enc, id],
            )?;
            DbHandle::sync_enqueue_row_push_conn(
                conn,
                SyncPushTable::TranscriptDocument,
                &meeting_id,
            )?;
            DbHandle::sync_enqueue_row_push_conn(conn, SyncPushTable::Meeting, &meeting_id)?;
            fts.insert(meeting_id);
            n += 1;
        }
    }
    Ok(n)
}

fn backfill_summary_section_content(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    backfill_summary_section_text_column(conn, "content", fts)
}

fn backfill_summary_section_transcript_context(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    backfill_summary_section_text_column(conn, "transcript_context", fts)
}

fn backfill_summary_section_original_content(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    backfill_summary_section_text_column(conn, "original_content", fts)
}

fn backfill_summary_section_text_column(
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
    let mut n = 0usize;
    loop {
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
        if batch.is_empty() {
            break;
        }
        let update_sql = format!("UPDATE summary_section SET {column} = ?1 WHERE id = ?2");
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
    }
    Ok(n)
}

fn backfill_summary_action_items(
    conn: &Connection,
    fts: &mut HashSet<String>,
) -> Result<usize, DbError> {
    let mut n = 0usize;
    loop {
        let mut stmt = conn.prepare(
            "SELECT sai.id, s.meeting_id, sai.text FROM summary_action_item sai \
             JOIN summary s ON s.id = sai.summary_id \
             WHERE length(sai.text) >= 1024 AND sai.text NOT LIKE 'LZ1:%' LIMIT ?1",
        )?;
        let batch: Vec<(String, String, String)> = stmt
            .query_map(params![BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        if batch.is_empty() {
            break;
        }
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
    }
    Ok(n)
}

fn backfill_private_notes(conn: &Connection, fts: &mut HashSet<String>) -> Result<usize, DbError> {
    let mut n = 0usize;
    loop {
        let mut stmt = conn.prepare(
            "SELECT id, meeting_id, text FROM private_note \
             WHERE length(text) >= 1024 AND text NOT LIKE 'LZ1:%' LIMIT ?1",
        )?;
        let batch: Vec<(String, String, String)> = stmt
            .query_map(params![BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        if batch.is_empty() {
            break;
        }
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
    }
    Ok(n)
}
