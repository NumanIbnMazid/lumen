//! Cloud library sync (brief 0014).
//!
//! The **push/pull engine, Turso, and auth** are not wired yet. This module
//! holds the shared vocabulary for `sync_state.state` and table names so
//! [`crate::db::DbHandle`] can enqueue rows when local data changes. A later
//! change will spawn a Tokio task that drains `pending_push` rows.
//!
//! Other states from the brief (`pending_delete`, `clean`) will be used once
//! the worker marks round-trips and tombstones.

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
