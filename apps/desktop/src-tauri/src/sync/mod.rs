//! Cloud library sync (brief 0014).
//!
//! The **Turso client and Supabase auth** are not wired yet. This module holds
//! the shared vocabulary for `sync_state.state` and table names so
//! [`crate::db::DbHandle`] can enqueue rows when local data changes.
//!
//! [`DbHandle::sync_claim_pending_push_batch`] is the hook a future Tokio push
//! task will use after moving work to `in_flight`. On every process start we
//! call [`DbHandle::recover_sync_queue_stale_in_flight`] so a crash mid-push
//! does not strand rows in `in_flight` forever.
//!
//! [`push_tick`] starts a background interval when `LUMEN_CLOUD_SYNC_URL` is
//! set; with `LUMEN_CLOUD_SYNC_AUTH_TOKEN` it pings Turso via [`turso`].
//!
//! Other states from the brief (`pending_delete`, `clean`) will be used once
//! the worker marks round-trips and tombstones.

pub mod push_tick;
pub mod turso;

use serde::Serialize;

/// `sync_state.state` — delete should propagate to the cloud (reserved).
pub const STATE_PENDING_DELETE: &str = "pending_delete";

/// `sync_state.state` — matches server; nothing to send (reserved).
pub const STATE_CLEAN: &str = "clean";

/// `sync_state.state` — row is dirty and should be upserted to the cloud.
pub const STATE_PENDING_PUSH: &str = "pending_push";

/// `sync_state.state` — a round-trip is in progress (worker must not clobber).
pub const STATE_IN_FLIGHT: &str = "in_flight";

/// Tables that participate in the future cloud push queue (`sync_state.table_name`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncPushTable {
    Meeting,
    Recording,
    TranscriptSegment,
    Speaker,
    PrivateNote,
    Summary,
    SummarySection,
    SummaryActionItem,
    SummaryTimestamp,
}

impl SyncPushTable {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Meeting => "meeting",
            Self::Recording => "recording",
            Self::TranscriptSegment => "transcript_segment",
            Self::Speaker => "speaker",
            Self::PrivateNote => "private_note",
            Self::Summary => "summary",
            Self::SummarySection => "summary_section",
            Self::SummaryActionItem => "summary_action_item",
            Self::SummaryTimestamp => "summary_timestamp",
        }
    }
}

/// One row from `sync_state` for debugging / a future push worker.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncQueuePeekRow {
    pub table_name: String,
    pub row_id: String,
    pub state: String,
}

/// Row counts in `sync_state` by queue phase (local-only until a push worker exists).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncQueueSnapshot {
    pub total_rows: i64,
    pub pending_push: i64,
    pub in_flight: i64,
    pub pending_delete: i64,
    pub clean: i64,
}
