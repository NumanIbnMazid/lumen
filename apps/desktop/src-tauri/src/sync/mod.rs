//! Cloud library sync (brief 0014).
//!
//! Supabase password auth and refresh live in [`supabase_auth`] (brief 0014 §A). This module holds
//! the shared vocabulary for
//! `sync_state.state` and table names so [`crate::db::DbHandle`] can enqueue
//! rows when local data changes.
//!
//! [`DbHandle::sync_claim_pending_push_batch`] is used by [`push_tick`] after a
//! successful Turso ping; claims are ordered like the push worker (parents before children),
//! not raw `table_name` lexicographic order. On every process start we call
//! [`DbHandle::recover_sync_queue_stale_in_flight`] so a crash mid-push does not
//! strand rows in `in_flight` forever.
//!
//! [`push_tick`] starts a background interval when `LUMEN_CLOUD_SYNC_URL` is
//! set; Turso push/pull runs only when [`turso::remote_credentials`] succeeds: URL + bearer **and**
//! a signed-in Supabase user (or `LUMEN_CLOUD_SYNC_HEADLESS=1` with `LUMEN_CLOUD_SYNC_AUTH_TOKEN`).
//! The bearer is `LUMEN_CLOUD_SYNC_AUTH_TOKEN` when set, otherwise the Supabase access JWT from
//! [`supabase_auth`] when signed in. It pings Turso via [`turso`],
//! pushes local changes, then runs [`pull_tick::pull_once_after_ping`] to
//! merge remote rows in dependency order using per-table cursors in
//! `sync_pull_cursor` (migration v19 seeds the `meeting` cursor from the legacy
//! `sync_cursor` row when present). [`cloud_sync_actor_user_id`] keys those
//! cursors and scopes Turso pull queries. Prefer signing in (Settings) so the Supabase user id is
//! used; on sign-in / session restore [`crate::db::DbHandle::stamp_cloud_actor_user_id_if_missing`]
//! fills NULL or empty `user_id` on local replicated rows and re-enqueues them for push.
//! `LUMEN_CLOUD_SYNC_USER_ID` remains a dev override when no session exists.
//!
//! The `pending_delete` `sync_state` state remains reserved for a queued tombstone path. Today,
//! permanent trash delete issues matching `DELETE`s on Turso via
//! [`turso::try_delete_remote_meeting_scope_best_effort`] when [`turso::remote_credentials`] succeed.

pub mod conflict;
pub mod notifier;
pub mod pull_tick;
pub mod push_tick;
pub mod supabase_auth;
pub mod turso;
pub mod turso_bootstrap;
pub mod voiceprint_pull;
pub mod voiceprint_wipe;

use std::sync::{Mutex, OnceLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

/// `sync_state.state` — delete should propagate to the cloud (reserved).
pub const STATE_PENDING_DELETE: &str = "pending_delete";

/// `sync_state.state` — matches server; nothing to send (reserved).
pub const STATE_CLEAN: &str = "clean";

/// `sync_state.state` — row is dirty and should be upserted to the cloud.
pub const STATE_PENDING_PUSH: &str = "pending_push";

/// `sync_state.state` — a round-trip is in progress (worker must not clobber).
pub const STATE_IN_FLIGHT: &str = "in_flight";

/// Placeholder `sync_pull_cursor.user_id` / row `user_id` filter until Supabase auth supplies
/// `auth.uid()` (brief 0014 §A). Non-empty [`cloud_sync_actor_user_id`] tightens Turso pull queries.
pub const SYNC_PULL_DEFAULT_USER_ID: &str = "";

/// SQL fragment for Turso pull queries: when `scope_user_id` is non-empty, return rows owned by
/// that account **and** legacy rows with empty `user_id` (created before sign-in). Without the
/// legacy branch, a signed-in device never pulls transcript/recording/device rows another machine
/// pushed while still unsigned — cross-device sync appears broken.
pub const PULL_USER_SCOPE_SQL: &str =
    "(?2 = '' OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '')";

static CLOUD_SYNC_APP: OnceLock<Mutex<Option<AppHandle>>> = OnceLock::new();

/// Called once from `main` so pull apply can notify the React shell.
pub fn register_cloud_sync_emitter(app: AppHandle) {
    let cell = CLOUD_SYNC_APP.get_or_init(|| Mutex::new(None));
    let mut g = crate::sync_util::safe_lock(cell);
    *g = Some(app);
}

/// Notifies open session views that remote transcript documents were merged locally.
pub fn emit_transcript_documents_updated(meeting_ids: &[String]) {
    if meeting_ids.is_empty() {
        return;
    }
    let cell = CLOUD_SYNC_APP.get_or_init(|| Mutex::new(None));
    let app = crate::sync_util::safe_lock(cell).clone();
    let Some(app) = app else {
        return;
    };
    #[derive(Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Payload {
        meeting_ids: Vec<String>,
    }
    let _ = app.emit(
        "transcript-documents-updated",
        Payload {
            meeting_ids: meeting_ids.to_vec(),
        },
    );
}

/// Resolved sync partition id: active Supabase session user id, else `LUMEN_CLOUD_SYNC_USER_ID`,
/// else [`SYNC_PULL_DEFAULT_USER_ID`].
pub fn cloud_sync_actor_user_id() -> String {
    if let Some(uid) = supabase_auth::session_user_id() {
        if !uid.is_empty() {
            return uid;
        }
    }
    std::env::var("LUMEN_CLOUD_SYNC_USER_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| SYNC_PULL_DEFAULT_USER_ID.to_string())
}

/// Tables that participate in the future cloud push queue (`sync_state.table_name`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncPushTable {
    Meeting,
    Device,
    UserPreferences,
    SummaryCustomTemplate,
    VoiceProfile,
    VoiceProfileIdentifier,
    Recording,
    TranscriptDocument,
    PrivateNote,
    Summary,
    SummarySection,
    SummaryActionItem,
    SummaryTimestamp,
    SessionChatMessage,
    Folder,
    Tag,
    MeetingTag,
}

/// `sync_state.row_id` for a `meeting_tag`, whose primary key is a pair
/// (LUM-0264).
///
/// The queue keys rows by a single string, so the pair is encoded into one.
/// `|` is safe as the separator because both halves are UUIDs; a delimiter
/// that could appear inside an id would make the split ambiguous, which is
/// how a tag ends up attached to the wrong meeting on the other device.
#[must_use]
pub fn meeting_tag_row_id(meeting_id: &str, tag_id: &str) -> String {
    format!("{meeting_id}|{tag_id}")
}

/// Inverse of [`meeting_tag_row_id`]. `None` when the key is not a pair, which
/// means a queue row written by a different (older or newer) build — the caller
/// drops it rather than guessing.
#[must_use]
pub fn split_meeting_tag_row_id(row_id: &str) -> Option<(&str, &str)> {
    let (meeting_id, tag_id) = row_id.split_once('|')?;
    (!meeting_id.is_empty() && !tag_id.is_empty()).then_some((meeting_id, tag_id))
}

/// Transcript bodies may leave this device (LUM-0269).
///
/// LUM-0160 pinned this to `false` because the body reached the sync service as
/// plain gzip. That containment was correct and it was also expensive: with
/// bodies never uploaded, a reinstall restored a meeting list and nothing else,
/// and every derived surface — segments, `speaker` rows, voice-library session
/// counts, search — came back empty, because all of them are materialised from
/// the document.
///
/// The versioned sealed wire format the containment was waiting for now exists
/// in [`crate::crypto::transcript_seal`], keyed by an account-scoped DEK that a
/// new device recovers from a passphrase escrow rather than minting. The seal
/// is applied at exactly one place — `turso::seal_body_for_wire` — which fails
/// closed when this device holds no key, so flipping this flag cannot put an
/// unsealed body on the wire.
pub const TRANSCRIPT_BODY_SYNC_ENABLED: bool = true;

impl SyncPushTable {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Meeting => "meeting",
            Self::Device => "device",
            Self::UserPreferences => "user_preferences",
            Self::SummaryCustomTemplate => "summary_custom_template",
            Self::VoiceProfile => "voice_profile",
            Self::VoiceProfileIdentifier => "voice_profile_identifier",
            Self::Recording => "recording",
            Self::TranscriptDocument => "transcript_document",
            Self::PrivateNote => "private_note",
            Self::Summary => "summary",
            Self::SummarySection => "summary_section",
            Self::SummaryActionItem => "summary_action_item",
            Self::SummaryTimestamp => "summary_timestamp",
            Self::SessionChatMessage => "session_chat_message",
            Self::Folder => "folder",
            Self::Tag => "tag",
            Self::MeetingTag => "meeting_tag",
        }
    }
}

/// `ORDER BY` clause (including trailing `, row_id`) so [`crate::db::DbHandle::sync_claim_pending_push_batch`]
/// claims rows in the same dependency order as [`crate::sync::push_tick`] upserts — **not**
/// lexicographic `table_name` (which would pull `device` before `meeting` and break Turso FK
/// inserts).
///
/// LUM-0264 put `folder` and `tag` at the front, ahead of `meeting`. A meeting
/// carries `folder_id`, and a `meeting_tag` names both a meeting and a tag, so
/// pushing either before the row it points at gives the other device a
/// reference to something that does not exist there yet — a dangling filing
/// that is harder to diagnose than the missing feature was.
pub const SYNC_STATE_CLAIM_ORDER_BY: &str = "CASE table_name \
  WHEN 'folder' THEN 0 \
  WHEN 'tag' THEN 1 \
  WHEN 'meeting' THEN 2 \
  WHEN 'meeting_tag' THEN 3 \
  WHEN 'device' THEN 4 \
  WHEN 'user_preferences' THEN 5 \
  WHEN 'summary_custom_template' THEN 6 \
  WHEN 'voice_profile' THEN 7 \
  WHEN 'voice_profile_identifier' THEN 8 \
  WHEN 'recording' THEN 9 \
  WHEN 'transcript_document' THEN 10 \
  WHEN 'summary' THEN 11 \
  WHEN 'summary_section' THEN 12 \
  WHEN 'summary_action_item' THEN 13 \
  WHEN 'summary_timestamp' THEN 14 \
  WHEN 'private_note' THEN 15 \
  WHEN 'session_chat_message' THEN 16 \
  ELSE 99 END, row_id";

/// One row from `sync_state` for debugging / a future push worker.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncQueuePeekRow {
    pub table_name: String,
    pub row_id: String,
    pub state: String,
}

/// High-level cloud sync state surfaced to the UI. Maps to one short user-facing line so
/// settings / sidebar / help all display the same vocabulary — no `pending_push` / `in_flight`
/// internals leak to end users (those live behind a power-user disclosure).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncUserStatus {
    /// `LUMEN_CLOUD_SYNC_URL` is not set; sync is intentionally off for this install.
    Disabled,
    /// Supabase env is set but no session — the user must sign in to back up.
    SignedOut,
    /// Auth is good but the last Turso ping failed or the OS reports no network.
    Offline,
    /// A sync tick is actively running (claim → push → pull). UI shows a spinner.
    Syncing,
    /// Local changes exist that haven't reached the cloud yet — usually transient between
    /// `pulse_local_change` and the debounce expiring. Persists if a previous push failed.
    Pending,
    /// Everything local has been confirmed by the cloud at least once. Steady-state.
    Synced,
    /// Unresolved OCC conflicts need user review (WI 1).
    Conflict,
    /// Status summary could not be read (IPC/DB failure).
    Unavailable,
}

impl SyncUserStatus {
    /// Lowercase, snake_case key matching the `#[serde]` rename — handy for log lines and tests.
    #[allow(dead_code)]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::SignedOut => "signed_out",
            Self::Offline => "offline",
            Self::Syncing => "syncing",
            Self::Pending => "pending",
            Self::Synced => "synced",
            Self::Conflict => "conflict",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthHealth {
    SignedIn,
    RefreshFailing,
    SignedOut,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteHealth {
    Reachable,
    PingFailed,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueHealth {
    Clean,
    Pending,
    Conflict,
    ErrorReadingQueue,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentPushFailure {
    pub table_name: String,
    pub row_id: String,
    pub display_title: Option<String>,
    pub last_error_clipped: String,
    pub attempts: i64,
    pub first_failed_at_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingConflictRow {
    pub id: i64,
    pub meeting_id: String,
    pub table_name: String,
    pub local_version: i64,
    pub remote_version: i64,
    pub observed_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnresolvedSyncConflictRow {
    pub id: i64,
    /// NULL for non-transcript conflicts (e.g. `voice_profile`), which are keyed
    /// by `(table_name, row_key)` rather than a meeting (LUM-0084/0085).
    pub meeting_id: Option<String>,
    pub meeting_title: Option<String>,
    pub table_name: String,
    /// The conflicting row's key within `table_name` (LUM-0084). For
    /// `transcript_document` this equals `meeting_id`; for `voice_profile` it is
    /// the profile id.
    pub row_key: String,
    /// Human label for a non-meeting entity (e.g. the voice profile's name), when
    /// resolvable — so the UI shows "Voice profile: Alice" not a bare UUID.
    pub entity_title: Option<String>,
    pub local_version: i64,
    pub remote_version: i64,
    pub observed_at: i64,
}

/// Outcome of a guarded transcript-document remote upsert (brief 0015 §4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpsertOutcome {
    Applied,
    Conflict,
}

/// High-level sync state for the UI. Lightweight — does not touch `sync_state` so it is safe
/// to poll every second from React without contending with the live recording write path.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusSummary {
    pub status: SyncUserStatus,
    pub auth_health: AuthHealth,
    pub remote_health: RemoteHealth,
    pub queue_health: QueueHealth,
    /// Outstanding writes still waiting to reach the cloud (pending_push + in_flight). Capped
    /// to a small computed sample when the queue is huge; the exact number is only meaningful
    /// in `Pending` / `Syncing`.
    pub pending_changes: i64,
    /// Wall-clock Unix ms of the most recent successful sync round-trip, when known.
    pub last_synced_at_unix_ms: Option<i64>,
    pub last_pushed_at_unix_ms: Option<i64>,
    pub last_pulled_at_unix_ms: Option<i64>,
    /// `true` when this install is signed in to a Supabase user (used by the UI to decide
    /// whether to show "Sign in" or "Sign out").
    pub signed_in: bool,
    /// Email of the signed-in user (when available) for sidebar / settings labelling.
    pub user_email: Option<String>,
    /// User-safe one-line note when the last attempt failed (e.g. "Cloud database did not
    /// respond"). Optional — UI hides this on `Synced`.
    pub message: Option<String>,
    /// Most recent `sync_state.last_error` from a queued row (no secrets, clipped). Surfaced
    /// in the UI when the queue stays `Pending` so the user can see *why* and act on it
    /// (e.g. schema mismatch, FK violation, auth issue) instead of waiting indefinitely.
    pub recent_push_error: Option<String>,
    pub recent_push_failures: Vec<RecentPushFailure>,
    pub conflict_count: i64,
    pub cloud_sync_paused: bool,
}

/// Row counts in `sync_state` by queue phase.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncQueueSnapshot {
    pub total_rows: i64,
    pub pending_push: i64,
    pub in_flight: i64,
    pub pending_delete: i64,
    pub clean: i64,
    /// Distinct `last_error` strings from `pending_push` rows (push failures), most common first.
    pub pending_push_error_samples: Vec<String>,
}

/// Columns read from local `meeting` for `INSERT OR REPLACE` into a remote libSQL DB.
#[derive(Debug, Clone)]
pub struct MeetingPushRow {
    pub id: String,
    pub title: Option<String>,
    pub status: String,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub duration_ms: Option<i64>,
    pub title_regen_after_stop: i64,
    pub deleted_at: Option<i64>,
    pub user_id: Option<String>,
    pub updated_at: Option<i64>,
    /// LUM-0264. Nullable, and a reference to a `folder` row — which is why
    /// `folder` is pushed before `meeting` in [`SYNC_STATE_CLAIM_ORDER_BY`].
    pub folder_id: Option<String>,
    /// Filing edits have their own clock; title edits are not filing decisions.
    pub folder_updated_at: Option<i64>,
    /// LUM-0261/LUM-0264: a JSON array of invitee names. No foreign key, so it
    /// travels with the meeting row and needs no ordering of its own.
    pub calendar_attendees: Option<String>,
}

/// An explicit filing clock wins independently of metadata. Equal-clock
/// operations choose the lexically smaller folder ID (unfiled wins a tie).
/// Legacy snapshots can initialise filing only while neither side has a clock.
pub(crate) const FILING_ACCEPT_LOCAL_SQL: &str = "((?3 IS NOT NULL AND (folder_updated_at IS NULL OR ?3 > folder_updated_at OR (?3 = folder_updated_at AND COALESCE(?2,'') <= COALESCE(folder_id,'')))) OR (?3 IS NULL AND folder_updated_at IS NULL AND COALESCE(?4,0) >= COALESCE(updated_at,0)))";

/// Columns read from local `folder` for the remote upsert (LUM-0264).
#[derive(Debug, Clone)]
pub struct FolderPushRow {
    pub id: String,
    pub name: String,
    pub user_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub row_version: i64,
}

/// Columns read from local `tag` for the remote upsert (LUM-0264).
#[derive(Debug, Clone)]
pub struct TagPushRow {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub user_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub row_version: i64,
}

/// Columns read from local `meeting_tag` for the remote upsert (LUM-0264).
///
/// `deleted_at` is the whole reason this row has sync columns at all: untagging
/// has to travel, and a hard delete is invisible to the other device.
#[derive(Debug, Clone)]
pub struct MeetingTagPushRow {
    pub meeting_id: String,
    pub tag_id: String,
    pub user_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub row_version: i64,
}

/// Columns read from local `recording` for `INSERT OR REPLACE` into a remote libSQL DB.
#[derive(Debug, Clone)]
pub struct RecordingPushRow {
    pub id: String,
    pub meeting_id: String,
    pub status: String,
    pub encrypted_path: Option<String>,
    pub duration_ms: Option<i64>,
    pub created_at: i64,
    pub user_id: Option<String>,
    pub updated_at: Option<i64>,
    pub origin_device_id: Option<String>,
    pub deleted_at: Option<i64>,
}

/// Columns read from local `transcript_document` for upsert into Turso / libSQL (brief 0015 phase 4).
#[derive(Debug, Clone)]
pub struct TranscriptDocumentPushRow {
    pub meeting_id: String,
    pub content: std::sync::Arc<[u8]>,
    pub content_size: i64,
    pub segment_count: i64,
    pub doc_schema: i64,
    pub row_version: i64,
    pub user_id: Option<String>,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub model: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SummaryPushRow {
    pub id: String,
    pub meeting_id: String,
    pub title: String,
    pub template: String,
    pub output_language: Option<String>,
    pub detail_level: Option<String>,
    pub provider: String,
    pub model: Option<String>,
    pub created_at: i64,
    pub fallback_notice: Option<String>,
    pub user_id: Option<String>,
    pub updated_at: Option<i64>,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SummarySectionPushRow {
    pub id: String,
    pub summary_id: String,
    /// Parent `summary.created_at` (joined) — pull watermark floor when `updated_at` is NULL (audit F2).
    pub summary_created_at: i64,
    pub position: i64,
    pub title: String,
    pub content: String,
    pub speakers_json: Option<String>,
    pub anchor_time_s: Option<f64>,
    pub transcript_context: Option<String>,
    pub end_time_s: Option<f64>,
    pub original_content: Option<String>,
    pub manually_edited_at: Option<i64>,
    pub user_id: Option<String>,
    pub updated_at: Option<i64>,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SummaryActionItemPushRow {
    pub id: String,
    pub summary_id: String,
    pub summary_created_at: i64,
    pub position: i64,
    pub text: String,
    pub user_id: Option<String>,
    pub updated_at: Option<i64>,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SummaryTimestampPushRow {
    pub id: String,
    pub summary_id: String,
    pub summary_created_at: i64,
    pub label: String,
    pub time_s: f64,
    pub user_id: Option<String>,
    pub updated_at: Option<i64>,
    pub deleted_at: Option<i64>,
}

/// Columns read from local `private_note` for `INSERT OR REPLACE` into a remote libSQL DB.
#[derive(Debug, Clone)]
pub struct PrivateNotePushRow {
    pub id: String,
    pub meeting_id: String,
    pub timestamp_ms: i64,
    pub transcript_segment_id: Option<String>,
    pub text: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub user_id: Option<String>,
    pub deleted_at: Option<i64>,
}

/// Columns read from local `session_chat_message` for upsert into a Turso / libSQL remote.
#[derive(Debug, Clone)]
pub struct SessionChatMessagePushRow {
    pub id: String,
    pub meeting_id: String,
    pub role: String,
    pub content: String,
    pub model: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub user_id: Option<String>,
    pub deleted_at: Option<i64>,
}

/// Columns read from local `device` for `INSERT OR REPLACE` into a remote libSQL DB.
#[derive(Debug, Clone)]
pub struct DevicePushRow {
    pub id: String,
    pub user_id: String,
    pub label: String,
    pub platform: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    pub removed_at: Option<i64>,
}

/// One row per signed-in user: JSON payload of UI / recap preferences (no API keys).
#[derive(Debug, Clone)]
pub struct UserPreferencesPushRow {
    pub user_id: String,
    pub payload_json: String,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SummaryCustomTemplatePushRow {
    pub id: String,
    pub user_id: String,
    pub name: String,
    pub icon: String,
    pub created_by: String,
    pub session_context: String,
    pub instructions: String,
    pub sections_json: String,
    pub position: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    /// Monotonic version for the LUM-0083 OCC-guarded push (mirrors `transcript_document`).
    pub row_version: i64,
}

#[derive(Debug, Clone)]
pub struct VoiceProfilePushRow {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub user_id: Option<String>,
    pub updated_at: Option<i64>,
    pub deleted_at: Option<i64>,
    /// Monotonic version for the LUM-0083 OCC-guarded push (mirrors `transcript_document`).
    pub row_version: i64,
    /// LUM-0078: ciphertext of the voiceprint (device-DEK-sealed **envelope**:
    /// the observation count is INSIDE the sealed payload — see
    /// `crypto::voiceprint::seal_voiceprint_envelope` — so the merge weight is
    /// authenticated and no plaintext biometric metadata column exists
    /// remotely). Populated ONLY when this row is the consented self profile —
    /// the row reader attaches it strictly via the `voiceprint_egress_scope`
    /// choke point.
    pub encrypted_acoustic_embedding: Option<Vec<u8>>,
    pub dek_key_id: Option<String>,
    pub acoustic_embedding_model: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VoiceProfileIdentifierPushRow {
    pub id: String,
    pub voice_profile_id: String,
    pub vendor: String,
    pub identifier: String,
    pub created_at: i64,
    pub user_id: Option<String>,
    pub updated_at: Option<i64>,
    pub deleted_at: Option<i64>,
    /// Monotonic version for the LUM-0083 OCC-guarded push (mirrors `transcript_document`).
    pub row_version: i64,
}

#[cfg(test)]
mod pull_user_scope_tests {
    use super::PULL_USER_SCOPE_SQL;

    #[test]
    fn pull_user_scope_includes_legacy_empty_user_id() {
        assert!(
            PULL_USER_SCOPE_SQL.contains("TRIM(COALESCE(user_id, '')) = ''"),
            "signed-in pulls must include legacy rows with empty user_id"
        );
    }
}

#[cfg(test)]
mod cloud_sync_actor_user_id_tests {
    use super::supabase_auth;
    use super::{cloud_sync_actor_user_id, SYNC_PULL_DEFAULT_USER_ID};

    #[test]
    fn matches_legacy_placeholder_when_env_unset() {
        let _session = supabase_auth::test_session_guard();
        supabase_auth::test_reset_session_and_disk();
        assert_eq!(cloud_sync_actor_user_id(), SYNC_PULL_DEFAULT_USER_ID);
    }
}
