//! Replace live transcript rows with batch ASR output while keeping speaker rows coherent.
//!
//! Batch diarization often emits **fewer** speaker labels than live streaming ASR. Mapping only by
//! batch label collapses distinct live speakers. We snapshot `transcript_segment` rows before
//! clearing them and assign each batch segment’s speaker by **maximum interval overlap** with the
//! prior live transcript for that meeting.

use std::collections::{HashMap, VecDeque};

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use crate::{
    db::{
        now_ms, DbHandle, TranscriptJson, TranscriptMetadataJson, TranscriptSegmentJson,
        TranscriptSegmentRow, TranscriptSpeakerJson,
    },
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
///
/// Brief 0015 phase 3: builds one [`TranscriptJson`] in memory and applies it via the materialised
/// view (no per-row `sync_state` for transcript tables).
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

    // F23: do NOT clear here — the clear + apply is run atomically below via
    // `clear_and_apply_transcript_document_with_rebuild` so a mid-flight failure
    // can never leave the meeting with no segments and a stale queue row.

    let mut label_to_id: HashMap<String, String> = HashMap::new();
    let mut reusable_speaker_ids: VecDeque<String> = VecDeque::new();
    let mut speakers_by_id: HashMap<String, TranscriptSpeakerJson> = HashMap::new();

    if let Ok(mut rows) = db.get_speakers(meeting_id) {
        rows.sort_by_key(|s| {
            (
                s.name.as_deref().unwrap_or("").trim().is_empty(),
                s.created_at,
            )
        });
        reusable_speaker_ids = rows.iter().map(|s| s.id.clone()).collect();
        for s in rows {
            speakers_by_id.insert(
                s.id.clone(),
                TranscriptSpeakerJson {
                    id: s.id,
                    label: s.label,
                    name: s.name,
                    voice_profile_id: s.voice_profile_id,
                    match_source: s.match_source.clone(),
                    created_at: s.created_at,
                    updated_at: s.created_at,
                    embedding_b64: None,
                    // Batch path: identifiers stashed during the live session live on
                    // the persisted `speaker` row already; the next document rebuild
                    // (`sync_transcript_document_snapshot`) will re-include them via
                    // `build_json_from_db`. Carrying them through this fixture isn't
                    // necessary because batch never queries them directly.
                    pending_speechmatics_identifiers: Vec::new(),
                },
            );
        }
    }

    let mut out_segments: Vec<TranscriptSegmentJson> = Vec::with_capacity(segments.len());
    let mut max_end_ms: i64 = 0;
    let mut first_lang: Option<String> = None;

    for (start_ms, end_ms, text, sp_label, seg_asr_lang) in segments {
        if should_abort_post_processing(db, meeting_id) {
            return Err(POST_PROCESSING_ABORTED_MSG.into());
        }

        let speaker_id = if let Some(ref lab) = sp_label {
            if let Some(sid) = best_speaker_id_by_live_overlap(&live_segments, start_ms, end_ms) {
                reusable_speaker_ids.retain(|id| id != &sid);
                if let Some(sp) = speakers_by_id.get_mut(&sid) {
                    sp.match_source = source_tag.to_string();
                }
                Some(sid)
            } else if let Some(id) = label_to_id.get(lab) {
                if let Some(sp) = speakers_by_id.get_mut(id) {
                    sp.match_source = source_tag.to_string();
                }
                Some(id.clone())
            } else if let Some(row) = db
                .get_speaker_by_label(meeting_id, lab)
                .map_err(|e| format!("speaker lookup: {e}"))?
            {
                reusable_speaker_ids.retain(|id| id != &row.id);
                if let Some(sp) = speakers_by_id.get_mut(&row.id) {
                    sp.match_source = source_tag.to_string();
                }
                label_to_id.insert(lab.clone(), row.id.clone());
                Some(row.id)
            } else if let Some(existing_id) = reusable_speaker_ids.pop_front() {
                if let Some(sp) = speakers_by_id.get_mut(&existing_id) {
                    sp.match_source = source_tag.to_string();
                }
                label_to_id.insert(lab.clone(), existing_id.clone());
                Some(existing_id)
            } else {
                let now = now_ms();
                let id = Uuid::new_v4().to_string();
                let row = TranscriptSpeakerJson {
                    id: id.clone(),
                    label: lab.clone(),
                    name: None,
                    voice_profile_id: None,
                    match_source: source_tag.to_string(),
                    created_at: now,
                    updated_at: now,
                    embedding_b64: None,
                    pending_speechmatics_identifiers: Vec::new(),
                };
                label_to_id.insert(lab.clone(), id.clone());
                speakers_by_id.insert(id.clone(), row);
                Some(id)
            }
        } else {
            None
        };

        let lang = seg_asr_lang
            .as_deref()
            .or(segment_asr_language)
            .map(|s| s.to_string());
        if first_lang.is_none() {
            first_lang = lang.clone();
        }
        max_end_ms = max_end_ms.max(end_ms);

        let now = now_ms();
        let seg_id = Uuid::new_v4().to_string();
        let (spk, sp_reason, sp_upd) = if let Some(ref sid) = speaker_id {
            (Some(sid.clone()), Some(source_tag.to_string()), Some(now))
        } else {
            (None, None, None)
        };

        out_segments.push(TranscriptSegmentJson {
            id: seg_id,
            start_ms,
            end_ms,
            text,
            language: lang,
            confidence: None,
            speaker_id: spk,
            speaker_update_reason: sp_reason,
            created_at: Some(now),
            speaker_updated_at: sp_upd,
        });
    }

    let mut speaker_vec: Vec<TranscriptSpeakerJson> = speakers_by_id.into_values().collect();
    speaker_vec.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.label.cmp(&b.label))
    });

    let doc = TranscriptJson {
        schema: 1,
        speakers: speaker_vec,
        segments: out_segments,
        metadata: TranscriptMetadataJson {
            source: "speechmatics_batch".to_string(),
            asr_duration_ms: Some(max_end_ms),
            language: first_lang,
        },
    };

    db.clear_and_apply_transcript_document_with_rebuild(meeting_id, &doc)
        .map_err(|e| format!("clear_and_apply_transcript_document_with_rebuild: {e}"))?;

    // The rebuild replaced every live segment id with a fresh uuid. Any open
    // `useTranscript` store still holds the old live ids in its in-memory
    // `segments` array — the delta poll triggered by `speaker-updated` would
    // *append* the new rows on top, producing the visible duplication. Emit
    // `transcript-documents-updated` so the frontend refetches the full
    // snapshot (which replaces, not merges).
    #[derive(Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct TranscriptDocumentsUpdated<'a> {
        meeting_ids: &'a [&'a str],
    }
    let _ = app.emit(
        "transcript-documents-updated",
        TranscriptDocumentsUpdated {
            meeting_ids: &[meeting_id],
        },
    );
    let _ = app.emit("speaker-updated", meeting_id.to_string());
    Ok(())
}
