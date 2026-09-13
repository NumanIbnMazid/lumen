//! Turso → local pull (brief 0014 D.2).
//!
//! Applies remote rows in parent-first dependency order. Each replicated table has its own
//! high-water mark in [`crate::db::DbHandle::sync_pull_cursor_pulled_through`] so mixed timelines
//! cannot skip rows. `sync_cursor` remains for compatibility; pull uses `sync_pull_cursor` only.
//!
//! Audit F1: each batch runs SQLite `apply_*` + cursor advance in one transaction so the cursor
//! never advances past uncommitted rows. Helpers take `&Connection` / `&Transaction` via
//! [`crate::db::DbHandle::apply_*_from_remote_pull_conn`] to avoid nested `conn.lock()` deadlocks.

use super::{cloud_sync_actor_user_id, SyncPushTable};

const PULL_BATCH_LIMIT: i64 = 100;

static REBOOTSTRAP_ATTEMPTED: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashSet<String>>,
> = std::sync::OnceLock::new();

fn rebootstrap_attempted() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    REBOOTSTRAP_ATTEMPTED.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// When pull hits `no such table` for a non-legacy table, re-run remote DDL once per
/// table per process (schema may have been bootstrapped before a new table landed).
async fn maybe_rebootstrap_missing_remote_table(err: &str) {
    let Some(table) = super::push_tick::extract_missing_table_from_error(err) else {
        return;
    };
    if super::turso::LEGACY_DROPPED_REMOTE_TABLES.contains(&table.as_str()) {
        return;
    }
    let first_attempt = {
        let mut guard = match rebootstrap_attempted().lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(table.clone())
    };
    if !first_attempt {
        return;
    }
    super::turso_bootstrap::invalidate_schema_cache();
    match super::turso_bootstrap::ensure_schema().await {
        Ok(()) => {
            log::info!("cloud sync: re-applied remote schema DDL after missing table `{table}`")
        }
        Err(e) => log::warn!("cloud sync: schema re-bootstrap after missing `{table}`: {e}"),
    }
}

/// Audit F18: per-table consecutive failure counters for pull. Once a table accumulates
/// `PULL_TABLE_FAILURE_THRESHOLD` consecutive errors, [`pull_table_blocked`] surfaces it to
/// diagnostics. Reset on the next successful apply.
const PULL_TABLE_FAILURE_THRESHOLD: u32 = 10;

static PULL_FAILURE_COUNTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, u32>>,
> = std::sync::OnceLock::new();

fn pull_failure_counts() -> &'static std::sync::Mutex<std::collections::HashMap<String, u32>> {
    PULL_FAILURE_COUNTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn record_pull_outcome(table: &str, ok: bool) {
    let mut guard = match pull_failure_counts().lock() {
        Ok(g) => g,
        Err(poisoned) => {
            log::warn!(
                "cloud sync pull: failure-count lock poisoned, recovering for table={}",
                table
            );
            poisoned.into_inner()
        }
    };
    if ok {
        guard.remove(table);
    } else {
        let n = guard.entry(table.to_string()).or_insert(0);
        *n = n.saturating_add(1);
        if *n >= PULL_TABLE_FAILURE_THRESHOLD {
            log::error!(
                "cloud sync pull table {table} blocked after {n} consecutive failures (audit F18)"
            );
        }
    }
}

/// Audit F18: returns `true` when `table` has logged at least
/// [`PULL_TABLE_FAILURE_THRESHOLD`] consecutive pull failures since the last success.
#[allow(dead_code)] // Used by diagnostics / Help when any table is wedged (audit F18).
pub fn pull_table_blocked(table: &str) -> bool {
    let guard = match pull_failure_counts().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard
        .get(table)
        .copied()
        .map(|n| n >= PULL_TABLE_FAILURE_THRESHOLD)
        .unwrap_or(false)
}

/// Audit F17: redact email-shaped substrings in user-facing error / log strings.
pub(crate) fn redact_pii(s: &str) -> String {
    // Simple email pattern; bounded so a long noisy string can't blow the stack.
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        // Find the start of the local part (alphanum / . / _ / + / -).
        let start = i;
        let mut local_end = i;
        while local_end < bytes.len() {
            let c = bytes[local_end];
            let is_local = c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'+' | b'-');
            if !is_local {
                break;
            }
            local_end += 1;
        }
        // Need an `@` next and at least one valid domain char afterwards.
        if local_end > start && local_end < bytes.len() && bytes[local_end] == b'@' {
            let mut domain_end = local_end + 1;
            while domain_end < bytes.len() {
                let c = bytes[domain_end];
                let is_dom = c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-');
                if !is_dom {
                    break;
                }
                domain_end += 1;
            }
            // Must contain a `.` in the domain portion to be email-shaped.
            if domain_end > local_end + 1 && s.as_bytes()[local_end + 1..domain_end].contains(&b'.')
            {
                out.push_str("<email>");
                i = domain_end;
                continue;
            }
        }
        // Copy a single character from `start` and advance one byte (UTF-8-safe via `s.chars`).
        let ch_end = s[start..]
            .char_indices()
            .nth(1)
            .map(|(o, _)| start + o)
            .unwrap_or(s.len());
        out.push_str(&s[start..ch_end]);
        i = ch_end;
    }
    out
}

fn meeting_pull_watermark(row: &crate::sync::MeetingPushRow) -> i64 {
    row.updated_at.or(row.started_at).unwrap_or(row.created_at)
}

pub async fn pull_once_after_ping(db: &std::sync::Arc<crate::db::DbHandle>) -> Result<(), String> {
    // Audit F8: scope guard. Run user_id resolution before any cursor read so a multi-account
    // device cannot inherit a prior session's cursor on the empty-string fallback.
    let user_id = cloud_sync_actor_user_id();
    if user_id.trim().is_empty() {
        log::warn!(
            "cloud sync pull skipped: empty cloud_sync_actor_user_id (sign in or set LUMEN_CLOUD_SYNC_USER_ID for headless)"
        );
        return Ok(());
    }

    if super::supabase_auth::is_supabase_env_configured()
        && !super::turso::uses_env_token_as_turso_bearer()
    {
        super::supabase_auth::ensure_fresh_access_token()
            .await
            .map_err(|e| format!("supabase session: {e}"))?;
    }

    let (url, _) = super::turso::remote_credentials().ok_or("remote credentials missing")?;
    let remote_conn = super::turso::connect_remote_libsql(&url).await?;

    // Audit F18: per-table outcome tracking. We record success/failure to update consecutive
    // failure counters so diagnostics can surface a wedged table without modifying ipc/.
    let mut pull_errors: Vec<String> = Vec::new();
    macro_rules! pull_step {
        ($name:expr, $fut:expr) => {{
            match $fut.await {
                Ok(()) => record_pull_outcome($name, true),
                Err(e) => {
                    maybe_rebootstrap_missing_remote_table(&e).await;
                    record_pull_outcome($name, false);
                    let redacted = redact_pii(&e);
                    log::warn!("cloud sync pull {}: {}", $name, redacted);
                    pull_errors.push(format!("{}: {}", $name, redacted));
                }
            }
        }};
    }

    pull_step!("meeting", pull_meetings(&remote_conn, db, &user_id));
    pull_step!("device", pull_devices(&remote_conn, db, &user_id));
    pull_step!(
        "user_preferences",
        pull_user_preferences(&remote_conn, db, &user_id)
    );
    pull_step!(
        "voice_profile",
        pull_voice_profiles(&remote_conn, db, &user_id)
    );
    pull_step!(
        "summary_custom_template",
        pull_summary_custom_templates(&remote_conn, db, &user_id)
    );
    pull_step!(
        "voice_profile_identifier",
        pull_voice_profile_identifiers(&remote_conn, db, &user_id)
    );
    pull_step!("recording", pull_recordings(&remote_conn, db, &user_id));
    pull_step!(
        "transcript_document",
        pull_transcript_documents(&remote_conn, db, &user_id)
    );
    pull_step!("summary", pull_summaries(&remote_conn, db, &user_id));
    pull_step!(
        "summary_section",
        pull_summary_sections(&remote_conn, db, &user_id)
    );
    pull_step!(
        "summary_action_item",
        pull_summary_action_items(&remote_conn, db, &user_id)
    );
    pull_step!(
        "summary_timestamp",
        pull_summary_timestamps(&remote_conn, db, &user_id)
    );
    pull_step!(
        "private_note",
        pull_private_notes(&url, &remote_conn, db, &user_id)
    );
    pull_step!(
        "session_chat_message",
        pull_session_chat_messages(&url, &remote_conn, db, &user_id)
    );

    if !pull_errors.is_empty() {
        return Err(pull_errors.join("; "));
    }
    Ok(())
}

async fn pull_meetings(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Meeting.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_meetings_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter()
            .map(|r| (meeting_pull_watermark(r), r.id.clone())),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_meeting_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("pull meeting apply join: {e}"))?
    .map_err(|e| format!("pull meeting apply: {e}"))?;
    Ok(())
}

/// Ensures parent `meeting` rows exist before child tables that reference `meeting(id)`.
async fn hydrate_meetings_for_pull(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
    meeting_ids: &[String],
) -> Result<(), String> {
    if meeting_ids.is_empty() {
        return Ok(());
    }
    let db_check = db.clone();
    let ids = meeting_ids.to_vec();
    let missing = tokio::task::spawn_blocking(move || db_check.meeting_ids_missing_locally(&ids))
        .await
        .map_err(|e| format!("meeting hydrate missing check join: {e}"))?
        .map_err(|e| format!("meeting hydrate missing check: {e}"))?;
    if missing.is_empty() {
        return Ok(());
    }
    let mut hydrated = Vec::new();
    for id in &missing {
        match super::turso::fetch_meeting_by_id_remote(remote_conn, user_id, id).await {
            Ok(Some(row)) => hydrated.push(row),
            Ok(None) => log::warn!(
                "cloud sync pull: meeting {id} not found on remote; dependent rows may be skipped"
            ),
            Err(e) => return Err(format!("fetch meeting {id}: {e}")),
        }
    }
    if hydrated.is_empty() {
        return Ok(());
    }
    let db_apply = db.clone();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for row in &hydrated {
                crate::db::DbHandle::apply_meeting_from_remote_pull_conn(tx, row)?;
            }
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("meeting hydrate apply join: {e}"))?
    .map_err(|e| format!("meeting hydrate apply: {e}"))?;
    Ok(())
}

/// Ensures parent `summary` rows exist before child tables that reference `summary(id)`.
async fn hydrate_summaries_for_pull(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
    summary_ids: &[String],
) -> Result<(), String> {
    if summary_ids.is_empty() {
        return Ok(());
    }
    let db_check = db.clone();
    let ids = summary_ids.to_vec();
    let missing = tokio::task::spawn_blocking(move || db_check.summary_ids_missing_locally(&ids))
        .await
        .map_err(|e| format!("summary hydrate missing check join: {e}"))?
        .map_err(|e| format!("summary hydrate missing check: {e}"))?;
    if missing.is_empty() {
        return Ok(());
    }
    let mut hydrated = Vec::new();
    for id in &missing {
        match super::turso::fetch_summary_by_id_remote(remote_conn, user_id, id).await {
            Ok(Some(row)) => hydrated.push(row),
            Ok(None) => log::warn!(
                "cloud sync pull: summary {id} not found on remote; dependent rows may be skipped"
            ),
            Err(e) => return Err(format!("fetch summary {id}: {e}")),
        }
    }
    if hydrated.is_empty() {
        return Ok(());
    }
    // Ensure the parent meetings exist before inserting the summaries.
    let meeting_ids: Vec<String> = hydrated.iter().map(|r| r.meeting_id.clone()).collect();
    hydrate_meetings_for_pull(remote_conn, db, user_id, &meeting_ids).await?;
    let db_apply = db.clone();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for row in &hydrated {
                crate::db::DbHandle::apply_summary_from_remote_pull_conn(tx, row)?;
            }
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("summary hydrate apply join: {e}"))?
    .map_err(|e| format!("summary hydrate apply: {e}"))?;
    Ok(())
}

async fn read_pull_cursor(
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
    table: &str,
) -> Result<(i64, String), String> {
    let db_c = db.clone();
    let u = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_c.sync_pull_cursor_ensure_row(&u, &t)?;
        db_c.sync_pull_cursor_read(&u, &t)
    })
    .await
    .map_err(|e| format!("sync_pull_cursor join: {e}"))?
    .map_err(|e| format!("sync_pull_cursor: {e}"))
}

fn advance_cursor(
    since: i64,
    since_last_id: &str,
    pairs: impl Iterator<Item = (i64, String)>,
) -> (i64, String) {
    let mut batch_max = since;
    let mut last_id = since_last_id.to_string();
    for (wm, id) in pairs {
        if wm > batch_max || (wm == batch_max && id > last_id) {
            batch_max = wm;
            last_id = id;
        }
    }
    (batch_max, last_id)
}

async fn pull_devices(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Device.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_devices_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter()
            .map(|r| (super::turso::device_pull_watermark(r), r.id.clone())),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_device_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("pull device apply join: {e}"))?
    .map_err(|e| format!("pull device apply: {e}"))?;
    Ok(())
}

async fn pull_user_preferences(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::UserPreferences.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_user_preferences_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    // No surrogate `id` (one row per `user_id`); `user_id` is the tiebreak key,
    // matching the composite SQL in `fetch_user_preferences_changed_since_remote`.
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter().map(|r| {
            (
                super::turso::user_preferences_pull_watermark(r),
                r.user_id.clone(),
            )
        }),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_user_preferences_from_remote_pull_conn(tx, r)?;
            }
            Ok(())
        })?;
        let mut errors: Vec<String> = Vec::new();
        for r in &rows {
            if let Err(e) =
                crate::ipc::settings::apply_remote_user_preferences_pulled_row(&db_apply, r)
            {
                errors.push(redact_pii(&e));
            }
        }
        if !errors.is_empty() {
            return Err(crate::db::DbError::PullApply(format!(
                "user_preferences config merge failed ({} error(s)): {}",
                errors.len(),
                errors.first().cloned().unwrap_or_default()
            )));
        }
        db_apply.run_pull_apply_transaction(|tx| {
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })?;
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull user_preferences apply join: {e}"))?
    .map_err(|e| format!("pull user_preferences apply: {e}"))?;
    Ok(())
}

async fn pull_voice_profiles(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::VoiceProfile.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_voice_profiles_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter()
            .map(|r| (super::turso::voice_profile_pull_watermark(r), r.id.clone())),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_voice_profile_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })?;
        // LUM-0078 Leg B2: after the row-level apply commits, fold any sealed
        // voiceprints into local acoustic state (dark-flag + DEK gated inside;
        // decrypt-fail / foreign-DEK / stale blobs all keep local state).
        for r in rows
            .iter()
            .filter(|r| r.encrypted_acoustic_embedding.is_some())
        {
            match crate::sync::voiceprint_pull::apply_pulled_voiceprint(&db_apply, r) {
                Ok(outcome) => log::debug!("voiceprint pull {}: {outcome:?}", r.id),
                Err(e) => log::warn!("voiceprint pull {}: {e}", r.id),
            }
        }
        Ok::<(), crate::db::DbError>(())
    })
    .await
    .map_err(|e| format!("pull voice_profile apply join: {e}"))?
    .map_err(|e| format!("pull voice_profile apply: {e}"))?;
    Ok(())
}

async fn pull_summary_custom_templates(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::SummaryCustomTemplate.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summary_custom_templates_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter().map(|r| {
            (
                super::turso::summary_custom_template_pull_watermark(r),
                r.id.clone(),
            )
        }),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_summary_custom_template_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("pull summary_custom_template apply join: {e}"))?
    .map_err(|e| format!("pull summary_custom_template apply: {e}"))?;
    Ok(())
}

async fn pull_voice_profile_identifiers(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::VoiceProfileIdentifier.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_voice_profile_identifiers_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter().map(|r| {
            (
                super::turso::voice_profile_identifier_pull_watermark(r),
                r.id.clone(),
            )
        }),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_voice_profile_identifier_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("pull voice_profile_identifier apply join: {e}"))?
    .map_err(|e| format!("pull voice_profile_identifier apply: {e}"))?;
    Ok(())
}

async fn pull_recordings(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Recording.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_recordings_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let meeting_ids: Vec<String> = rows.iter().map(|r| r.meeting_id.clone()).collect();
    hydrate_meetings_for_pull(remote_conn, db, user_id, &meeting_ids).await?;
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter()
            .map(|r| (super::turso::recording_pull_watermark(r), r.id.clone())),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_recording_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("pull recording apply join: {e}"))?
    .map_err(|e| format!("pull recording apply: {e}"))?;
    Ok(())
}

async fn pull_transcript_documents(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    if !super::TRANSCRIPT_BODY_SYNC_ENABLED {
        return Ok(());
    }

    let actor = super::supabase_auth::TranscriptActorSnapshot::capture()?;
    if actor.user_id != user_id {
        return Err("Transcript account changed.".into());
    }
    let _operation = crate::ipc::transcript_backup::TRANSCRIPT_KEY_OPERATION
        .lock()
        .await;
    actor.ensure_current()?;
    // LUM-0269: without the account's transcript key this device cannot read a
    // single remote body, so it must not touch the cursor. Returning here
    // leaves the whole backlog exactly where it is; the moment the owner
    // restores the key, the next tick pulls it all down. Advancing past rows we
    // could not read would silently consume the very transcripts the owner
    // reinstalled to get back.
    if crate::crypto::transcript_key::load_library_dek(user_id).is_none() {
        log::info!(
            "cloud sync pull: transcript backup is locked on this device; \
             leaving the transcript cursor untouched until the key is restored"
        );
        return Ok(());
    }

    let table = SyncPushTable::TranscriptDocument.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let batch = super::turso::fetch_transcript_documents_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if batch.locked > 0 {
        log::warn!(
            "cloud sync pull: {} transcript document(s) were sealed with a key this device \
             does not hold; skipping them",
            batch.locked
        );
    }
    let meeting_ids: Vec<String> = batch.rows.iter().map(|r| r.meeting_id.clone()).collect();
    if !meeting_ids.is_empty() {
        hydrate_meetings_for_pull(remote_conn, db, user_id, &meeting_ids).await?;
    }
    let db_apply = db.clone();
    tokio::task::spawn_blocking(move || apply_transcript_pull_batch(&db_apply, &actor, &batch))
        .await
        .map_err(|e| format!("pull transcript_document apply join: {e}"))?
        .map_err(|e| format!("pull transcript_document apply: {e}"))?;
    super::emit_transcript_documents_updated(&meeting_ids);
    Ok(())
}

fn apply_transcript_pull_batch(
    db: &crate::db::DbHandle,
    actor: &super::supabase_auth::TranscriptActorSnapshot,
    batch: &super::turso::TranscriptPullBatch,
) -> Result<(), String> {
    let Some((batch_max, batch_last_id)) = &batch.max_watermark else {
        return Ok(());
    };
    db.with_current_transcript_actor(actor, |conn| {
        let mut apply = || -> Result<(), crate::db::DbError> {
            let tx = conn.transaction()?;
            for row in &batch.rows {
                if row
                    .user_id
                    .as_deref()
                    .is_some_and(|owner| !owner.trim().is_empty() && owner != actor.user_id)
                {
                    return Err(crate::db::DbError::PullApply(
                        "Transcript account does not own the remote document.".into(),
                    ));
                }
                if !crate::db::DbHandle::bind_transcript_pull_owner_conn(
                    &tx,
                    &row.meeting_id,
                    &actor.user_id,
                )? {
                    continue;
                }
                if batch.legacy_meeting_ids.contains(&row.meeting_id) {
                    // Old plaintext is fill-only, regardless of remote version.
                    crate::db::transcript_document::fill_transcript_document_if_absent_pull_tx(
                        &tx, row,
                    )?;
                } else {
                    crate::db::transcript_document::apply_transcript_document_from_remote_pull_tx(
                        &tx, row,
                    )?;
                }
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                &tx,
                &actor.user_id,
                SyncPushTable::TranscriptDocument.as_str(),
                *batch_max,
                batch_last_id,
                crate::db::now_ms(),
            )?;
            tx.commit().map_err(crate::db::DbError::from)
        };
        apply().map_err(|e| e.to_string())
    })
}

async fn pull_summaries(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::Summary.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summaries_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let meeting_ids: Vec<String> = rows.iter().map(|r| r.meeting_id.clone()).collect();
    hydrate_meetings_for_pull(remote_conn, db, user_id, &meeting_ids).await?;
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter()
            .map(|r| (super::turso::summary_pull_watermark(r), r.id.clone())),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_summary_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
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
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summary_sections_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let summary_ids: Vec<String> = rows.iter().map(|r| r.summary_id.clone()).collect();
    hydrate_summaries_for_pull(remote_conn, db, user_id, &summary_ids).await?;
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter().map(|r| {
            (
                super::turso::summary_section_pull_watermark(r),
                r.id.clone(),
            )
        }),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_summary_section_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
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
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summary_action_items_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let summary_ids: Vec<String> = rows.iter().map(|r| r.summary_id.clone()).collect();
    hydrate_summaries_for_pull(remote_conn, db, user_id, &summary_ids).await?;
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter().map(|r| {
            (
                super::turso::summary_action_item_pull_watermark(r),
                r.id.clone(),
            )
        }),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_summary_action_item_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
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
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_summary_timestamps_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let summary_ids: Vec<String> = rows.iter().map(|r| r.summary_id.clone()).collect();
    hydrate_summaries_for_pull(remote_conn, db, user_id, &summary_ids).await?;
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter().map(|r| {
            (
                super::turso::summary_timestamp_pull_watermark(r),
                r.id.clone(),
            )
        }),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_summary_timestamp_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("pull summary_timestamp apply join: {e}"))?
    .map_err(|e| format!("pull summary_timestamp apply: {e}"))?;
    Ok(())
}

async fn pull_private_notes(
    remote_url: &str,
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::PrivateNote.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = match super::turso::fetch_private_notes_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await
    {
        Ok(rows) => {
            let meeting_ids: Vec<String> = rows.iter().map(|r| r.meeting_id.clone()).collect();
            hydrate_meetings_for_pull(remote_conn, db, user_id, &meeting_ids).await?;
            rows
        }
        Err(e) if super::turso::is_turso_auth_error_message(&e) => {
            log::info!("cloud sync pull private_note: reconnecting after auth error");
            let fresh = super::turso::connect_remote_libsql(remote_url).await?;
            let rows = super::turso::fetch_private_notes_changed_since_remote(
                &fresh,
                user_id,
                since,
                &since_last_id,
                PULL_BATCH_LIMIT,
            )
            .await?;
            let meeting_ids: Vec<String> = rows.iter().map(|r| r.meeting_id.clone()).collect();
            hydrate_meetings_for_pull(&fresh, db, user_id, &meeting_ids).await?;
            rows
        }
        Err(e) => return Err(e),
    };
    if rows.is_empty() {
        return Ok(());
    }
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter()
            .map(|r| (super::turso::private_note_pull_watermark(r), r.id.clone())),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_private_note_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("pull private_note apply join: {e}"))?
    .map_err(|e| format!("pull private_note apply: {e}"))?;
    Ok(())
}

async fn pull_session_chat_messages(
    remote_url: &str,
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = SyncPushTable::SessionChatMessage.as_str();
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = match super::turso::fetch_session_chat_messages_changed_since_remote(
        remote_conn,
        user_id,
        since,
        &since_last_id,
        PULL_BATCH_LIMIT,
    )
    .await
    {
        Ok(rows) => {
            let meeting_ids: Vec<String> = rows.iter().map(|r| r.meeting_id.clone()).collect();
            hydrate_meetings_for_pull(remote_conn, db, user_id, &meeting_ids).await?;
            rows
        }
        Err(e) if super::turso::is_turso_auth_error_message(&e) => {
            log::info!("cloud sync pull session_chat_message: reconnecting after auth error");
            let fresh = super::turso::connect_remote_libsql(remote_url).await?;
            let rows = super::turso::fetch_session_chat_messages_changed_since_remote(
                &fresh,
                user_id,
                since,
                &since_last_id,
                PULL_BATCH_LIMIT,
            )
            .await?;
            let meeting_ids: Vec<String> = rows.iter().map(|r| r.meeting_id.clone()).collect();
            hydrate_meetings_for_pull(&fresh, db, user_id, &meeting_ids).await?;
            rows
        }
        Err(e) => return Err(e),
    };
    if rows.is_empty() {
        return Ok(());
    }
    let (batch_max, last_seen_id) = advance_cursor(
        since,
        &since_last_id,
        rows.iter().map(|r| {
            (
                super::turso::session_chat_message_pull_watermark(r),
                r.id.clone(),
            )
        }),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_session_chat_message_from_remote_pull_conn(tx, r)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &uid,
                &t,
                batch_max,
                &last_seen_id,
                crate::db::now_ms(),
            )?;
            Ok(())
        })
    })
    .await
    .map_err(|e| format!("pull session_chat_message apply join: {e}"))?
    .map_err(|e| format!("pull session_chat_message apply: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod advance_cursor_tests {
    use super::advance_cursor;

    // The composite pull cursor (LUM-0082) only avoids the F2 skip if the pull loop actually
    // advances `last_id` past each batch. `pull_meetings` did; the flag-gated tables persisted an
    // un-advanced `since_last_id` (permanently ""), which — once the composite SQL is enabled —
    // turns F2's *skip* into a worse *livelock*: with more than `LIMIT` rows sharing one watermark,
    // every tick re-scans the same `id > ''` boundary group and never reaches the tail. This test
    // pins `advance_cursor` to the property that makes the two-tick progression safe: it returns the
    // max `(watermark, id)` of the batch, so the next tick's `id > last_id` strictly progresses.
    #[test]
    fn advance_cursor_progresses_past_a_watermark_tie_group() {
        // Simulate LIMIT=2 paging over three rows all tied at watermark 100.
        let all = [(100i64, "p1"), (100, "p2"), (100, "p3")];

        // Tick 1: first two rows.
        let (max1, last1) =
            advance_cursor(0, "", all[0..2].iter().map(|(w, id)| (*w, id.to_string())));
        assert_eq!(
            (max1, last1.as_str()),
            (100, "p2"),
            "cursor advances to the last id in the batch, not ''"
        );

        // Tick 2 resumes from (100, "p2") → the SQL `id > 'p2'` yields p3; advance again.
        let (max2, last2) = advance_cursor(
            max1,
            &last1,
            all[2..3].iter().map(|(w, id)| (*w, id.to_string())),
        );
        assert_eq!(
            (max2, last2.as_str()),
            (100, "p3"),
            "no livelock: the tail row is reached and the cursor keeps moving"
        );
        assert!(
            last2 > last1,
            "last_id is strictly monotonic across ticks within a tie group"
        );
    }

    // Regression guard for the OFF path: on a mixed batch, `advance_cursor`'s `batch_max` must equal
    // the old `.map(watermark).max().unwrap_or(since)` so flipping the flag OFF is byte-identical.
    #[test]
    fn advance_cursor_batch_max_matches_plain_max() {
        let pairs = [(10i64, "a"), (30, "b"), (20, "c")];
        let (batch_max, _) =
            advance_cursor(5, "", pairs.iter().map(|(w, id)| (*w, id.to_string())));
        let plain_max = pairs.iter().map(|(w, _)| *w).max().unwrap_or(5);
        assert_eq!(
            batch_max, plain_max,
            "batch_max is unchanged from the pre-composite behavior"
        );
        assert_eq!(batch_max, 30);
    }

    /// LUM-0269 replaced LUM-0160's "pinned false" assertion with this one.
    /// Body sync is on again, and what must now stay true is that it is only
    /// ever reachable through the sealing wire boundary — never by binding a
    /// raw local blob. `seal_body_for_wire` is the single place that turns a
    /// body into wire bytes, and it fails closed without a key.
    const _: () = assert!(crate::sync::TRANSCRIPT_BODY_SYNC_ENABLED);
}

#[cfg(test)]
mod transcript_lock_tests;
