//! Background push tick (brief 0014 §D.5 v2 — event-driven).
//!
//! When `LUMEN_CLOUD_SYNC_URL` is non-empty, the worker waits on
//! [`super::notifier::notified`]; every local write that lands in `sync_state` pulses the
//! notifier from [`crate::db::DbHandle::sync_enqueue_row_push_conn`]. After a pulse the worker
//! sleeps a short debounce window (1.5 s idle, 60 s while a meeting is recording) and then runs
//! one [`run_cloud_sync_tick`]. A long idle interval (15 min) is the safety net that picks up
//! cross-device changes when nothing local has happened.
//!
//! Each tick: optional Supabase JWT refresh → Turso ping → up to [`max_push_rounds_per_tick`]
//! claim/push rounds of [`PUSH_BATCH_SIZE`] rows in dependency order
//! (`meeting` → `device` → `user_preferences` → `voice_profile` → `voice_embedding` → `voice_profile_identifier` →
//! `recording` → `transcript_document` → `summary` →
//! `summary_section` → `summary_action_item` → `summary_timestamp` → `private_note`) →
//! [`super::pull_tick::pull_once_after_ping`].
//!
//! [`flush_with_deadline`] is what `main.rs` calls during shutdown so a user who quits right
//! after a meeting still gets the recording uploaded (best-effort, bounded by the deadline).

use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU8, Ordering},
        Mutex as StdMutex, OnceLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use tokio::sync::Mutex;
use tokio::time::timeout;

const PING_UNKNOWN: u8 = 0;
const PING_OK: u8 = 1;
const PING_FAIL: u8 = 2;

static LAST_REMOTE_PING_OUTCOME: AtomicU8 = AtomicU8::new(PING_UNKNOWN);
static WARNED_MISSING_AUTH_TOKEN: AtomicBool = AtomicBool::new(false);
static CLOUD_SYNC_TICK_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_TURSO_PING_DIAGNOSTIC: OnceLock<StdMutex<Option<String>>> = OnceLock::new();

fn last_turso_ping_diagnostic_mtx() -> &'static StdMutex<Option<String>> {
    LAST_TURSO_PING_DIAGNOSTIC.get_or_init(|| StdMutex::new(None))
}

/// User-safe detail when the last Turso ping failed or credentials were missing (no secrets).
pub fn last_turso_ping_diagnostic() -> Option<String> {
    last_turso_ping_diagnostic_mtx()
        .lock()
        .ok()
        .and_then(|g| g.clone())
}

fn set_last_turso_ping_diagnostic(msg: Option<&str>) {
    let val = msg.map(|s| {
        let mut it = s.chars();
        let head: String = it.by_ref().take(380).collect();
        if it.next().is_none() {
            head
        } else {
            format!("{head}…")
        }
    });
    if let Ok(mut g) = last_turso_ping_diagnostic_mtx().lock() {
        *g = val;
    }
}

/// `(end_unix_ms, duration_ms)` from the last completed [`run_cloud_sync_tick`] (any outcome).
static LAST_SYNC_TICK_SUMMARY: OnceLock<StdMutex<Option<(i64, u32)>>> = OnceLock::new();

fn last_sync_tick_summary_mtx() -> &'static StdMutex<Option<(i64, u32)>> {
    LAST_SYNC_TICK_SUMMARY.get_or_init(|| StdMutex::new(None))
}

fn unix_ms_wall_clock() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i128::from(i64::MAX) as u128) as i64)
        .unwrap_or(0)
}

fn record_sync_tick_finished(start: Instant) {
    let end = unix_ms_wall_clock();
    let dur_ms =
        u32::try_from(start.elapsed().as_millis().min(u128::from(u32::MAX))).unwrap_or(u32::MAX);
    if let Ok(mut g) = last_sync_tick_summary_mtx().lock() {
        *g = Some((end, dur_ms));
    }
}

/// Wall-clock ms (Unix) when the last cloud sync tick finished, if any tick has completed.
pub fn last_sync_tick_completed_at_unix_ms() -> Option<i64> {
    last_sync_tick_summary_mtx()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|(t, _)| *t))
}

/// How long the last tick took (ping + push rounds + pull), milliseconds.
pub fn last_sync_tick_duration_ms() -> Option<u32> {
    last_sync_tick_summary_mtx()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|(_, d)| *d))
}

struct SyncTickFinishedRecorder(Instant);

impl Drop for SyncTickFinishedRecorder {
    fn drop(&mut self) {
        record_sync_tick_finished(self.0);
    }
}

struct CloudSyncTickActiveGuard;

impl Drop for CloudSyncTickActiveGuard {
    fn drop(&mut self) {
        CLOUD_SYNC_TICK_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// True while [`run_cloud_sync_tick`] holds the tick mutex (ping, push, pull). Diagnostics / UI use
/// this because `sync_state.in_flight` is usually zero between fast claims and remote upserts.
pub fn cloud_sync_tick_active() -> bool {
    CLOUD_SYNC_TICK_ACTIVE.load(Ordering::SeqCst)
}

/// Serializes [`run_cloud_sync_tick`] so the background interval, `trigger_cloud_sync_now`, and
/// overlapping `online` handlers never run two ticks against the same DB concurrently.
fn cloud_sync_tick_mutex() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Set false after the worker's first successful remote ping so boot pulls remote state before push.
static BOOT_PULL_BEFORE_PUSH: AtomicBool = AtomicBool::new(true);

/// Latest Turso ping outcome for diagnostics (`None` if ping never ran with full credentials).
pub fn last_remote_ping_succeeded() -> Option<bool> {
    match LAST_REMOTE_PING_OUTCOME.load(Ordering::SeqCst) {
        PING_OK => Some(true),
        PING_FAIL => Some(false),
        _ => None,
    }
}

fn record_remote_ping_outcome(ok: bool) {
    LAST_REMOTE_PING_OUTCOME.store(if ok { PING_OK } else { PING_FAIL }, Ordering::SeqCst);
}

/// Rows claimed per push round. Larger batches reduce per-row overhead; we still upload one
/// libsql statement per row (the API does not expose multi-row UPSERT), but fewer
/// transactions on the local SQLite mutex keeps the live recording path responsive.
const PUSH_BATCH_SIZE: usize = 50;

/// Debounce window after a `pulse_local_change` before the worker runs a tick. Short enough to
/// feel instant ("I just hit Save"); long enough to coalesce streaming transcript updates into
/// fewer `transcript_document` pushes.
const DEBOUNCE_IDLE_MS: u64 = 1_500;

/// Longer debounce while a meeting is recording. Live transcription updates the meeting's
/// `transcript_document` snapshot periodically; pushing on every small change would burn Turso
/// writes and contend with the audio thread on the SQLite mutex.
const DEBOUNCE_RECORDING_MS: u64 = 60_000;

/// Cross-device safety-net interval. When no local writes have happened we still wake every
/// fifteen minutes to pull remote changes (e.g. edits on the user's other machine). The 120 s
/// poll the legacy worker used was excessive for an event-driven design.
const IDLE_INTERVAL_SECS: u64 = 900;

/// Short retry interval used after a tick that left work undone — i.e. the ping or push
/// failed but pending rows remain. Avoids waiting the full idle interval after a transient
/// problem (auth not yet restored, Wi-Fi blip, Turso 5xx). Capped low because each tick is
/// cheap when there's no work.
const RETRY_INTERVAL_SECS: u64 = 30;

/// Whole-tick safety-net ceiling. Even with per-call libsql timeouts (10 s each), a slow
/// network plus a couple of hundred queued rows could exceed normal patience. Anything longer
/// than this and we abort the tick, mark `NeedsRetry`, and pick up next interval — far better
/// than a wedged worker silently never progressing.
/// Whole-tick safety net (audit F9). Per-operation timeouts in `turso` should fire first.
const TICK_TIMEOUT_BASE_SECS: u64 = 180;
const TICK_TIMEOUT_MAX_SECS: u64 = 600;
const TICK_TIMEOUT_PER_PENDING_SECS: u64 = 2;

/// Skip pull phases while the push queue is deep so a tick spends its budget uploading.
const DEFER_PULL_QUEUE_DEPTH: i64 = 30;

const MAX_PUSH_ROUNDS_ENV: &str = "LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS";
const DEFAULT_MAX_PUSH_ROUNDS: u32 = 40;
const ABS_MAX_PUSH_ROUNDS_CAP: u32 = 200;

/// Persisted in local `app_meta` so "last synced" survives app restarts.
pub(crate) const APP_META_CLOUD_SYNC_LAST_SUCCESS_MS: &str = "cloud_sync_last_success_unix_ms";

/// Wall-clock Unix ms of the most recent successful Turso ping + push tick (any rows or none).
/// `0` until the first successful round-trip in this process.
static LAST_SUCCESSFUL_SYNC_UNIX_MS: AtomicI64 = AtomicI64::new(0);
static LAST_PULLED_AT_UNIX_MS: AtomicI64 = AtomicI64::new(0);

fn cloud_sync_paused_from_settings() -> bool {
    crate::ipc::settings::load_settings_from_disk().cloud_sync_paused
}

/// Stable device id for the Postgres-plane shadow write (LUM-0033 dual-write);
/// falls back to a constant so the shadow push never blocks on it.
async fn device_id_for_shadow(db: &std::sync::Arc<crate::db::DbHandle>) -> String {
    let dbc = db.clone();
    tokio::task::spawn_blocking(move || dbc.install_device_id())
        .await
        .ok()
        .and_then(|r| r.ok())
        .flatten()
        .unwrap_or_else(|| "desktop-unknown".to_string())
}

fn record_successful_sync(db: &crate::db::DbHandle) {
    let now = unix_ms_wall_clock();
    LAST_SUCCESSFUL_SYNC_UNIX_MS.store(now, Ordering::SeqCst);
    if let Err(e) = db.set_app_meta_i64(APP_META_CLOUD_SYNC_LAST_SUCCESS_MS, now) {
        log::warn!("persist cloud sync last-success timestamp: {e}");
    }
}

/// Loads the persisted last-success timestamp from local `app_meta` into the in-memory cache.
pub fn hydrate_last_successful_sync_from_db(db: &crate::db::DbHandle) {
    match db.app_meta_i64(APP_META_CLOUD_SYNC_LAST_SUCCESS_MS) {
        Ok(Some(ts)) if ts > 0 => {
            LAST_SUCCESSFUL_SYNC_UNIX_MS.store(ts, Ordering::SeqCst);
        }
        Ok(_) => {}
        Err(e) => log::warn!("read cloud sync last-success timestamp: {e}"),
    }
}

/// Wall-clock Unix ms of the most recent successful sync round-trip (push + pull). `None` if
/// the process has not yet seen a successful tick.
pub fn last_successful_sync_at_unix_ms() -> Option<i64> {
    match LAST_SUCCESSFUL_SYNC_UNIX_MS.load(Ordering::SeqCst) {
        0 => None,
        n => Some(n),
    }
}

pub fn last_pulled_at_unix_ms() -> Option<i64> {
    match LAST_PULLED_AT_UNIX_MS.load(Ordering::SeqCst) {
        0 => None,
        n => Some(n),
    }
}

fn record_pulled_now() {
    LAST_PULLED_AT_UNIX_MS.store(unix_ms_wall_clock(), Ordering::SeqCst);
}

fn parse_max_push_rounds_env_value(s: &str) -> Option<u32> {
    if s.is_empty() {
        return None;
    }
    s.parse::<u32>().ok()
}

fn clamp_push_rounds(n: u32) -> u32 {
    n.clamp(1, ABS_MAX_PUSH_ROUNDS_CAP)
}

/// Scale the whole-tick ceiling with queue depth so large backlogs can drain without aborting
/// mid-batch (each row is a sequential remote upsert).
fn tick_timeout_for_pending(pending: i64) -> u64 {
    let extra = pending.max(0) as u64 * TICK_TIMEOUT_PER_PENDING_SECS;
    (TICK_TIMEOUT_BASE_SECS + extra).clamp(TICK_TIMEOUT_BASE_SECS, TICK_TIMEOUT_MAX_SECS)
}

/// How many `sync_claim_pending_push_batch` iterations to run after a successful ping, per tick.
/// Set `LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS` (default **40**, clamped **1..=200**). Higher drains the
/// queue faster but each tick takes longer.
#[must_use]
pub fn max_push_rounds_per_tick() -> u32 {
    std::env::var(MAX_PUSH_ROUNDS_ENV)
        .ok()
        .and_then(|v| parse_max_push_rounds_env_value(v.trim()))
        .map(clamp_push_rounds)
        .unwrap_or(DEFAULT_MAX_PUSH_ROUNDS)
}

/// Non-empty `LUMEN_CLOUD_SYNC_URL` opts into the background sync loop.
pub fn should_spawn_background_worker() -> bool {
    std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

/// URL set without auth token — used for diagnostics only.
pub fn cloud_sync_url_configured_without_token() -> bool {
    let url_ok = std::env::var("LUMEN_CLOUD_SYNC_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !url_ok {
        return false;
    }
    let env_tok = std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let from_supabase = crate::sync::supabase_auth::has_usable_access_token()
        || crate::sync::supabase_auth::has_persisted_refresh_token();
    !(env_tok || from_supabase)
}

fn clip_push_error_message(msg: &str) -> String {
    const MAX_CHARS: usize = 400;
    let redacted = crate::sync::pull_tick::redact_pii(msg);
    let mut it = redacted.chars();
    let head: String = it.by_ref().take(MAX_CHARS).collect();
    if it.next().is_none() {
        head
    } else {
        format!("{head}…")
    }
}

/// `true` when the remote rejected an upsert because a referenced parent row
/// is missing. Hrana surfaces this as
/// `SQLite error: FOREIGN KEY constraint failed` inside the error string;
/// matching on the substring lets the push tick re-enqueue the parent so the
/// next tick brings the relationship into sync instead of looping on the
/// same FK error every time.
fn is_foreign_key_error(err: &str) -> bool {
    err.contains("FOREIGN KEY")
}

/// Extracts the missing table name from a Hrana / SQLite "no such table" error.
pub(crate) fn extract_missing_table_from_error(err: &str) -> Option<String> {
    let needle = "no such table: ";
    let start = err.find(needle)? + needle.len();
    let tail = &err[start..];
    let end = tail
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .unwrap_or(tail.len());
    let raw = &tail[..end];
    let name = raw.rsplit('.').next().unwrap_or(raw); // strip `main.`
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Try to auto-heal a remote "no such table" error by dropping orphan
/// triggers / views / indexes that reference the dropped table (legacy
/// transcript_segment / speaker / speaker_embedding from brief 0015 phase 5
/// — official cleanup in `docs/sql/turso-cleanup-0015.sql` removed the
/// tables but some users have leftover triggers from older builds that
/// still fire and fail).
///
/// Sets a sticky user-facing diagnostic via `set_last_turso_ping_diagnostic`
/// whether or not the heal applies, so the user can see why their queue
/// was stuck and what was fixed.
async fn try_auto_heal_remote_schema(
    remote_conn: &libsql::Connection,
    err: &str,
    upsert_label: &str,
) -> bool {
    let Some(missing_table) = extract_missing_table_from_error(err) else {
        return false;
    };
    if !super::turso::LEGACY_DROPPED_REMOTE_TABLES.contains(&missing_table.as_str()) {
        super::turso_bootstrap::invalidate_schema_cache();
        match super::turso_bootstrap::ensure_schema().await {
            Ok(()) => {
                log::info!(
                    "cloud sync: applied remote schema DDL after missing `{missing_table}` on {upsert_label}"
                );
                set_last_turso_ping_diagnostic(None);
                return true;
            }
            Err(e) => {
                set_last_turso_ping_diagnostic(Some(&format!(
                    "Remote schema is missing table `{missing_table}` (surfaced on {upsert_label}) \
                     and automatic bootstrap failed: {e}. Restart Lumen after updating, or apply \
                     docs/sql/turso-baseline-schema.sql in the Turso console."
                )));
                return false;
            }
        }
    }
    match super::turso::heal_remote_orphans_for_dropped_table(remote_conn, &missing_table).await {
        Ok(result) => {
            let outcome = summarize_auto_heal_outcome(&missing_table, upsert_label, &result);
            if !outcome.log_dropped.is_empty() {
                log::warn!(
                    "[cloud-sync] auto-healed {upsert_label}: dropped orphan remote objects ({}) that referenced missing legacy table '{missing_table}'",
                    outcome.log_dropped
                );
            }
            if !outcome.log_stuck.is_empty() {
                log::warn!(
                    "[cloud-sync] {upsert_label}: still stuck on {} after auto-heal",
                    outcome.log_stuck
                );
            }
            set_last_turso_ping_diagnostic(Some(&outcome.diagnostic));
            outcome.recoverable
        }
        Err(e) => {
            log::warn!("[cloud-sync] auto-heal introspection failed: {e}");
            set_last_turso_ping_diagnostic(Some(&format!(
                "Could not auto-heal Turso schema for missing `{missing_table}` (\
                 introspection error: {e})."
            )));
            false
        }
    }
}

/// Output of [`summarize_auto_heal_outcome`]: the diagnostic to surface to the
/// user, optional log fragments for `dropped` / `stuck` lists, and whether the
/// caller should treat the push as recoverable (retry now) or still-stuck
/// (leave in `pending_push` for the next tick once the operator fixes things).
#[derive(Debug, PartialEq, Eq)]
struct AutoHealOutcome {
    /// The user-facing diagnostic string. `set_last_turso_ping_diagnostic` is
    /// called with this exact text.
    diagnostic: String,
    /// Empty if nothing was dropped; otherwise the comma-joined dropped list
    /// the caller logs at `warn`.
    log_dropped: String,
    /// Empty if nothing was stuck; otherwise the comma-joined stuck list the
    /// caller logs at `warn`.
    log_stuck: String,
    /// `true` only when the heal fully resolved the missing-table reference
    /// (we dropped objects and nothing was stuck). When `false`, the caller
    /// keeps the row in `pending_push` so retrying with the same broken
    /// schema doesn't burn cycles.
    recoverable: bool,
}

/// Pure summary of the auto-heal pass — extracted so we can unit-test every
/// branch (dropped-only, stuck-only, partial, empty) without a libsql conn.
/// The actual side effects (logging, surfacing the diagnostic) happen in the
/// caller.
fn summarize_auto_heal_outcome(
    missing_table: &str,
    upsert_label: &str,
    result: &super::turso::OrphanScanResult,
) -> AutoHealOutcome {
    let any_dropped = !result.dropped.is_empty();
    let any_stuck = !result.stuck_references.is_empty();
    let dropped_summary = result.dropped.join(", ");
    let stuck_summary = result.stuck_references.join(", ");
    match (any_dropped, any_stuck) {
        (true, true) => AutoHealOutcome {
            diagnostic: format!(
                "Auto-healed part of the Turso schema: dropped {dropped_summary} that \
                 referenced legacy `{missing_table}` (removed in brief 0015 phase 5). \
                 Still stuck: {stuck_summary} — these cannot be auto-dropped without \
                 losing data. Recreate them per `docs/sql/turso-baseline-schema.sql`, \
                 or run the flush + baseline recipe in \
                 `docs/sql/turso-flush-replicated-tables.sql` (cloud-destructive, \
                 local-safe — next sync re-pushes from this device)."
            ),
            log_dropped: dropped_summary,
            log_stuck: stuck_summary,
            recoverable: false,
        },
        (true, false) => AutoHealOutcome {
            diagnostic: format!(
                "Auto-healed Turso schema: dropped {dropped_summary} that referenced \
                 the legacy `{missing_table}` table (removed in brief 0015 phase 5). \
                 Sync will retry on the next tick."
            ),
            log_dropped: dropped_summary,
            log_stuck: String::new(),
            recoverable: true,
        },
        (false, true) => AutoHealOutcome {
            diagnostic: format!(
                "Remote rejected {upsert_label}: missing table `{missing_table}` is \
                 still referenced by {stuck_summary} — these cannot be auto-dropped \
                 without losing data. Recreate them per \
                 `docs/sql/turso-baseline-schema.sql`, or run the flush + baseline \
                 recipe in `docs/sql/turso-flush-replicated-tables.sql` \
                 (cloud-destructive, local-safe — next sync re-pushes from this device)."
            ),
            log_dropped: String::new(),
            log_stuck: stuck_summary,
            recoverable: false,
        },
        (false, false) => AutoHealOutcome {
            // Nothing in sqlite_master mentions the missing table, yet the push
            // fails with `no such table`. Most likely a libsql server-side
            // schema cache that hasn't refreshed after an ad-hoc cleanup;
            // secondarily, a NULL-`sql` schema row that LIKE cannot match.
            // Direct the user at the canonical remedy rather than guessing.
            diagnostic: format!(
                "Remote rejected {upsert_label}: missing table `{missing_table}`, but \
                 no remaining object in `sqlite_master` mentions it. Restart Lumen to \
                 clear any client-side schema cache; if that doesn't help, apply \
                 `docs/sql/turso-baseline-schema.sql` to refresh the remote schema."
            ),
            log_dropped: String::new(),
            log_stuck: String::new(),
            recoverable: false,
        },
    }
}

/// Re-enqueues a parent row whose child push just failed with an FK error
/// (or whose sibling parent failed in this batch). Idempotent: if the row is
/// already `pending_push`, this just touches it; if it's `in_flight` (mid
/// retry from this very batch) `sync_enqueue_row_push_conn`'s IIF leaves it
/// alone so we don't fight the in-flight handler.
async fn reenqueue_parent_for_retry(
    db: &std::sync::Arc<crate::db::DbHandle>,
    table: crate::sync::SyncPushTable,
    row_id: String,
) {
    let dbc = db.clone();
    let _ =
        tokio::task::spawn_blocking(move || dbc.sync_force_reenqueue_pending(table, &row_id)).await;
}

/// Reverts a child row to `pending_push` with a clear "parent failed" reason
/// so the user-visible queue diagnostic explains why this row is waiting
/// rather than showing a generic FK error from the remote.
async fn revert_child_blocked_by_parent(
    db: &std::sync::Arc<crate::db::DbHandle>,
    child_table: &'static str,
    child_id: String,
    parent_table: &'static str,
    parent_id: &str,
) -> Result<(), String> {
    let reason = clip_push_error_message(&format!(
        "skipped: parent {parent_table} {parent_id} failed in same batch — will retry next tick"
    ));
    let dbf = db.clone();
    let key = vec![(child_table.to_string(), child_id)];
    tokio::task::spawn_blocking(move || dbf.sync_revert_in_flight_to_pending_push(&key, &reason))
        .await
        .map_err(|e| format!("revert blocked-by-parent join: {e}"))?
        .map_err(|e| format!("revert blocked-by-parent: {e}"))?;
    Ok(())
}

/// Outcome of one [`run_cloud_sync_tick`]. The worker uses this to decide whether to wait the
/// long idle interval (everything done) or schedule a short retry (work still pending).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncTickOutcome {
    /// Ping ok, all push rounds succeeded, pull ok. Steady state.
    Clean,
    /// Ping failed, credentials missing, or push surfaced an error. Worker should retry soon.
    NeedsRetry,
    /// User paused cloud sync in Settings (metered / manual).
    Paused,
}

/// Wrap [`run_cloud_sync_tick_with_outcome`] with the whole-tick timeout. Returns
/// `NeedsRetry` if the timeout fires so the worker schedules a short retry.
pub async fn run_cloud_sync_tick_bounded(
    db: &std::sync::Arc<crate::db::DbHandle>,
) -> SyncTickOutcome {
    let db_pending = std::sync::Arc::clone(db);
    let pending = tokio::task::spawn_blocking(move || db_pending.sync_pending_count())
        .await
        .ok()
        .and_then(|r| r.ok())
        .unwrap_or(0);
    let timeout_secs = tick_timeout_for_pending(pending);
    match timeout(
        Duration::from_secs(timeout_secs),
        run_cloud_sync_tick_with_outcome(db),
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(_) => {
            set_last_turso_ping_diagnostic(Some(&format!(
                "Sync attempt exceeded {timeout_secs} s and was cancelled; will retry shortly."
            )));
            log::warn!("cloud sync tick: aborted after {timeout_secs} s safety timeout");
            let db_recover = std::sync::Arc::clone(db);
            match tokio::task::spawn_blocking(move || {
                db_recover.recover_sync_queue_stale_in_flight()
            })
            .await
            {
                Ok(Ok(n)) if n > 0 => {
                    log::info!(
                        "cloud sync timeout: reset {n} in_flight row(s) to pending_push for retry"
                    );
                }
                Ok(Err(e)) => log::warn!("cloud sync timeout in_flight recovery: {e}"),
                Err(e) => log::warn!("cloud sync timeout in_flight recovery task: {e}"),
                _ => {}
            }
            SyncTickOutcome::NeedsRetry
        }
    }
}

/// Same as [`run_cloud_sync_tick`] but returns whether the tick completed cleanly. Used by the
/// background worker for its retry-vs-idle decision; the public-facing `run_cloud_sync_tick`
/// keeps the simple `()` return for IPC callers (`trigger_cloud_sync_now`, shutdown flush).
pub async fn run_cloud_sync_tick_with_outcome(
    db: &std::sync::Arc<crate::db::DbHandle>,
) -> SyncTickOutcome {
    if cloud_sync_paused_from_settings() {
        return SyncTickOutcome::Paused;
    }
    let tick_id = format!("{:08x}", rand::random::<u32>());
    let _tick_guard = cloud_sync_tick_mutex().lock().await;
    let tick_start = Instant::now();
    let _finished_recorder = SyncTickFinishedRecorder(tick_start);
    CLOUD_SYNC_TICK_ACTIVE.store(true, Ordering::SeqCst);
    let _active_clear = CloudSyncTickActiveGuard;

    if crate::sync::supabase_auth::is_supabase_env_configured()
        && !super::turso::uses_env_token_as_turso_bearer()
    {
        if let Err(e) = crate::sync::supabase_auth::ensure_fresh_access_token().await {
            log::warn!("Supabase session refresh: {e}");
        }
    }

    let mut remote_reachable = false;
    let mut credentials_missing = false;
    match super::turso::remote_credentials() {
        Some((url, token)) => match super::turso::ping_remote(&url, &token).await {
            Ok(()) => {
                record_remote_ping_outcome(true);
                set_last_turso_ping_diagnostic(None);
                remote_reachable = true;
            }
            Err(e) => {
                record_remote_ping_outcome(false);
                set_last_turso_ping_diagnostic(Some(&e));
                log::warn!("Turso ping failed: {e}");
            }
        },
        None => {
            credentials_missing = true;
            if std::env::var("LUMEN_CLOUD_SYNC_URL")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                if crate::sync::supabase_auth::isolated_debug_replay_active() {
                    set_last_turso_ping_diagnostic(Some(
                        "Live-test replay mode is active; cloud sync is intentionally disabled to protect your library. Restart normally without LUMEN_TEST_REPLAY=1 to resume sync.",
                    ));
                } else if super::turso::resolved_turso_auth_token().is_some()
                    && !super::turso::cloud_sync_remote_actor_ready()
                {
                    set_last_turso_ping_diagnostic(Some(
                        "Cloud sync URL is set and a Turso token is available, but you are not signed in. Sign in under Settings → Cloud sync (so rows get a user id), or set LUMEN_CLOUD_SYNC_HEADLESS=1 with LUMEN_CLOUD_SYNC_AUTH_TOKEN for headless/CI uploads.",
                    ));
                } else {
                    set_last_turso_ping_diagnostic(Some(
                        "Missing Turso bearer: set LUMEN_CLOUD_SYNC_AUTH_TOKEN or sign in so Supabase can supply a JWT.",
                    ));
                }
            } else {
                set_last_turso_ping_diagnostic(None);
            }
            if cloud_sync_url_configured_without_token()
                && !WARNED_MISSING_AUTH_TOKEN.swap(true, Ordering::SeqCst)
            {
                log::warn!(
                    "LUMEN_CLOUD_SYNC_URL is set but no Turso bearer token: sign in (Settings → Cloud sync) or set LUMEN_CLOUD_SYNC_AUTH_TOKEN."
                );
            }
        }
    }

    if !remote_reachable {
        // Either no bearer/url or the ping failed. Both deserve a short retry so the worker
        // catches up shortly after Supabase session restoration or after a Wi-Fi blip,
        // instead of waiting the full 15-min idle interval.
        let _ = credentials_missing;
        return SyncTickOutcome::NeedsRetry;
    }

    // Rows left `in_flight` by a prior timeout or crash block new claims — reset before push.
    let db_reset = db.clone();
    match tokio::task::spawn_blocking(move || db_reset.recover_sync_queue_stale_in_flight()).await {
        Ok(Ok(n)) if n > 0 => {
            log::info!("cloud sync: reset {n} stale in_flight row(s) before push");
        }
        Ok(Err(e)) => log::warn!("cloud sync in_flight recovery: {e}"),
        Err(e) => log::warn!("cloud sync in_flight recovery task: {e}"),
        _ => {}
    }

    if let Some((url, token)) = super::turso::remote_credentials() {
        if let Err(e) = maybe_reconcile_after_empty_remote(db, &url, &token).await {
            log::warn!("cloud sync reconcile: {e}");
        }
    }

    // Usage minutes are queued locally at recording stop; flush when cloud is reachable.
    let _ = tokio::task::spawn_blocking(crate::cloud::usage::try_flush_pending).await;

    let pending_before_push = db.sync_pending_count().unwrap_or(0);
    let defer_pull = pending_before_push > DEFER_PULL_QUEUE_DEPTH;
    if defer_pull {
        log::info!(
            "cloud sync: deferring pull ({pending_before_push} queue rows; threshold {DEFER_PULL_QUEUE_DEPTH}) to prioritize push"
        );
    }

    // On cold start, pull remote rows before pushing so stale local queue entries do not
    // create false OCC conflicts against already-synced Turso state.
    if !defer_pull && BOOT_PULL_BEFORE_PUSH.swap(false, Ordering::SeqCst) {
        match super::pull_tick::pull_once_after_ping(db).await {
            Ok(()) => record_pulled_now(),
            Err(e) => log::warn!("cloud sync boot pull: {e}"),
        }
    } else if defer_pull {
        // Keep boot-pull enabled for the next tick once the queue drains.
        BOOT_PULL_BEFORE_PUSH.store(true, Ordering::SeqCst);
    }

    let max_push_rounds = max_push_rounds_per_tick();
    let mut push_ok = true;
    let mut hit_round_cap = false;
    let mut defer_locked_transcripts = false;
    for round in 0..max_push_rounds {
        match push_once_after_ping(db, &mut defer_locked_transcripts).await {
            Err(e) => {
                log::warn!("cloud sync push: {e}");
                push_ok = false;
                break;
            }
            Ok(false) => break,
            Ok(true) => {
                if round + 1 == max_push_rounds {
                    hit_round_cap = true;
                    log::info!(
                        "cloud sync push: stopped after {max_push_rounds} batches (env {MAX_PUSH_ROUNDS_ENV}; queue may still have rows)"
                    );
                }
            }
        }
    }
    // Single pull is enough — the second pass the legacy tick did was a defensive double-take
    // because pulls and pushes used to run on the same 2-min cadence. With event-driven
    // wake-ups the next local-or-remote change will trigger another tick anyway.
    let defer_pull = should_defer_pull_after_push(db, defer_pull, defer_locked_transcripts);
    let pull_ok = if defer_pull {
        true
    } else {
        match super::pull_tick::pull_once_after_ping(db).await {
            Ok(()) => {
                record_pulled_now();
                true
            }
            Err(e) => {
                log::warn!("cloud sync [tick={tick_id}] pull: {e}");
                false
            }
        }
    };
    // Even when push_ok / pull_ok report no errors, individual rows can have been reverted
    // back to `pending_push` mid-batch (e.g. a FK constraint failure on Turso). Check the
    // queue count one more time so a non-empty queue triggers the short retry interval and
    // we don't appear "Synced" while rows are silently stuck.
    let pending_after = db.sync_pending_count().unwrap_or(0);
    if push_ok && pull_ok && !hit_round_cap && pending_after == 0 {
        record_successful_sync(db);
        SyncTickOutcome::Clean
    } else {
        SyncTickOutcome::NeedsRetry
    }
}

fn should_defer_pull_after_push(
    db: &crate::db::DbHandle,
    deferred_before_push: bool,
    deferred_locked_transcripts: bool,
) -> bool {
    if !deferred_before_push || !deferred_locked_transcripts {
        return deferred_before_push;
    }
    // Locked transcripts cannot use the upload budget. Keeping them in the
    // backlog threshold would suppress downloads on every subsequent tick.
    match db.sync_pending_non_transcript_count() {
        Ok(eligible) => eligible > DEFER_PULL_QUEUE_DEPTH,
        Err(e) => {
            log::warn!("cloud sync: keeping pull deferred; eligible queue count failed: {e}");
            true
        }
    }
}

/// After a successful ping, optionally re-enqueue local rows when Turso was wiped. Runs once per
/// sync tick (not per push batch) so a drained queue is not immediately bulk re-queued.
async fn maybe_reconcile_after_empty_remote(
    db: &std::sync::Arc<crate::db::DbHandle>,
    url: &str,
    token: &str,
) -> Result<(), String> {
    let db_check = db.clone();
    let stats = tokio::task::spawn_blocking(move || {
        let local_meetings = db_check.count_active_meetings()?;
        let local_voice_profiles = db_check.count_active_voice_profiles()?;
        let local_templates = db_check.count_active_summary_custom_templates()?;
        let pending = db_check.sync_pending_count()?;
        Ok::<_, crate::db::DbError>((
            local_meetings,
            local_voice_profiles,
            local_templates,
            pending,
        ))
    })
    .await
    .map_err(|e| format!("reconcile stats join: {e}"))?
    .map_err(|e| format!("reconcile stats: {e}"))?;

    let (local_meetings, local_voice_profiles, local_templates, pending) = stats;
    if pending > 0 {
        return Ok(());
    }
    if local_meetings == 0 && local_voice_profiles == 0 && local_templates == 0 {
        return Ok(());
    }

    let remote_db = libsql::Builder::new_remote(url.to_owned(), token.to_owned())
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    let remote_conn = remote_db
        .connect()
        .map_err(|e| format!("libsql connect: {e}"))?;

    let user_id = super::cloud_sync_actor_user_id();

    // LUM-0122: consent-withdrawal wipes run FIRST, before any push work — the
    // Art. 17 erasure outranks new uploads, and a failure only leaves the
    // intent pending for the next tick.
    if let Err(e) = super::voiceprint_wipe::process_pending_wipes(db, &remote_conn).await {
        log::warn!("voiceprint wipe processing: {e}");
    }
    let remote_meetings =
        super::turso::count_remote_active_meetings(&remote_conn, &user_id).await?;
    let remote_meetings_any =
        super::turso::count_remote_active_meetings_unscoped(&remote_conn).await?;
    let remote_voice_profiles =
        super::turso::count_remote_active_voice_profiles(&remote_conn, &user_id).await?;
    let remote_voice_profiles_any =
        super::turso::count_remote_active_voice_profiles_unscoped(&remote_conn).await?;
    let remote_templates =
        super::turso::count_remote_active_summary_custom_templates(&remote_conn, &user_id).await?;
    let remote_templates_any =
        super::turso::count_remote_active_summary_custom_templates_unscoped(&remote_conn).await?;

    let meetings_truly_missing =
        local_meetings > 0 && remote_meetings == 0 && remote_meetings_any == 0;
    let voice_profiles_truly_missing =
        local_voice_profiles > 0 && remote_voice_profiles == 0 && remote_voice_profiles_any == 0;
    let templates_truly_missing =
        local_templates > 0 && remote_templates == 0 && remote_templates_any == 0;

    if local_meetings > 0 && remote_meetings == 0 && remote_meetings_any > 0 {
        log::warn!(
            "cloud sync: remote has {remote_meetings_any} meeting(s) but none match user scope; \
             skipping bulk meeting re-enqueue (check meeting.user_id on Turso)"
        );
    }

    if !meetings_truly_missing && !voice_profiles_truly_missing && !templates_truly_missing {
        return Ok(());
    }

    if meetings_truly_missing {
        log::info!(
            "cloud sync: remote has no meetings; re-enqueueing {local_meetings} local meeting(s) for upload"
        );
        let db_reconcile = db.clone();
        tokio::task::spawn_blocking(move || db_reconcile.reconcile_meetings_cloud_push_queue())
            .await
            .map_err(|e| format!("reconcile meetings join: {e}"))?
            .map_err(|e| format!("reconcile meetings: {e}"))?;
    }

    if voice_profiles_truly_missing || templates_truly_missing {
        log::info!(
            "cloud sync: remote missing account-scoped data \
             (voice_profiles local={local_voice_profiles} remote={remote_voice_profiles}, \
             templates local={local_templates} remote={remote_templates}); \
             re-enqueueing account scope only"
        );
        let db_reconcile = db.clone();
        tokio::task::spawn_blocking(move || db_reconcile.reconcile_account_cloud_push_queue())
            .await
            .map_err(|e| format!("reconcile account join: {e}"))?
            .map_err(|e| format!("reconcile account: {e}"))?;
    }

    Ok(())
}

async fn push_once_after_ping(
    db: &std::sync::Arc<crate::db::DbHandle>,
    defer_locked_transcripts: &mut bool,
) -> Result<bool, String> {
    let (url, token) = super::turso::remote_credentials().ok_or("remote credentials missing")?;

    if crate::sync::supabase_auth::is_supabase_env_configured()
        && !super::turso::uses_env_token_as_turso_bearer()
    {
        crate::sync::supabase_auth::ensure_fresh_access_token()
            .await
            .map_err(|e| format!("supabase session: {e}"))?;
    }

    if !super::turso::cloud_sync_remote_actor_ready() {
        return Ok(false);
    }

    let db_maint = db.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let _ = db_maint.sync_purge_obsolete_queue_rows();
        db_maint.heal_transcript_documents_for_cloud_sync()
    })
    .await;

    let db_backlog = db.clone();
    tokio::task::spawn_blocking(move || {
        crate::ipc::transcript_backup::reconcile_installed_transcript_backup(&db_backlog)
    })
    .await
    .map_err(|e| format!("transcript backlog join: {e}"))??;

    let db_claim = db.clone();
    let defer_transcripts = *defer_locked_transcripts;
    let claimed = tokio::task::spawn_blocking(move || {
        if defer_transcripts {
            db_claim.sync_claim_pending_push_batch_with_transcript_deferral(PUSH_BATCH_SIZE, true)
        } else {
            db_claim.sync_claim_pending_push_batch(PUSH_BATCH_SIZE)
        }
    })
    .await
    .map_err(|e| format!("sync claim join: {e}"))?
    .map_err(|e| format!("sync claim: {e}"))?;

    if claimed.is_empty() {
        return Ok(false);
    }

    let meeting_table = super::SyncPushTable::Meeting.as_str();
    let device_table = super::SyncPushTable::Device.as_str();
    let user_preferences_table = super::SyncPushTable::UserPreferences.as_str();
    let summary_custom_template_table = super::SyncPushTable::SummaryCustomTemplate.as_str();
    let voice_profile_table = super::SyncPushTable::VoiceProfile.as_str();
    let voice_profile_identifier_table = super::SyncPushTable::VoiceProfileIdentifier.as_str();
    let recording_table = super::SyncPushTable::Recording.as_str();
    let transcript_document_table = super::SyncPushTable::TranscriptDocument.as_str();
    let folder_table = super::SyncPushTable::Folder.as_str();
    let tag_table = super::SyncPushTable::Tag.as_str();
    let meeting_tag_table = super::SyncPushTable::MeetingTag.as_str();
    let summary_table = super::SyncPushTable::Summary.as_str();
    let summary_section_table = super::SyncPushTable::SummarySection.as_str();
    let summary_action_item_table = super::SyncPushTable::SummaryActionItem.as_str();
    let summary_timestamp_table = super::SyncPushTable::SummaryTimestamp.as_str();
    let private_note_table = super::SyncPushTable::PrivateNote.as_str();
    let session_chat_message_table = super::SyncPushTable::SessionChatMessage.as_str();
    let mut unsupported: Vec<(String, String)> = Vec::new();
    let mut deferred_locked: Vec<(String, String)> = Vec::new();
    // LUM-0269: transcripts can only be sealed by a device that holds the
    // account key. Resolved once per batch rather than per row — it reads the OS
    // keychain, and the answer cannot change mid-batch in any way that matters.
    let transcript_key_present = super::supabase_auth::TranscriptActorSnapshot::capture()
        .ok()
        .is_some_and(|a| crate::crypto::transcript_key::load_library_dek(&a.user_id).is_some());
    let mut meeting_ids: Vec<String> = Vec::new();
    let mut device_ids: Vec<String> = Vec::new();
    let mut user_preferences_ids: Vec<String> = Vec::new();
    let mut summary_custom_template_ids: Vec<String> = Vec::new();
    let mut voice_profile_ids: Vec<String> = Vec::new();
    let mut voice_profile_identifier_ids: Vec<String> = Vec::new();
    let mut recording_ids: Vec<String> = Vec::new();
    let mut transcript_document_meeting_ids: Vec<String> = Vec::new();
    let mut summary_ids: Vec<String> = Vec::new();
    let mut summary_section_ids: Vec<String> = Vec::new();
    let mut summary_action_item_ids: Vec<String> = Vec::new();
    let mut summary_timestamp_ids: Vec<String> = Vec::new();
    let mut private_note_ids: Vec<String> = Vec::new();
    let mut session_chat_message_ids: Vec<String> = Vec::new();
    let mut folder_ids: Vec<String> = Vec::new();
    let mut tag_ids: Vec<String> = Vec::new();
    let mut meeting_tag_keys: Vec<String> = Vec::new();
    for row in &claimed {
        match row.table_name.as_str() {
            t if t == meeting_table => meeting_ids.push(row.row_id.clone()),
            t if t == device_table => device_ids.push(row.row_id.clone()),
            t if t == user_preferences_table => user_preferences_ids.push(row.row_id.clone()),
            t if t == summary_custom_template_table => {
                summary_custom_template_ids.push(row.row_id.clone())
            }
            t if t == voice_profile_table => voice_profile_ids.push(row.row_id.clone()),
            t if t == voice_profile_identifier_table => {
                voice_profile_identifier_ids.push(row.row_id.clone())
            }
            t if t == recording_table => recording_ids.push(row.row_id.clone()),
            t if t == transcript_document_table => {
                // LUM-0269 replaced LUM-0160's drop-on-the-floor with a defer.
                // The old code ACKed the queue entry, which meant a transcript
                // that could not be pushed was never pushed again — the reason a
                // reinstall found nothing to restore. A locked device now leaves
                // the row pending instead, so the backlog drains the moment the
                // owner enters their recovery passphrase.
                if !super::TRANSCRIPT_BODY_SYNC_ENABLED || !transcript_key_present {
                    deferred_locked.push((row.table_name.clone(), row.row_id.clone()));
                } else {
                    transcript_document_meeting_ids.push(row.row_id.clone());
                }
            }
            t if t == summary_table => summary_ids.push(row.row_id.clone()),
            t if t == summary_section_table => summary_section_ids.push(row.row_id.clone()),
            t if t == summary_action_item_table => summary_action_item_ids.push(row.row_id.clone()),
            t if t == summary_timestamp_table => summary_timestamp_ids.push(row.row_id.clone()),
            t if t == private_note_table => private_note_ids.push(row.row_id.clone()),
            t if t == session_chat_message_table => {
                session_chat_message_ids.push(row.row_id.clone())
            }
            t if t == folder_table => folder_ids.push(row.row_id.clone()),
            t if t == tag_table => tag_ids.push(row.row_id.clone()),
            t if t == meeting_tag_table => meeting_tag_keys.push(row.row_id.clone()),
            _ => unsupported.push((row.table_name.clone(), row.row_id.clone())),
        }
    }

    if !unsupported.is_empty() {
        let dropped = unsupported.len();
        let dbu = db.clone();
        let keys = unsupported;
        tokio::task::spawn_blocking(move || dbu.sync_drop_in_flight_rows(&keys))
            .await
            .map_err(|e| format!("drop unsupported join: {e}"))?
            .map_err(|e| format!("drop unsupported: {e}"))?;
        log::warn!(
            "cloud sync push: dropped {dropped} unsupported sync_state row(s) (legacy schema)"
        );
    }

    if !deferred_locked.is_empty() {
        // Do not let the same blocked rows fill every remaining batch. A new
        // tick starts clear so successful recovery makes them eligible again.
        *defer_locked_transcripts = true;
        let count = deferred_locked.len();
        let dbu = db.clone();
        let keys = deferred_locked;
        tokio::task::spawn_blocking(move || {
            dbu.sync_revert_in_flight_to_pending_push(
                &keys,
                "transcript backup is locked on this device",
            )
        })
        .await
        .map_err(|e| format!("defer locked transcripts join: {e}"))?
        .map_err(|e| format!("defer locked transcripts: {e}"))?;
        log::warn!(
            "cloud sync push: {count} transcript document(s) are waiting for this device's \
             recovery passphrase; everything else keeps syncing"
        );
    }

    let remote_db = libsql::Builder::new_remote(url, token)
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    let remote_conn = remote_db
        .connect()
        .map_err(|e| format!("libsql connect: {e}"))?;

    let mut succeeded: Vec<(String, String)> = Vec::new();
    // Parents that failed in this batch — children with these parent ids must
    // skip their own upsert (their remote FK would fail anyway) and get
    // reverted to `pending_push` with a clear "blocked by parent" reason.
    // Self-heal for cross-batch case lives in the FK-error path of each child
    // loop (`is_foreign_key_error` → `reenqueue_parent_for_retry`).
    let mut failed_meeting_ids: HashSet<String> = HashSet::new();
    let mut failed_summary_ids: HashSet<String> = HashSet::new();
    let mut failed_voice_profile_ids: HashSet<String> = HashSet::new();

    // LUM-0264. Folders and tags go first: a meeting carries `folder_id`, so a
    // meeting pushed ahead of its folder gives the other device a reference to
    // a row that is not there yet.
    for folder_id in folder_ids {
        let id = folder_id.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || db_read.folder_row_for_cloud_push(&id))
            .await
            .map_err(|e| format!("folder read join: {e}"))?
            .map_err(|e| format!("folder read: {e}"))?;
        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(folder_table.to_string(), folder_id)];
            tokio::task::spawn_blocking(move || dbf.sync_drop_in_flight_rows(&key))
                .await
                .map_err(|e| format!("drop missing folder join: {e}"))?
                .map_err(|e| format!("drop missing folder: {e}"))?;
            continue;
        };
        match super::turso::upsert_folder_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((folder_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push folder {}: {}", snap.id, e);
                let dbf = db.clone();
                let key = vec![(folder_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .ok();
            }
        }
    }

    for tag_id in tag_ids {
        let id = tag_id.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || db_read.tag_row_for_cloud_push(&id))
            .await
            .map_err(|e| format!("tag read join: {e}"))?
            .map_err(|e| format!("tag read: {e}"))?;
        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(tag_table.to_string(), tag_id)];
            tokio::task::spawn_blocking(move || dbf.sync_drop_in_flight_rows(&key))
                .await
                .map_err(|e| format!("drop missing tag join: {e}"))?
                .map_err(|e| format!("drop missing tag: {e}"))?;
            continue;
        };
        match super::turso::upsert_tag_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((tag_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push tag {}: {}", snap.id, e);
                let dbf = db.clone();
                let key = vec![(tag_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .ok();
            }
        }
    }

    for mid in meeting_ids {
        let meeting_id = mid.clone();
        let db_read = db.clone();
        let snapshot =
            tokio::task::spawn_blocking(move || db_read.meeting_row_for_cloud_push(&meeting_id))
                .await
                .map_err(|e| format!("meeting read join: {e}"))?
                .map_err(|e| format!("meeting read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(meeting_table.to_string(), mid)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(&key, "meeting row missing locally")
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_meeting_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((meeting_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push meeting {}: {}", snap.id, e);
                failed_meeting_ids.insert(snap.id.clone());
                // "no such table: …" almost always means an orphan trigger from
                // an older Lumen build is wired into `meeting` and references a
                // table that brief 0015 phase 5 already dropped. Try to fix it
                // in place so the next tick succeeds instead of looping forever.
                try_auto_heal_remote_schema(&remote_conn, &e, "meeting upsert").await;
                let dbf = db.clone();
                let key = vec![(meeting_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    // After the meeting loop: a `meeting_tag` names a meeting and a tag, and
    // both must already be on the remote.
    for key_str in meeting_tag_keys {
        let Some((meeting_id, tag_id)) = super::split_meeting_tag_row_id(&key_str) else {
            // A queue row from a build that keyed this table differently. Drop
            // it rather than guess which half is which.
            log::warn!("cloud sync push: unparseable meeting_tag queue key; dropping");
            let dbf = db.clone();
            let key = vec![(meeting_tag_table.to_string(), key_str.clone())];
            tokio::task::spawn_blocking(move || dbf.sync_drop_in_flight_rows(&key))
                .await
                .ok();
            continue;
        };
        let (mid, tid) = (meeting_id.to_string(), tag_id.to_string());
        let db_read = db.clone();
        let snapshot =
            tokio::task::spawn_blocking(move || db_read.meeting_tag_row_for_cloud_push(&mid, &tid))
                .await
                .map_err(|e| format!("meeting_tag read join: {e}"))?
                .map_err(|e| format!("meeting_tag read: {e}"))?;
        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(meeting_tag_table.to_string(), key_str.clone())];
            tokio::task::spawn_blocking(move || dbf.sync_drop_in_flight_rows(&key))
                .await
                .map_err(|e| format!("drop missing meeting_tag join: {e}"))?
                .map_err(|e| format!("drop missing meeting_tag: {e}"))?;
            continue;
        };
        if failed_meeting_ids.contains(&snap.meeting_id) {
            revert_child_blocked_by_parent(
                db,
                meeting_tag_table,
                key_str.clone(),
                meeting_table,
                &snap.meeting_id,
            )
            .await?;
            continue;
        }
        match super::turso::upsert_meeting_tag_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((meeting_tag_table.to_string(), key_str.clone())),
            Err(e) => {
                log::warn!("cloud sync push meeting_tag {key_str}: {e}");
                let dbf = db.clone();
                let key = vec![(meeting_tag_table.to_string(), key_str.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .ok();
            }
        }
    }

    for dev_id in device_ids {
        let device_id = dev_id.clone();
        let db_read = db.clone();
        let snapshot =
            tokio::task::spawn_blocking(move || db_read.device_row_for_cloud_push(&device_id))
                .await
                .map_err(|e| format!("device read join: {e}"))?
                .map_err(|e| format!("device read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(device_table.to_string(), dev_id)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(&key, "device row missing locally")
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_device_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((device_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push device {}: {}", snap.id, e);
                let dbf = db.clone();
                let key = vec![(device_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for pref_uid in user_preferences_ids {
        let uid = pref_uid.clone();
        let db_read = db.clone();
        let snapshot =
            tokio::task::spawn_blocking(move || db_read.user_preferences_row_for_cloud_push(&uid))
                .await
                .map_err(|e| format!("user_preferences read join: {e}"))?
                .map_err(|e| format!("user_preferences read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(user_preferences_table.to_string(), pref_uid)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "user_preferences row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_user_preferences_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((user_preferences_table.to_string(), snap.user_id.clone())),
            Err(e) => {
                log::warn!("cloud sync push user_preferences {}: {}", snap.user_id, e);
                let dbf = db.clone();
                let key = vec![(user_preferences_table.to_string(), snap.user_id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for template_id in summary_custom_template_ids {
        let tid = template_id.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.summary_custom_template_row_for_cloud_push(&tid)
        })
        .await
        .map_err(|e| format!("summary_custom_template read join: {e}"))?
        .map_err(|e| format!("summary_custom_template read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(summary_custom_template_table.to_string(), template_id)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "summary_custom_template row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_summary_custom_template_remote(&remote_conn, &snap).await {
            Ok(super::UpsertOutcome::Applied) => {
                succeeded.push((summary_custom_template_table.to_string(), snap.id.clone()))
            }
            Ok(super::UpsertOutcome::Conflict) => {
                // LUM-0083/0084: guard ON and remote is newer. Converged → ack
                // (loop broken); genuinely divergent → record a sync_conflict
                // for LUM-0085 and ack (remote is the current winner; the pull
                // path applies it locally). Only a failed fetch retries.
                let remote = super::turso::fetch_summary_custom_template_by_id_remote(
                    &remote_conn,
                    &snap.id,
                )
                .await
                .ok()
                .flatten();
                match remote {
                    Some(r)
                        if super::conflict::summary_custom_template_synced_fields_equal(
                            &snap, &r,
                        ) =>
                    {
                        log::info!(
                            "cloud sync push summary_custom_template {}: converged with remote (v{}); clearing pending",
                            snap.id,
                            r.row_version
                        );
                        succeeded
                            .push((summary_custom_template_table.to_string(), snap.id.clone()));
                    }
                    Some(r) => {
                        log::warn!(
                            "cloud sync push summary_custom_template {}: OCC conflict recorded (local v{} vs remote v{})",
                            snap.id,
                            snap.row_version,
                            r.row_version
                        );
                        let dbf = db.clone();
                        let (local_row, remote_row) = (snap.clone(), r.clone());
                        let record = tokio::task::spawn_blocking(move || {
                            dbf.record_summary_custom_template_conflict(
                                &local_row,
                                &remote_row,
                                crate::db::now_ms(),
                            )
                        })
                        .await;
                        if let Err(e) = record
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                        {
                            log::warn!("record summary_custom_template conflict {}: {e}", snap.id);
                        }
                        succeeded
                            .push((summary_custom_template_table.to_string(), snap.id.clone()));
                    }
                    None => {
                        let dbf = db.clone();
                        let key =
                            vec![(summary_custom_template_table.to_string(), snap.id.clone())];
                        tokio::task::spawn_blocking(move || {
                            dbf.sync_revert_in_flight_to_pending_push(
                                &key,
                                "OCC conflict: remote fetch failed",
                            )
                        })
                        .await
                        .map_err(|e| format!("revert conflict join: {e}"))?
                        .map_err(|e| format!("revert conflict: {e}"))?;
                    }
                }
            }
            Err(e) => {
                log::warn!("cloud sync push summary_custom_template {}: {}", snap.id, e);
                let dbf = db.clone();
                let key = vec![(summary_custom_template_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    // LUM-0078 (D1 C1/C3): resolve the biometric egress scope ONCE per tick via
    // the single choke point. At most the consented self profile id; None for
    // everything else — rows outside the scope push without ciphertext columns.
    let voiceprint_egress_scope = {
        let db_read = db.clone();
        let actor = super::cloud_sync_actor_user_id();
        tokio::task::spawn_blocking(move || {
            crate::crypto::voiceprint_key::voiceprint_egress_scope(&db_read, &actor)
        })
        .await
        .map_err(|e| format!("egress scope join: {e}"))?
        .map_err(|e| format!("egress scope: {e}"))?
    };
    for vpid in voice_profile_ids {
        let profile_id = vpid.clone();
        let db_read = db.clone();
        let egress = voiceprint_egress_scope.clone();
        // LUM-0155: `voice_profile.name` is a display name — for a third-party
        // profile, another person's name. It used to push unconditionally on
        // this (primary, always-on) plane while the identical datum was scoped
        // on the postgres shadow plane twenty lines below. Both planes now ask
        // the same gate.
        let decision = tokio::task::spawn_blocking(move || {
            db_read.voice_profile_push_decision(&profile_id, egress.as_deref())
        })
        .await
        .map_err(|e| format!("voice_profile read join: {e}"))?
        .map_err(|e| format!("voice_profile read: {e}"))?;

        let (snap, tombstone_only) = match decision {
            crate::db::VoiceProfilePushDecision::Allowed(row) => (*row, false),
            crate::db::VoiceProfilePushDecision::TombstoneOnly(row) => (*row, true),
            crate::db::VoiceProfilePushDecision::Suppressed => {
                // Withheld by consent, not a failure. ACK so the row leaves the
                // queue permanently instead of being retried every tick.
                log::debug!(
                    "[voiceprint] voice_profile {vpid} withheld: display name outside the \
                     consented egress scope"
                );
                succeeded.push((voice_profile_table.to_string(), vpid));
                continue;
            }
            crate::db::VoiceProfilePushDecision::Missing => {
                let dbf = db.clone();
                let key = vec![(voice_profile_table.to_string(), vpid)];
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(
                        &key,
                        "voice_profile row missing locally",
                    )
                })
                .await
                .map_err(|e| format!("revert missing join: {e}"))?
                .map_err(|e| format!("revert missing: {e}"))?;
                continue;
            }
        };

        let push_result = if tombstone_only {
            super::turso::tombstone_voice_profile_remote(&remote_conn, &snap).await
        } else {
            super::turso::upsert_voice_profile_remote(&remote_conn, &snap).await
        };
        match push_result {
            Ok(super::UpsertOutcome::Applied) => {
                // LUM-0078: the sealed voiceprint envelope is written by a
                // SEPARATE deliberate statement, only for the egress-scope
                // profile and only when ciphertext exists — the base upsert
                // stays byte-identical, so sibling devices without local
                // consent can never clobber an uploaded ciphertext.
                if let (Some(ciphertext), Some(dek), Some(model)) = (
                    snap.encrypted_acoustic_embedding.as_deref(),
                    snap.dek_key_id.as_deref(),
                    snap.acoustic_embedding_model.as_deref(),
                ) {
                    if let Err(e) = super::turso::update_voice_profile_ciphertext_remote(
                        &remote_conn,
                        &snap.id,
                        ciphertext,
                        dek,
                        model,
                    )
                    .await
                    {
                        log::warn!("voiceprint ciphertext push {}: {e}", snap.id);
                    }
                }
                succeeded.push((voice_profile_table.to_string(), snap.id.clone()));
                // LUM-0033 phased migration (decision 9b2ff08e): shadow dual-write
                // the profile label graph to the Postgres plane when
                // LUMEN_SYNC_PLANE=postgres. Best-effort and non-fatal by design —
                // Turso remains the primary; failures only log. Deleted profiles
                // are skipped (no tombstone on the Postgres plane yet).
                if crate::cloud::sync::sync_plane() == crate::cloud::sync::SyncPlane::Postgres
                    && snap.deleted_at.is_none()
                {
                    let write = crate::cloud::sync::NamedSpeakerWrite {
                        id: snap.id.clone(),
                        display_name: snap.name.clone(),
                        embedding_ref: None,
                        created_at: snap.created_at,
                        updated_at: snap.updated_at.unwrap_or(snap.created_at),
                        device_id: device_id_for_shadow(db).await,
                        base_revision: 0,
                    };
                    let profile_id = snap.id.clone();
                    // LUM-0145: the shadow plane pushed display names with no
                    // consent scoping at all. Reuse this tick's biometric egress
                    // scope so a third party's name cannot reach the Postgres
                    // plane either.
                    let ns_scope = crate::cloud::sync::NamedSpeakerEgressScope::from_egress_scope(
                        voiceprint_egress_scope.clone(),
                    );
                    let shadow = tokio::task::spawn_blocking(move || {
                        crate::cloud::sync::push_named_speakers_lww(&[write], &ns_scope)
                    })
                    .await;
                    match shadow {
                        Ok(Ok(applied)) => log::info!(
                            "sync-plane shadow push voice_profile {profile_id}: {applied} applied"
                        ),
                        Ok(Err(e)) => log::warn!(
                            "sync-plane shadow push voice_profile {profile_id} failed (non-fatal): {e}"
                        ),
                        Err(e) => log::warn!(
                            "sync-plane shadow push voice_profile {profile_id} join failed: {e}"
                        ),
                    }
                }
            }
            Ok(super::UpsertOutcome::Conflict) => {
                // LUM-0084 slice 2B/2C-2: reaching Conflict means the guard is ON and the
                // remote is newer. Fetch it to decide: if the two rows already agree on the
                // synced fields (the pull path applied remote — 2C-1), the conflict is
                // spurious → ACK (clear pending), which breaks the retry loop. If they
                // genuinely diverge, record a sync_conflict (for LUM-0085 to resolve) and
                // accept remote as the current winner (already applied locally) → also ACK.
                // Only a failed remote fetch reverts to pending for a later retry. Remote
                // exists either way, so children aren't blocked (no failed_voice_profile_ids).
                let remote = super::turso::fetch_voice_profile_by_id_remote(&remote_conn, &snap.id)
                    .await
                    .ok()
                    .flatten();
                match remote {
                    Some(r) if super::conflict::voice_profile_synced_fields_equal(&snap, &r) => {
                        log::info!(
                            "cloud sync push voice_profile {}: converged with remote (v{}); clearing pending",
                            snap.id,
                            r.row_version
                        );
                        succeeded.push((voice_profile_table.to_string(), snap.id.clone()));
                    }
                    Some(r) => {
                        log::warn!(
                            "cloud sync push voice_profile {}: OCC conflict recorded (local v{} vs remote v{})",
                            snap.id,
                            snap.row_version,
                            r.row_version
                        );
                        let dbf = db.clone();
                        let (local_row, remote_row) = (snap.clone(), r.clone());
                        tokio::task::spawn_blocking(move || {
                            dbf.record_voice_profile_conflict(
                                &local_row,
                                &remote_row,
                                crate::db::now_ms(),
                            )
                        })
                        .await
                        .map_err(|e2| format!("record vp conflict join: {e2}"))?
                        .map_err(|e2| format!("record vp conflict: {e2}"))?;
                        succeeded.push((voice_profile_table.to_string(), snap.id.clone()));
                    }
                    None => {
                        log::warn!(
                            "cloud sync push voice_profile {}: OCC conflict but remote fetch empty; will retry",
                            snap.id
                        );
                        let dbf = db.clone();
                        let key = vec![(voice_profile_table.to_string(), snap.id.clone())];
                        tokio::task::spawn_blocking(move || {
                            dbf.sync_revert_in_flight_to_pending_push(
                                &key,
                                "Push conflict: could not read remote; retrying.",
                            )
                        })
                        .await
                        .map_err(|e2| format!("revert after conflict join: {e2}"))?
                        .map_err(|e2| format!("revert after conflict: {e2}"))?;
                    }
                }
            }
            Err(e) => {
                log::warn!("cloud sync push voice_profile {}: {}", snap.id, e);
                failed_voice_profile_ids.insert(snap.id.clone());
                let dbf = db.clone();
                let key = vec![(voice_profile_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for vii_id in voice_profile_identifier_ids {
        let ident_id = vii_id.clone();
        let db_read = db.clone();
        // LUM-0145: identifiers are vendor speaker prints (voice-derived, and
        // covering third parties). They ride the SAME egress scope as the sealed
        // embedding — resolved once above — instead of pushing unscoped.
        let egress = voiceprint_egress_scope.clone();
        let decision = tokio::task::spawn_blocking(move || {
            db_read.voice_profile_identifier_row_for_cloud_push(&ident_id, egress.as_deref())
        })
        .await
        .map_err(|e| format!("voice_profile_identifier read join: {e}"))?
        .map_err(|e| format!("voice_profile_identifier read: {e}"))?;

        let snap = match decision {
            crate::db::IdentifierPushDecision::Allowed(row) => *row,
            crate::db::IdentifierPushDecision::Suppressed => {
                // Withheld by consent, not a failure. ACK so the row leaves the
                // queue permanently instead of being retried every tick.
                log::debug!(
                    "[voiceprint] identifier {vii_id} withheld: outside consented egress scope"
                );
                succeeded.push((voice_profile_identifier_table.to_string(), vii_id));
                continue;
            }
            crate::db::IdentifierPushDecision::Missing => {
                let dbf = db.clone();
                let key = vec![(voice_profile_identifier_table.to_string(), vii_id)];
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(
                        &key,
                        "voice_profile_identifier row missing locally",
                    )
                })
                .await
                .map_err(|e| format!("revert missing join: {e}"))?
                .map_err(|e| format!("revert missing: {e}"))?;
                continue;
            }
        };

        if failed_voice_profile_ids.contains(&snap.voice_profile_id) {
            revert_child_blocked_by_parent(
                db,
                voice_profile_identifier_table,
                snap.id.clone(),
                voice_profile_table,
                &snap.voice_profile_id,
            )
            .await?;
            continue;
        }

        match super::turso::upsert_voice_profile_identifier_remote(&remote_conn, &snap).await {
            Ok(super::UpsertOutcome::Applied) => {
                succeeded.push((voice_profile_identifier_table.to_string(), snap.id.clone()))
            }
            Ok(super::UpsertOutcome::Conflict) => {
                // LUM-0084 2B/2C-2 (identifier variant, mirrors voice_profile): fetch remote
                // → converged fields → ack (breaks the loop); genuine divergence → record a
                // sync_conflict + accept remote + ack; failed fetch → retry.
                let remote = super::turso::fetch_voice_profile_identifier_by_id_remote(
                    &remote_conn,
                    &snap.id,
                )
                .await
                .ok()
                .flatten();
                match remote {
                    Some(r)
                        if super::conflict::voice_profile_identifier_synced_fields_equal(
                            &snap, &r,
                        ) =>
                    {
                        log::info!(
                            "cloud sync push voice_profile_identifier {}: converged with remote (v{}); clearing pending",
                            snap.id,
                            r.row_version
                        );
                        succeeded
                            .push((voice_profile_identifier_table.to_string(), snap.id.clone()));
                    }
                    Some(r) => {
                        log::warn!(
                            "cloud sync push voice_profile_identifier {}: OCC conflict recorded (local v{} vs remote v{})",
                            snap.id,
                            snap.row_version,
                            r.row_version
                        );
                        let dbf = db.clone();
                        let (local_row, remote_row) = (snap.clone(), r.clone());
                        tokio::task::spawn_blocking(move || {
                            dbf.record_voice_profile_identifier_conflict(
                                &local_row,
                                &remote_row,
                                crate::db::now_ms(),
                            )
                        })
                        .await
                        .map_err(|e2| format!("record vpi conflict join: {e2}"))?
                        .map_err(|e2| format!("record vpi conflict: {e2}"))?;
                        succeeded
                            .push((voice_profile_identifier_table.to_string(), snap.id.clone()));
                    }
                    None => {
                        log::warn!(
                            "cloud sync push voice_profile_identifier {}: OCC conflict but remote fetch empty; will retry",
                            snap.id
                        );
                        let dbf = db.clone();
                        let key =
                            vec![(voice_profile_identifier_table.to_string(), snap.id.clone())];
                        tokio::task::spawn_blocking(move || {
                            dbf.sync_revert_in_flight_to_pending_push(
                                &key,
                                "Push conflict: could not read remote; retrying.",
                            )
                        })
                        .await
                        .map_err(|e2| format!("revert after conflict join: {e2}"))?
                        .map_err(|e2| format!("revert after conflict: {e2}"))?;
                    }
                }
            }
            Err(e) => {
                log::warn!(
                    "cloud sync push voice_profile_identifier {}: {}",
                    snap.id,
                    e
                );
                if is_foreign_key_error(&e) {
                    reenqueue_parent_for_retry(
                        db,
                        super::SyncPushTable::VoiceProfile,
                        snap.voice_profile_id.clone(),
                    )
                    .await;
                }
                let dbf = db.clone();
                let key = vec![(voice_profile_identifier_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for rid in recording_ids {
        let recording_id = rid.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.recording_row_for_cloud_push(&recording_id)
        })
        .await
        .map_err(|e| format!("recording read join: {e}"))?
        .map_err(|e| format!("recording read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(recording_table.to_string(), rid)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(&key, "recording row missing locally")
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        if failed_meeting_ids.contains(&snap.meeting_id) {
            revert_child_blocked_by_parent(
                db,
                recording_table,
                snap.id.clone(),
                meeting_table,
                &snap.meeting_id,
            )
            .await?;
            continue;
        }

        match super::turso::upsert_recording_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((recording_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push recording {}: {}", snap.id, e);
                if is_foreign_key_error(&e) {
                    reenqueue_parent_for_retry(
                        db,
                        super::SyncPushTable::Meeting,
                        snap.meeting_id.clone(),
                    )
                    .await;
                }
                try_auto_heal_remote_schema(&remote_conn, &e, "recording upsert").await;
                let dbf = db.clone();
                let key = vec![(recording_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for mid in transcript_document_meeting_ids {
        let meeting_id = mid.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.transcript_document_row_for_cloud_push(&meeting_id)
        })
        .await
        .map_err(|e| format!("transcript_document read join: {e}"))?
        .map_err(|e| format!("transcript_document read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(transcript_document_table.to_string(), mid)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "transcript_document row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        if failed_meeting_ids.contains(&snap.meeting_id) {
            revert_child_blocked_by_parent(
                db,
                transcript_document_table,
                snap.meeting_id.clone(),
                meeting_table,
                &snap.meeting_id,
            )
            .await?;
            continue;
        }

        let force_push = {
            let dbf = db.clone();
            let mid = snap.meeting_id.clone();
            tokio::task::spawn_blocking(move || dbf.transcript_force_cloud_push_pending(&mid))
                .await
                .unwrap_or(false)
        };

        if force_push {
            match super::turso::upsert_transcript_document_remote_force(&remote_conn, &snap).await {
                Ok(()) => {
                    succeeded.push((
                        transcript_document_table.to_string(),
                        snap.meeting_id.clone(),
                    ));
                    let dbf = db.clone();
                    let mid = snap.meeting_id.clone();
                    tokio::task::spawn_blocking(move || {
                        dbf.clear_transcript_force_cloud_push(&mid)
                    })
                    .await
                    .ok();
                }
                Err(e) => {
                    log::warn!(
                        "cloud sync push transcript_document {} (force): {}",
                        snap.meeting_id,
                        e
                    );
                    try_auto_heal_remote_schema(
                        &remote_conn,
                        &e,
                        "transcript_document force upsert",
                    )
                    .await;
                    let dbf = db.clone();
                    let key = vec![(
                        transcript_document_table.to_string(),
                        snap.meeting_id.clone(),
                    )];
                    let err = clip_push_error_message(&e);
                    tokio::task::spawn_blocking(move || {
                        dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                    })
                    .await
                    .map_err(|e2| format!("revert after force upsert join: {e2}"))?
                    .map_err(|e2| format!("revert after force upsert: {e2}"))?;
                }
            }
            continue;
        }

        match super::turso::upsert_transcript_document_remote(&remote_conn, &snap).await {
            Ok(super::UpsertOutcome::Applied) => succeeded.push((
                transcript_document_table.to_string(),
                snap.meeting_id.clone(),
            )),
            Ok(super::UpsertOutcome::Conflict) => {
                let skip_conflict = {
                    let dbf = db.clone();
                    let mid = snap.meeting_id.clone();
                    tokio::task::spawn_blocking(move || {
                        dbf.transcript_force_cloud_push_pending(&mid)
                    })
                    .await
                    .unwrap_or(false)
                };
                if skip_conflict {
                    continue;
                }
                log::warn!(
                    "cloud sync push transcript_document {}: OCC conflict (row_version={})",
                    snap.meeting_id,
                    snap.row_version
                );
                let remote = super::turso::fetch_transcript_document_by_meeting_remote(
                    &remote_conn,
                    &snap.meeting_id,
                )
                .await
                .ok()
                .flatten();
                let key = vec![(
                    transcript_document_table.to_string(),
                    snap.meeting_id.clone(),
                )];
                let Some(remote_row) = remote else {
                    log::warn!(
                        "cloud sync push transcript_document {}: OCC conflict but remote fetch failed; will retry",
                        snap.meeting_id
                    );
                    let err = clip_push_error_message(
                        "Push conflict: could not read remote version; retrying.",
                    );
                    let dbf = db.clone();
                    tokio::task::spawn_blocking(move || {
                        dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                    })
                    .await
                    .ok();
                    continue;
                };
                if remote_row.was_legacy {
                    let dbf = db.clone();
                    tokio::task::spawn_blocking(move || {
                        dbf.reconcile_legacy_transcript_push_conflict(
                            &remote_row.actor,
                            &remote_row.row,
                        )
                    })
                    .await
                    .map_err(|e| format!("legacy transcript conflict join: {e}"))??;
                    continue;
                }
                let remote_row = remote_row.row;
                let remote_version = remote_row.row_version;
                let remote_blob = remote_row.content.to_vec();
                if crate::db::transcript_blobs_semantically_equal(
                    snap.content.as_ref(),
                    remote_blob.as_slice(),
                ) {
                    log::info!(
                        "cloud sync push transcript_document {}: semantically equal to remote (v{remote_version}); marking clean",
                        snap.meeting_id
                    );
                    let dbf = db.clone();
                    let meeting_id = snap.meeting_id.clone();
                    let rb = remote_blob.clone();
                    tokio::task::spawn_blocking(move || {
                        dbf.heal_transcript_push_semantically_synced(
                            &meeting_id,
                            &rb,
                            remote_version,
                        )
                    })
                    .await
                    .ok();
                    succeeded.push((
                        transcript_document_table.to_string(),
                        snap.meeting_id.clone(),
                    ));
                    continue;
                }
                // Local version is behind remote — stale device (e.g. row_version=1 created by
                // heal_transcript_documents_for_cloud_sync while remote already has a higher
                // version). Adopt remote silently; no user-facing conflict.
                if snap.row_version < remote_version {
                    log::info!(
                        "cloud sync push transcript_document {}: local v{} is stale (remote v{}); adopting remote",
                        snap.meeting_id,
                        snap.row_version,
                        remote_version,
                    );
                    let dbf = db.clone();
                    let remote_row_for_heal = remote_row;
                    tokio::task::spawn_blocking(move || {
                        dbf.heal_transcript_push_stale_local(&remote_row_for_heal)
                    })
                    .await
                    .ok();
                    succeeded.push((
                        transcript_document_table.to_string(),
                        snap.meeting_id.clone(),
                    ));
                    continue;
                }
                let dbf = db.clone();
                let meeting_id = snap.meeting_id.clone();
                let local_blob = snap.content.to_vec();
                let local_version = snap.row_version;
                tokio::task::spawn_blocking(move || {
                    dbf.record_transcript_push_conflict(
                        &meeting_id,
                        local_version,
                        &local_blob,
                        remote_version,
                        &remote_blob,
                    )
                })
                .await
                .ok();
                let err = clip_push_error_message(
                    "Edit conflict: another device has a newer version. Review in session details.",
                );
                let dbf = db.clone();
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .ok();
            }
            Err(e) => {
                log::warn!(
                    "cloud sync push transcript_document {}: {}",
                    snap.meeting_id,
                    e
                );
                if is_foreign_key_error(&e) {
                    reenqueue_parent_for_retry(
                        db,
                        super::SyncPushTable::Meeting,
                        snap.meeting_id.clone(),
                    )
                    .await;
                }
                let dbf = db.clone();
                let key = vec![(
                    transcript_document_table.to_string(),
                    snap.meeting_id.clone(),
                )];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for sum_id in summary_ids {
        let summary_id = sum_id.clone();
        let db_read = db.clone();
        let snapshot =
            tokio::task::spawn_blocking(move || db_read.summary_row_for_cloud_push(&summary_id))
                .await
                .map_err(|e| format!("summary read join: {e}"))?
                .map_err(|e| format!("summary read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(summary_table.to_string(), sum_id)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(&key, "summary row missing locally")
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        if failed_meeting_ids.contains(&snap.meeting_id) {
            // Mark this summary failed too so its downstream sections/items/timestamps
            // in this same batch get the "blocked by parent" reason instead of an FK
            // error from the remote.
            failed_summary_ids.insert(snap.id.clone());
            revert_child_blocked_by_parent(
                db,
                summary_table,
                snap.id.clone(),
                meeting_table,
                &snap.meeting_id,
            )
            .await?;
            continue;
        }

        match super::turso::upsert_summary_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((summary_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push summary {}: {}", snap.id, e);
                failed_summary_ids.insert(snap.id.clone());
                if is_foreign_key_error(&e) {
                    reenqueue_parent_for_retry(
                        db,
                        super::SyncPushTable::Meeting,
                        snap.meeting_id.clone(),
                    )
                    .await;
                }
                let dbf = db.clone();
                let key = vec![(summary_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for sec_id in summary_section_ids {
        let section_id = sec_id.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.summary_section_row_for_cloud_push(&section_id)
        })
        .await
        .map_err(|e| format!("summary_section read join: {e}"))?
        .map_err(|e| format!("summary_section read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(summary_section_table.to_string(), sec_id)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "summary_section row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        if failed_summary_ids.contains(&snap.summary_id) {
            revert_child_blocked_by_parent(
                db,
                summary_section_table,
                snap.id.clone(),
                summary_table,
                &snap.summary_id,
            )
            .await?;
            continue;
        }

        match super::turso::upsert_summary_section_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((summary_section_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push summary_section {}: {}", snap.id, e);
                if is_foreign_key_error(&e) {
                    reenqueue_parent_for_retry(
                        db,
                        super::SyncPushTable::Summary,
                        snap.summary_id.clone(),
                    )
                    .await;
                }
                let dbf = db.clone();
                let key = vec![(summary_section_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for item_id in summary_action_item_ids {
        let aid = item_id.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.summary_action_item_row_for_cloud_push(&aid)
        })
        .await
        .map_err(|e| format!("summary_action_item read join: {e}"))?
        .map_err(|e| format!("summary_action_item read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(summary_action_item_table.to_string(), item_id)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "summary_action_item row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        if failed_summary_ids.contains(&snap.summary_id) {
            revert_child_blocked_by_parent(
                db,
                summary_action_item_table,
                snap.id.clone(),
                summary_table,
                &snap.summary_id,
            )
            .await?;
            continue;
        }

        match super::turso::upsert_summary_action_item_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((summary_action_item_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push summary_action_item {}: {}", snap.id, e);
                if is_foreign_key_error(&e) {
                    reenqueue_parent_for_retry(
                        db,
                        super::SyncPushTable::Summary,
                        snap.summary_id.clone(),
                    )
                    .await;
                }
                let dbf = db.clone();
                let key = vec![(summary_action_item_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for ts_id in summary_timestamp_ids {
        let tid = ts_id.clone();
        let db_read = db.clone();
        let snapshot =
            tokio::task::spawn_blocking(move || db_read.summary_timestamp_row_for_cloud_push(&tid))
                .await
                .map_err(|e| format!("summary_timestamp read join: {e}"))?
                .map_err(|e| format!("summary_timestamp read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(summary_timestamp_table.to_string(), ts_id)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "summary_timestamp row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        if failed_summary_ids.contains(&snap.summary_id) {
            revert_child_blocked_by_parent(
                db,
                summary_timestamp_table,
                snap.id.clone(),
                summary_table,
                &snap.summary_id,
            )
            .await?;
            continue;
        }

        match super::turso::upsert_summary_timestamp_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((summary_timestamp_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push summary_timestamp {}: {}", snap.id, e);
                if is_foreign_key_error(&e) {
                    reenqueue_parent_for_retry(
                        db,
                        super::SyncPushTable::Summary,
                        snap.summary_id.clone(),
                    )
                    .await;
                }
                let dbf = db.clone();
                let key = vec![(summary_timestamp_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    for nid in private_note_ids {
        let note_id = nid.clone();
        let db_read = db.clone();
        let snapshot =
            tokio::task::spawn_blocking(move || db_read.private_note_row_for_cloud_push(&note_id))
                .await
                .map_err(|e| format!("private_note read join: {e}"))?
                .map_err(|e| format!("private_note read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(private_note_table.to_string(), nid)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(&key, "private_note row missing locally")
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        if failed_meeting_ids.contains(&snap.meeting_id) {
            revert_child_blocked_by_parent(
                db,
                private_note_table,
                snap.id.clone(),
                meeting_table,
                &snap.meeting_id,
            )
            .await?;
            continue;
        }

        match super::turso::upsert_private_note_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((private_note_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push private_note {}: {}", snap.id, e);
                if is_foreign_key_error(&e) {
                    reenqueue_parent_for_retry(
                        db,
                        super::SyncPushTable::Meeting,
                        snap.meeting_id.clone(),
                    )
                    .await;
                }
                let dbf = db.clone();
                let key = vec![(private_note_table.to_string(), snap.id.clone())];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    // --- session_chat_message push ---
    for msg_id_str in session_chat_message_ids {
        let msg_id = msg_id_str.clone();
        let snap = match tokio::task::spawn_blocking({
            let db_read = db.clone();
            move || db_read.session_chat_message_row_for_cloud_push(&msg_id)
        })
        .await
        .map_err(|e| format!("session_chat_message read join: {e}"))?
        .map_err(|e| format!("session_chat_message read: {e}"))?
        {
            Some(r) => r,
            None => {
                let dbf = db.clone();
                let key = vec![(session_chat_message_table.to_string(), msg_id_str)];
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(
                        &key,
                        "session_chat_message row missing locally",
                    )
                })
                .await
                .map_err(|e| format!("revert missing join: {e}"))?
                .map_err(|e| format!("revert missing: {e}"))?;
                continue;
            }
        };

        let snap_id = snap.id.clone();
        match super::turso::upsert_session_chat_message_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((session_chat_message_table.to_string(), snap_id)),
            Err(e) => {
                log::warn!("cloud sync push session_chat_message {}: {}", snap_id, e);
                let dbf = db.clone();
                let key = vec![(session_chat_message_table.to_string(), snap_id)];
                let err = clip_push_error_message(&e);
                tokio::task::spawn_blocking(move || {
                    dbf.sync_revert_in_flight_to_pending_push(&key, &err)
                })
                .await
                .map_err(|e2| format!("revert after upsert join: {e2}"))?
                .map_err(|e2| format!("revert after upsert: {e2}"))?;
            }
        }
    }

    if !succeeded.is_empty() {
        let dbc = db.clone();
        let keys = succeeded.clone();
        tokio::task::spawn_blocking(move || dbc.sync_mark_in_flight_as_clean(&keys, None))
            .await
            .map_err(|e| format!("mark clean join: {e}"))?
            .map_err(|e| format!("mark clean: {e}"))?;
    }

    Ok(true)
}

/// Spawns the event-driven sync worker. Call from `main` setup after `DbHandle` is ready.
///
/// The worker awaits [`super::notifier::notified`] (pulsed by every local write that goes into
/// `sync_state`) and a long idle timeout in parallel. Whichever fires first triggers one
/// [`run_cloud_sync_tick`] after a short debounce that coalesces bursts of enqueues from a
/// single transaction.
pub fn spawn_background_worker(db: std::sync::Arc<crate::db::DbHandle>) {
    if !should_spawn_background_worker() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // Brief startup grace so the first tick can run after synchronous session
        // restoration in `main.rs::setup` without racing the notifier.
        tokio::time::sleep(Duration::from_millis(500)).await;

        // Ensure the remote Turso schema exists before the first push tick.
        // Idempotent + caches after the first success; logs on failure but
        // doesn't block — the push tick itself surfaces auth / network errors
        // through `sync_state.last_error`.
        if let Err(e) = super::turso_bootstrap::ensure_schema().await {
            log::warn!("[lumen] cloud sync: Turso schema bootstrap failed: {e}");
        }

        let db_purge = db.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            db_purge.purge_old_sync_conflicts()?;
            db_purge.auto_resolve_conflicts_for_deleted_meetings()
        })
        .await;
        let mut last_outcome = run_cloud_sync_tick_bounded(&db).await;

        loop {
            let wait_secs = match last_outcome {
                SyncTickOutcome::Clean => IDLE_INTERVAL_SECS,
                SyncTickOutcome::NeedsRetry => RETRY_INTERVAL_SECS,
                SyncTickOutcome::Paused => IDLE_INTERVAL_SECS,
            };
            let idle = tokio::time::sleep(Duration::from_secs(wait_secs));
            tokio::pin!(idle);
            tokio::select! {
                _ = super::notifier::notified() => {
                    // Debounce: collapse any further pulses arriving in the same burst. We use
                    // a sleep (rather than draining a counted queue) because additional pulses
                    // do not change the work we need to do — they only ask us to run sooner.
                    let debounce_ms = if super::notifier::is_recording_active() {
                        DEBOUNCE_RECORDING_MS
                    } else {
                        DEBOUNCE_IDLE_MS
                    };
                    tokio::time::sleep(Duration::from_millis(debounce_ms)).await;
                }
                _ = &mut idle => {}
            }
            last_outcome = run_cloud_sync_tick_bounded(&db).await;
        }
    });
}

/// Best-effort upload during quit. Push-only, capped rounds — avoids wedging the UI behind a
/// full sync tick (pull + dozens of `spawn_blocking` batches) while the window is closing.
async fn run_shutdown_push_flush(db: &std::sync::Arc<crate::db::DbHandle>) {
    if cloud_sync_paused_from_settings() || !should_spawn_background_worker() {
        return;
    }
    let _tick_guard = cloud_sync_tick_mutex().lock().await;

    if crate::sync::supabase_auth::is_supabase_env_configured()
        && !super::turso::uses_env_token_as_turso_bearer()
    {
        if let Err(e) = crate::sync::supabase_auth::ensure_fresh_access_token().await {
            log::warn!("shutdown sync: session refresh: {e}");
        }
    }

    let remote_reachable = match super::turso::remote_credentials() {
        Some((url, token)) => match super::turso::ping_remote(&url, &token).await {
            Ok(()) => true,
            Err(e) => {
                log::warn!("shutdown sync: Turso ping failed: {e}");
                false
            }
        },
        None => false,
    };

    if !remote_reachable {
        return;
    }

    let _ = tokio::task::spawn_blocking(crate::cloud::usage::try_flush_pending).await;

    const SHUTDOWN_PUSH_ROUNDS: u32 = 3;
    let mut defer_locked_transcripts = false;
    for round in 0..SHUTDOWN_PUSH_ROUNDS {
        match push_once_after_ping(db, &mut defer_locked_transcripts).await {
            Err(e) => {
                log::warn!("shutdown sync push: {e}");
                break;
            }
            Ok(false) => break,
            Ok(true) if round + 1 == SHUTDOWN_PUSH_ROUNDS => {
                log::info!("shutdown sync: stopped after {SHUTDOWN_PUSH_ROUNDS} push batches");
            }
            Ok(true) => {}
        }
    }
}

/// Runs a final sync tick during application shutdown, bounded by `deadline`. Used by
/// `main.rs` to intercept the close request so a user who quits right after a meeting still
/// has their library uploaded. Best-effort — if the deadline elapses we leave any rows still
/// `pending_push` for the next launch.
pub async fn flush_with_deadline(db: std::sync::Arc<crate::db::DbHandle>, deadline: Duration) {
    if !should_spawn_background_worker() {
        return;
    }
    match timeout(deadline, run_shutdown_push_flush(&db)).await {
        Ok(()) => {}
        Err(_) => log::warn!(
            "cloud sync shutdown flush: deadline elapsed after {} ms (uploads will resume on next launch)",
            deadline.as_millis()
        ),
    }
}

#[cfg(test)]
mod pull_deferral_tests {
    use super::should_defer_pull_after_push;
    use crate::db::DbHandle;
    use crate::sync::SyncPushTable;

    fn queued_changes(summaries: usize) -> DbHandle {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_test_conn(|conn| {
            conn.execute("DELETE FROM sync_state", []).unwrap();
            for n in 0..75 {
                DbHandle::sync_enqueue_row_push_conn(
                    conn,
                    SyncPushTable::TranscriptDocument,
                    &format!("synthetic-transcript-{n}"),
                )
                .unwrap();
            }
            for n in 0..summaries {
                DbHandle::sync_enqueue_row_push_conn(
                    conn,
                    SyncPushTable::Summary,
                    &format!("synthetic-summary-{n}"),
                )
                .unwrap();
            }
        });
        db
    }

    #[test]
    fn locked_only_backlog_allows_downloads_after_push() {
        let db = queued_changes(0);
        assert!(!should_defer_pull_after_push(&db, true, true));
        assert_eq!(db.sync_pending_count().unwrap(), 75);
        assert!(should_defer_pull_after_push(&db, true, false));
    }

    #[test]
    fn eligible_backlog_keeps_upload_priority_until_it_drains() {
        let db = queued_changes(31);
        assert!(should_defer_pull_after_push(&db, true, true));
        let claimed = db
            .sync_claim_pending_push_batch_with_transcript_deferral(50, true)
            .unwrap();
        assert_eq!(claimed.len(), 31);
        assert!(
            should_defer_pull_after_push(&db, true, true),
            "in-flight uploads still count toward upload priority"
        );
        let keys = claimed
            .into_iter()
            .map(|r| (r.table_name, r.row_id))
            .collect::<Vec<_>>();
        db.sync_mark_in_flight_as_clean(&keys, None).unwrap();
        assert!(!should_defer_pull_after_push(&db, true, true));
        assert_eq!(db.sync_pending_count().unwrap(), 75);
    }

    #[test]
    fn small_eligible_backlog_allows_pull_but_read_failure_keeps_deferral() {
        let db = queued_changes(30);
        assert!(!should_defer_pull_after_push(&db, true, true));
        db.with_test_conn(|conn| conn.execute("DROP TABLE sync_state", []).unwrap());
        assert!(should_defer_pull_after_push(&db, true, true));
    }
}

#[cfg(test)]
mod tick_timeout_tests {
    use super::tick_timeout_for_pending;

    #[test]
    fn base_timeout_without_queue() {
        assert_eq!(tick_timeout_for_pending(0), 180);
    }

    #[test]
    fn scales_with_pending_rows() {
        assert_eq!(tick_timeout_for_pending(100), 380);
    }

    #[test]
    fn caps_at_max() {
        assert_eq!(tick_timeout_for_pending(500), 600);
    }
}

#[cfg(test)]
mod max_push_rounds_tests {
    use super::clamp_push_rounds;
    use super::parse_max_push_rounds_env_value;

    #[test]
    fn parse_accepts_unsigned() {
        assert_eq!(parse_max_push_rounds_env_value(""), None);
        assert_eq!(parse_max_push_rounds_env_value("abc"), None);
        assert_eq!(parse_max_push_rounds_env_value("0"), Some(0));
        assert_eq!(parse_max_push_rounds_env_value("15"), Some(15));
    }

    #[test]
    fn clamp_respects_bounds() {
        assert_eq!(clamp_push_rounds(0), 1);
        assert_eq!(clamp_push_rounds(1), 1);
        assert_eq!(clamp_push_rounds(200), 200);
        assert_eq!(clamp_push_rounds(201), 200);
    }
}

#[cfg(test)]
mod cloud_sync_tick_active_tests {
    use super::cloud_sync_tick_active;

    #[test]
    fn idle_tick_not_marked_active_outside_run() {
        assert!(!cloud_sync_tick_active());
    }
}

#[cfg(test)]
mod missing_table_parser_tests {
    use super::extract_missing_table_from_error;

    #[test]
    fn parses_main_qualified_table_from_hrana_error() {
        let msg = "meeting upsert: Hrana: `stream error: `Error { message: \"SQLite error: no such table: main.transcript_segment\", code: \"SQLITE_UNKNOWN\" }`";
        assert_eq!(
            extract_missing_table_from_error(msg).as_deref(),
            Some("transcript_segment")
        );
    }

    #[test]
    fn parses_unqualified_table_name() {
        let msg = "SQLite error: no such table: speaker";
        assert_eq!(
            extract_missing_table_from_error(msg).as_deref(),
            Some("speaker")
        );
    }

    #[test]
    fn returns_none_when_message_unrelated() {
        assert!(extract_missing_table_from_error("FOREIGN KEY constraint failed").is_none());
        assert!(extract_missing_table_from_error("").is_none());
    }
}

#[cfg(test)]
mod foreign_key_detect_tests {
    use super::is_foreign_key_error;

    #[test]
    fn matches_hrana_fk_phrasing() {
        assert!(is_foreign_key_error(
            "recording upsert: Hrana: stream error: SQLite error: FOREIGN KEY constraint failed"
        ));
    }

    #[test]
    fn rejects_unrelated_errors() {
        assert!(!is_foreign_key_error("UNIQUE constraint failed"));
        assert!(!is_foreign_key_error("no such table: foo"));
    }
}

#[cfg(test)]
mod auto_heal_diagnostic_tests {
    //! Verify the user-facing diagnostic surfaces the right offender names and
    //! the right "what should I do" remedy for each combination of
    //! `(any_dropped, any_stuck)`. This is the part most likely to regress as
    //! we tune the message wording.

    use super::summarize_auto_heal_outcome;
    use crate::sync::turso::OrphanScanResult;

    fn result(dropped: &[&str], stuck: &[&str]) -> OrphanScanResult {
        OrphanScanResult {
            dropped: dropped.iter().map(|s| s.to_string()).collect(),
            stuck_references: stuck.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn dropped_only_reports_clean_heal_and_is_recoverable() {
        let out = summarize_auto_heal_outcome(
            "transcript_segment",
            "meeting upsert",
            &result(&["trigger trg_meeting_to_segment"], &[]),
        );
        assert!(out.recoverable, "clean heal should let caller retry");
        assert!(out.diagnostic.contains("Auto-healed Turso schema"));
        assert!(out.diagnostic.contains("trigger trg_meeting_to_segment"));
        assert!(out.diagnostic.contains("Sync will retry on the next tick"));
        assert_eq!(out.log_dropped, "trigger trg_meeting_to_segment");
        assert!(out.log_stuck.is_empty());
    }

    #[test]
    fn stuck_only_names_offender_and_is_not_recoverable() {
        // The historic case: nothing droppable, but `private_note` still has
        // an FK to `transcript_segment`. Diagnostic must surface the table
        // name so the user knows what to recreate.
        let out = summarize_auto_heal_outcome(
            "transcript_segment",
            "meeting upsert",
            &result(&[], &["table `private_note`"]),
        );
        assert!(!out.recoverable);
        assert!(out.diagnostic.contains("Remote rejected meeting upsert"));
        assert!(out
            .diagnostic
            .contains("missing table `transcript_segment`"));
        assert!(
            out.diagnostic.contains("table `private_note`"),
            "stuck offender name must be in the diagnostic: {}",
            out.diagnostic
        );
        assert!(out
            .diagnostic
            .contains("docs/sql/turso-baseline-schema.sql"));
        assert!(out
            .diagnostic
            .contains("docs/sql/turso-flush-replicated-tables.sql"));
        assert!(out.log_dropped.is_empty());
        assert_eq!(out.log_stuck, "table `private_note`");
    }

    #[test]
    fn partial_heal_reports_both_lists_and_is_not_recoverable() {
        // Dropped one trigger but a regular table FK still pins us. Caller
        // must NOT retry — same error would recur. Diagnostic must show both
        // what we fixed AND what's left.
        let out = summarize_auto_heal_outcome(
            "speaker",
            "recording upsert",
            &result(
                &["trigger trg_speaker_propagate"],
                &["table `voice_profile_old`"],
            ),
        );
        assert!(!out.recoverable);
        assert!(out
            .diagnostic
            .contains("Auto-healed part of the Turso schema"));
        assert!(out
            .diagnostic
            .contains("dropped trigger trg_speaker_propagate"));
        assert!(out
            .diagnostic
            .contains("Still stuck: table `voice_profile_old`"));
    }

    #[test]
    fn empty_scan_directs_user_at_canonical_remedy() {
        // No orphan triggers/views/indexes AND no regular table referencing
        // the missing name — yet the upsert still fails. Most likely a
        // libsql server-side cache. Surface the right action.
        let out =
            summarize_auto_heal_outcome("transcript_segment", "meeting upsert", &result(&[], &[]));
        assert!(!out.recoverable);
        assert!(out
            .diagnostic
            .contains("no remaining object in `sqlite_master` mentions it"));
        assert!(out.diagnostic.contains("Restart Lumen"));
        assert!(out
            .diagnostic
            .contains("docs/sql/turso-baseline-schema.sql"));
    }

    #[test]
    fn dropped_summary_joins_multiple_objects() {
        let out = summarize_auto_heal_outcome(
            "transcript_segment",
            "meeting upsert",
            &result(
                &[
                    "trigger trg_a",
                    "view v_b",
                    "index idx_c",
                    "table transcript_segment_fts",
                ],
                &[],
            ),
        );
        assert!(out.recoverable);
        assert!(out
            .diagnostic
            .contains("trigger trg_a, view v_b, index idx_c, table transcript_segment_fts"));
    }

    #[test]
    fn stuck_summary_joins_multiple_tables() {
        let out = summarize_auto_heal_outcome(
            "transcript_segment",
            "meeting upsert",
            &result(&[], &["table `private_note`", "table `legacy_thing`"]),
        );
        assert!(out
            .diagnostic
            .contains("table `private_note`, table `legacy_thing`"));
    }
}

#[cfg(test)]
mod last_successful_sync_persistence_tests {
    use super::{
        hydrate_last_successful_sync_from_db, last_successful_sync_at_unix_ms,
        APP_META_CLOUD_SYNC_LAST_SUCCESS_MS,
    };
    use crate::db::DbHandle;

    #[test]
    fn hydrates_last_successful_sync_from_app_meta() {
        let db = DbHandle::open_in_memory().unwrap();
        db.set_app_meta_i64(APP_META_CLOUD_SYNC_LAST_SUCCESS_MS, 1_700_000_000_000)
            .unwrap();
        hydrate_last_successful_sync_from_db(&db);
        assert_eq!(last_successful_sync_at_unix_ms(), Some(1_700_000_000_000));
    }
}

#[cfg(test)]
mod legacy_transcript_tests;
