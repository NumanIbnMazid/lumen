//! Turso → local pull (brief 0014 D.2).
//!
//! Applies remote rows in parent-first dependency order. Each replicated table has its own
//! high-water mark in [`crate::db::DbHandle::sync_pull_cursor_pulled_through`] so mixed timelines
//! cannot skip rows. `sync_cursor` remains for compatibility; pull uses `sync_pull_cursor` only.

use super::{cloud_sync_actor_user_id, SyncPushTable};

const PULL_BATCH_LIMIT: i64 = 100;

fn meeting_pull_watermark(row: &crate::sync::MeetingPushRow) -> i64 {
    row.updated_at.or(row.started_at).unwrap_or(row.created_at)
}

/// Fetches remote changes and applies them locally without enqueueing push (`sync_state` untouched).
pub async fn pull_once_after_ping(db: &std::sync::Arc<crate::db::DbHandle>) -> Result<(), String> {
    if super::supabase_auth::is_supabase_env_configured()
        && !super::turso::uses_env_token_as_turso_bearer()
    {
        super::supabase_auth::ensure_fresh_access_token()
            .await
            .map_err(|e| format!("supabase session: {e}"))?;
    }

    let (url, token) = super::turso::remote_credentials().ok_or("remote credentials missing")?;

    let remote_db = libsql::Builder::new_remote(url, token)
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    let remote_conn = remote_db
        .connect()
        .map_err(|e| format!("libsql connect: {e}"))?;

    let user_id = cloud_sync_actor_user_id();

    pull_meetings(&remote_conn, db, &user_id).await?;
    pull_devices(&remote_conn, db, &user_id).await?;
    pull_voice_profiles(&remote_conn, db, &user_id).await?;
    pull_voice_embeddings(&remote_conn, db, &user_id).await?;
    pull_voice_profile_identifiers(&remote_conn, db, &user_id).await?;
    pull_speakers(&remote_conn, db, &user_id).await?;
    pull_speaker_embeddings(&remote_conn, db, &user_id).await?;
    pull_recordings(&remote_conn, db, &user_id).await?;
    pull_transcript_segments(&remote_conn, db, &user_id).await?;
    pull_summaries(&remote_conn, db, &user_id).await?;
    pull_summary_sections(&remote_conn, db, &user_id).await?;
    pull_summary_action_items(&remote_conn, db, &user_id).await?;
    pull_summary_timestamps(&remote_conn, db, &user_id).await?;
    pull_private_notes(&remote_conn, db, &user_id).await?;

    Ok(())
}

async fn pull_meetings(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Meeting.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_meetings_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(meeting_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_meeting_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull meeting apply join: {e}"))?
    .map_err(|e| format!("pull meeting apply: {e}"))?;
    Ok(())
}

async fn read_pull_cursor(
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
    table: &str,
) -> Result<i64, String> {
    let db_c = db.clone();
    let u = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_c.sync_pull_cursor_ensure_row(&u, &t)?;
        db_c.sync_pull_cursor_pulled_through(&u, &t)
    })
    .await
    .map_err(|e| format!("sync_pull_cursor join: {e}"))?
    .map_err(|e| format!("sync_pull_cursor: {e}"))
}

async fn pull_devices(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Device.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_devices_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::device_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_device_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull device apply join: {e}"))?
    .map_err(|e| format!("pull device apply: {e}"))?;
    Ok(())
}

async fn pull_voice_profiles(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::VoiceProfile.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_voice_profiles_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::voice_profile_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_voice_profile_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull voice_profile apply join: {e}"))?
    .map_err(|e| format!("pull voice_profile apply: {e}"))?;
    Ok(())
}

async fn pull_voice_embeddings(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::VoiceEmbedding.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_voice_embeddings_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::voice_embedding_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_voice_embedding_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull voice_embedding apply join: {e}"))?
    .map_err(|e| format!("pull voice_embedding apply: {e}"))?;
    Ok(())
}

async fn pull_voice_profile_identifiers(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::VoiceProfileIdentifier.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_voice_profile_identifiers_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::voice_profile_identifier_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_voice_profile_identifier_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull voice_profile_identifier apply join: {e}"))?
    .map_err(|e| format!("pull voice_profile_identifier apply: {e}"))?;
    Ok(())
}

async fn pull_speakers(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Speaker.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_speakers_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::speaker_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_speaker_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull speaker apply join: {e}"))?
    .map_err(|e| format!("pull speaker apply: {e}"))?;
    Ok(())
}

async fn pull_speaker_embeddings(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::SpeakerEmbedding.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_speaker_embeddings_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::speaker_embedding_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_speaker_embedding_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull speaker_embedding apply join: {e}"))?
    .map_err(|e| format!("pull speaker_embedding apply: {e}"))?;
    Ok(())
}

async fn pull_recordings(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Recording.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_recordings_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::recording_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_recording_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull recording apply join: {e}"))?
    .map_err(|e| format!("pull recording apply: {e}"))?;
    Ok(())
}

async fn pull_transcript_segments(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::TranscriptSegment.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_transcript_segments_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::transcript_segment_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_transcript_segment_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull transcript_segment apply join: {e}"))?
    .map_err(|e| format!("pull transcript_segment apply: {e}"))?;
    Ok(())
}

async fn pull_summaries(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Summary.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summaries_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::summary_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_summary_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull summary apply join: {e}"))?
    .map_err(|e| format!("pull summary apply: {e}"))?;
    Ok(())
}

async fn pull_summary_sections(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::SummarySection.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summary_sections_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::summary_section_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_summary_section_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull summary_section apply join: {e}"))?
    .map_err(|e| format!("pull summary_section apply: {e}"))?;
    Ok(())
}

async fn pull_summary_action_items(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::SummaryActionItem.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summary_action_items_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::summary_action_item_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_summary_action_item_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull summary_action_item apply join: {e}"))?
    .map_err(|e| format!("pull summary_action_item apply: {e}"))?;
    Ok(())
}

async fn pull_summary_timestamps(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::SummaryTimestamp.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summary_timestamps_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::summary_timestamp_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_summary_timestamp_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull summary_timestamp apply join: {e}"))?
    .map_err(|e| format!("pull summary_timestamp apply: {e}"))?;
    Ok(())
}

async fn pull_private_notes(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::PrivateNote.as_str();
    let since = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_private_notes_changed_since_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let partial = rows.len() as i64 >= PULL_BATCH_LIMIT;
    let batch_max = rows
        .iter()
        .map(super::turso::private_note_pull_watermark)
        .max()
        .unwrap_or(since);
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        for r in &rows {
            db_apply.apply_private_note_from_remote_pull(r)?;
        }
        if !partial {
            db_apply.sync_pull_cursor_set_pulled_through(
                &uid,
                &t,
                batch_max,
                crate::db::now_ms(),
            )?;
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull private_note apply join: {e}"))?
    .map_err(|e| format!("pull private_note apply: {e}"))?;
    Ok(())
}
