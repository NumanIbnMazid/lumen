//! Remote Turso / libSQL client helpers (brief 0014).

/// Returns `(database_url, auth_token)` when the URL is set and a bearer token is available.
///
/// **Order:** non-empty `LUMEN_CLOUD_SYNC_AUTH_TOKEN` wins (Turso platform token). Otherwise the
/// Supabase access JWT from [`super::supabase_auth`] after refresh — so you can stay signed in for
/// `user.id` / sync cursors while Turso still accepts a CLI-issued token without JWKS bridging.
pub fn remote_credentials() -> Option<(String, String)> {
    let url = std::env::var("LUMEN_CLOUD_SYNC_URL").ok()?;
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let token = cloud_sync_auth_token_from_env()
        .or_else(|| super::supabase_auth::current_access_token_for_turso())?;
    Some((url.to_string(), token))
}

fn cloud_sync_auth_token_from_env() -> Option<String> {
    let token = std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN").ok()?;
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

/// True when non-empty `LUMEN_CLOUD_SYNC_AUTH_TOKEN` will be chosen as the libSQL bearer (see
/// [`remote_credentials`]). Background sync skips Supabase access-token refresh in that case.
pub(crate) fn uses_env_token_as_turso_bearer() -> bool {
    cloud_sync_auth_token_from_env().is_some()
}

/// Tight per-call timeout so a corporate proxy / hung TLS handshake can't strand the sync
/// worker on one operation. libsql's lower layers don't surface their own deadline, which is
/// why the legacy worker appeared to "stick" on `Syncing…` whenever the network was flaky.
const REMOTE_OP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

async fn with_remote_timeout<T, E, F>(label: &str, fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, E>>,
    E: std::fmt::Display,
{
    match tokio::time::timeout(REMOTE_OP_TIMEOUT, fut).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(format!("{label}: {e}")),
        Err(_) => Err(format!(
            "{label}: timed out after {} s",
            REMOTE_OP_TIMEOUT.as_secs()
        )),
    }
}

/// Lightweight connectivity check (Hrana over HTTPS). Bounded by [`REMOTE_OP_TIMEOUT`].
pub async fn ping_remote(url: &str, token: &str) -> Result<(), String> {
    let db = with_remote_timeout(
        "libsql build",
        libsql::Builder::new_remote(url.to_string(), token.to_string()).build(),
    )
    .await?;
    let conn = db.connect().map_err(|e| format!("libsql connect: {e}"))?;
    with_remote_timeout("libsql execute", conn.execute("SELECT 1", ())).await?;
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
/// When `scope_user_id` is non-empty, only rows with that `user_id` are returned (brief 0014 §A).
pub async fn fetch_meetings_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::MeetingPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, title, status, created_at, started_at, ended_at, duration_ms, \
             title_regen_after_stop, deleted_at, user_id, updated_at \
             FROM meeting \
             WHERE COALESCE(updated_at, started_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, started_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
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

pub(crate) fn device_pull_watermark(row: &super::DevicePushRow) -> i64 {
    row.removed_at
        .unwrap_or(row.last_seen_at)
        .max(row.created_at)
}

/// Fetches `device` rows changed after `since_exclusive` (Turso → local pull).
pub async fn fetch_devices_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::DevicePushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, user_id, label, platform, created_at, last_seen_at, removed_at \
             FROM device \
             WHERE COALESCE(removed_at, last_seen_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(removed_at, last_seen_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql device pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql device pull row: {e}"))?
    {
        out.push(super::DevicePushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            user_id: row.get(1).map_err(|e| format!("{e}"))?,
            label: row.get(2).map_err(|e| format!("{e}"))?,
            platform: row.get(3).map_err(|e| format!("{e}"))?,
            created_at: row.get(4).map_err(|e| format!("{e}"))?,
            last_seen_at: row.get(5).map_err(|e| format!("{e}"))?,
            removed_at: row.get(6).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn voice_profile_pull_watermark(row: &super::VoiceProfilePushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_voice_profiles_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::VoiceProfilePushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, name, created_at, user_id, updated_at, deleted_at \
             FROM voice_profile \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql voice_profile pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_profile pull row: {e}"))?
    {
        out.push(super::VoiceProfilePushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            name: row.get(1).map_err(|e| format!("{e}"))?,
            created_at: row.get(2).map_err(|e| format!("{e}"))?,
            user_id: row.get(3).map_err(|e| format!("{e}"))?,
            updated_at: row.get(4).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(5).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn voice_embedding_pull_watermark(row: &super::VoiceEmbeddingPushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_voice_embeddings_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::VoiceEmbeddingPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, voice_profile_id, embedding, created_at, user_id, updated_at, deleted_at \
             FROM voice_embedding \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql voice_embedding pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_embedding pull row: {e}"))?
    {
        out.push(super::VoiceEmbeddingPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            voice_profile_id: row.get(1).map_err(|e| format!("{e}"))?,
            embedding: row.get(2).map_err(|e| format!("{e}"))?,
            created_at: row.get(3).map_err(|e| format!("{e}"))?,
            user_id: row.get(4).map_err(|e| format!("{e}"))?,
            updated_at: row.get(5).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(6).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn voice_profile_identifier_pull_watermark(
    row: &super::VoiceProfileIdentifierPushRow,
) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_voice_profile_identifiers_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::VoiceProfileIdentifierPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, voice_profile_id, vendor, identifier, created_at, user_id, updated_at, deleted_at \
             FROM voice_profile_identifier \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql voice_profile_identifier pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_profile_identifier pull row: {e}"))?
    {
        out.push(super::VoiceProfileIdentifierPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            voice_profile_id: row.get(1).map_err(|e| format!("{e}"))?,
            vendor: row.get(2).map_err(|e| format!("{e}"))?,
            identifier: row.get(3).map_err(|e| format!("{e}"))?,
            created_at: row.get(4).map_err(|e| format!("{e}"))?,
            user_id: row.get(5).map_err(|e| format!("{e}"))?,
            updated_at: row.get(6).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(7).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn speaker_pull_watermark(row: &super::SpeakerPushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_speakers_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::SpeakerPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, meeting_id, label, name, voice_profile_id, match_source, created_at, user_id, updated_at, deleted_at \
             FROM speaker \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql speaker pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql speaker pull row: {e}"))?
    {
        out.push(super::SpeakerPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
            label: row.get(2).map_err(|e| format!("{e}"))?,
            name: row.get(3).map_err(|e| format!("{e}"))?,
            voice_profile_id: row.get(4).map_err(|e| format!("{e}"))?,
            match_source: row.get(5).map_err(|e| format!("{e}"))?,
            created_at: row.get(6).map_err(|e| format!("{e}"))?,
            user_id: row.get(7).map_err(|e| format!("{e}"))?,
            updated_at: row.get(8).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(9).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn speaker_embedding_pull_watermark(row: &super::SpeakerEmbeddingPushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_speaker_embeddings_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::SpeakerEmbeddingPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT speaker_id, embedding, created_at, user_id, updated_at, deleted_at \
             FROM speaker_embedding \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql speaker_embedding pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql speaker_embedding pull row: {e}"))?
    {
        out.push(super::SpeakerEmbeddingPushRow {
            speaker_id: row.get(0).map_err(|e| format!("{e}"))?,
            embedding: row.get(1).map_err(|e| format!("{e}"))?,
            created_at: row.get(2).map_err(|e| format!("{e}"))?,
            user_id: row.get(3).map_err(|e| format!("{e}"))?,
            updated_at: row.get(4).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(5).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn recording_pull_watermark(row: &super::RecordingPushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_recordings_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::RecordingPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, meeting_id, status, encrypted_path, duration_ms, created_at, user_id, updated_at, origin_device_id, deleted_at \
             FROM recording \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql recording pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql recording pull row: {e}"))?
    {
        out.push(super::RecordingPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
            status: row.get(2).map_err(|e| format!("{e}"))?,
            encrypted_path: row.get(3).map_err(|e| format!("{e}"))?,
            duration_ms: row.get(4).map_err(|e| format!("{e}"))?,
            created_at: row.get(5).map_err(|e| format!("{e}"))?,
            user_id: row.get(6).map_err(|e| format!("{e}"))?,
            updated_at: row.get(7).map_err(|e| format!("{e}"))?,
            origin_device_id: row.get(8).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(9).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn transcript_segment_pull_watermark(row: &super::TranscriptSegmentPushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_transcript_segments_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::TranscriptSegmentPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, meeting_id, start_ms, end_ms, text, language, confidence, speaker_id, \
             speaker_updated_at, speaker_update_reason, created_at, user_id, updated_at, deleted_at \
             FROM transcript_segment \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql transcript_segment pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql transcript_segment pull row: {e}"))?
    {
        out.push(super::TranscriptSegmentPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
            start_ms: row.get(2).map_err(|e| format!("{e}"))?,
            end_ms: row.get(3).map_err(|e| format!("{e}"))?,
            text: row.get(4).map_err(|e| format!("{e}"))?,
            language: row.get(5).map_err(|e| format!("{e}"))?,
            confidence: row.get(6).map_err(|e| format!("{e}"))?,
            speaker_id: row.get(7).map_err(|e| format!("{e}"))?,
            speaker_updated_at: row.get(8).map_err(|e| format!("{e}"))?,
            speaker_update_reason: row.get(9).map_err(|e| format!("{e}"))?,
            created_at: row.get(10).map_err(|e| format!("{e}"))?,
            user_id: row.get(11).map_err(|e| format!("{e}"))?,
            updated_at: row.get(12).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(13).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn summary_pull_watermark(row: &super::SummaryPushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_summaries_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::SummaryPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, meeting_id, title, template, output_language, detail_level, provider, created_at, \
             fallback_notice, user_id, updated_at, deleted_at \
             FROM summary \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql summary pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary pull row: {e}"))?
    {
        out.push(super::SummaryPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
            title: row.get(2).map_err(|e| format!("{e}"))?,
            template: row.get(3).map_err(|e| format!("{e}"))?,
            output_language: row.get(4).map_err(|e| format!("{e}"))?,
            detail_level: row.get(5).map_err(|e| format!("{e}"))?,
            provider: row.get(6).map_err(|e| format!("{e}"))?,
            created_at: row.get(7).map_err(|e| format!("{e}"))?,
            fallback_notice: row.get(8).map_err(|e| format!("{e}"))?,
            user_id: row.get(9).map_err(|e| format!("{e}"))?,
            updated_at: row.get(10).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(11).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn summary_section_pull_watermark(row: &super::SummarySectionPushRow) -> i64 {
    row.updated_at.unwrap_or(0)
}

pub async fn fetch_summary_sections_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::SummarySectionPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, summary_id, position, title, content, speakers_json, anchor_time_s, \
             transcript_context, end_time_s, original_content, manually_edited_at, user_id, updated_at, deleted_at \
             FROM summary_section \
             WHERE COALESCE(updated_at, 0) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, 0) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql summary_section pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_section pull row: {e}"))?
    {
        out.push(super::SummarySectionPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            summary_id: row.get(1).map_err(|e| format!("{e}"))?,
            position: row.get(2).map_err(|e| format!("{e}"))?,
            title: row.get(3).map_err(|e| format!("{e}"))?,
            content: row.get(4).map_err(|e| format!("{e}"))?,
            speakers_json: row.get(5).map_err(|e| format!("{e}"))?,
            anchor_time_s: row.get(6).map_err(|e| format!("{e}"))?,
            transcript_context: row.get(7).map_err(|e| format!("{e}"))?,
            end_time_s: row.get(8).map_err(|e| format!("{e}"))?,
            original_content: row.get(9).map_err(|e| format!("{e}"))?,
            manually_edited_at: row.get(10).map_err(|e| format!("{e}"))?,
            user_id: row.get(11).map_err(|e| format!("{e}"))?,
            updated_at: row.get(12).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(13).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn summary_action_item_pull_watermark(row: &super::SummaryActionItemPushRow) -> i64 {
    row.updated_at.unwrap_or(0)
}

pub async fn fetch_summary_action_items_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::SummaryActionItemPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, summary_id, position, text, user_id, updated_at, deleted_at \
             FROM summary_action_item \
             WHERE COALESCE(updated_at, 0) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, 0) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql summary_action_item pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_action_item pull row: {e}"))?
    {
        out.push(super::SummaryActionItemPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            summary_id: row.get(1).map_err(|e| format!("{e}"))?,
            position: row.get(2).map_err(|e| format!("{e}"))?,
            text: row.get(3).map_err(|e| format!("{e}"))?,
            user_id: row.get(4).map_err(|e| format!("{e}"))?,
            updated_at: row.get(5).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(6).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn summary_timestamp_pull_watermark(row: &super::SummaryTimestampPushRow) -> i64 {
    row.updated_at.unwrap_or(0)
}

pub async fn fetch_summary_timestamps_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::SummaryTimestampPushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, summary_id, label, time_s, user_id, updated_at, deleted_at \
             FROM summary_timestamp \
             WHERE COALESCE(updated_at, 0) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, 0) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql summary_timestamp pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_timestamp pull row: {e}"))?
    {
        out.push(super::SummaryTimestampPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            summary_id: row.get(1).map_err(|e| format!("{e}"))?,
            label: row.get(2).map_err(|e| format!("{e}"))?,
            time_s: row.get(3).map_err(|e| format!("{e}"))?,
            user_id: row.get(4).map_err(|e| format!("{e}"))?,
            updated_at: row.get(5).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(6).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn private_note_pull_watermark(row: &super::PrivateNotePushRow) -> i64 {
    row.updated_at.max(row.created_at)
}

pub async fn fetch_private_notes_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    limit: i64,
) -> Result<Vec<super::PrivateNotePushRow>, String> {
    let mut rows = conn
        .query(
            "SELECT id, meeting_id, timestamp_ms, transcript_segment_id, text, created_at, updated_at, user_id, deleted_at \
             FROM private_note \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3) \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql private_note pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql private_note pull row: {e}"))?
    {
        out.push(super::PrivateNotePushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
            timestamp_ms: row.get(2).map_err(|e| format!("{e}"))?,
            transcript_segment_id: row.get(3).map_err(|e| format!("{e}"))?,
            text: row.get(4).map_err(|e| format!("{e}"))?,
            created_at: row.get(5).map_err(|e| format!("{e}"))?,
            updated_at: row.get(6).map_err(|e| format!("{e}"))?,
            user_id: row.get(7).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(8).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod remote_credentials_tests {
    use std::sync::Mutex;

    use super::super::supabase_auth;
    use super::remote_credentials;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn prefers_lumen_cloud_sync_auth_token_over_supabase_access_jwt() {
        let _g = ENV_LOCK.lock().expect("env test lock");
        supabase_auth::test_reset_session_and_disk();
        std::env::set_var("LUMEN_CLOUD_SYNC_URL", "libsql://example.turso.io");
        std::env::set_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "turso-cli-token");
        supabase_auth::test_seed_session_with_access_token("supabase-access-jwt");
        let (_, token) = remote_credentials().expect("remote_credentials");
        assert_eq!(token, "turso-cli-token");
        std::env::remove_var("LUMEN_CLOUD_SYNC_URL");
        std::env::remove_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN");
        supabase_auth::test_reset_session_and_disk();
    }

    #[test]
    fn falls_back_to_supabase_when_env_token_missing() {
        let _g = ENV_LOCK.lock().expect("env test lock");
        supabase_auth::test_reset_session_and_disk();
        std::env::set_var("LUMEN_CLOUD_SYNC_URL", "libsql://example.turso.io");
        supabase_auth::test_seed_session_with_access_token("only-supabase-jwt");
        let (_, token) = remote_credentials().expect("remote_credentials");
        assert_eq!(token, "only-supabase-jwt");
        std::env::remove_var("LUMEN_CLOUD_SYNC_URL");
        supabase_auth::test_reset_session_and_disk();
    }

    #[test]
    fn uses_env_token_flag_trims_empty() {
        let _g = ENV_LOCK.lock().expect("env test lock");
        std::env::set_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "not-empty");
        assert!(super::uses_env_token_as_turso_bearer());
        std::env::set_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "   ");
        assert!(!super::uses_env_token_as_turso_bearer());
        std::env::remove_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN");
        assert!(!super::uses_env_token_as_turso_bearer());
    }
}
