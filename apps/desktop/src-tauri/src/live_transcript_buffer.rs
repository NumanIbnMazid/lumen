//! In-memory transcript for live capture (brief 0015 phase 1).
//! Segments and speakers are flushed to SQLite once when recording finalizes.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, RwLock},
};

use serde_json::Value;
use uuid::Uuid;

use crate::db::{now_ms, SpeakerRow, TranscriptSegmentRow};

const MAX_SEGMENTS_IN_MEMORY: usize = 50_000;
const MAX_PENDING_SPEAKERS_RESULTS: usize = 64;

pub(crate) fn speechmatics_identifiers_overlap(existing: &[String], incoming: &[String]) -> bool {
    existing
        .iter()
        .any(|left| incoming.iter().any(|right| left.trim() == right.trim()))
}

#[derive(Clone)]
struct LiveTranscriptSegment {
    id: String,
    start_ms: i64,
    end_ms: i64,
    text: Arc<str>,
    language: Option<Arc<str>>,
    confidence: Option<f64>,
    speaker_id: Option<String>,
    speaker_updated_at: Option<i64>,
    speaker_update_reason: Option<String>,
    created_at: i64,
}

/// Live-capture transcript held in RAM until recording stop finalizes.
pub struct LiveTranscriptBuffer {
    meeting_id: String,
    speakers_by_label: RwLock<HashMap<String, SpeakerRow>>,
    segments: RwLock<VecDeque<LiveTranscriptSegment>>,
    /// Speechmatics `speaker_identifiers` keyed by diarization label (S1, Host, …).
    pending_identifiers_by_label: RwLock<HashMap<String, Vec<String>>>,
    /// `SpeakersResult` payloads received before rows exist in SQLite; replayed after flush.
    pending_speaker_results: Mutex<VecDeque<Value>>,
}

impl LiveTranscriptBuffer {
    pub fn new(meeting_id: String) -> Self {
        Self {
            meeting_id,
            speakers_by_label: RwLock::new(HashMap::new()),
            segments: RwLock::new(VecDeque::new()),
            pending_identifiers_by_label: RwLock::new(HashMap::new()),
            pending_speaker_results: Mutex::new(VecDeque::new()),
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
        let mut row = LiveTranscriptSegment {
            id,
            start_ms,
            end_ms,
            text: Arc::from(text),
            language: language.map(Arc::from),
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

        let mut segments = self.segments.write().expect("segments lock poisoned");
        segments.push_back(row.clone());
        while segments.len() > MAX_SEGMENTS_IN_MEMORY {
            let _ = segments.pop_front();
        }

        (self.snapshot_row(&row), new_speaker)
    }

    pub fn queue_speakers_result(&self, v: Value) {
        let mut q = self
            .pending_speaker_results
            .lock()
            .expect("pending speaker results lock poisoned");
        q.push_back(v);
        while q.len() > MAX_PENDING_SPEAKERS_RESULTS {
            let _ = q.pop_front();
        }
    }

    pub fn take_pending_speaker_results(&self) -> Vec<Value> {
        let mut q = self
            .pending_speaker_results
            .lock()
            .expect("pending speaker results lock poisoned");
        q.drain(..).collect()
    }

    pub fn snapshot_segments(&self) -> Vec<TranscriptSegmentRow> {
        let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
        g.iter().map(|row| self.snapshot_row(row)).collect()
    }

    pub fn snapshot_segments_since(&self, cursor_ms: i64) -> Vec<TranscriptSegmentRow> {
        let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
        g.iter()
            .filter(|r| {
                r.created_at > cursor_ms || r.speaker_updated_at.is_some_and(|t| t > cursor_ms)
            })
            .map(|row| self.snapshot_row(row))
            .collect()
    }

    pub fn snapshot_speakers(&self) -> Vec<SpeakerRow> {
        let g = self
            .speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let mut by_id: HashMap<String, SpeakerRow> = HashMap::new();
        for row in g.values() {
            match by_id.get(&row.id) {
                Some(existing) => {
                    let prefer_new = row.name.as_ref().is_some_and(|n| !n.trim().is_empty())
                        && existing.name.as_ref().is_none_or(|n| n.trim().is_empty());
                    if prefer_new {
                        by_id.insert(row.id.clone(), row.clone());
                    }
                }
                None => {
                    by_id.insert(row.id.clone(), row.clone());
                }
            }
        }
        by_id.into_values().collect()
    }

    pub fn contains_speaker_id(&self, speaker_id: &str) -> bool {
        self.speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .any(|s| s.id == speaker_id)
    }

    /// Resolve a Speechmatics diarization label (e.g. `S1`, `S2`, `Host`) to the
    /// in-memory speaker UUID created when the first final segment with that
    /// label landed. Returns `None` for labels we haven't seen yet — typical
    /// only at the very start of a meeting before any final segment has
    /// committed. Read-only lock, cheap to call from the partial hot path.
    pub fn speaker_id_by_label(&self, label: &str) -> Option<String> {
        if label.is_empty() {
            return None;
        }
        self.speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(label)
            .map(|s| s.id.clone())
    }

    /// When the speaker row exists only in RAM (before finalize flush), apply a display name so
    /// the Transcript tab and voice-profile linking can proceed without waiting for SQLite.
    pub fn merge_pending_identifiers_for_label(&self, label: &str, identifiers: &[String]) -> bool {
        if identifiers.is_empty() {
            return false;
        }
        let mut map = self
            .pending_identifiers_by_label
            .write()
            .expect("pending identifiers lock poisoned");
        let entry = map.entry(label.to_string()).or_default();
        if !entry.is_empty()
            && !identifiers.is_empty()
            && !speechmatics_identifiers_overlap(entry, identifiers)
        {
            log::warn!(
                "[lumen] SpeakersResult for label '{}' carried voice-prints with zero overlap \
                 to earlier prints for the same label — refusing to merge (Speechmatics may have \
                 recycled the label for a different speaker).",
                label,
            );
            return false;
        }
        let mut changed = false;
        for id in identifiers {
            let trimmed = id.trim();
            if trimmed.is_empty() || entry.iter().any(|e| e == trimmed) {
                continue;
            }
            entry.push(trimmed.to_string());
            changed = true;
        }
        changed
    }

    /// Inserts or updates a manually created speaker row (per-line correction).
    /// Uses the diarization `label` (`S3`, …) as the map key so it appears in
    /// `snapshot_speakers` alongside Speechmatics clusters.
    pub fn register_manual_speaker(&self, row: SpeakerRow) -> bool {
        let mut map = self
            .speakers_by_label
            .write()
            .expect("speakers lock poisoned");
        if let Some(existing) = map.get(&row.label) {
            if existing.id != row.id {
                log::warn!(
                    "[lumen] register_manual_speaker: label '{}' already used by speaker {}",
                    row.label,
                    existing.id
                );
                return false;
            }
        }
        map.insert(row.label.clone(), row);
        true
    }

    pub fn apply_voice_profile_recognition_for_label(
        &self,
        label: &str,
        voice_profile_id: &str,
        display_name: &str,
    ) -> bool {
        let trimmed = display_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let now = now_ms();
        let mut map = self
            .speakers_by_label
            .write()
            .expect("speakers lock poisoned");

        // GUARD 1 — cross-cluster voice-profile collision. One real person
        // speaks as one diarization cluster in a session; if any *other*
        // cluster is already linked to this `voice_profile_id` — whether by
        // automatic recognition (`match_source = "voice_library"`), a manual
        // rename (`"manual"`), per-line correction, or anything else — then
        // Speechmatics' new biometric match for this cluster is a false
        // positive (or contradicts user intent). Refuse the attachment so two
        // distinct clusters never share a name in the live UI.
        //
        // This intentionally does NOT gate on `match_source`. Earlier builds
        // only blocked when the other cluster had `match_source = "voice_library"`,
        // which let a manually-named S1 (match_source = "manual") plus an
        // auto-recognised S2 (match_source = "voice_library") plus an
        // auto-recognised S3 all end up labelled the same person — the
        // "three voices labelled X" bug.
        let already_assigned_elsewhere = map.iter().any(|(other_label, other_speaker)| {
            other_label != label
                && other_speaker.voice_profile_id.as_deref() == Some(voice_profile_id)
        });
        if already_assigned_elsewhere {
            log::warn!(
                "[lumen] speaker recognition skipped for label '{}': voice profile {} \
                 ({}) is already attached to another cluster in this session. \
                 Speechmatics may have biometric-matched two different speakers to \
                 the same voice — leaving this cluster anonymous so the two don't \
                 visually merge.",
                label,
                voice_profile_id,
                trimmed,
            );
            return false;
        }

        let Some(speaker) = map.get_mut(label) else {
            return false;
        };

        // GUARD 2 — mid-session flip on a SINGLE cluster. Once a speaker has
        // been linked to a voice profile, refuse to overwrite that link with
        // a DIFFERENT profile (e.g. Speechmatics flipping "Alice" → "Bob" on
        // the same cluster). First match wins. Manual reassignment
        // (`redirect_diarization_label_to_speaker`) bypasses this — it sets
        // `match_source = "manual"`.
        if let Some(existing_vp_id) = speaker.voice_profile_id.as_deref() {
            if existing_vp_id != voice_profile_id && speaker.match_source == "voice_library" {
                log::warn!(
                    "[lumen] speaker recognition flip suppressed for label '{}' \
                     (current vp_id={}, incoming vp_id={}, incoming name={}); \
                     keeping first recognition. Use manual reassignment if needed.",
                    label,
                    existing_vp_id,
                    voice_profile_id,
                    trimmed,
                );
                return false;
            }
        }

        let mut changed = false;
        if speaker.voice_profile_id.as_deref() != Some(voice_profile_id) {
            speaker.voice_profile_id = Some(voice_profile_id.to_string());
            changed = true;
        }
        if speaker.name.as_deref() != Some(trimmed) {
            speaker.name = Some(trimmed.to_string());
            changed = true;
        }
        if speaker.match_source != "voice_library" {
            speaker.match_source = "voice_library".to_string();
            changed = true;
        }
        if changed {
            speaker.updated_at = Some(now);
            let sid = speaker.id.clone();
            drop(map);
            self.touch_segments_for_speaker(&sid, now, "voice_library_live");
        }
        changed
    }

    pub fn take_pending_identifiers_for_speaker(&self, speaker_id: &str) -> Vec<String> {
        let label = self
            .speakers_by_label
            .read()
            .expect("speakers lock poisoned")
            .values()
            .find(|s| s.id == speaker_id)
            .map(|s| s.label.clone());
        let Some(label) = label else {
            return Vec::new();
        };
        self.pending_identifiers_by_label
            .write()
            .expect("pending identifiers lock poisoned")
            .remove(&label)
            .unwrap_or_default()
    }

    pub fn pending_identifiers_for_label(&self, label: &str) -> Vec<String> {
        self.pending_identifiers_by_label
            .read()
            .expect("pending identifiers lock poisoned")
            .get(label)
            .cloned()
            .unwrap_or_default()
    }

    pub fn pending_identifiers_for_speaker(&self, speaker_id: &str) -> Vec<String> {
        let Some(label) = self.diarization_label_for_speaker_id(speaker_id) else {
            return Vec::new();
        };
        self.pending_identifiers_for_label(&label)
    }

    fn touch_segments_for_speaker(&self, speaker_id: &str, now: i64, reason: &str) {
        let mut segments = self.segments.write().expect("segments lock poisoned");
        for row in segments.iter_mut() {
            if row.speaker_id.as_deref() == Some(speaker_id) {
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(reason.to_string());
            }
        }
    }

    /// Speechmatics diarization label (map key) for a speaker UUID, if any.
    pub fn diarization_label_for_speaker_id(&self, speaker_id: &str) -> Option<String> {
        self.speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(_, s)| s.id == speaker_id)
            .map(|(label, _)| label.clone())
    }

    /// Most common `speaker_id` among segments overlapping `[start_ms, end_ms]`.
    pub fn dominant_speaker_id_in_range(&self, start_ms: i64, end_ms: i64) -> Option<String> {
        let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
        let mut counts: HashMap<String, usize> = HashMap::new();
        for row in g.iter() {
            if row.end_ms < start_ms || row.start_ms > end_ms {
                continue;
            }
            if let Some(ref sid) = row.speaker_id {
                *counts.entry(sid.clone()).or_default() += 1;
            }
        }
        counts
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|(sid, _)| sid)
    }

    /// Point a Speechmatics word-tag at `target` for subsequent finals without
    /// rewriting segment rows that already landed. Currently only used by tests.
    #[allow(dead_code)]
    pub fn route_diarization_label_for_future_segments(&self, label: &str, target: &SpeakerRow) {
        if label.is_empty() {
            return;
        }
        self.speakers_by_label
            .write()
            .expect("speakers lock poisoned")
            .insert(label.to_string(), target.clone());
    }

    /// Point a diarization label (e.g. `S1`) at `target`, reassign every
    /// segment that belonged to the old cluster, and drop the orphaned speaker
    /// row so the Speakers strip and future finals show the identified person.
    pub fn redirect_diarization_label_to_speaker(
        &self,
        label: &str,
        mut target: SpeakerRow,
        reason: &str,
    ) -> bool {
        if label.is_empty() {
            return false;
        }
        let now = now_ms();
        let old_id = self
            .speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(label)
            .map(|s| s.id.clone());

        if old_id.as_deref() == Some(target.id.as_str()) {
            let mut map = self
                .speakers_by_label
                .write()
                .expect("speakers lock poisoned");
            if let Some(s) = map.get_mut(label) {
                if target.name.as_ref().is_some_and(|n| !n.trim().is_empty()) {
                    s.name = target.name.clone();
                }
                if target.voice_profile_id.is_some() {
                    s.voice_profile_id = target.voice_profile_id.clone();
                }
                s.match_source = "manual".to_string();
                s.updated_at = Some(now);
            }
            drop(map);
            self.touch_segments_for_speaker(&target.id, now, reason);
            return true;
        }

        let display_label = target
            .name
            .as_deref()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(target.label.as_str())
            .to_string();
        target.label = display_label;
        target.match_source = "manual".to_string();
        target.updated_at = Some(now);

        if let Some(ref old) = old_id {
            let mut segments = self.segments.write().expect("segments lock poisoned");
            for row in segments.iter_mut() {
                if row.speaker_id.as_deref() == Some(old.as_str()) {
                    row.speaker_id = Some(target.id.clone());
                    row.speaker_updated_at = Some(now);
                    row.speaker_update_reason = Some(reason.to_string());
                }
            }
            let mut map = self
                .speakers_by_label
                .write()
                .expect("speakers lock poisoned");
            map.retain(|k, s| k == label || s.id != *old);
            map.insert(label.to_string(), target);
        } else {
            let mut map = self
                .speakers_by_label
                .write()
                .expect("speakers lock poisoned");
            map.insert(label.to_string(), target);
        }
        true
    }

    /// Reassign every segment from one speaker UUID to another (no label remap).
    pub fn reassign_all_segments_from_speaker(
        &self,
        from_speaker_id: &str,
        to_speaker_id: &str,
        reason: &str,
    ) -> usize {
        if from_speaker_id == to_speaker_id {
            return 0;
        }
        let now = now_ms();
        let mut count = 0usize;
        let mut segments = self.segments.write().expect("segments lock poisoned");
        for row in segments.iter_mut() {
            if row.speaker_id.as_deref() == Some(from_speaker_id) {
                row.speaker_id = Some(to_speaker_id.to_string());
                row.speaker_updated_at = Some(now);
                row.speaker_update_reason = Some(reason.to_string());
                count += 1;
            }
        }
        count
    }

    /// Reassign every in-memory segment overlapping `[start_ms, end_ms]` to
    /// `speaker_id`. Used by the Transcript tab's per-sentence speaker picker
    /// while capture is still in RAM — SQLite rows do not exist yet, so
    /// updating the DB alone would leave the live UI on the old diarization
    /// label until stop/finalize.
    pub fn assign_speaker_for_range(
        &self,
        start_ms: i64,
        end_ms: i64,
        speaker_id: Option<&str>,
        reason: &str,
    ) -> usize {
        let now = now_ms();
        let mut count = 0usize;
        let mut segments = self.segments.write().expect("segments lock poisoned");
        for row in segments.iter_mut() {
            if row.end_ms < start_ms || row.start_ms > end_ms {
                continue;
            }
            row.speaker_id = speaker_id.map(|s| s.to_string());
            row.speaker_updated_at = Some(now);
            row.speaker_update_reason = Some(reason.to_string());
            count += 1;
        }
        count
    }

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
                s.updated_at = Some(now_ms());
                let sid = s.id.clone();
                drop(map);
                self.touch_segments_for_speaker(&sid, now_ms(), "manual_live");
                return Some(self.meeting_id.clone());
            }
        }
        None
    }

    /// Mirror `assign_speaker_name`'s voice-profile linkage onto the buffer's
    /// speaker row. Without this, GUARD 1 in
    /// [`Self::apply_voice_profile_recognition_for_label`] can't see that a
    /// manually-named cluster is already attached to the profile, and lets
    /// SpeakersResult auto-attach the same profile to a second cluster.
    pub fn apply_voice_profile_link_in_buffer(
        &self,
        speaker_id: &str,
        voice_profile_id: &str,
    ) -> bool {
        let mut map = self
            .speakers_by_label
            .write()
            .expect("speakers lock poisoned");
        for s in map.values_mut() {
            if s.id == speaker_id {
                if s.voice_profile_id.as_deref() != Some(voice_profile_id) {
                    s.voice_profile_id = Some(voice_profile_id.to_string());
                    s.updated_at = Some(now_ms());
                    return true;
                }
                return false;
            }
        }
        false
    }

    fn snapshot_row(&self, row: &LiveTranscriptSegment) -> TranscriptSegmentRow {
        TranscriptSegmentRow {
            id: row.id.clone(),
            meeting_id: self.meeting_id.clone(),
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            text: row.text.to_string(),
            language: row.language.as_ref().map(ToString::to_string),
            confidence: row.confidence,
            speaker_id: row.speaker_id.clone(),
            speaker_updated_at: row.speaker_updated_at,
            speaker_update_reason: row.speaker_update_reason.clone(),
            created_at: row.created_at,
        }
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

    #[test]
    fn segments_are_capped() {
        let b = LiveTranscriptBuffer::new("m-cap".into());
        for i in 0..(MAX_SEGMENTS_IN_MEMORY + 10) {
            let txt = format!("seg-{i}");
            let _ =
                b.push_final_segment(i as i64, i as i64 + 1, txt, Some("en".into()), None, None);
        }
        let segs = b.snapshot_segments();
        assert_eq!(segs.len(), MAX_SEGMENTS_IN_MEMORY);
        assert_eq!(segs.first().map(|s| s.text.as_str()), Some("seg-10"));
        let last_expected = format!("seg-{}", MAX_SEGMENTS_IN_MEMORY + 9);
        assert_eq!(
            segs.last().map(|s| s.text.as_str()),
            Some(last_expected.as_str())
        );
    }

    #[test]
    fn speaker_id_by_label_returns_uuid_after_first_final() {
        let b = LiveTranscriptBuffer::new("m-lookup".into());
        assert_eq!(b.speaker_id_by_label("S1"), None);
        assert_eq!(b.speaker_id_by_label(""), None);
        let (row, _) =
            b.push_final_segment(0, 100, "hi".into(), Some("en".into()), None, Some("S1"));
        let sid = row
            .speaker_id
            .expect("speaker assigned by push_final_segment");
        assert_eq!(b.speaker_id_by_label("S1").as_deref(), Some(sid.as_str()));
        assert_eq!(b.speaker_id_by_label("S2"), None);
        let (row2, _) =
            b.push_final_segment(100, 200, "bye".into(), Some("en".into()), None, Some("S2"));
        let sid2 = row2.speaker_id.expect("speaker assigned");
        assert_eq!(b.speaker_id_by_label("S1").as_deref(), Some(sid.as_str()));
        assert_eq!(b.speaker_id_by_label("S2").as_deref(), Some(sid2.as_str()));
        assert_ne!(sid, sid2);
    }

    #[test]
    fn voice_profile_recognition_updates_live_speaker() {
        let b = LiveTranscriptBuffer::new("m-vp".into());
        let (row, _) =
            b.push_final_segment(0, 100, "hello".into(), Some("en".into()), None, Some("S1"));
        assert!(b.apply_voice_profile_recognition_for_label("S1", "vp-1", "Alice"));
        let sp = b.snapshot_speakers();
        assert_eq!(sp[0].name.as_deref(), Some("Alice"));
        assert_eq!(sp[0].voice_profile_id.as_deref(), Some("vp-1"));
        assert_eq!(sp[0].match_source, "voice_library");
        let segs = b.snapshot_segments();
        assert_eq!(
            segs[0].speaker_update_reason.as_deref(),
            Some("voice_library_live")
        );
        assert_eq!(segs[0].speaker_id, row.speaker_id);
    }

    #[test]
    fn voice_profile_recognition_refuses_to_flip_an_already_linked_speaker() {
        // Regression for the user-reported "multiple people identified as
        // same speaker" bug: when Speechmatics's biometric matcher flip-flops
        // mid-session and tries to re-link a recognised cluster to a
        // DIFFERENT voice profile, the live buffer must keep the first match
        // (which was made on the strongest evidence — the cluster had just
        // been observed). Manual reassignment is the intended escape hatch
        // and uses match_source = "manual", which bypasses this guard.
        let b = LiveTranscriptBuffer::new("m-flip".into());
        let _ = b.push_final_segment(0, 100, "hi".into(), Some("en".into()), None, Some("S1"));
        assert!(b.apply_voice_profile_recognition_for_label("S1", "vp-alice", "Alice"));

        // Speechmatics now mistakenly re-emits a SpeakersResult attributing
        // this cluster to a different enrolled voice (e.g. "Bob"). The flip
        // must be suppressed — the speaker stays as Alice.
        let flipped = b.apply_voice_profile_recognition_for_label("S1", "vp-bob", "Bob");
        assert!(
            !flipped,
            "second recognition with a different profile must be ignored"
        );

        let sp = b.snapshot_speakers();
        assert_eq!(sp.len(), 1);
        assert_eq!(sp[0].name.as_deref(), Some("Alice"));
        assert_eq!(sp[0].voice_profile_id.as_deref(), Some("vp-alice"));
    }

    #[test]
    fn voice_profile_recognition_refuses_cross_cluster_attachment() {
        // Regression for the user's second report ("still wrong but
        // improvements"): Speechmatics's biometric matcher can attribute
        // the SAME enrolled voice profile to TWO DIFFERENT diarisation
        // clusters in one session (e.g. cluster S1 → Alice and cluster S2
        // → Alice). One real person speaks as one cluster — the second
        // attachment is a biometric false positive and must NOT auto-link
        // or the two distinct speakers visually collapse under the same
        // name in the UI.
        //
        // The first cluster to get the recognition wins; subsequent
        // clusters with the same profile id stay anonymous (S1, S2, …)
        // until the user manually links them.
        let b = LiveTranscriptBuffer::new("m-leak".into());
        let _ = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let _ = b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, Some("S2"));

        // First cluster gets recognised as Alice — should succeed.
        assert!(b.apply_voice_profile_recognition_for_label("S1", "vp-alice", "Alice"));

        // Second cluster gets the SAME voice profile id attached — must
        // be refused.
        let leaked = b.apply_voice_profile_recognition_for_label("S2", "vp-alice", "Alice");
        assert!(
            !leaked,
            "second cluster must NOT take the voice profile that's already attached to S1"
        );

        // S2 stays anonymous.
        let sp = b.snapshot_speakers();
        let s1 = sp.iter().find(|s| s.label == "S1").expect("S1 row");
        let s2 = sp.iter().find(|s| s.label == "S2").expect("S2 row");
        assert_eq!(s1.voice_profile_id.as_deref(), Some("vp-alice"));
        assert_eq!(s1.name.as_deref(), Some("Alice"));
        assert_eq!(s2.voice_profile_id, None);
        assert_eq!(s2.name, None);
        assert_eq!(s2.match_source, "unknown");
    }

    #[test]
    fn voice_profile_recognition_blocked_by_manual_attachment_on_another_cluster() {
        // User-reported regression ("three voices labelled X"): manual rename
        // and per-line correction both leave a cluster's match_source as
        // "manual"/"unknown", not "voice_library". Earlier the cross-cluster
        // guard only fired when the existing attachment was from
        // `voice_library`, so a manually-named S1 (Alice) followed by an
        // auto-recognised S2 (also Alice) collapsed two distinct voices
        // under one name. The guard must block on ANY existing linkage to
        // the same profile, regardless of match_source.
        let b = LiveTranscriptBuffer::new("m-manual-blocks".into());
        let _ = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let _ = b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, Some("S2"));

        // Mimic `apply_speaker_name` + `apply_voice_profile_link_in_buffer`:
        // S1 was manually named "Alice" and linked to vp-alice.
        {
            let mut map = b.speakers_by_label.write().unwrap();
            if let Some(s) = map.get_mut("S1") {
                s.voice_profile_id = Some("vp-alice".into());
                s.name = Some("Alice".into());
                s.match_source = "manual".into();
            }
        }

        let allowed = b.apply_voice_profile_recognition_for_label("S2", "vp-alice", "Alice");
        assert!(
            !allowed,
            "auto-recognition must not attach the same voice profile to a second cluster, \
             even when the first attachment was manual"
        );
        let sp = b.snapshot_speakers();
        let s2 = sp.iter().find(|s| s.label == "S2").expect("S2 row");
        assert_eq!(s2.voice_profile_id, None);
        assert_eq!(s2.name, None);
    }

    #[test]
    fn voice_profile_recognition_blocked_when_third_cluster_arrives() {
        // Variant of the three-voices-labelled-X bug: one cluster gets
        // voice_library recognition, one gets manual rename, and a third
        // SpeakersResult must NOT attach the same profile a third time.
        let b = LiveTranscriptBuffer::new("m-third-cluster".into());
        let _ = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let _ = b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, Some("S2"));
        let _ = b.push_final_segment(200, 300, "c".into(), Some("en".into()), None, Some("S3"));

        // S1 manually linked, S2 auto-recognised, S3 must stay anonymous.
        {
            let mut map = b.speakers_by_label.write().unwrap();
            if let Some(s) = map.get_mut("S1") {
                s.voice_profile_id = Some("vp-alice".into());
                s.name = Some("Alice".into());
                s.match_source = "manual".into();
            }
        }
        assert!(!b.apply_voice_profile_recognition_for_label("S2", "vp-alice", "Alice"));
        assert!(!b.apply_voice_profile_recognition_for_label("S3", "vp-alice", "Alice"));
        let sp = b.snapshot_speakers();
        let attached: Vec<_> = sp
            .iter()
            .filter(|s| s.voice_profile_id.as_deref() == Some("vp-alice"))
            .collect();
        assert_eq!(
            attached.len(),
            1,
            "exactly one cluster per session may carry a given voice profile"
        );
    }

    #[test]
    fn apply_voice_profile_link_in_buffer_unlocks_guard_for_manual_rename_path() {
        // When `assign_speaker_name` links a profile in SQLite it must also
        // call `apply_voice_profile_link_in_buffer`, otherwise GUARD 1 can't
        // see the linkage and lets SpeakersResult auto-attach the profile to
        // a second cluster. This test pins that contract.
        let b = LiveTranscriptBuffer::new("m-buffer-link".into());
        let (s1_row, _) =
            b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let _ = b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, Some("S2"));
        let s1_id = s1_row.speaker_id.expect("S1 speaker id");

        // Simulate `assign_speaker_name` setting name then propagating the link.
        assert!(
            b.apply_speaker_name_if_in_buffer(&s1_id, "Alice").is_some(),
            "speaker should be in buffer"
        );
        assert!(b.apply_voice_profile_link_in_buffer(&s1_id, "vp-alice"));

        let s2_attempt = b.apply_voice_profile_recognition_for_label("S2", "vp-alice", "Alice");
        assert!(
            !s2_attempt,
            "GUARD 1 must block S2 once the buffer knows S1 owns vp-alice"
        );
    }

    #[test]
    fn voice_profile_recognition_with_same_profile_is_idempotent() {
        // Same vp_id arriving twice (e.g. SpeakersResult re-emitted with the
        // same biometric match) should not be rejected — only DIFFERENT
        // profile ids are guarded.
        let b = LiveTranscriptBuffer::new("m-same".into());
        let _ = b.push_final_segment(0, 100, "hi".into(), Some("en".into()), None, Some("S1"));
        assert!(b.apply_voice_profile_recognition_for_label("S1", "vp-alice", "Alice"));
        let second = b.apply_voice_profile_recognition_for_label("S1", "vp-alice", "Alice");
        assert!(!second, "no-op when nothing actually changes");
    }

    #[test]
    fn pending_identifiers_refuse_disjoint_merge_for_same_label() {
        let b = LiveTranscriptBuffer::new("m-disjoint".into());
        assert!(b.merge_pending_identifiers_for_label("S1", &["id-a".into()]));
        let second = b.merge_pending_identifiers_for_label("S1", &["id-b".into()]);
        assert!(
            !second,
            "disjoint identifier sets for the same label must not be merged"
        );
        let pending = b.pending_identifiers_for_label("S1");
        assert_eq!(pending, vec!["id-a"]);
    }

    #[test]
    fn pending_identifiers_merge_and_drain_on_rename() {
        let b = LiveTranscriptBuffer::new("m-pend".into());
        let (row, _) =
            b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        assert!(b.merge_pending_identifiers_for_label("S1", &["id-a".into(), "id-a".into()]));
        let sid = row.speaker_id.expect("sid");
        let drained = b.take_pending_identifiers_for_speaker(&sid);
        assert_eq!(drained, vec!["id-a".to_string()]);
        assert!(b.pending_identifiers_for_label("S1").is_empty());
    }

    #[test]
    fn redirect_diarization_label_reassigns_all_cluster_segments_and_future_lookup() {
        let b = LiveTranscriptBuffer::new("m-redir".into());
        let (r1, _) = b.push_final_segment(0, 500, "a".into(), Some("en".into()), None, Some("S1"));
        let (r2, _) =
            b.push_final_segment(500, 1000, "b".into(), Some("en".into()), None, Some("S1"));
        let (r3, _) =
            b.push_final_segment(1000, 1500, "c".into(), Some("en".into()), None, Some("S2"));
        let s1_id = r1.speaker_id.clone().expect("s1");
        assert_eq!(r2.speaker_id, r1.speaker_id);

        let target = SpeakerRow {
            id: "alice-id".into(),
            meeting_id: "m-redir".into(),
            label: "Alice".into(),
            name: Some("Alice".into()),
            voice_profile_id: Some("vp-1".into()),
            match_source: "manual".into(),
            created_at: now_ms(),
            updated_at: None,
        };
        assert!(b.redirect_diarization_label_to_speaker("S1", target, "manual_sentence_assign"));

        let segs = b.snapshot_segments();
        assert_eq!(segs[0].speaker_id.as_deref(), Some("alice-id"));
        assert_eq!(segs[1].speaker_id.as_deref(), Some("alice-id"));
        assert_eq!(segs[2].speaker_id, r3.speaker_id);

        assert_eq!(b.speaker_id_by_label("S1").as_deref(), Some("alice-id"));
        assert_eq!(b.snapshot_speakers().len(), 2);
        assert!(b
            .snapshot_speakers()
            .iter()
            .all(|s| s.id != s1_id || s.name.as_deref() == Some("Alice")));

        let (r4, _) =
            b.push_final_segment(1500, 2000, "d".into(), Some("en".into()), None, Some("S1"));
        assert_eq!(r4.speaker_id.as_deref(), Some("alice-id"));
    }

    #[test]
    fn route_label_for_future_segments_does_not_rewrite_past_segments() {
        let b = LiveTranscriptBuffer::new("m-future".into());
        let (first, _) = b.push_final_segment(0, 500, "old".into(), None, None, Some("S1"));
        let old_id = first.speaker_id.clone().expect("S1 speaker");
        let target = SpeakerRow {
            id: "sp-bob".into(),
            meeting_id: "m-future".into(),
            label: "S2".into(),
            name: Some("Bob".into()),
            voice_profile_id: None,
            match_source: "manual".into(),
            created_at: now_ms(),
            updated_at: None,
        };
        b.register_manual_speaker(target.clone());
        b.route_diarization_label_for_future_segments("S1", &target);
        assert_eq!(
            b.snapshot_segments()[0].speaker_id.as_deref(),
            Some(old_id.as_str()),
            "already-landed segments must not be rewritten"
        );
        let (second, _) = b.push_final_segment(600, 1000, "new".into(), None, None, Some("S1"));
        assert_eq!(second.speaker_id.as_deref(), Some("sp-bob"));
    }

    #[test]
    fn register_manual_speaker_appears_in_snapshot() {
        let b = LiveTranscriptBuffer::new("m-manual".into());
        let row = SpeakerRow {
            id: "sp-manual".into(),
            meeting_id: "m-manual".into(),
            label: "S9".into(),
            name: Some("Jordan".into()),
            voice_profile_id: None,
            match_source: "manual".into(),
            created_at: now_ms(),
            updated_at: None,
        };
        assert!(b.register_manual_speaker(row));
        let sp = b.snapshot_speakers();
        assert!(sp
            .iter()
            .any(|s| s.label == "S9" && s.name.as_deref() == Some("Jordan")));
    }

    #[test]
    fn assign_speaker_for_range_updates_overlapping_segments() {
        let b = LiveTranscriptBuffer::new("m-assign".into());
        let (r1, _) = b.push_final_segment(0, 500, "a".into(), Some("en".into()), None, Some("S1"));
        let (r2, _) =
            b.push_final_segment(500, 1000, "b".into(), Some("en".into()), None, Some("S1"));
        let (r3, _) =
            b.push_final_segment(1000, 1500, "c".into(), Some("en".into()), None, Some("S2"));
        let _ = b.push_final_segment(1500, 2000, "d".into(), Some("en".into()), None, Some("S2"));

        let s1_id = r1.speaker_id.clone().expect("s1");
        let s2_id = r3.speaker_id.clone().expect("s2");
        assert_ne!(s1_id, s2_id);

        let cursor = r2.created_at;
        std::thread::sleep(std::time::Duration::from_millis(2));
        let updated = b.assign_speaker_for_range(400, 1200, Some(&s2_id), "manual_sentence_assign");
        assert_eq!(updated, 3);

        let segs = b.snapshot_segments();
        assert_eq!(segs[0].speaker_id.as_deref(), Some(s2_id.as_str()));
        assert_eq!(segs[1].speaker_id.as_deref(), Some(s2_id.as_str()));
        assert_eq!(segs[2].speaker_id.as_deref(), Some(s2_id.as_str()));
        assert_eq!(segs[3].speaker_id.as_deref(), Some(s2_id.as_str()));

        let delta = b.snapshot_segments_since(cursor);
        assert_eq!(delta.len(), 3);
        assert!(delta
            .iter()
            .all(|r| r.speaker_id.as_deref() == Some(s2_id.as_str())));
    }

    #[test]
    fn pending_speaker_results_are_capped() {
        let b = LiveTranscriptBuffer::new("m-cap".into());
        for i in 0..(MAX_PENDING_SPEAKERS_RESULTS + 5) {
            b.queue_speakers_result(serde_json::json!({ "i": i }));
        }
        let got = b.take_pending_speaker_results();
        assert_eq!(got.len(), MAX_PENDING_SPEAKERS_RESULTS);
        assert_eq!(got.first().and_then(|v| v["i"].as_u64()), Some(5));
    }
}
