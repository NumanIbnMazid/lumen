//! Background push tick (brief 0014).
//!
//! When `LUMEN_CLOUD_SYNC_URL` is non-empty, a Tokio interval task runs every
//! two minutes. If Turso auth is available (`LUMEN_CLOUD_SYNC_AUTH_TOKEN` or a signed-in Supabase
//! access JWT), the tick pings the
//! remote libSQL endpoint. After a **successful** ping it claims a batch of
//! `pending_push` rows, upserts in dependency order (`meeting` → `device` → `voice_profile` →
//! `voice_embedding` → `voice_profile_identifier` → `speaker` →
//! `speaker_embedding` → `recording` → `transcript_segment` → `summary` →
//! `summary_section` → `summary_action_item` → `summary_timestamp` →
//! `private_note`), then marks rows `clean` or reverts with `last_error`. Other
//! tables are reverted until their push paths exist. After ping it runs up to
//! [`max_push_rounds_per_tick`] push batches per tick (configurable), then two Turso → local pulls
//! ([`super::pull_tick::pull_once_after_ping`]) so large backlogs spread across ticks unless the cap
//! is raised.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Mutex as StdMutex, OnceLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use tokio::sync::Mutex;
use tokio::time::MissedTickBehavior;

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

const MAX_PUSH_ROUNDS_ENV: &str = "LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS";
const DEFAULT_MAX_PUSH_ROUNDS: u32 = 40;
const ABS_MAX_PUSH_ROUNDS_CAP: u32 = 200;

fn parse_max_push_rounds_env_value(s: &str) -> Option<u32> {
    if s.is_empty() {
        return None;
    }
    s.parse::<u32>().ok()
}

fn clamp_push_rounds(n: u32) -> u32 {
    n.clamp(1, ABS_MAX_PUSH_ROUNDS_CAP)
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
    let mut it = msg.chars();
    let head: String = it.by_ref().take(MAX_CHARS).collect();
    if it.next().is_none() {
        head
    } else {
        format!("{head}…")
    }
}

/// Runs one interval tick: optional Turso ping, then push and meeting pull when ping succeeded.
pub async fn run_cloud_sync_tick(db: &std::sync::Arc<crate::db::DbHandle>) {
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
            if std::env::var("LUMEN_CLOUD_SYNC_URL")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                set_last_turso_ping_diagnostic(Some(
                    "Missing Turso bearer: set LUMEN_CLOUD_SYNC_AUTH_TOKEN or sign in so Supabase can supply a JWT.",
                ));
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

    if remote_reachable {
        let max_push_rounds = max_push_rounds_per_tick();
        for round in 0..max_push_rounds {
            match push_once_after_ping(db).await {
                Err(e) => {
                    log::warn!("cloud sync push: {e}");
                    break;
                }
                Ok(false) => break,
                Ok(true) => {
                    if round + 1 == max_push_rounds {
                        log::info!(
                            "cloud sync push: stopped after {max_push_rounds} batches (env {MAX_PUSH_ROUNDS_ENV}; queue may still have rows)"
                        );
                    }
                }
            }
        }
        if let Err(e) = super::pull_tick::pull_once_after_ping(db).await {
            log::warn!("cloud sync pull (1): {e}");
        }
        if let Err(e) = super::pull_tick::pull_once_after_ping(db).await {
            log::warn!("cloud sync pull (2): {e}");
        }
    }
}

/// One push batch after a successful ping. Returns `Ok(true)` if work was claimed (more batches may
/// be needed), `Ok(false)` if there was nothing to send.
async fn push_once_after_ping(db: &std::sync::Arc<crate::db::DbHandle>) -> Result<bool, String> {
    let (url, token) = super::turso::remote_credentials().ok_or("remote credentials missing")?;

    let db_claim = db.clone();
    let claimed = tokio::task::spawn_blocking(move || db_claim.sync_claim_pending_push_batch(50))
        .await
        .map_err(|e| format!("sync claim join: {e}"))?
        .map_err(|e| format!("sync claim: {e}"))?;

    if claimed.is_empty() {
        return Ok(false);
    }

    let meeting_table = super::SyncPushTable::Meeting.as_str();
    let device_table = super::SyncPushTable::Device.as_str();
    let voice_profile_table = super::SyncPushTable::VoiceProfile.as_str();
    let voice_embedding_table = super::SyncPushTable::VoiceEmbedding.as_str();
    let voice_profile_identifier_table = super::SyncPushTable::VoiceProfileIdentifier.as_str();
    let speaker_table = super::SyncPushTable::Speaker.as_str();
    let speaker_embedding_table = super::SyncPushTable::SpeakerEmbedding.as_str();
    let recording_table = super::SyncPushTable::Recording.as_str();
    let transcript_table = super::SyncPushTable::TranscriptSegment.as_str();
    let summary_table = super::SyncPushTable::Summary.as_str();
    let summary_section_table = super::SyncPushTable::SummarySection.as_str();
    let summary_action_item_table = super::SyncPushTable::SummaryActionItem.as_str();
    let summary_timestamp_table = super::SyncPushTable::SummaryTimestamp.as_str();
    let private_note_table = super::SyncPushTable::PrivateNote.as_str();
    let mut unsupported: Vec<(String, String)> = Vec::new();
    let mut meeting_ids: Vec<String> = Vec::new();
    let mut device_ids: Vec<String> = Vec::new();
    let mut voice_profile_ids: Vec<String> = Vec::new();
    let mut voice_embedding_ids: Vec<String> = Vec::new();
    let mut voice_profile_identifier_ids: Vec<String> = Vec::new();
    let mut speaker_ids: Vec<String> = Vec::new();
    let mut speaker_embedding_ids: Vec<String> = Vec::new();
    let mut recording_ids: Vec<String> = Vec::new();
    let mut transcript_segment_ids: Vec<String> = Vec::new();
    let mut summary_ids: Vec<String> = Vec::new();
    let mut summary_section_ids: Vec<String> = Vec::new();
    let mut summary_action_item_ids: Vec<String> = Vec::new();
    let mut summary_timestamp_ids: Vec<String> = Vec::new();
    let mut private_note_ids: Vec<String> = Vec::new();
    for row in &claimed {
        match row.table_name.as_str() {
            t if t == meeting_table => meeting_ids.push(row.row_id.clone()),
            t if t == device_table => device_ids.push(row.row_id.clone()),
            t if t == voice_profile_table => voice_profile_ids.push(row.row_id.clone()),
            t if t == voice_embedding_table => voice_embedding_ids.push(row.row_id.clone()),
            t if t == voice_profile_identifier_table => {
                voice_profile_identifier_ids.push(row.row_id.clone())
            }
            t if t == speaker_table => speaker_ids.push(row.row_id.clone()),
            t if t == speaker_embedding_table => speaker_embedding_ids.push(row.row_id.clone()),
            t if t == recording_table => recording_ids.push(row.row_id.clone()),
            t if t == transcript_table => transcript_segment_ids.push(row.row_id.clone()),
            t if t == summary_table => summary_ids.push(row.row_id.clone()),
            t if t == summary_section_table => summary_section_ids.push(row.row_id.clone()),
            t if t == summary_action_item_table => summary_action_item_ids.push(row.row_id.clone()),
            t if t == summary_timestamp_table => summary_timestamp_ids.push(row.row_id.clone()),
            t if t == private_note_table => private_note_ids.push(row.row_id.clone()),
            _ => unsupported.push((row.table_name.clone(), row.row_id.clone())),
        }
    }

    if !unsupported.is_empty() {
        let dbu = db.clone();
        let keys = unsupported.clone();
        tokio::task::spawn_blocking(move || {
            dbu.sync_revert_in_flight_to_pending_push(
                &keys,
                "push: unsupported sync_state.table_name (schema drift?)",
            )
        })
        .await
        .map_err(|e| format!("revert unsupported join: {e}"))?
        .map_err(|e| format!("revert unsupported: {e}"))?;
    }

    let remote_db = libsql::Builder::new_remote(url, token)
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    let remote_conn = remote_db
        .connect()
        .map_err(|e| format!("libsql connect: {e}"))?;

    let mut succeeded: Vec<(String, String)> = Vec::new();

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

    for vpid in voice_profile_ids {
        let profile_id = vpid.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.voice_profile_row_for_cloud_push(&profile_id)
        })
        .await
        .map_err(|e| format!("voice_profile read join: {e}"))?
        .map_err(|e| format!("voice_profile read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(voice_profile_table.to_string(), vpid)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(&key, "voice_profile row missing locally")
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_voice_profile_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((voice_profile_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push voice_profile {}: {}", snap.id, e);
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

    for ve_id in voice_embedding_ids {
        let embedding_id = ve_id.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.voice_embedding_row_for_cloud_push(&embedding_id)
        })
        .await
        .map_err(|e| format!("voice_embedding read join: {e}"))?
        .map_err(|e| format!("voice_embedding read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(voice_embedding_table.to_string(), ve_id)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "voice_embedding row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_voice_embedding_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((voice_embedding_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push voice_embedding {}: {}", snap.id, e);
                let dbf = db.clone();
                let key = vec![(voice_embedding_table.to_string(), snap.id.clone())];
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
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.voice_profile_identifier_row_for_cloud_push(&ident_id)
        })
        .await
        .map_err(|e| format!("voice_profile_identifier read join: {e}"))?
        .map_err(|e| format!("voice_profile_identifier read: {e}"))?;

        let Some(snap) = snapshot else {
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
        };

        match super::turso::upsert_voice_profile_identifier_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((voice_profile_identifier_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!(
                    "cloud sync push voice_profile_identifier {}: {}",
                    snap.id,
                    e
                );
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

    for spk in speaker_ids {
        let speaker_id = spk.clone();
        let db_read = db.clone();
        let snapshot =
            tokio::task::spawn_blocking(move || db_read.speaker_row_for_cloud_push(&speaker_id))
                .await
                .map_err(|e| format!("speaker read join: {e}"))?
                .map_err(|e| format!("speaker read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(speaker_table.to_string(), spk)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(&key, "speaker row missing locally")
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_speaker_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((speaker_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push speaker {}: {}", snap.id, e);
                let dbf = db.clone();
                let key = vec![(speaker_table.to_string(), snap.id.clone())];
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

    for se_id in speaker_embedding_ids {
        let speaker_id = se_id.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.speaker_embedding_row_for_cloud_push(&speaker_id)
        })
        .await
        .map_err(|e| format!("speaker_embedding read join: {e}"))?
        .map_err(|e| format!("speaker_embedding read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(speaker_embedding_table.to_string(), se_id)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "speaker_embedding row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_speaker_embedding_remote(&remote_conn, &snap).await {
            Ok(()) => {
                succeeded.push((speaker_embedding_table.to_string(), snap.speaker_id.clone()))
            }
            Err(e) => {
                log::warn!(
                    "cloud sync push speaker_embedding {}: {}",
                    snap.speaker_id,
                    e
                );
                let dbf = db.clone();
                let key = vec![(speaker_embedding_table.to_string(), snap.speaker_id.clone())];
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

        match super::turso::upsert_recording_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((recording_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push recording {}: {}", snap.id, e);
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

    for sid in transcript_segment_ids {
        let segment_id = sid.clone();
        let db_read = db.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            db_read.transcript_segment_row_for_cloud_push(&segment_id)
        })
        .await
        .map_err(|e| format!("transcript_segment read join: {e}"))?
        .map_err(|e| format!("transcript_segment read: {e}"))?;

        let Some(snap) = snapshot else {
            let dbf = db.clone();
            let key = vec![(transcript_table.to_string(), sid)];
            tokio::task::spawn_blocking(move || {
                dbf.sync_revert_in_flight_to_pending_push(
                    &key,
                    "transcript_segment row missing locally",
                )
            })
            .await
            .map_err(|e| format!("revert missing join: {e}"))?
            .map_err(|e| format!("revert missing: {e}"))?;
            continue;
        };

        match super::turso::upsert_transcript_segment_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((transcript_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push transcript_segment {}: {}", snap.id, e);
                let dbf = db.clone();
                let key = vec![(transcript_table.to_string(), snap.id.clone())];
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

        match super::turso::upsert_summary_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((summary_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push summary {}: {}", snap.id, e);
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

        match super::turso::upsert_summary_section_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((summary_section_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push summary_section {}: {}", snap.id, e);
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

        match super::turso::upsert_summary_action_item_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((summary_action_item_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push summary_action_item {}: {}", snap.id, e);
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

        match super::turso::upsert_summary_timestamp_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((summary_timestamp_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push summary_timestamp {}: {}", snap.id, e);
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

        match super::turso::upsert_private_note_remote(&remote_conn, &snap).await {
            Ok(()) => succeeded.push((private_note_table.to_string(), snap.id.clone())),
            Err(e) => {
                log::warn!("cloud sync push private_note {}: {}", snap.id, e);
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

/// Spawns a low-frequency interval task. Call from `main` setup after `DbHandle` is ready.
pub fn spawn_background_worker(db: std::sync::Arc<crate::db::DbHandle>) {
    if !should_spawn_background_worker() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(120));
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            run_cloud_sync_tick(&db).await;
        }
    });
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
