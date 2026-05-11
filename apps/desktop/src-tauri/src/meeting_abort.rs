//! Cooperative cancellation when the user moves a session to **trash** (soft-delete) or removes
//! it while batch transcription or recap is still running — avoids writing summaries for
//! discarded sessions and reduces FK issues when rows disappear.

use crate::db::DbHandle;

pub const POST_PROCESSING_ABORTED_MSG: &str =
    "Session was removed or moved to trash; background processing stopped.";

pub fn should_abort_post_processing(db: &DbHandle, meeting_id: &str) -> bool {
    db.meeting_is_active_not_trashed(meeting_id)
        .map(|active| !active)
        .unwrap_or(true)
}
