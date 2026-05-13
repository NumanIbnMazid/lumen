//! In-memory transcript for live capture (brief 0015 phase 1).
//! Segments and speakers are flushed to SQLite once when recording finalizes.

use std::{
    collections::HashMap,
    sync::{Mutex, RwLock},
};

use serde_json::Value;
use uuid::Uuid;

use crate::db::{now_ms, SpeakerRow, TranscriptSegmentRow};

/// Live-capture transcript held in RAM until recording stop finalizes.
pub struct LiveTranscriptBuffer {
    meeting_id: String,
    speakers_by_label: RwLock<HashMap<String, SpeakerRow>>,
    segments: RwLock<Vec<TranscriptSegmentRow>>,
    /// `SpeakersResult` payloads received before rows exist in SQLite; replayed after flush.
    pending_speaker_results: Mutex<Vec<Value>>,
}

impl LiveTranscriptBuffer {
    pub fn new(meeting_id: String) -> Self {
        Self {
            meeting_id,
            speakers_by_label: RwLock::new(HashMap::new()),
            segments: RwLock::new(Vec::new()),
            pending_speaker_results: Mutex::new(Vec::new()),
        }
    }

    pub fn meeting_id(&self) -> &str {
        &self.meeting_id
    }

    /// Append a final segment (Speechmatics `AddTranscript`). Updates `speaker_id` when a label is present.
    pub fn push_final_segment(
        &self,
        start_ms: i64,
        end_ms: i64,
        text: String,
        language: Option<String>,
        confidence: Option<f64>,
        speaker_label: Option<&str>,
    ) -> (TranscriptSegmentRow, bool) {
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let mut row = TranscriptSegmentRow {
            id,
            meeting_id: self.meeting_id.clone(),
            start_ms,
            end_ms,
            text,
            language,
            confidence,
            speaker_id: None,
            speaker_updated_at: None,
            speaker_update_reason: None,
            created_at: now,
        };

        let mut new_speaker = false;
        if let Some(label) = speaker_label.filter(|s| !s.is_empty()) {
            let speaker = {
                let mut map = self
                    .speakers_by_label
                    .write()
                    .expect("speakers lock poisoned");
                if let Some(existing) = map.get(label) {
                    existing.clone()
                } else {
                    new_speaker = true;
                    let sid = Uuid::new_v4().to_string();
                    let s = SpeakerRow {
                        id: sid,
                        meeting_id: self.meeting_id.clone(),
                        label: label.to_string(),
                        name: None,
                        voice_profile_id: None,
                        match_source: "unknown".to_string(),
                        created_at: now,
                        updated_at: None,
                    };
                    map.insert(label.to_string(), s.clone());
                    s
                }
            };
            row.speaker_id = Some(speaker.id);
            row.speaker_updated_at = Some(now);
            row.speaker_update_reason = Some("speechmatics_live".to_string());
        }

        self.segments
            .write()
            .expect("segments lock poisoned")
            .push(row.clone());

        (row, new_speaker)
    }

    pub fn queue_speakers_result(&self, v: Value) {
        let mut q = self
            .pending_speaker_results
            .lock()
            .expect("pending speaker results lock poisoned");
        q.push(v);
    }

    pub fn take_pending_speaker_results(&self) -> Vec<Value> {
        let mut q = self
            .pending_speaker_results
            .lock()
            .expect("pending speaker results lock poisoned");
        std::mem::take(&mut *q)
    }

    pub fn snapshot_segments(&self) -> Vec<TranscriptSegmentRow> {
        let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
        g.clone()
    }

    pub fn snapshot_segments_since(&self, cursor_ms: i64) -> Vec<TranscriptSegmentRow> {
        let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
        g.iter()
            .filter(|r| {
                r.created_at > cursor_ms || r.speaker_updated_at.is_some_and(|t| t > cursor_ms)
            })
            .cloned()
            .collect()
    }

    pub fn snapshot_speakers(&self) -> Vec<SpeakerRow> {
        let g = self
            .speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner());
        g.values().cloned().collect()
    }

    pub fn contains_speaker_id(&self, speaker_id: &str) -> bool {
        self.speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .any(|s| s.id == speaker_id)
    }

    /// When the speaker row exists only in RAM (before finalize flush), apply a display name so
    /// the Transcript tab and voice-profile linking can proceed without waiting for SQLite.
    pub fn apply_speaker_name_if_in_buffer(&self, speaker_id: &str, name: &str) -> Option<String> {
        let trimmed = name.trim();
        let mut map = self
            .speakers_by_label
            .write()
            .expect("speakers lock poisoned");
        for s in map.values_mut() {
            if s.id == speaker_id {
                if !trimmed.is_empty() {
                    s.name = Some(trimmed.to_string());
                    s.match_source = "manual".to_string();
                } else {
                    s.name = None;
                }
                return Some(self.meeting_id.clone());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_segment_without_speaker() {
        let b = LiveTranscriptBuffer::new("m1".into());
        let (row, new_spk) =
            b.push_final_segment(0, 100, "hi".into(), Some("en".into()), None, None);
        assert!(!new_spk);
        assert!(row.speaker_id.is_none());
        assert_eq!(b.snapshot_segments().len(), 1);
    }

    #[test]
    fn push_segment_with_label_creates_speaker_once() {
        let b = LiveTranscriptBuffer::new("m1".into());
        let (_, n1) = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let (_, n2) =
            b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, Some("S1"));
        assert!(n1);
        assert!(!n2);
        assert_eq!(b.snapshot_speakers().len(), 1);
        assert_eq!(b.snapshot_segments().len(), 2);
        assert_eq!(
            b.snapshot_segments()[0].speaker_id,
            b.snapshot_segments()[1].speaker_id
        );
    }

    #[test]
    fn snapshot_segments_since_respects_cursor() {
        let b = LiveTranscriptBuffer::new("m1".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, None);
        std::thread::sleep(std::time::Duration::from_millis(2));
        let _ = b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, None);
        let since = b.snapshot_segments_since(r1.created_at);
        assert_eq!(since.len(), 1);
        assert_eq!(since[0].text, "b");
    }

    #[test]
    fn apply_name_updates_buffer_speaker() {
        let b = LiveTranscriptBuffer::new("m-live".into());
        let (row, _) =
            b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let sid = row.speaker_id.expect("sid");
        assert_eq!(
            b.apply_speaker_name_if_in_buffer(&sid, "Pat"),
            Some("m-live".into())
        );
        let sp = b.snapshot_speakers();
        assert_eq!(sp.len(), 1);
        assert_eq!(sp[0].name.as_deref(), Some("Pat"));
        assert_eq!(sp[0].match_source, "manual");
    }
}
