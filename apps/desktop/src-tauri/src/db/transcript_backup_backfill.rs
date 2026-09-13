//! Re-enqueue transcript snapshots discarded while cloud body sync was disabled.
use super::{DbError, DbHandle};
use rusqlite::{params, Connection, OptionalExtension};

fn marker(account: &str) -> String {
    format!("transcript_backup_backfill_v1:{account}")
}

/// Caller holds the captured actor and a transaction. Queue changes and the
/// per-key migration receipt commit together; active work is never reset.
pub(crate) fn enqueue_backup_backlog_conn(
    conn: &Connection,
    account: &str,
    key_id: &str,
) -> Result<usize, DbError> {
    if account.trim().is_empty() || key_id.is_empty() {
        return Err(DbError::PullApply(
            "Transcript backup account or key is missing.".into(),
        ));
    }
    let marker = marker(account);
    let completed: Option<String> = conn
        .query_row("SELECT value FROM app_meta WHERE key=?1", [&marker], |r| {
            r.get(0)
        })
        .optional()?;
    if completed.as_deref() == Some(key_id) {
        return Ok(0);
    }
    let changed = conn.execute(
        "INSERT INTO sync_state(table_name,row_id,state,last_error,server_version)
         SELECT 'transcript_document', d.meeting_id, 'pending_push', NULL, NULL
         FROM transcript_document d JOIN meeting m ON m.id=d.meeting_id
         WHERE d.user_id=?1 AND d.deleted_at IS NULL AND LENGTH(d.content)>0
           AND m.deleted_at IS NULL
           AND (m.user_id=?1 OR m.user_id IS NULL OR TRIM(m.user_id)='')
           AND NOT EXISTS (SELECT 1 FROM locally_purged_meeting p WHERE p.id=d.meeting_id)
           AND NOT EXISTS (SELECT 1 FROM sync_conflict c
             WHERE c.table_name='transcript_document' AND c.resolved_at IS NULL
               AND (c.row_key=d.meeting_id OR (c.row_key IS NULL AND c.meeting_id=d.meeting_id)))
         ON CONFLICT(table_name,row_id) DO UPDATE SET state='pending_push',last_error=NULL
         WHERE sync_state.state='clean'",
        [account],
    )?;
    conn.execute("INSERT INTO app_meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![marker,key_id])?;
    Ok(changed)
}

impl DbHandle {
    pub(crate) fn reconcile_transcript_backup_backlog(
        &self,
        actor: &crate::sync::supabase_auth::TranscriptActorSnapshot,
        key_id: &str,
    ) -> Result<usize, String> {
        self.with_current_transcript_actor(actor, |conn| {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            let changed = enqueue_backup_backlog_conn(&tx, &actor.user_id, key_id)
                .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            Ok(changed)
        })
    }
}
