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

    // LUM-0264: folders and tags land before the meeting that references a
    // folder, and `meeting_tag` after both, so a pulled meeting never points at
    // a folder this device has not received yet.
    pull_step!("folder", pull_folders(&remote_conn, db, &user_id));
    pull_step!("tag", pull_tags(&remote_conn, db, &user_id));
    pull_step!("meeting", pull_meetings(&remote_conn, db, &user_id));
    pull_step!("meeting_tag", pull_meeting_tags(&remote_conn, db, &user_id));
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
    pull_meeting_metadata(remote_conn, db, user_id).await?;
    pull_meeting_changes(remote_conn, db, user_id).await
}

async fn pull_meeting_changes(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = "meeting:remote-sequence-v1";
    let (since, _) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_meeting_changes_by_receipt_remote(
        remote_conn,
        user_id,
        since,
        PULL_BATCH_LIMIT,
    )
    .await?;
    let Some(last) = rows.last() else {
        return Ok(());
    };
    let sequence = last.sequence;
    let last_id = last.id.clone();
    hydrate_organisation_for_pull(
        remote_conn,
        db,
        user_id,
        SyncPushTable::Folder,
        rows.iter()
            .filter(|r| r.deleted_at.is_none())
            .filter_map(|r| r.folder_id.as_ref().map(|id| (r.id.clone(), id.clone())))
            .collect(),
    )
    .await?;
    let db = db.clone();
    let user_id = user_id.to_owned();
    tokio::task::spawn_blocking(move || {
        db.run_pull_apply_transaction(|tx| {
            for row in &rows {
                crate::db::DbHandle::apply_meeting_from_remote_pull_conn(tx, row)?;
            }
            crate::db::DbHandle::sync_pull_cursor_set_pulled_through_conn(
                tx,
                &user_id,
                table,
                sequence,
                &last_id,
                crate::db::now_ms(),
            )
        })
    })
    .await
    .map_err(|e| format!("meeting change apply join: {e}"))?
    .map_err(|e| format!("meeting change apply: {e}"))
}

async fn pull_meeting_metadata(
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
    hydrate_organisation_for_pull(
        remote_conn,
        db,
        user_id,
        SyncPushTable::Folder,
        meeting_folder_references(&rows),
    )
    .await?;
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

/// Hydrates only references from one bounded child page. Missing or failed
/// parents fail that page before cursor advancement; the next tick retries it.
async fn hydrate_organisation_for_pull(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
    table: SyncPushTable,
    references: Vec<(String, String)>,
) -> Result<(), String> {
    if references.len() > PULL_BATCH_LIMIT as usize {
        return Err("organisation hydration exceeds pull page limit".into());
    }
    let db_check = db.clone();
    let missing = tokio::task::spawn_blocking(move || {
        db_check.organisation_ids_missing_locally(table, &references)
    })
    .await
    .map_err(|e| format!("organisation parent check join: {e}"))?
    .map_err(|e| format!("organisation parent check: {e}"))?;
    for id in missing {
        match table {
            SyncPushTable::Folder => {
                let row = super::turso::fetch_folder_by_id_remote(remote_conn, user_id, &id)
                    .await?
                    .ok_or("folder parent unavailable; child page will retry")?;
                let db_apply = db.clone();
                tokio::task::spawn_blocking(move || {
                    db_apply.run_pull_apply_transaction(|tx| {
                        crate::db::DbHandle::apply_folder_from_remote_pull_conn(tx, &row)
                    })
                })
                .await
                .map_err(|e| format!("folder hydrate join: {e}"))?
                .map_err(|e| format!("folder hydrate apply: {e}"))?;
            }
            SyncPushTable::Tag => {
                let row = super::turso::fetch_tag_by_id_remote(remote_conn, user_id, &id)
                    .await?
                    .ok_or("tag parent unavailable; child page will retry")?;
                let db_apply = db.clone();
                tokio::task::spawn_blocking(move || {
                    db_apply.run_pull_apply_transaction(|tx| {
                        crate::db::DbHandle::apply_tag_from_remote_pull_conn(tx, &row)
                    })
                })
                .await
                .map_err(|e| format!("tag hydrate join: {e}"))?
                .map_err(|e| format!("tag hydrate apply: {e}"))?;
            }
            _ => return Err("invalid organisation parent table".into()),
        }
    }
    Ok(())
}

fn meeting_folder_references(rows: &[super::MeetingPushRow]) -> Vec<(String, String)> {
    rows.iter()
        .filter(|r| r.deleted_at.is_none())
        .filter_map(|r| r.folder_id.as_ref().map(|id| (r.id.clone(), id.clone())))
        .collect()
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
    hydrate_organisation_for_pull(
        remote_conn,
        db,
        user_id,
        SyncPushTable::Folder,
        meeting_folder_references(&hydrated),
    )
    .await?;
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

async fn pull_folders(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = "folder:remote-sequence-v1";
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_folders_changed_since_remote(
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
        rows.iter().map(|r| (r.sequence, r.id.clone())),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_folder_from_remote_pull_conn(tx, r)?;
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
    .map_err(|e| format!("pull folder apply join: {e}"))?
    .map_err(|e| format!("pull folder apply: {e}"))?;
    Ok(())
}

async fn pull_tags(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = "tag:remote-sequence-v1";
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_tags_changed_since_remote(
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
        rows.iter().map(|r| (r.sequence, r.id.clone())),
    );
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_tag_from_remote_pull_conn(tx, r)?;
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
    .map_err(|e| format!("pull tag apply join: {e}"))?
    .map_err(|e| format!("pull tag apply: {e}"))?;
    Ok(())
}

async fn pull_meeting_tags(
    remote_conn: &libsql::Connection,
    db: &std::sync::Arc<crate::db::DbHandle>,
    user_id: &str,
) -> Result<(), String> {
    let table = "meeting_tag:remote-sequence-v1";
    let (since, since_last_id) = read_pull_cursor(db, user_id, table).await?;
    let rows = super::turso::fetch_meeting_tags_changed_since_remote(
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
    let last_row = rows.last().expect("nonempty pull page");
    let batch_max = last_row.sequence;
    let last_seen_id = super::meeting_tag_row_id(&last_row.meeting_id, &last_row.tag_id);
    let meeting_ids: Vec<String> = rows
        .iter()
        .filter(|r| r.deleted_at.is_none())
        .map(|r| r.meeting_id.clone())
        .collect();
    hydrate_meetings_for_pull(remote_conn, db, user_id, &meeting_ids).await?;
    hydrate_organisation_for_pull(
        remote_conn,
        db,
        user_id,
        SyncPushTable::Tag,
        rows.iter()
            .filter(|r| r.deleted_at.is_none())
            .map(|r| (r.meeting_id.clone(), r.tag_id.clone()))
            .collect(),
    )
    .await?;
    let db_apply = db.clone();
    let uid = user_id.to_string();
    let t = table.to_string();
    tokio::task::spawn_blocking(move || {
        db_apply.run_pull_apply_transaction(|tx| {
            for r in &rows {
                crate::db::DbHandle::apply_meeting_tag_from_remote_pull_conn(tx, r)?;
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
    .map_err(|e| format!("pull meeting_tag apply join: {e}"))?
    .map_err(|e| format!("pull meeting_tag apply: {e}"))?;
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

#[cfg(test)]
mod organisation_reliability_tests {
    use super::*;
    use std::sync::Arc;

    async fn setup(count: usize, joins: usize) -> (libsql::Connection, Arc<crate::db::DbHandle>) {
        let remote = libsql::Builder::new_local(":memory:")
            .build()
            .await
            .unwrap();
        let conn = remote.connect().unwrap();
        conn.execute_batch(super::super::turso_bootstrap::TURSO_SCHEMA)
            .await
            .unwrap();
        for sql in super::super::turso_bootstrap::REMOTE_COLUMN_MIGRATIONS {
            let _ = conn.execute(sql, ()).await;
        }
        super::super::turso_bootstrap::ensure_organisation_change_log(&conn)
            .await
            .unwrap();
        for n in 0..count {
            let id = format!("{n:03}");
            conn.execute(
                "INSERT INTO folder(id,name,user_id,created_at,updated_at,deleted_at,row_version) VALUES (?1,?2,'a',1,100,NULL,1)",
                libsql::params![format!("f-{id}"), format!("Folder {id}")],
            )
            .await
            .unwrap();
            conn.execute(
                "INSERT INTO tag(id,name,color,user_id,created_at,updated_at,deleted_at,row_version) VALUES (?1,?2,NULL,'a',1,100,NULL,1)",
                libsql::params![format!("t-{id}"), format!("Tag {id}")],
            )
            .await
            .unwrap();
            conn.execute(
                "INSERT INTO meeting(id,title,status,created_at,started_at,ended_at,duration_ms,title_regen_after_stop,deleted_at,user_id,updated_at,folder_id,calendar_attendees) VALUES (?1,?2,'done',1,NULL,NULL,NULL,0,NULL,'a',100,?3,NULL)",
                libsql::params![
                    format!("m-{id}"),
                    format!("Synthetic {id}"),
                    format!("f-{id}")
                ],
            )
            .await
            .unwrap();
            if n < joins {
                conn.execute(
                    "INSERT INTO meeting_tag(meeting_id,tag_id,user_id,created_at,updated_at,deleted_at,row_version) VALUES (?1,?2,'a',1,200,NULL,1)",
                    libsql::params![format!("m-{id}"), format!("t-{id}")],
                )
                .await
                .unwrap();
            }
        }
        (
            conn,
            Arc::new(crate::db::DbHandle::open_in_memory().unwrap()),
        )
    }

    fn count(db: &crate::db::DbHandle, table: &str) -> i64 {
        let mut result = 0;
        db.run_pull_apply_transaction(|tx| {
            result = tx.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
            Ok(())
        })
        .unwrap();
        result
    }

    #[tokio::test]
    async fn delayed_organisation_writes_are_discovered_after_consuming_cursor() {
        let (remote, db) = setup(1, 1).await;
        pull_folders(&remote, &db, "a").await.unwrap();
        pull_tags(&remote, &db, "a").await.unwrap();
        pull_meeting_tags(&remote, &db, "a").await.unwrap();
        let folder = crate::sync::FolderPushRow {
            id: "offline-folder".into(),
            name: "Offline".into(),
            user_id: Some("a".into()),
            created_at: 1,
            updated_at: 50,
            deleted_at: None,
            row_version: 1,
        };
        super::super::turso::upsert_folder_remote(&remote, &folder)
            .await
            .unwrap();
        let tag = crate::sync::TagPushRow {
            id: "t-000".into(),
            name: "Changed at the same time".into(),
            color: None,
            user_id: Some("a".into()),
            created_at: 1,
            updated_at: 100,
            deleted_at: None,
            row_version: 2,
        };
        super::super::turso::upsert_tag_remote(&remote, &tag)
            .await
            .unwrap();
        let join = crate::sync::MeetingTagPushRow {
            meeting_id: "m-000".into(),
            tag_id: "t-000".into(),
            user_id: Some("a".into()),
            created_at: 1,
            updated_at: 200,
            deleted_at: Some(200),
            row_version: 2,
        };
        super::super::turso::upsert_meeting_tag_remote(&remote, &join)
            .await
            .unwrap();
        pull_folders(&remote, &db, "a").await.unwrap();
        pull_tags(&remote, &db, "a").await.unwrap();
        pull_meeting_tags(&remote, &db, "a").await.unwrap();
        assert!(db
            .folder_row_for_cloud_push("offline-folder")
            .unwrap()
            .is_some());
        assert_eq!(
            db.tag_row_for_cloud_push("t-000").unwrap().unwrap().name,
            tag.name
        );
        assert!(db.tags_for_meeting("m-000").unwrap().is_empty());
    }

    #[tokio::test]
    async fn colliding_parent_names_preserve_ids_and_allow_later_children() {
        let (remote, db) = setup(3, 3).await;
        remote
            .execute_batch(
                "UPDATE folder SET name='Work' WHERE id IN ('f-000','f-001');
            UPDATE tag SET name='Urgent' WHERE id IN ('t-000','t-001');",
            )
            .await
            .unwrap();
        pull_folders(&remote, &db, "a").await.unwrap();
        pull_tags(&remote, &db, "a").await.unwrap();
        pull_meetings(&remote, &db, "a").await.unwrap();
        pull_meeting_tags(&remote, &db, "a").await.unwrap();
        for table in ["folder", "tag", "meeting", "meeting_tag"] {
            assert_eq!(
                count(&db, table),
                3,
                "{table} retains both IDs and the later child"
            );
        }
        assert_eq!(
            db.meeting_row_for_cloud_push("m-001")
                .unwrap()
                .unwrap()
                .folder_id
                .as_deref(),
            Some("f-001")
        );
        assert_eq!(db.tags_for_meeting("m-001").unwrap()[0].id, "t-001");
    }

    #[tokio::test]
    async fn legacy_remote_rows_backfill_once_and_old_timestamp_cursors_are_not_reused() {
        let remote_db = libsql::Builder::new_local(":memory:")
            .build()
            .await
            .unwrap();
        let remote = remote_db.connect().unwrap();
        remote
            .execute_batch(super::super::turso_bootstrap::TURSO_SCHEMA)
            .await
            .unwrap();
        for sql in super::super::turso_bootstrap::REMOTE_COLUMN_MIGRATIONS {
            let _ = remote.execute(sql, ()).await;
        }
        remote.execute_batch("INSERT INTO folder(id,name,user_id,created_at,updated_at) VALUES ('legacy','Legacy','a',1,50);
            INSERT INTO tag(id,name,user_id,created_at,updated_at) VALUES ('legacy','Legacy','a',1,50);
            INSERT INTO meeting(id,title,status,user_id,created_at,updated_at,folder_id) VALUES ('legacy','Synthetic','done','a',1,50,'legacy');
            INSERT INTO meeting_tag(meeting_id,tag_id,user_id,created_at,updated_at) VALUES ('legacy','legacy','a',1,50);").await.unwrap();
        super::super::turso_bootstrap::ensure_organisation_change_log(&remote)
            .await
            .unwrap();
        let receipts = remote_receipts(&remote).await;
        super::super::turso_bootstrap::ensure_organisation_change_log(&remote)
            .await
            .unwrap();
        assert_eq!(remote_receipts(&remote).await, receipts);
        let db = Arc::new(crate::db::DbHandle::open_in_memory().unwrap());
        for table in ["folder", "tag", "meeting_tag"] {
            db.sync_pull_cursor_ensure_row("a", table).unwrap();
            db.sync_pull_cursor_set_pulled_through(
                "a",
                table,
                9_000_000_000_000,
                "already-consumed",
                1,
            )
            .unwrap();
        }
        pull_folders(&remote, &db, "a").await.unwrap();
        pull_tags(&remote, &db, "a").await.unwrap();
        pull_meeting_tags(&remote, &db, "a").await.unwrap();
        for table in ["folder", "tag", "meeting_tag"] {
            assert_eq!(count(&db, table), 1);
            assert_eq!(
                read_pull_cursor(&db, "a", table).await.unwrap(),
                (9_000_000_000_000, "already-consumed".into())
            );
        }
        assert_eq!(db.tags_for_meeting("legacy").unwrap()[0].id, "legacy");
        // A row arriving later with an older device clock is still a new receipt.
        remote.execute_batch("INSERT INTO folder(id,name,user_id,created_at,updated_at) VALUES ('late','Late','a',1,2);
            INSERT INTO tag(id,name,user_id,created_at,updated_at) VALUES ('late','Late','a',1,2);
            INSERT INTO meeting_tag(meeting_id,tag_id,user_id,created_at,updated_at) VALUES ('legacy','late','a',1,2);").await.unwrap();
        pull_folders(&remote, &db, "a").await.unwrap();
        pull_tags(&remote, &db, "a").await.unwrap();
        pull_meeting_tags(&remote, &db, "a").await.unwrap();
        for table in ["folder", "tag", "meeting_tag"] {
            assert_eq!(count(&db, table), 2);
        }
    }

    async fn remote_receipts(remote: &libsql::Connection) -> Vec<(String, String, i64)> {
        let mut rows = remote
            .query(
                "SELECT table_name,row_id,sequence FROM organisation_change ORDER BY sequence",
                (),
            )
            .await
            .unwrap();
        let mut out = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            out.push((
                row.get(0).unwrap(),
                row.get(1).unwrap(),
                row.get(2).unwrap(),
            ));
        }
        out
    }

    #[tokio::test]
    async fn receipt_and_row_commit_together_and_rejected_writes_cannot_reappear() {
        let (remote, db) = setup(1, 1).await;
        pull_tags(&remote, &db, "a").await.unwrap();
        let before = remote_receipts(&remote).await;
        let mut tag = crate::sync::TagPushRow {
            id: "t-000".into(),
            name: "Changed".into(),
            color: None,
            user_id: Some("a".into()),
            created_at: 1,
            updated_at: 200,
            deleted_at: None,
            row_version: 2,
        };
        remote.execute_batch("CREATE TRIGGER synthetic_receipt_failure BEFORE INSERT ON organisation_change BEGIN SELECT RAISE(ABORT,'synthetic receipt failure'); END;").await.unwrap();
        assert!(super::super::turso::upsert_tag_remote(&remote, &tag)
            .await
            .is_err());
        assert_eq!(remote_receipts(&remote).await, before);
        assert_eq!(
            super::super::turso::fetch_tag_by_id_remote(&remote, "a", "t-000")
                .await
                .unwrap()
                .unwrap()
                .name,
            "Tag 000"
        );
        remote
            .execute_batch("DROP TRIGGER synthetic_receipt_failure")
            .await
            .unwrap();
        super::super::turso::upsert_tag_remote(&remote, &tag)
            .await
            .unwrap();
        pull_tags(&remote, &db, "a").await.unwrap();
        let accepted = remote_receipts(&remote).await;
        tag.updated_at = 50;
        tag.name = "Rejected older edit".into();
        super::super::turso::upsert_tag_remote(&remote, &tag)
            .await
            .unwrap();
        tag.updated_at = 300;
        tag.user_id = Some("b".into());
        super::super::turso::upsert_tag_remote(&remote, &tag)
            .await
            .unwrap();
        assert_eq!(remote_receipts(&remote).await, accepted);
        pull_tags(&remote, &db, "a").await.unwrap();
        assert_eq!(
            db.tag_row_for_cloud_push("t-000").unwrap().unwrap().name,
            "Changed"
        );
        let max = accepted.iter().map(|r| r.2).max().unwrap();
        remote.execute_batch("DELETE FROM meeting_tag; DELETE FROM tag; DELETE FROM folder;
            INSERT INTO tag(id,name,user_id,created_at,updated_at,row_version) VALUES ('recreated','Recreated','a',1,1,1);").await.unwrap();
        assert!(remote_receipts(&remote)
            .await
            .iter()
            .filter(|r| r.0 == "tag")
            .all(|r| r.2 > max));
        pull_tags(&remote, &db, "a").await.unwrap();
        assert!(db.tag_row_for_cloud_push("recreated").unwrap().is_some());
    }

    #[tokio::test]
    async fn conflicting_tag_operations_and_folder_filings_settle_after_retries() {
        let (remote, a) = setup(2, 1).await;
        let b = Arc::new(crate::db::DbHandle::open_in_memory().unwrap());
        for db in [&a, &b] {
            pull_meeting_tags(&remote, db, "a").await.unwrap();
        }
        let removed = crate::sync::MeetingTagPushRow {
            meeting_id: "m-000".into(),
            tag_id: "t-000".into(),
            user_id: Some("a".into()),
            created_at: 1,
            updated_at: 300,
            deleted_at: Some(300),
            row_version: 2,
        };
        let mut attached = removed.clone();
        attached.updated_at = 400;
        attached.deleted_at = None;
        attached.row_version = 3;
        for row in [&attached, &removed, &attached, &removed] {
            super::super::turso::upsert_meeting_tag_remote(&remote, row)
                .await
                .unwrap();
        }
        let mut filed = a.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
        filed.updated_at = Some(400);
        filed.folder_updated_at = Some(400);
        filed.folder_id = Some("f-001".into());
        super::super::turso::upsert_meeting_remote(&remote, &filed)
            .await
            .unwrap();
        filed.updated_at = Some(300);
        filed.folder_updated_at = Some(300);
        filed.folder_id = Some("f-000".into());
        super::super::turso::upsert_meeting_remote(&remote, &filed)
            .await
            .unwrap();
        for db in [&a, &b] {
            pull_meetings(&remote, db, "a").await.unwrap();
            pull_meeting_tags(&remote, db, "a").await.unwrap();
            assert_eq!(
                db.meeting_row_for_cloud_push("m-000")
                    .unwrap()
                    .unwrap()
                    .folder_id
                    .as_deref(),
                Some("f-001")
            );
            assert_eq!(db.tags_for_meeting("m-000").unwrap()[0].id, "t-000");
        }
        let mut tombstone = attached;
        tombstone.updated_at = 500;
        tombstone.deleted_at = Some(500);
        super::super::turso::upsert_meeting_tag_remote(&remote, &tombstone)
            .await
            .unwrap();
        for db in [&a, &b] {
            pull_meeting_tags(&remote, db, "a").await.unwrap();
            assert!(db.tags_for_meeting("m-000").unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn delayed_filing_and_unfiling_preserve_newer_metadata_and_are_discovered() {
        let (remote, a) = setup(2, 0).await;
        let b = Arc::new(crate::db::DbHandle::open_in_memory().unwrap());
        pull_meetings(&remote, &a, "a").await.unwrap();
        let mut metadata = a.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
        metadata.updated_at = Some(900);
        metadata.folder_updated_at = Some(100);
        metadata.title = Some("New title".into());
        metadata.calendar_attendees = Some("[\"Synthetic invitee\"]".into());
        metadata.duration_ms = Some(12345);
        super::super::turso::upsert_meeting_remote(&remote, &metadata)
            .await
            .unwrap();
        remote.execute("UPDATE meeting SET origin_device_id='server-device',row_version=77,declared_language='en',detected_language='en' WHERE id='m-000'",()).await.unwrap();
        for db in [&a, &b] {
            pull_meetings(&remote, db, "a").await.unwrap();
        }
        let mut filing = metadata.clone();
        filing.updated_at = Some(300);
        filing.folder_updated_at = Some(300);
        filing.folder_id = Some("f-001".into());
        filing.title = Some("Old title".into());
        filing.calendar_attendees = None;
        filing.duration_ms = Some(1);
        super::super::turso::upsert_meeting_remote(&remote, &filing)
            .await
            .unwrap();
        // A newer metadata clock cannot impersonate a new filing.
        metadata.updated_at = Some(1000);
        metadata.title = Some("Newest title".into());
        super::super::turso::upsert_meeting_remote(&remote, &metadata)
            .await
            .unwrap();
        for db in [&a, &b] {
            pull_meetings(&remote, db, "a").await.unwrap();
            let row = db.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
            assert_eq!(row.folder_id.as_deref(), Some("f-001"));
            assert_eq!(row.folder_updated_at, Some(300));
            assert_eq!(row.title.as_deref(), Some("Newest title"));
            assert_eq!(row.calendar_attendees, metadata.calendar_attendees);
            assert_eq!(row.duration_ms, Some(12345));
        }
        // This unfile arrives behind both consumed general meeting cursors.
        filing.updated_at = Some(400);
        filing.folder_updated_at = Some(400);
        filing.folder_id = None;
        super::super::turso::upsert_meeting_remote(&remote, &filing)
            .await
            .unwrap();
        for db in [&a, &b] {
            pull_meetings(&remote, db, "a").await.unwrap();
            let row = db.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
            assert_eq!(row.folder_id, None);
            assert_eq!(row.folder_updated_at, Some(400));
            assert_eq!(row.updated_at, Some(1000));
            assert_eq!(row.title.as_deref(), Some("Newest title"));
        }
        let mut raw=remote.query("SELECT origin_device_id,row_version,declared_language,detected_language FROM meeting WHERE id='m-000'",()).await.unwrap();
        let row = raw.next().await.unwrap().unwrap();
        assert_eq!(row.get::<String>(0).unwrap(), "server-device");
        assert_eq!(row.get::<i64>(1).unwrap(), 77);
        assert_eq!(row.get::<String>(2).unwrap(), "en");
        assert_eq!(row.get::<String>(3).unwrap(), "en");
        let mut foreign = metadata;
        foreign.user_id = Some("b".into());
        foreign.updated_at = Some(9000);
        foreign.folder_updated_at = Some(9000);
        super::super::turso::upsert_meeting_remote(&remote, &foreign)
            .await
            .unwrap();
        assert_eq!(
            super::super::turso::fetch_meeting_by_id_remote(&remote, "a", "m-000")
                .await
                .unwrap()
                .unwrap()
                .folder_id,
            None
        );
    }

    #[tokio::test]
    async fn equal_clock_opposite_filings_choose_one_answer_in_either_upload_order() {
        for reverse in [false, true] {
            let (remote, db) = setup(2, 0).await;
            pull_meetings(&remote, &db, "a").await.unwrap();
            let mut first = db.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
            first.updated_at = Some(300);
            first.folder_updated_at = Some(300);
            first.folder_id = Some("f-001".into());
            let mut second = first.clone();
            second.folder_id = None;
            let pair = if reverse {
                [&second, &first]
            } else {
                [&first, &second]
            };
            for row in pair.into_iter().cycle().take(4) {
                super::super::turso::upsert_meeting_remote(&remote, row)
                    .await
                    .unwrap();
            }
            pull_meetings(&remote, &db, "a").await.unwrap();
            assert_eq!(
                db.meeting_row_for_cloud_push("m-000")
                    .unwrap()
                    .unwrap()
                    .folder_id,
                None
            );
        }
    }

    #[tokio::test]
    async fn legacy_meeting_replace_receives_a_new_filing_receipt() {
        let (remote, db) = setup(2, 0).await;
        pull_meetings(&remote, &db, "a").await.unwrap();
        let before = remote_receipts(&remote).await;
        remote.execute("INSERT OR REPLACE INTO meeting(id,title,status,created_at,user_id,updated_at,folder_id) VALUES ('m-000','Synthetic legacy client','done',1,'a',50,'f-001')",()).await.unwrap();
        let after = remote_receipts(&remote).await;
        let old = before
            .iter()
            .find(|r| r.0 == "meeting" && r.1 == "m-000")
            .unwrap()
            .2;
        let new = after
            .iter()
            .find(|r| r.0 == "meeting" && r.1 == "m-000")
            .unwrap()
            .2;
        assert!(new > old);
        assert_eq!(after.len(), before.len());
    }

    #[tokio::test]
    async fn real_local_filing_and_folder_deletion_do_not_promote_stale_metadata() {
        let (remote, a) = setup(2, 0).await;
        let b = Arc::new(crate::db::DbHandle::open_in_memory().unwrap());
        for db in [&a, &b] {
            pull_meetings(&remote, db, "a").await.unwrap();
        }
        let mut metadata = a.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
        metadata.updated_at = Some(300);
        metadata.title = Some("New remote title".into());
        metadata.calendar_attendees = Some("[\"Synthetic invitee\"]".into());
        metadata.duration_ms = Some(23456);
        super::super::turso::upsert_meeting_remote(&remote, &metadata)
            .await
            .unwrap();
        for db in [&a, &b] {
            db.stamp_cloud_actor_user_id_if_missing("a").unwrap();
        }
        a.set_meeting_folder("m-000", Some("f-001")).unwrap();
        let filed = a.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
        super::super::turso::upsert_meeting_remote(&remote, &filed)
            .await
            .unwrap();
        let result = super::super::turso::fetch_meeting_by_id_remote(&remote, "a", "m-000")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            result.title, metadata.title,
            "a filing does not acquire authority over its stale title"
        );
        assert_eq!(result.calendar_attendees, metadata.calendar_attendees);
        assert_eq!(result.duration_ms, metadata.duration_ms);
        assert_eq!(result.folder_id.as_deref(), Some("f-001"));
        assert_eq!(result.updated_at, Some(300));
        b.delete_folder("f-000", filed.folder_updated_at.unwrap() + 1)
            .unwrap();
        let unfiled = b.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
        super::super::turso::upsert_meeting_remote(&remote, &unfiled)
            .await
            .unwrap();
        for db in [&a, &b] {
            pull_meetings(&remote, db, "a").await.unwrap();
            let row = db.meeting_row_for_cloud_push("m-000").unwrap().unwrap();
            assert_eq!(row.title, metadata.title);
            assert_eq!(row.calendar_attendees, metadata.calendar_attendees);
            assert_eq!(row.duration_ms, metadata.duration_ms);
            assert_eq!(row.folder_id, None);
            assert_eq!(row.updated_at, Some(300));
        }
    }

    #[tokio::test]
    async fn actual_calendar_backfill_and_late_meeting_are_discovered_without_new_edit_clocks() {
        let (remote, a) = setup(0, 0).await;
        let b = Arc::new(crate::db::DbHandle::open_in_memory().unwrap());
        remote.execute("INSERT INTO meeting(id,title,status,user_id,created_at,updated_at) VALUES ('calendar','Original','done','a',1,100)",()).await.unwrap();
        for db in [&a, &b] {
            pull_meetings(&remote, db, "a").await.unwrap();
        }
        a.run_pull_apply_transaction(|tx| { tx.execute("UPDATE meeting SET calendar_attendees='[\"Synthetic invitee\"]' WHERE id='calendar'",[])?; Ok(()) }).unwrap();
        a.stamp_cloud_actor_user_id_if_missing("a").unwrap();
        let backfill = a.meeting_row_for_cloud_push("calendar").unwrap().unwrap();
        assert_eq!(backfill.updated_at, Some(100));
        assert_eq!(backfill.folder_updated_at, None);
        super::super::turso::upsert_meeting_remote(&remote, &backfill)
            .await
            .unwrap();
        pull_meetings(&remote, &b, "a").await.unwrap();
        assert_eq!(
            b.meeting_row_for_cloud_push("calendar")
                .unwrap()
                .unwrap()
                .calendar_attendees,
            backfill.calendar_attendees
        );
        let mut late = backfill.clone();
        late.id = "older-offline-calendar".into();
        late.updated_at = Some(50);
        super::super::turso::upsert_meeting_remote(&remote, &late)
            .await
            .unwrap();
        pull_meetings(&remote, &b, "a").await.unwrap();
        assert!(b
            .meeting_row_for_cloud_push("older-offline-calendar")
            .unwrap()
            .is_some());
        let mut newer = backfill.clone();
        newer.updated_at = Some(300);
        newer.title = Some("Newer title".into());
        newer.calendar_attendees = Some("[\"Newer synthetic invitee\"]".into());
        newer.duration_ms = Some(34567);
        super::super::turso::upsert_meeting_remote(&remote, &newer)
            .await
            .unwrap();
        super::super::turso::upsert_meeting_remote(&remote, &backfill)
            .await
            .unwrap();
        pull_meetings(&remote, &b, "a").await.unwrap();
        let result = b.meeting_row_for_cloud_push("calendar").unwrap().unwrap();
        assert_eq!(result.title, newer.title);
        assert_eq!(result.calendar_attendees, newer.calendar_attendees);
        assert_eq!(result.duration_ms, newer.duration_ms);
        assert_eq!(result.updated_at, Some(300));
    }

    #[tokio::test]
    async fn organisation_pages_with_tied_timestamps_are_consumed_once() {
        let (remote, db) = setup(205, 205).await;
        remote
            .execute(
                "INSERT INTO folder(id,name,user_id,created_at,updated_at,deleted_at,row_version) VALUES ('foreign','Foreign','b',1,100,NULL,1)",
                (),
            )
            .await
            .unwrap();
        remote
            .execute(
                "INSERT INTO tag(id,name,color,user_id,created_at,updated_at,deleted_at,row_version) VALUES ('foreign','Foreign',NULL,'b',1,100,NULL,1)",
                (),
            )
            .await
            .unwrap();
        remote.execute("INSERT INTO meeting(id,title,status,created_at,started_at,ended_at,duration_ms,title_regen_after_stop,deleted_at,user_id,updated_at,folder_id,calendar_attendees) VALUES ('foreign','Foreign','done',1,NULL,NULL,NULL,0,NULL,'b',100,NULL,NULL)",()).await.unwrap();
        remote
            .execute(
                "INSERT INTO meeting_tag(meeting_id,tag_id,user_id,created_at,updated_at,deleted_at,row_version) VALUES ('foreign','foreign','b',1,200,NULL,1)",
                (),
            )
            .await
            .unwrap();
        for expected in [100, 200, 205, 205] {
            pull_folders(&remote, &db, "a").await.unwrap();
            pull_tags(&remote, &db, "a").await.unwrap();
            pull_meetings(&remote, &db, "a").await.unwrap();
            pull_meeting_tags(&remote, &db, "a").await.unwrap();
            for table in ["folder", "tag", "meeting", "meeting_tag"] {
                assert_eq!(
                    count(&db, table),
                    expected,
                    "{table} must retain the full boundary tie"
                );
            }
        }
        assert_eq!(
            read_pull_cursor(&db, "a", "folder:remote-sequence-v1")
                .await
                .unwrap(),
            (817, "f-204".into())
        );
        assert_eq!(
            read_pull_cursor(&db, "a", "meeting_tag:remote-sequence-v1")
                .await
                .unwrap(),
            (820, "m-204|t-204".into())
        );
    }

    #[tokio::test]
    async fn page_two_parents_are_hydrated_before_the_join_cursor_advances() {
        let (remote, db) = setup(205, 0).await;
        remote
            .execute(
                "INSERT INTO meeting_tag(meeting_id,tag_id,user_id,created_at,updated_at,deleted_at,row_version) VALUES ('m-204','t-204','a',1,200,NULL,1)",
                (),
            )
            .await
            .unwrap();
        pull_folders(&remote, &db, "a").await.unwrap();
        pull_tags(&remote, &db, "a").await.unwrap();
        pull_meetings(&remote, &db, "a").await.unwrap();
        assert_eq!(count(&db, "meeting"), 100);
        pull_meeting_tags(&remote, &db, "a").await.unwrap();
        assert_eq!(count(&db, "meeting"), 101);
        assert_eq!(count(&db, "tag"), 101);
        assert_eq!(count(&db, "folder"), 101);
        assert_eq!(count(&db, "meeting_tag"), 1);
        assert_eq!(db.tags_for_meeting("m-204").unwrap()[0].id, "t-204");
        assert_eq!(
            db.meeting_row_for_cloud_push("m-204")
                .unwrap()
                .unwrap()
                .folder_id
                .as_deref(),
            Some("f-204")
        );
    }

    #[tokio::test]
    async fn failed_parent_pulls_leave_child_cursors_retryable() {
        let (remote, db) = setup(1, 1).await;
        remote
            .execute_batch("ALTER TABLE folder RENAME TO unavailable_folder")
            .await
            .unwrap();
        assert!(pull_meetings(&remote, &db, "a").await.is_err());
        assert_eq!(
            read_pull_cursor(&db, "a", "meeting").await.unwrap(),
            (0, String::new())
        );
        assert_eq!(count(&db, "meeting"), 0);
        remote
            .execute_batch("ALTER TABLE unavailable_folder RENAME TO folder")
            .await
            .unwrap();
        pull_meetings(&remote, &db, "a").await.unwrap();
        remote
            .execute_batch("ALTER TABLE tag RENAME TO unavailable_tag")
            .await
            .unwrap();
        assert!(pull_tags(&remote, &db, "a").await.is_err());
        assert!(pull_meeting_tags(&remote, &db, "a").await.is_err());
        assert_eq!(
            read_pull_cursor(&db, "a", "meeting_tag:remote-sequence-v1")
                .await
                .unwrap(),
            (0, String::new())
        );
        assert_eq!(count(&db, "meeting_tag"), 0);
        remote
            .execute_batch("ALTER TABLE unavailable_tag RENAME TO tag")
            .await
            .unwrap();
        pull_meeting_tags(&remote, &db, "a").await.unwrap();
        assert_eq!(db.tags_for_meeting("m-000").unwrap()[0].id, "t-000");
    }

    #[tokio::test]
    async fn an_explicit_local_purge_is_not_hydrated_or_resurrected() {
        let (remote, db) = setup(1, 1).await;
        db.run_pull_apply_transaction(|tx| {
            tx.execute(
                "INSERT INTO locally_purged_meeting(id,purged_at) VALUES ('m-000',1)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        remote
            .execute_batch("DROP TABLE folder; DROP TABLE tag;")
            .await
            .unwrap();
        pull_meetings(&remote, &db, "a").await.unwrap();
        pull_meeting_tags(&remote, &db, "a").await.unwrap();
        assert_eq!(count(&db, "meeting"), 0);
        assert_eq!(count(&db, "meeting_tag"), 0);
        assert_eq!(
            read_pull_cursor(&db, "a", "meeting_tag:remote-sequence-v1")
                .await
                .unwrap(),
            (4, "m-000|t-000".into())
        );
    }
}
