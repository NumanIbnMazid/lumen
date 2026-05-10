//! Replace live transcript rows with batch ASR output while keeping speaker rows coherent.
//!
//! Batch diarization often emits **fewer** speaker labels than live streaming ASR. Mapping only by
//! batch label collapses distinct live speakers. We snapshot `transcript_segment` rows before
//! clearing them and assign each batch segment’s speaker by **maximum interval overlap** with the
//! prior live transcript for that meeting.

use std::collections::{HashMap, VecDeque};

use tauri::{AppHandle, Emitter};

use crate::{
    db::{DbHandle, TranscriptSegmentRow},
    meeting_abort::{should_abort_post_processing, POST_PROCESSING_ABORTED_MSG},
};

fn best_speaker_id_by_live_overlap(
    live: &[TranscriptSegmentRow],
    start_ms: i64,
    end_ms: i64,
) -> Option<String> {
    let mut overlap_ms: HashMap<String, i64> = HashMap::new();
    for seg in live {
        let Some(ref sid) = seg.speaker_id else {
            continue;
        };
        let s = seg.start_ms.max(start_ms);
        let e = seg.end_ms.min(end_ms);
        let ov = e.saturating_sub(s);
        if ov > 0 {
            *overlap_ms.entry(sid.clone()).or_insert(0) += ov;
        }
    }
    overlap_ms
        .into_iter()
        .max_by_key(|(_, ms)| *ms)
        .filter(|(_, ms)| *ms > 0)
        .map(|(id, _)| id)
}

/// Clears live transcript segments, inserts batch segments, and assigns speakers.
///
/// Each segment tuple is `(start_ms, end_ms, text, speaker_label, asr_language)`. Use `None` for
/// `asr_language` when unknown (e.g. AssemblyAI); Speechmatics batch may set per-segment language.
/// `segment_asr_language` is applied only when a segment’s ASR language is `None`.
///
/// Speaker assignment order per segment:
/// 1. Live overlap — preserves distinct live speakers even when batch merges labels.
/// 2. Cached batch label → id for segments where overlap is unavailable.
/// 3. Existing `speaker` row with matching batch label.
/// 4. Reuse an existing speaker id from the meeting (unnamed / oldest first).
/// 5. Create a new speaker row.
pub fn persist_batch_segments_replace_live(
    db: &DbHandle,
    meeting_id: &str,
    segments: Vec<(i64, i64, String, Option<String>, Option<String>)>,
    source_tag: &str,
    segment_asr_language: Option<&str>,
    app: &AppHandle,
) -> Result<(), String> {
    if should_abort_post_processing(db, meeting_id) {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    let live_segments = db
        .get_transcript_segments(meeting_id)
        .map_err(|e| format!("snapshot transcript: {e}"))?;

    db.clear_meeting_live_transcript_and_speakers(meeting_id)
        .map_err(|e| format!("clear transcript: {e}"))?;

    let mut label_to_id: HashMap<String, String> = HashMap::new();
    let mut reusable_speaker_ids: VecDeque<String> = VecDeque::new();
    if let Ok(mut rows) = db.get_speakers(meeting_id) {
        rows.sort_by_key(|s| {
            (
                s.name.as_deref().unwrap_or("").trim().is_empty(),
                s.created_at,
            )
        });
        reusable_speaker_ids = rows.into_iter().map(|s| s.id).collect();
    }

    for (start_ms, end_ms, text, sp_label, seg_asr_lang) in segments {
        if should_abort_post_processing(db, meeting_id) {
            return Err(POST_PROCESSING_ABORTED_MSG.into());
        }

        let speaker_id = if let Some(ref lab) = sp_label {
            if let Some(sid) = best_speaker_id_by_live_overlap(&live_segments, start_ms, end_ms) {
                reusable_speaker_ids.retain(|id| id != &sid);
                let _ = db.set_speaker_match_source(&sid, source_tag);
                Some(sid)
            } else if let Some(id) = label_to_id.get(lab) {
                Some(id.clone())
            } else if let Some(row) = db
                .get_speaker_by_label(meeting_id, lab)
                .map_err(|e| format!("speaker lookup: {e}"))?
            {
                reusable_speaker_ids.retain(|id| id != &row.id);
                let _ = db.set_speaker_match_source(&row.id, source_tag);
                label_to_id.insert(lab.clone(), row.id.clone());
                Some(row.id)
            } else if let Some(existing_id) = reusable_speaker_ids.pop_front() {
                let _ = db.set_speaker_match_source(&existing_id, source_tag);
                label_to_id.insert(lab.clone(), existing_id.clone());
                Some(existing_id)
            } else {
                let row = db
                    .upsert_speaker_by_label(meeting_id, lab)
                    .map_err(|e| format!("speaker: {e}"))?;
                let _ = db.set_speaker_match_source(&row.id, source_tag);
                label_to_id.insert(lab.clone(), row.id.clone());
                Some(row.id)
            }
        } else {
            None
        };

        let row = db
            .insert_transcript_segment(
                meeting_id,
                start_ms,
                end_ms,
                &text,
                seg_asr_lang.as_deref().or(segment_asr_language),
                None,
            )
            .map_err(|e| format!("insert segment: {e}"))?;
        if let Some(ref sid) = speaker_id {
            db.assign_speaker_to_segment(&row.id, sid, source_tag)
                .map_err(|e| format!("assign speaker: {e}"))?;
        }
    }
    let _ = app.emit("speaker-updated", meeting_id.to_string());
    Ok(())
}
