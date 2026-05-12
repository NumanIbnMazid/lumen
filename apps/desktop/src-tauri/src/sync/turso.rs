//! Remote Turso / libSQL client helpers (brief 0014).

/// Returns `(database_url, auth_token)` when both env vars are non-empty after trim.
pub fn remote_credentials() -> Option<(String, String)> {
    let url = std::env::var("LUMEN_CLOUD_SYNC_URL").ok()?;
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let token = std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN").ok()?;
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    Some((url.to_string(), token.to_string()))
}

/// Lightweight connectivity check (Hrana over HTTPS).
pub async fn ping_remote(url: &str, token: &str) -> Result<(), String> {
    let db = libsql::Builder::new_remote(url.to_string(), token.to_string())
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    let conn = db.connect().map_err(|e| format!("libsql connect: {e}"))?;
    conn.execute("SELECT 1", ())
        .await
        .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `meeting` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_meeting_remote(
    conn: &libsql::Connection,
    row: &super::MeetingPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO meeting (id, title, status, created_at, started_at, ended_at, \
         duration_ms, title_regen_after_stop, deleted_at, user_id, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        (
            row.id.clone(),
            row.title.clone(),
            row.status.clone(),
            row.created_at,
            row.started_at,
            row.ended_at,
            row.duration_ms,
            row.title_regen_after_stop,
            row.deleted_at,
            row.user_id.clone(),
            row.updated_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `device` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_device_remote(
    conn: &libsql::Connection,
    row: &super::DevicePushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO device (id, user_id, label, platform, created_at, last_seen_at, \
         removed_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            row.id.clone(),
            row.user_id.clone(),
            row.label.clone(),
            row.platform.clone(),
            row.created_at,
            row.last_seen_at,
            row.removed_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `voice_profile` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_voice_profile_remote(
    conn: &libsql::Connection,
    row: &super::VoiceProfilePushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO voice_profile (id, name, created_at, user_id, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            row.id.clone(),
            row.name.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `voice_embedding` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_voice_embedding_remote(
    conn: &libsql::Connection,
    row: &super::VoiceEmbeddingPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO voice_embedding (id, voice_profile_id, embedding, created_at, user_id, \
         updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            row.id.clone(),
            row.voice_profile_id.clone(),
            row.embedding.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `voice_profile_identifier` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_voice_profile_identifier_remote(
    conn: &libsql::Connection,
    row: &super::VoiceProfileIdentifierPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO voice_profile_identifier (id, voice_profile_id, vendor, identifier, \
         created_at, user_id, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        (
            row.id.clone(),
            row.voice_profile_id.clone(),
            row.vendor.clone(),
            row.identifier.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `speaker` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_speaker_remote(
    conn: &libsql::Connection,
    row: &super::SpeakerPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO speaker (id, meeting_id, label, name, voice_profile_id, \
         match_source, created_at, user_id, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        (
            row.id.clone(),
            row.meeting_id.clone(),
            row.label.clone(),
            row.name.clone(),
            row.voice_profile_id.clone(),
            row.match_source.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `speaker_embedding` row (`speaker_id` is the primary key).
pub async fn upsert_speaker_embedding_remote(
    conn: &libsql::Connection,
    row: &super::SpeakerEmbeddingPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO speaker_embedding (speaker_id, embedding, created_at, user_id, \
         updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            row.speaker_id.clone(),
            row.embedding.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `recording` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_recording_remote(
    conn: &libsql::Connection,
    row: &super::RecordingPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO recording (id, meeting_id, status, encrypted_path, duration_ms, \
         created_at, user_id, updated_at, origin_device_id, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        (
            row.id.clone(),
            row.meeting_id.clone(),
            row.status.clone(),
            row.encrypted_path.clone(),
            row.duration_ms,
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.origin_device_id.clone(),
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `transcript_segment` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_transcript_segment_remote(
    conn: &libsql::Connection,
    row: &super::TranscriptSegmentPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO transcript_segment (id, meeting_id, start_ms, end_ms, text, \
         language, confidence, speaker_id, speaker_updated_at, speaker_update_reason, created_at, \
         user_id, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        (
            row.id.clone(),
            row.meeting_id.clone(),
            row.start_ms,
            row.end_ms,
            row.text.clone(),
            row.language.clone(),
            row.confidence,
            row.speaker_id.clone(),
            row.speaker_updated_at,
            row.speaker_update_reason.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `summary` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_summary_remote(
    conn: &libsql::Connection,
    row: &super::SummaryPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO summary (id, meeting_id, title, template, output_language, \
         detail_level, provider, created_at, fallback_notice, user_id, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        (
            row.id.clone(),
            row.meeting_id.clone(),
            row.title.clone(),
            row.template.clone(),
            row.output_language.clone(),
            row.detail_level.clone(),
            row.provider.clone(),
            row.created_at,
            row.fallback_notice.clone(),
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `summary_section` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_summary_section_remote(
    conn: &libsql::Connection,
    row: &super::SummarySectionPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO summary_section (id, summary_id, position, title, content, \
         speakers_json, anchor_time_s, transcript_context, end_time_s, original_content, \
         manually_edited_at, user_id, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        (
            row.id.clone(),
            row.summary_id.clone(),
            row.position,
            row.title.clone(),
            row.content.clone(),
            row.speakers_json.clone(),
            row.anchor_time_s,
            row.transcript_context.clone(),
            row.end_time_s,
            row.original_content.clone(),
            row.manually_edited_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `summary_action_item` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_summary_action_item_remote(
    conn: &libsql::Connection,
    row: &super::SummaryActionItemPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO summary_action_item (id, summary_id, position, text, user_id, \
         updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            row.id.clone(),
            row.summary_id.clone(),
            row.position,
            row.text.clone(),
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `summary_timestamp` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_summary_timestamp_remote(
    conn: &libsql::Connection,
    row: &super::SummaryTimestampPushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO summary_timestamp (id, summary_id, label, time_s, user_id, \
         updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            row.id.clone(),
            row.summary_id.clone(),
            row.label.clone(),
            row.time_s,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Upserts one `private_note` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_private_note_remote(
    conn: &libsql::Connection,
    row: &super::PrivateNotePushRow,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO private_note (id, meeting_id, timestamp_ms, transcript_segment_id, \
         text, created_at, updated_at, user_id, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            row.id.clone(),
            row.meeting_id.clone(),
            row.timestamp_ms,
            row.transcript_segment_id.clone(),
            row.text.clone(),
            row.created_at,
            row.updated_at,
            row.user_id.clone(),
            row.deleted_at,
        ),
    )
    .await
    .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}

/// Fetches `meeting` rows changed after `since_exclusive` for the Turso → local pull path.
pub async fn fetch_meetings_changed_since_remote(
    conn: &libsql::Connection,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::MeetingPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, title, status, created_at, started_at, ended_at, duration_ms, \
             title_regen_after_stop, deleted_at, user_id, updated_at \
             FROM meeting \
             WHERE COALESCE(updated_at, started_at, created_at) > ?1 \
             ORDER BY COALESCE(updated_at, started_at, created_at) ASC \
             LIMIT ?2",
            libsql::params![since_exclusive, limit],
        )
        .await
        .map_err(|e| format!("libsql meeting pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql meeting pull row: {e}"))?
    {
        out.push(super::MeetingPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            title: row.get(1).map_err(|e| format!("{e}"))?,
            status: row.get(2).map_err(|e| format!("{e}"))?,
            created_at: row.get(3).map_err(|e| format!("{e}"))?,
            started_at: row.get(4).map_err(|e| format!("{e}"))?,
            ended_at: row.get(5).map_err(|e| format!("{e}"))?,
            duration_ms: row.get(6).map_err(|e| format!("{e}"))?,
            title_regen_after_stop: row.get(7).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(8).map_err(|e| format!("{e}"))?,
            user_id: row.get(9).map_err(|e| format!("{e}"))?,
            updated_at: row.get(10).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}
