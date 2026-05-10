//! Cooperative cancellation when the user deletes a meeting while batch transcription or recap
//! is still running — avoids rusqlite FOREIGN KEY failures writing speakers/transcripts without a row.

use crate::db::DbHandle;

pub const POST_PROCESSING_ABORTED_MSG: &str =
    "Session was deleted; background processing stopped.";

pub fn should_abort_post_processing(db: &DbHandle, meeting_id: &str) -> bool {
    db.meeting_exists(meeting_id)
        .map(|exists| !exists)
        .unwrap_or(true)
}
