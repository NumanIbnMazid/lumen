//! Turso → local pull (brief 0014 D.2).
//!
//! First slice: `meeting` rows only, ordered by `COALESCE(updated_at, started_at, created_at)`.
//! Additional replicated tables and Supabase-scoped `user_id` filtering land in follow-up work.

const MEETING_PULL_LIMIT: i64 = 100;

fn meeting_pull_watermark(row: &crate::sync::MeetingPushRow) -> i64 {
    row.updated_at.or(row.started_at).unwrap_or(row.created_at)
}

/// Fetches remote meetings newer than [`crate::db::DbHandle::sync_cursor_pulled_through`] and
/// applies them locally without enqueueing push (`sync_state` is untouched for those rows).
pub async fn pull_once_after_ping(db: &std::sync::Arc<crate::db::DbHandle>) -> Result<(), String> {
    let (url, token) = super::turso::remote_credentials().ok_or("remote credentials missing")?;

    let db_cursor = db.clone();
    let user_id = super::SYNC_PULL_DEFAULT_USER_ID.to_string();
    let uid_for_cursor = user_id.clone();
    let since = tokio::task::spawn_blocking(move || {
        db_cursor.sync_cursor_ensure_row(&uid_for_cursor)?;
        db_cursor.sync_cursor_pulled_through(&uid_for_cursor)
    })
    .await
    .map_err(|e| format!("sync_cursor join: {e}"))?
    .map_err(|e| format!("sync_cursor: {e}"))?;

    let remote_db = libsql::Builder::new_remote(url, token)
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    let remote_conn = remote_db
        .connect()
        .map_err(|e| format!("libsql connect: {e}"))?;

    let rows =
        super::turso::fetch_meetings_changed_since_remote(&remote_conn, since, MEETING_PULL_LIMIT)
            .await?;

    if rows.is_empty() {
        return Ok(());
    }

    let partial = rows.len() as i64 >= MEETING_PULL_LIMIT;
    let batch_max = rows
        .iter()
        .map(meeting_pull_watermark)
        .max()
        .unwrap_or(since);

    let db_apply = db.clone();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_meeting_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_cursor_set_pulled_through(&user_id, batch_max, crate::db::now_ms())?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull apply join: {e}"))?
    .map_err(|e| format!("pull apply: {e}"))?;

    Ok(())
}
