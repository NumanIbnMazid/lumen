//! In-memory transcript for live capture (brief 0015 phase 1).
//! Segments and speakers are flushed to SQLite once when recording finalizes.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, RwLock},
};

use serde_json::Value;
use uuid::Uuid;

use crate::db::{now_ms, SpeakerRow, TranscriptSegmentRow};
use crate::transcription::speechmatics::parse_enrollment_wire_label;

const MAX_SEGMENTS_IN_MEMORY: usize = 50_000;
const MAX_PENDING_SPEAKERS_RESULTS: usize = 64;

/// Minimum Jaccard similarity threshold to consider two identifier sets as
/// belonging to the same physical voice. Below this threshold with sufficient
/// identifier count, we assume Speechmatics has merged distinct voices into
/// one cluster and fork a new speaker.
///
/// Jaccard = |intersection| / |union|. Below this threshold on accumulated
/// prints we fork a new cluster — similar-but-different voices often sit
/// around 0.2–0.4, so 0.5 errs on the side of splitting rather than merging.
const MIN_JACCARD_SIMILARITY_FOR_SAME_VOICE: f64 = 0.5;

/// Minimum total identifiers required before applying Jaccard similarity.
/// With very few identifiers, the similarity metric is too noisy to be reliable.
const MIN_IDENTIFIERS_FOR_JACCARD_CHECK: usize = 2;

pub(crate) fn speechmatics_identifiers_overlap(existing: &[String], incoming: &[String]) -> bool {
    existing
        .iter()
        .any(|left| incoming.iter().any(|right| left.trim() == right.trim()))
}

/// Compute Jaccard similarity between two identifier sets.
/// Returns a value between 0.0 (no overlap) and 1.0 (identical).
pub(crate) fn jaccard_similarity(set_a: &[String], set_b: &[String]) -> f64 {
    if set_a.is_empty() && set_b.is_empty() {
        return 1.0;
    }

    let set_a: std::collections::HashSet<&str> = set_a.iter().map(|s| s.trim()).collect();
    let set_b: std::collections::HashSet<&str> = set_b.iter().map(|s| s.trim()).collect();

    let intersection = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();

    if union == 0 {
        0.0
    } else {
        intersection as f64 / union as f64
    }
}

/// How a voice-profile match reached a diarization cluster — drives whether a
/// cross-cluster collision should redirect (same person, new label) or stay
/// blocked (likely false-positive overlap).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceProfileRecognitionSource {
    /// Speechmatics echoed an enrollment wire label (`lumen-{pid}`).
    WireLabel,
    /// Within-session print overlap on a native diarization tag (`S1`, …).
    PrintOverlap,
}

/// Result of stashing Speechmatics voice-prints on a diarization cluster.
pub(crate) struct IdentifierMergeResult {
    pub changed: bool,
    /// Fresh cluster key when Speechmatics recycled the label for a new voice.
    pub forked_to_label: Option<String>,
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
    /// Diarization-label → speaker_id overlay applied to **future** word-tags only.
    /// Set when a per-line correction reassigns from an anonymous cluster to a
    /// new speaker — past segments stay attributed to the original anonymous
    /// row in `speakers_by_label`, but new words bearing the same `S{n}` are
    /// routed to the corrected speaker so the user doesn't have to relabel
    /// every subsequent utterance from the same physical voice.
    future_label_redirect: RwLock<HashMap<String, String>>,
    /// Speechmatics enrollment wire labels (`lumen-{pid}`) → session-local
    /// `S{n}` map keys. Speechmatics echoes the enrollment label on word
    /// streams it biometrically recognises across sessions; we never use the
    /// wire label directly as a `speakers_by_label` key (that would let one
    /// wire label collapse multiple voices into one row when Speechmatics
    /// false-positives). Instead the wire label is allocated a stable `S{n}`
    /// for this session at first sight, and that `S{n}` carries the enrolled
    /// name + `voice_profile_id`. See [`Self::resolve_wire_label_to_internal`].
    wire_label_to_internal: RwLock<HashMap<String, String>>,
    /// `SpeakersResult` payloads received before rows exist in SQLite; replayed after flush.
    pending_speaker_results: Mutex<VecDeque<Value>>,
    /// Map-key (`S{n}` / `L{n}`) of the speaker whose utterance is currently
    /// in-flight as a partial — i.e. talking *right now*, before their first
    /// final segment lands. The UI snapshot treats this cluster as active so a
    /// brand-new speaker shows in the speaker row the instant they start
    /// speaking, instead of one speaker behind (only appearing once the next
    /// person takes over and their final finally commits). Cleared on each
    /// final so it never lingers as an empty row through end-of-session silence.
    active_partial_label: RwLock<Option<String>>,
}

impl LiveTranscriptBuffer {
    pub fn new(meeting_id: String) -> Self {
        Self {
            meeting_id,
            speakers_by_label: RwLock::new(HashMap::new()),
            segments: RwLock::new(VecDeque::new()),
            pending_identifiers_by_label: RwLock::new(HashMap::new()),
            future_label_redirect: RwLock::new(HashMap::new()),
            wire_label_to_internal: RwLock::new(HashMap::new()),
            pending_speaker_results: Mutex::new(VecDeque::new()),
            active_partial_label: RwLock::new(None),
        }
    }

    /// Record that `label` is the cluster currently speaking as an in-flight
    /// partial (or clear it with `None` once the utterance finalizes). Lets
    /// [`Self::snapshot_speakers_for_ui`] surface the live speaker before any
    /// final segment exists for them.
    pub fn set_active_partial_label(&self, label: Option<&str>) {
        let mut slot = self
            .active_partial_label
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *slot = label
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string);
    }

    fn active_partial_speaker_id(&self) -> Option<String> {
        let label = self
            .active_partial_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()?;
        self.redirected_speaker_id_for_label(&label)
            .or_else(|| self.speaker_id_by_label(&label))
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
            // Per-line correction may have routed future words tagged with this
            // label to a different speaker. Consult that overlay first, falling
            // back to the natural `speakers_by_label` lookup. Past segments are
            // not touched — they keep their original speaker_id, so the old
            // anonymous cluster row stays addressable in `speakers_by_label`.
            let redirect_target_id = self
                .future_label_redirect
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(label)
                .cloned();
            let speaker = if let Some(target_id) = redirect_target_id {
                let map = self
                    .speakers_by_label
                    .read()
                    .unwrap_or_else(|e| e.into_inner());
                map.values()
                    .find(|s| s.id == target_id)
                    .cloned()
                    .or_else(|| map.get(label).cloned())
            } else {
                self.speakers_by_label
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(label)
                    .cloned()
            };
            let speaker = match speaker {
                Some(s) => s,
                None => {
                    let mut map = self
                        .speakers_by_label
                        .write()
                        .expect("speakers lock poisoned");
                    // Re-check after upgrading the lock to handle the rare race
                    // where another thread created the row between the read above
                    // and this write.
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
        let mut out: Vec<SpeakerRow> = by_id.into_values().collect();
        crate::db::DbHandle::sort_speakers_by_first_seen(&mut out);
        out
    }

    /// Speakers with actual evidence in this session: at least one final
    /// segment, a display name, or a voice-profile link. Rows created
    /// proactively (partials / `SpeakersResult` arriving ahead of finals,
    /// forks that never received a word) are internal bookkeeping and must not
    /// reach the speaker strip or the flush document — they show up as
    /// inexplicable extra "Speaker N" chips and consume numbering slots.
    /// Mirrors the disk-path ghost filter in `get_speakers`.
    pub fn snapshot_speakers_for_ui(&self) -> Vec<SpeakerRow> {
        let mut active_ids: std::collections::HashSet<String> = {
            let g = self.segments.read().unwrap_or_else(|e| e.into_inner());
            g.iter().filter_map(|r| r.speaker_id.clone()).collect()
        };
        // The speaker talking right now exists only as an in-flight partial
        // (no committed final yet) — include them so a fresh speaker appears
        // the instant they start, not one turn late.
        if let Some(live) = self.active_partial_speaker_id() {
            active_ids.insert(live);
        }
        self.snapshot_speakers()
            .into_iter()
            .filter(|s| {
                active_ids.contains(&s.id)
                    || s.name.as_ref().is_some_and(|n| !n.trim().is_empty())
                    || s.voice_profile_id
                        .as_ref()
                        .is_some_and(|p| !p.trim().is_empty())
            })
            .collect()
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

    /// Returns the speaker UUID that a per-line correction has routed `label`
    /// to via `future_label_redirect`, or `None` when no redirect exists.
    /// Callers on the partial hot path should prefer this over
    /// `speaker_id_by_label` so in-flight words reflect the correction
    /// immediately rather than waiting for the next final to land.
    pub fn redirected_speaker_id_for_label(&self, label: &str) -> Option<String> {
        if label.is_empty() {
            return None;
        }
        self.future_label_redirect
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(label)
            .cloned()
    }

    /// Next unused diarization-style label (`S{n}`) for this session. Scans
    /// both `speakers_by_label` (live word stream + manual rows) so the
    /// allocated label cannot collide with a Speechmatics-issued one.
    fn next_internal_label(&self) -> String {
        let map = self
            .speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let mut max_n: u32 = 0;
        for speaker in map.values() {
            let lab = speaker.label.trim();
            let upper = lab.to_ascii_uppercase();
            if let Some(rest) = upper.strip_prefix('S') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u32>() {
                        max_n = max_n.max(n);
                    }
                }
            }
        }
        format!("S{}", max_n.saturating_add(1))
    }

    /// Map a Speechmatics enrollment wire label (`lumen-{profile_id}`) to a
    /// stable session-internal `L{n}` cluster key. The first time a given
    /// wire label is seen in this session a fresh `L{n}` is allocated; the
    /// mapping is sticky for the rest of the session so all subsequent
    /// word-stream tags resolve to the same cluster.
    ///
    /// `L{n}` is intentionally separate from Speechmatics' native `S{n}`
    /// diarization labels. Pre-resolving a wire label during an early
    /// `SpeakersResult` must not steal `S1`, which would otherwise name the
    /// wrong person when the word stream lands.
    ///
    /// Returns the existing mapping when present, the freshly-allocated one
    /// on first sight, and `None` when the label isn't a wire label at all
    /// (callers should fall through to using the raw label).
    pub fn resolve_wire_label_to_internal(&self, wire_label: &str) -> Option<String> {
        let profile_id = parse_enrollment_wire_label(wire_label)?;
        if let Some(existing) = self
            .wire_label_to_internal
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(wire_label)
            .cloned()
        {
            return Some(existing);
        }
        // Same enrolled voice already mapped in this session — reuse that
        // cluster instead of allocating a fresh `L{n}`.
        if let Some(canonical_label) = self.diarization_label_for_voice_profile(&profile_id) {
            let mut map = self
                .wire_label_to_internal
                .write()
                .expect("wire label map lock poisoned");
            map.insert(wire_label.to_string(), canonical_label.clone());
            return Some(canonical_label);
        }
        let mut map = self
            .wire_label_to_internal
            .write()
            .expect("wire label map lock poisoned");
        // Re-check after upgrading the lock — another thread may have raced.
        if let Some(existing) = map.get(wire_label).cloned() {
            return Some(existing);
        }
        let mut max_n: u32 = 0;
        for internal in map.values() {
            let upper = internal.trim().to_ascii_uppercase();
            if let Some(rest) = upper.strip_prefix('L') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u32>() {
                        max_n = max_n.max(n);
                    }
                }
            }
        }
        let next = format!("L{}", max_n.saturating_add(1));
        map.insert(wire_label.to_string(), next.clone());
        Some(next)
    }

    /// When the speaker row exists only in RAM (before finalize flush), apply a display name so
    /// the Transcript tab and voice-profile linking can proceed without waiting for SQLite.
    pub fn merge_pending_identifiers_for_label(
        &self,
        label: &str,
        identifiers: &[String],
    ) -> IdentifierMergeResult {
        if identifiers.is_empty() {
            return IdentifierMergeResult {
                changed: false,
                forked_to_label: None,
            };
        }
        let mut map = self
            .pending_identifiers_by_label
            .write()
            .expect("pending identifiers lock poisoned");
        let entry = map.entry(label.to_string()).or_default();

        // Check for zero overlap (label recycling) — fork logic. Require a
        // minimum amount of evidence on BOTH sides before concluding that
        // Speechmatics recycled the label for a different voice: `GetSpeakers`
        // print snapshots are not guaranteed stable, and a 1-print stash vs a
        // 1-print incoming set forking a whole new speaker row was a major
        // source of phantom "Speaker N" proliferation. Below the threshold the
        // prints are unioned into the stash like any normal merge.
        if entry.len() >= MIN_IDENTIFIERS_FOR_JACCARD_CHECK
            && identifiers.len() >= MIN_IDENTIFIERS_FOR_JACCARD_CHECK
            && !speechmatics_identifiers_overlap(entry, identifiers)
        {
            log::warn!(
                "[lumen] SpeakersResult for label '{}' carried voice-prints with zero overlap \
                 to earlier prints for the same label — forking a fresh cluster for the new \
                 voice (Speechmatics likely recycled the label mid-session).",
                label,
            );
            drop(map);
            let new_label = self.fork_diarization_label_on_disjoint_identifiers(label, identifiers);
            return IdentifierMergeResult {
                changed: new_label.is_some(),
                forked_to_label: new_label,
            };
        }

        // NEW: Detect when Speechmatics has merged distinct voices into one cluster.
        // If we have enough identifiers and the Jaccard similarity is low, it suggests
        // two different physical voices are being tagged with the same label.
        if entry.len() >= MIN_IDENTIFIERS_FOR_JACCARD_CHECK
            && identifiers.len() >= MIN_IDENTIFIERS_FOR_JACCARD_CHECK
        {
            let similarity = jaccard_similarity(entry, identifiers);
            if similarity < MIN_JACCARD_SIMILARITY_FOR_SAME_VOICE {
                log::warn!(
                    "[lumen] SpeakersResult for label '{}' has low Jaccard similarity ({:.2}) \
                     to accumulated prints — likely Speechmatics merged distinct voices into \
                     one cluster. Forking a new speaker for the incoming voice.",
                    label,
                    similarity,
                );
                drop(map);
                let new_label =
                    self.fork_diarization_label_on_disjoint_identifiers(label, identifiers);
                return IdentifierMergeResult {
                    changed: new_label.is_some(),
                    forked_to_label: new_label,
                };
            }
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
        IdentifierMergeResult {
            changed,
            forked_to_label: None,
        }
    }

    /// Unconditionally union `identifiers` into the pending stash for
    /// `label` — no fork / disjoint-refusal heuristics. Reserved for paths
    /// where a human (or an established merge) has already asserted the
    /// prints belong to this cluster's voice, e.g. manual speaker
    /// reassignment carrying the merged cluster's prints over.
    pub fn union_pending_identifiers_for_label(&self, label: &str, identifiers: &[String]) {
        if label.is_empty() || identifiers.is_empty() {
            return;
        }
        let mut map = self
            .pending_identifiers_by_label
            .write()
            .expect("pending identifiers lock poisoned");
        let entry = map.entry(label.to_string()).or_default();
        for id in identifiers {
            let trimmed = id.trim();
            if trimmed.is_empty() || entry.iter().any(|e| e == trimmed) {
                continue;
            }
            entry.push(trimmed.to_string());
        }
    }

    /// When Speechmatics reuses a diarization label for a different physical
    /// voice, split **future** word-tags onto a fresh anonymous cluster.
    /// Past segments keep their original attribution.
    fn fork_diarization_label_on_disjoint_identifiers(
        &self,
        label: &str,
        incoming_identifiers: &[String],
    ) -> Option<String> {
        if label.is_empty() || incoming_identifiers.is_empty() {
            return None;
        }
        if self
            .future_label_redirect
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(label)
        {
            log::debug!(
                "[lumen] skip fork for label '{}': user correction already routes future words",
                label
            );
            return None;
        }

        let new_label = self.next_internal_label();
        let now = now_ms();
        let new_speaker_id = Uuid::new_v4().to_string();
        let new_speaker = SpeakerRow {
            id: new_speaker_id.clone(),
            meeting_id: self.meeting_id.clone(),
            label: new_label.clone(),
            name: None,
            voice_profile_id: None,
            match_source: "unknown".to_string(),
            created_at: now,
            updated_at: None,
        };

        {
            let mut speakers = self
                .speakers_by_label
                .write()
                .expect("speakers lock poisoned");
            speakers.insert(new_label.clone(), new_speaker);
        }

        self.future_label_redirect
            .write()
            .expect("future label redirect lock poisoned")
            .insert(label.to_string(), new_speaker_id);

        {
            let mut pending = self
                .pending_identifiers_by_label
                .write()
                .expect("pending identifiers lock poisoned");
            pending.insert(
                new_label.clone(),
                incoming_identifiers
                    .iter()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            );
        }

        log::info!(
            "[lumen] forked diarization label '{}' after disjoint voice-prints; \
             future words bearing '{}' route to the new cluster '{}'",
            label,
            label,
            new_label,
        );
        Some(new_label)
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

    /// Ensures a speaker row exists for `label` before the first word segment
    /// lands — e.g. when `SpeakersResult` arrives ahead of `AddTranscript`.
    /// Returns `true` when a new row was inserted.
    ///
    /// Labels routed by `future_label_redirect` are a deliberate no-op: after
    /// `merge_cluster_into_canonical_speaker` (or a per-line correction) the
    /// label's words belong to the redirect target, and recreating a row here
    /// would resurrect the merged-away cluster as a permanent anonymous
    /// "Speaker N" ghost (GUARD 0 blocks it from ever being named again).
    pub fn ensure_speaker_row_for_label(&self, label: &str) -> bool {
        let trimmed = label.trim();
        if trimmed.is_empty() {
            return false;
        }
        if self
            .future_label_redirect
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(trimmed)
        {
            return false;
        }
        if self
            .speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(trimmed)
        {
            return false;
        }
        let mut map = self
            .speakers_by_label
            .write()
            .expect("speakers lock poisoned");
        if map.contains_key(trimmed) {
            return false;
        }
        let now = now_ms();
        let sid = Uuid::new_v4().to_string();
        map.insert(
            trimmed.to_string(),
            SpeakerRow {
                id: sid,
                meeting_id: self.meeting_id.clone(),
                label: trimmed.to_string(),
                name: None,
                voice_profile_id: None,
                match_source: "unknown".to_string(),
                created_at: now,
                updated_at: None,
            },
        );
        true
    }

    /// Diarization map key (`S1`, `L2`, …) for the cluster already linked to
    /// `voice_profile_id` in this session, if any.
    pub fn diarization_label_for_voice_profile(&self, profile_id: &str) -> Option<String> {
        self.speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(_, s)| s.voice_profile_id.as_deref() == Some(profile_id))
            .map(|(label, _)| label.clone())
    }

    /// Same-cluster test for consolidation. Speechmatics `speaker_identifiers`
    /// are fingerprints of one voice, and `GetSpeakers` snapshots accumulate —
    /// when a cluster gets re-labelled mid-session (label churn, biometric
    /// lock switching `S3` → `lumen-{pid}`), the old label's frozen stash is a
    /// subset of the new label's growing one. Jaccard punishes exactly that
    /// containment shape, so gate on either:
    /// the smaller set fully contained in the larger (the churn shape), or at
    /// least two shared prints with overlap coefficient ≥ 0.5. Genuinely
    /// distinct voices share zero prints; one stray shared print (stash
    /// pollution from a bad earlier union) is never enough on its own.
    fn prints_suggest_same_cluster(&self, label_a: &str, label_b: &str) -> bool {
        let a = self.pending_identifiers_for_label(label_a);
        let b = self.pending_identifiers_for_label(label_b);
        if a.is_empty() || b.is_empty() {
            return false;
        }
        let set_a: std::collections::HashSet<&str> = a.iter().map(|s| s.trim()).collect();
        let set_b: std::collections::HashSet<&str> = b.iter().map(|s| s.trim()).collect();
        let intersection = set_a.intersection(&set_b).count();
        if intersection == 0 {
            return false;
        }
        let min_len = set_a.len().min(set_b.len());
        if intersection == min_len {
            return true;
        }
        intersection >= 2 && intersection as f64 / min_len as f64 >= 0.5
    }

    fn identifiers_suggest_same_voice(&self, label_a: &str, label_b: &str) -> bool {
        let a = self.pending_identifiers_for_label(label_a);
        let b = self.pending_identifiers_for_label(label_b);
        if a.len() < MIN_IDENTIFIERS_FOR_JACCARD_CHECK
            || b.len() < MIN_IDENTIFIERS_FOR_JACCARD_CHECK
        {
            return speechmatics_identifiers_overlap(&a, &b);
        }
        jaccard_similarity(&a, &b) >= MIN_JACCARD_SIMILARITY_FOR_SAME_VOICE
    }

    /// Route a duplicate cluster onto the canonical speaker row for this
    /// meeting and drop the orphan from the live speaker strip.
    pub fn merge_cluster_into_canonical_speaker(
        &self,
        duplicate_label: &str,
        canonical_label: &str,
        reason: &str,
    ) -> bool {
        if duplicate_label.is_empty() || canonical_label.is_empty() {
            return false;
        }
        if duplicate_label == canonical_label {
            return false;
        }
        let (canonical, orphan_id) = {
            let map = self
                .speakers_by_label
                .read()
                .unwrap_or_else(|e| e.into_inner());
            let Some(canonical) = map.get(canonical_label).cloned() else {
                return false;
            };
            let Some(orphan_id) = map.get(duplicate_label).map(|s| s.id.clone()) else {
                return false;
            };
            if orphan_id == canonical.id {
                return false;
            }
            (canonical, orphan_id)
        };

        let _reassigned =
            self.reassign_all_segments_from_speaker(&orphan_id, &canonical.id, reason);
        self.route_diarization_label_for_future_segments(duplicate_label, &canonical);

        {
            let mut map = self
                .speakers_by_label
                .write()
                .expect("speakers lock poisoned");
            map.retain(|_, s| s.id != orphan_id);
            if !map.contains_key(canonical_label) {
                map.insert(canonical_label.to_string(), canonical);
            }
        }

        // Re-point any enrollment wire label that resolved to the duplicate
        // cluster at the canonical one. Without this, the sticky
        // `wire_label_to_internal` entry keeps resolving to the merged-away
        // label: every later partial/`SpeakersResult` re-creates a ghost row
        // under it (which GUARD 0 then prevents from ever being named) and
        // voice-prints get stashed where enrollment promotion can't find them.
        {
            let mut wire = self
                .wire_label_to_internal
                .write()
                .expect("wire label map lock poisoned");
            for internal in wire.values_mut() {
                if internal == duplicate_label {
                    *internal = canonical_label.to_string();
                }
            }
        }

        // The merge asserts both labels are the same physical voice, so fold
        // the duplicate's pending voice-prints into the canonical stash.
        {
            let mut pending = self
                .pending_identifiers_by_label
                .write()
                .expect("pending identifiers lock poisoned");
            if let Some(orphan_prints) = pending.remove(duplicate_label) {
                let entry = pending.entry(canonical_label.to_string()).or_default();
                for print in orphan_prints {
                    let trimmed = print.trim();
                    if trimmed.is_empty() || entry.iter().any(|e| e == trimmed) {
                        continue;
                    }
                    entry.push(trimmed.to_string());
                }
            }
        }

        log::info!(
            "[lumen] merged duplicate cluster '{}' into canonical '{}' ({})",
            duplicate_label,
            canonical_label,
            reason
        );
        true
    }

    pub fn apply_voice_profile_recognition_for_label(
        &self,
        label: &str,
        voice_profile_id: &str,
        display_name: &str,
        source: VoiceProfileRecognitionSource,
    ) -> bool {
        let trimmed = display_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let now = now_ms();

        // GUARD 0 — user-correction overrides auto-recognition.
        //
        // If the user used per-line correction to redirect this cluster's
        // future words to a specific target speaker, do NOT re-apply
        // auto-recognition. Without this guard the next wire-label echo
        // (`lumen-{X}`) from Speechmatics' biometric matcher would call
        // back through here and reset the OLD anonymous cluster row's
        // name/vp_id to X — visually the badge would flip back to X even
        // though future words are routed to G via `future_label_redirect`.
        //
        // The redirect map is checked before we even touch the speakers
        // map, so this is a fast read-lock-only short-circuit.
        let redirected = self
            .future_label_redirect
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(label);
        if redirected {
            log::debug!(
                "[lumen] speaker recognition skipped for label '{}': user-corrected via \
                 future_label_redirect (incoming vp_id={}, name='{}'). Per-line correction \
                 is authoritative over Speechmatics' biometric matcher.",
                label,
                voice_profile_id,
                trimmed,
            );
            return false;
        }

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
            let canonical_label = map
                .iter()
                .find(|(other_label, other_speaker)| {
                    *other_label != label
                        && other_speaker.voice_profile_id.as_deref() == Some(voice_profile_id)
                })
                .map(|(other_label, _)| other_label.clone());
            drop(map);
            if let Some(canonical_label) = canonical_label {
                let should_merge = match source {
                    VoiceProfileRecognitionSource::WireLabel => true,
                    VoiceProfileRecognitionSource::PrintOverlap => {
                        self.identifiers_suggest_same_voice(label, &canonical_label)
                    }
                };
                if should_merge {
                    let reason = match source {
                        VoiceProfileRecognitionSource::WireLabel => "voice_library_wire_redirect",
                        VoiceProfileRecognitionSource::PrintOverlap => {
                            "voice_library_overlap_redirect"
                        }
                    };
                    return self.merge_cluster_into_canonical_speaker(
                        label,
                        &canonical_label,
                        reason,
                    );
                }
            }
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

        // GUARD 2 — mid-session flip on a SINGLE cluster. Once a cluster has
        // been linked to ANY voice profile, refuse to overwrite that link
        // with a different profile. First match wins.
        //
        // Earlier builds gated this on `match_source == "voice_library"`,
        // which let a wire-label echo (`lumen-{Z}`) flip a manually-named or
        // user-corrected cluster back to a different person — the "existing
        // X identified as Z" bug. Whole-cluster manual reassignment
        // (`redirect_diarization_label_to_speaker`) bypasses this guard by
        // bypassing this function entirely.
        if let Some(existing_vp_id) = speaker.voice_profile_id.as_deref() {
            if existing_vp_id != voice_profile_id {
                log::warn!(
                    "[lumen] speaker recognition flip suppressed for label '{}' \
                     (current vp_id={}, source='{}', incoming vp_id={}, name='{}'); \
                     keeping first attachment. Use manual reassignment if needed.",
                    label,
                    existing_vp_id,
                    speaker.match_source,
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

    /// Merge diarization clusters whose accumulated voice-prints say they are
    /// the same physical voice. Speechmatics' `speaker_identifiers` are
    /// fingerprints of one voice — when two clusters share prints (vendor
    /// label churn split one person across `S3` and `S7`, or a warm-up
    /// cluster preceded a biometric lock), they belong to one speaker.
    ///
    /// Identity guards — a consolidation must never *unidentify* or collapse
    /// two real people:
    /// - never merges two clusters carrying different names or different
    ///   voice profiles;
    /// - never merges two user-established (`match_source == "manual"`)
    ///   clusters — user intent wins even when prints overlap;
    /// - skips labels routed by `future_label_redirect` (already corrected);
    /// - an established cluster (name or profile) is always the canonical
    ///   side; two anonymous clusters merge into the earlier one.
    ///
    /// Returns `true` when at least one merge happened.
    pub fn consolidate_clusters_by_print_overlap(&self) -> bool {
        let mut merged_any = false;
        // Each merge unions stashes and drops a row, so re-derive candidates
        // after every merge. Bounded by the number of clusters.
        loop {
            let candidate = self.find_print_overlap_merge_candidate();
            let Some((dup_label, canonical_label)) = candidate else {
                break;
            };
            if !self.merge_cluster_into_canonical_speaker(
                &dup_label,
                &canonical_label,
                "print_overlap_consolidation",
            ) {
                // Defensive: a failed merge means the map changed under us —
                // bail rather than risk a livelock on the same pair.
                break;
            }
            merged_any = true;
        }
        merged_any
    }

    fn find_print_overlap_merge_candidate(&self) -> Option<(String, String)> {
        let redirected: Vec<String> = self
            .future_label_redirect
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect();
        let mut rows: Vec<(String, SpeakerRow)> = self
            .speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(label, _)| !redirected.iter().any(|r| r == *label))
            .map(|(label, row)| (label.clone(), row.clone()))
            .collect();
        rows.sort_by(|(la, ra), (lb, rb)| {
            ra.created_at.cmp(&rb.created_at).then_with(|| la.cmp(lb))
        });

        let established = |row: &SpeakerRow| {
            row.name.as_ref().is_some_and(|n| !n.trim().is_empty())
                || row
                    .voice_profile_id
                    .as_ref()
                    .is_some_and(|p| !p.trim().is_empty())
        };

        for i in 0..rows.len() {
            for j in (i + 1)..rows.len() {
                let (label_a, row_a) = &rows[i];
                let (label_b, row_b) = &rows[j];
                if row_a.id == row_b.id {
                    continue;
                }
                // Two distinct identified people must never collapse.
                let name_a = row_a
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty());
                let name_b = row_b
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty());
                if let (Some(a), Some(b)) = (name_a, name_b) {
                    if !a.eq_ignore_ascii_case(b) {
                        continue;
                    }
                }
                if let (Some(a), Some(b)) = (
                    row_a.voice_profile_id.as_deref(),
                    row_b.voice_profile_id.as_deref(),
                ) {
                    if a != b {
                        continue;
                    }
                }
                // Don't second-guess two explicit user actions.
                if row_a.match_source == "manual" && row_b.match_source == "manual" {
                    continue;
                }
                if !self.prints_suggest_same_cluster(label_a, label_b) {
                    continue;
                }
                // Canonical side: established beats anonymous; ties go to the
                // earlier cluster (rows are sorted by first appearance).
                let (dup, canonical) = if established(row_b) && !established(row_a) {
                    (label_a.clone(), label_b.clone())
                } else {
                    (label_b.clone(), label_a.clone())
                };
                return Some((dup, canonical));
            }
        }
        None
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

    /// Returns the `voice_profile_id` for the speaker whose diarization cluster
    /// is keyed under `label` in the live buffer, if that speaker already has
    /// one. Used to immediately enroll voice-prints when SpeakersResult arrives
    /// for a speaker who was manually named before Speechmatics' response landed.
    pub fn voice_profile_id_for_label(&self, label: &str) -> Option<String> {
        self.speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(label)
            .and_then(|s| s.voice_profile_id.clone())
    }

    /// True when a cluster OTHER than the one keyed under `label` carries
    /// `voice_profile_id`. Compares by speaker UUID (not map key) because the
    /// same row can be addressable under multiple label keys after merges and
    /// manual registrations. Lets hot-path callers detect a pending GUARD 1
    /// collision cheaply before paying for DB lookups.
    pub fn voice_profile_linked_to_other_cluster(&self, label: &str, profile_id: &str) -> bool {
        let map = self
            .speakers_by_label
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let own_id = map.get(label).map(|s| s.id.clone());
        map.values().any(|s| {
            s.voice_profile_id.as_deref() == Some(profile_id)
                && own_id.as_deref() != Some(s.id.as_str())
        })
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

    /// Point a Speechmatics diarization label (`S1`, `S2`, …) at `target` for
    /// **subsequent** word-tags only. Already-landed segments keep their
    /// original `speaker_id` and the original anonymous cluster row stays in
    /// `speakers_by_label` (so the Speakers strip still shows it for the old
    /// lines). New words bearing this label go to `target.id` via the
    /// `future_label_redirect` overlay consulted in `push_final_segment`.
    ///
    /// Used by per-line correction to make the same physical voice keep
    /// resolving to the corrected speaker after a single relabel — without
    /// destroying the original cluster's past attribution.
    pub fn route_diarization_label_for_future_segments(&self, label: &str, target: &SpeakerRow) {
        if label.is_empty() {
            return;
        }
        // Make sure the target row is addressable via `speakers_by_label`. The
        // line-correction caller registers it via `register_manual_speaker`
        // first, but we re-insert here defensively in case a future caller
        // forgets — the redirect would otherwise fall back to the old label
        // lookup at the next final segment.
        {
            let mut map = self
                .speakers_by_label
                .write()
                .expect("speakers lock poisoned");
            if !map.values().any(|s| s.id == target.id) {
                map.insert(target.label.clone(), target.clone());
            }
        }
        self.future_label_redirect
            .write()
            .expect("future label redirect lock poisoned")
            .insert(label.to_string(), target.id.clone());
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
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-1",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        ));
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
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        ));

        // Speechmatics now mistakenly re-emits a SpeakersResult attributing
        // this cluster to a different enrolled voice (e.g. "Bob"). The flip
        // must be suppressed — the speaker stays as Alice.
        let flipped = b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-bob",
            "Bob",
            VoiceProfileRecognitionSource::PrintOverlap,
        );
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
    fn voice_profile_recognition_blocked_by_redirect_overlay() {
        // GUARD 0: once per-line correction has set up a future redirect for
        // this label, auto-recognition must NOT re-name the underlying
        // anonymous cluster. Otherwise the user sees the OLD row flip back to
        // the auto-recognized name every time Speechmatics echoes the wire
        // label on a new word — exactly the "I relabel as G but it keeps as X"
        // failure mode from the field.
        let b = LiveTranscriptBuffer::new("m-guard0".into());
        let (s1, _) = b.push_final_segment(0, 100, "hi".into(), None, None, Some("S1"));
        let _s1_id = s1.speaker_id.expect("s1 id");
        // Per-line correction sets up the redirect from S1 → G.
        let g_target = SpeakerRow {
            id: "sp-g".into(),
            meeting_id: "m-guard0".into(),
            label: "M1".into(),
            name: Some("G".into()),
            voice_profile_id: Some("vp-g".into()),
            match_source: "manual".into(),
            created_at: now_ms(),
            updated_at: None,
        };
        b.register_manual_speaker(g_target.clone());
        b.route_diarization_label_for_future_segments("S1", &g_target);

        // Speechmatics wire-label echo arrives and would normally name S1 as X.
        let recognized = b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-x",
            "X",
            VoiceProfileRecognitionSource::PrintOverlap,
        );
        assert!(
            !recognized,
            "GUARD 0 must skip recognition for redirected labels"
        );
        // Source row stays anonymous.
        let snap = b.snapshot_speakers();
        let s1_row = snap
            .iter()
            .find(|s| s.label == "S1")
            .expect("S1 still in snapshot");
        assert!(s1_row.name.is_none());
        assert!(s1_row.voice_profile_id.is_none());
    }

    #[test]
    fn voice_profile_recognition_blocked_when_cluster_was_manually_named() {
        // Strengthened GUARD 2: any existing vp_id mismatch blocks the new
        // attempt, regardless of `match_source`. Earlier builds only
        // suppressed `voice_library → voice_library` flips, which let a
        // wire-label echo overwrite a manually-named cluster.
        let b = LiveTranscriptBuffer::new("m-guard2".into());
        let (row, _) = b.push_final_segment(0, 100, "hi".into(), None, None, Some("S1"));
        let s1_id = row.speaker_id.expect("s1 id");
        // Manual rename path: name + match_source = "manual" via the buffer.
        b.apply_speaker_name_if_in_buffer(&s1_id, "Alice");
        b.apply_voice_profile_link_in_buffer(&s1_id, "vp-alice");

        // Speechmatics' biometric matcher now (incorrectly) wants to flip
        // this cluster to Bob via a wire-label echo. Must be refused.
        let flipped = b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-bob",
            "Bob",
            VoiceProfileRecognitionSource::PrintOverlap,
        );
        assert!(
            !flipped,
            "GUARD 2 must block flips against manually-set clusters too"
        );
        let snap = b.snapshot_speakers();
        let s1 = snap.iter().find(|s| s.label == "S1").expect("S1");
        assert_eq!(s1.voice_profile_id.as_deref(), Some("vp-alice"));
        assert_eq!(s1.name.as_deref(), Some("Alice"));
    }

    #[test]
    fn wire_label_recognition_redirects_duplicate_cluster_to_canonical() {
        // When Speechmatics assigns a new native cluster to a voice already
        // recognised in this session, wire-label recognition should merge the
        // duplicate into the canonical row instead of leaving "Speaker N" in
        // the strip until a manual rename.
        let b = LiveTranscriptBuffer::new("m-wire-redirect".into());
        let _ = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::WireLabel,
        ));
        let _ = b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, Some("S4"));
        let merged = b.apply_voice_profile_recognition_for_label(
            "S4",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::WireLabel,
        );
        assert!(
            merged,
            "wire-label collision must redirect to canonical cluster"
        );
        let sp = b.snapshot_speakers();
        assert_eq!(sp.len(), 1, "orphan cluster row must be dropped from strip");
        assert_eq!(sp[0].label, "S1");
        assert_eq!(sp[0].name.as_deref(), Some("Alice"));
        assert_eq!(b.speaker_id_by_label("S4"), None);
    }

    #[test]
    fn resolve_wire_label_reuses_existing_cluster_for_same_profile() {
        let b = LiveTranscriptBuffer::new("m-wire-reuse".into());
        let _ = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::WireLabel,
        ));
        let wire = "lumen-vp-alice";
        let mapped = b
            .resolve_wire_label_to_internal(wire)
            .expect("wire maps to existing cluster");
        assert_eq!(mapped, "S1");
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
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        ));

        // Second cluster gets the SAME voice profile id attached — must
        // be refused.
        let leaked = b.apply_voice_profile_recognition_for_label(
            "S2",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        );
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

        let allowed = b.apply_voice_profile_recognition_for_label(
            "S2",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        );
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
        assert!(!b.apply_voice_profile_recognition_for_label(
            "S2",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        ));
        assert!(!b.apply_voice_profile_recognition_for_label(
            "S3",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        ));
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

        let s2_attempt = b.apply_voice_profile_recognition_for_label(
            "S2",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        );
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
        assert!(b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        ));
        let second = b.apply_voice_profile_recognition_for_label(
            "S1",
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::PrintOverlap,
        );
        assert!(!second, "no-op when nothing actually changes");
    }

    #[test]
    fn pending_identifiers_fork_on_disjoint_merge_for_same_label() {
        let b = LiveTranscriptBuffer::new("m-fork".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        let s1_id = r1.speaker_id.clone().expect("s1 id");
        assert!(
            b.merge_pending_identifiers_for_label("S1", &["id-a".into(), "id-a2".into()])
                .changed
        );
        let fork = b.merge_pending_identifiers_for_label("S1", &["id-b".into(), "id-b2".into()]);
        assert!(
            fork.forked_to_label.is_some(),
            "disjoint identifier sets must fork a fresh cluster"
        );
        let fork_label = fork.forked_to_label.expect("fork label");
        assert_eq!(b.pending_identifiers_for_label("S1"), vec!["id-a", "id-a2"]);
        assert_eq!(
            b.pending_identifiers_for_label(&fork_label),
            vec!["id-b", "id-b2"]
        );

        let (r2, _) =
            b.push_final_segment(100, 200, "b".into(), Some("en".into()), None, Some("S1"));
        assert_ne!(
            r2.speaker_id.as_deref(),
            Some(s1_id.as_str()),
            "future S1 words must route to the forked cluster"
        );
        assert_eq!(
            b.speaker_id_by_label(&fork_label).as_deref(),
            r2.speaker_id.as_deref()
        );
    }

    #[test]
    fn single_print_disjoint_does_not_fork() {
        // Engine print snapshots are not guaranteed stable; one stale print vs
        // one fresh print is not enough evidence of label recycling to spawn a
        // whole new speaker row. Below the evidence threshold the incoming
        // prints are unioned into the stash instead.
        let b = LiveTranscriptBuffer::new("m-no-fork".into());
        let _ = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        assert!(
            b.merge_pending_identifiers_for_label("S1", &["id-a".into()])
                .changed
        );
        let merge = b.merge_pending_identifiers_for_label("S1", &["id-b".into()]);
        assert!(
            merge.forked_to_label.is_none(),
            "1-print disjoint sets must not fork a new cluster"
        );
        assert!(merge.changed);
        assert_eq!(b.pending_identifiers_for_label("S1"), vec!["id-a", "id-b"]);
        assert_eq!(b.snapshot_speakers().len(), 1);
    }

    #[test]
    fn ensure_speaker_row_skips_redirected_labels() {
        // After a merge (or per-line correction) routes a label's future words
        // to another speaker, the proactive row-creation path must not
        // resurrect the merged-away cluster as an anonymous ghost.
        let b = LiveTranscriptBuffer::new("m-no-resurrect".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let target = {
            let snap = b.snapshot_speakers();
            snap.iter()
                .find(|s| s.id == r1.speaker_id.clone().expect("sid"))
                .cloned()
                .expect("S1 row")
        };
        b.route_diarization_label_for_future_segments("S9", &target);
        assert!(
            !b.ensure_speaker_row_for_label("S9"),
            "redirected label must not get a fresh speaker row"
        );
        assert_eq!(b.snapshot_speakers().len(), 1);
        // Non-redirected labels still create rows as before.
        assert!(b.ensure_speaker_row_for_label("S2"));
    }

    #[test]
    fn merge_remaps_wire_label_to_canonical() {
        // Field scenario behind "a new Speaker N appears then renames itself
        // to a known person": the wire label allocates a fresh L1 cluster,
        // the user (or a prior recognition) has the same profile on S1, and
        // GUARD 1 merges L1 into S1. After the merge the sticky
        // `wire_label_to_internal` entry must resolve to the canonical label
        // (otherwise every later partial resurrects a ghost row under L1) and
        // L1's pending prints must fold into S1's stash.
        let b = LiveTranscriptBuffer::new("m-wire-remap".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let s1_id = r1.speaker_id.expect("s1 id");

        // Wire label first seen while no cluster is linked → fresh L1 cluster.
        let wire = "lumen-vp-alice";
        let mapped = b.resolve_wire_label_to_internal(wire).expect("mapped");
        assert_eq!(mapped, "L1", "fresh wire label allocates L1");
        let _ = b.push_final_segment(100, 200, "b".into(), None, None, Some(&mapped));
        b.merge_pending_identifiers_for_label(&mapped, &["print-l1".into()]);

        // User manually names + links S1 as Alice (same physical person).
        b.apply_speaker_name_if_in_buffer(&s1_id, "Alice");
        assert!(b.apply_voice_profile_link_in_buffer(&s1_id, "vp-alice"));

        // Next wire echo: GUARD 1 sees S1 already holds vp-alice and merges
        // the duplicate L1 cluster into the canonical S1 row.
        assert!(b.apply_voice_profile_recognition_for_label(
            &mapped,
            "vp-alice",
            "Alice",
            VoiceProfileRecognitionSource::WireLabel,
        ));

        // Sticky wire mapping now resolves to the canonical label.
        assert_eq!(
            b.resolve_wire_label_to_internal(wire).as_deref(),
            Some("S1"),
            "wire label must remap to the canonical label after merge"
        );
        // Duplicate's prints folded into the canonical stash.
        let prints = b.pending_identifiers_for_label("S1");
        assert!(
            prints.iter().any(|p| p == "print-l1"),
            "canonical stash must contain the merged cluster's prints, got {prints:?}"
        );
        // No ghost row resurrects via the proactive creation path.
        assert!(!b.ensure_speaker_row_for_label(&mapped));
        assert_eq!(b.snapshot_speakers().len(), 1);
        assert_eq!(b.snapshot_speakers()[0].name.as_deref(), Some("Alice"));
    }

    #[test]
    fn consolidate_merges_relabelled_cluster_into_named() {
        // Vendor label churn: Alice's cluster was S1 early on, then the
        // engine re-labelled it S7. The cumulative GetSpeakers snapshot for
        // S7 contains S1's prints — consolidation must fold S7 back into the
        // named Alice row instead of leaving a second "Speaker 2".
        let b = LiveTranscriptBuffer::new("m-consolidate-named".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let s1_id = r1.speaker_id.expect("s1 id");
        b.apply_speaker_name_if_in_buffer(&s1_id, "Alice");
        b.merge_pending_identifiers_for_label("S1", &["p1".into(), "p2".into()]);

        let (r2, _) = b.push_final_segment(100, 200, "b".into(), None, None, Some("S7"));
        let s7_id = r2.speaker_id.expect("s7 id");
        assert_ne!(s1_id, s7_id);
        b.merge_pending_identifiers_for_label("S7", &["p1".into(), "p2".into(), "p3".into()]);

        assert!(b.consolidate_clusters_by_print_overlap());
        let rows = b.snapshot_speakers();
        assert_eq!(rows.len(), 1, "S7 must fold into Alice, got {rows:?}");
        assert_eq!(rows[0].name.as_deref(), Some("Alice"));
        assert_eq!(rows[0].id, s1_id);

        // Future S7 words follow the merge.
        let (r3, _) = b.push_final_segment(200, 300, "c".into(), None, None, Some("S7"));
        assert_eq!(r3.speaker_id.as_deref(), Some(s1_id.as_str()));
        // The duplicate's new print joined the canonical stash.
        assert!(b
            .pending_identifiers_for_label("S1")
            .iter()
            .any(|p| p == "p3"));
    }

    #[test]
    fn consolidate_merges_two_anonymous_clusters_into_earlier() {
        let b = LiveTranscriptBuffer::new("m-consolidate-anon".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let s1_id = r1.speaker_id.expect("s1 id");
        let _ = b.push_final_segment(100, 200, "b".into(), None, None, Some("S2"));
        b.merge_pending_identifiers_for_label("S1", &["p1".into(), "p2".into()]);
        b.merge_pending_identifiers_for_label("S2", &["p1".into(), "p2".into(), "p3".into()]);

        assert!(b.consolidate_clusters_by_print_overlap());
        let rows = b.snapshot_speakers();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, s1_id, "earlier cluster is canonical");
    }

    #[test]
    fn consolidate_never_collapses_two_named_speakers() {
        // Even if stashes got polluted with a shared print, two identified
        // people must never merge — "no speaker gets unidentified".
        let b = LiveTranscriptBuffer::new("m-consolidate-guard".into());
        let (r1, _) = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let (r2, _) = b.push_final_segment(100, 200, "b".into(), None, None, Some("S2"));
        b.apply_speaker_name_if_in_buffer(&r1.speaker_id.expect("s1"), "Alice");
        b.apply_speaker_name_if_in_buffer(&r2.speaker_id.expect("s2"), "Bob");
        b.merge_pending_identifiers_for_label("S1", &["p1".into(), "p2".into()]);
        b.merge_pending_identifiers_for_label("S2", &["p1".into(), "p2".into()]);

        assert!(!b.consolidate_clusters_by_print_overlap());
        assert_eq!(b.snapshot_speakers().len(), 2);
    }

    #[test]
    fn consolidate_ignores_disjoint_or_weakly_overlapping_prints() {
        let b = LiveTranscriptBuffer::new("m-consolidate-disjoint".into());
        let _ = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let _ = b.push_final_segment(100, 200, "b".into(), None, None, Some("S2"));
        // Disjoint sets: clearly two voices.
        b.merge_pending_identifiers_for_label("S1", &["p1".into(), "p2".into()]);
        b.merge_pending_identifiers_for_label("S2", &["q1".into(), "q2".into()]);
        assert!(!b.consolidate_clusters_by_print_overlap());
        assert_eq!(b.snapshot_speakers().len(), 2);

        // One stray shared print in larger stashes (overlap coefficient
        // 1/3 < 0.5) must not merge either.
        let (r3, _) = b.push_final_segment(200, 300, "c".into(), None, None, Some("S3"));
        let _ = r3;
        b.union_pending_identifiers_for_label("S3", &["p1".into(), "x1".into(), "x2".into()]);
        assert!(!b.consolidate_clusters_by_print_overlap());
        assert_eq!(b.snapshot_speakers().len(), 3);
    }

    #[test]
    fn union_pending_identifiers_for_label_is_unconditional() {
        // Manual-authority union: disjoint prints must neither fork a new
        // cluster nor be refused.
        let b = LiveTranscriptBuffer::new("m-union".into());
        let _ = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        assert!(
            b.merge_pending_identifiers_for_label("S1", &["id-a".into(), "id-a2".into()])
                .changed
        );
        b.union_pending_identifiers_for_label("S1", &["id-b".into(), "id-b2".into()]);
        assert_eq!(
            b.pending_identifiers_for_label("S1"),
            vec!["id-a", "id-a2", "id-b", "id-b2"]
        );
        assert_eq!(b.snapshot_speakers().len(), 1, "no fork on manual union");
    }

    #[test]
    fn snapshot_speakers_for_ui_shows_active_partial_before_first_final() {
        // Regression: a brand-new speaker talking right now exists only as an
        // in-flight partial (a row with no committed segment). The UI snapshot
        // must surface them immediately instead of one turn late.
        let b = LiveTranscriptBuffer::new("m-partial-active".into());
        assert!(b.ensure_speaker_row_for_label("S1"));
        // No final yet → hidden without the active-partial marker.
        assert!(b.snapshot_speakers_for_ui().is_empty());

        b.set_active_partial_label(Some("S1"));
        let live = b.snapshot_speakers_for_ui();
        assert_eq!(live.len(), 1, "active partial speaker must be visible");
        assert_eq!(live[0].label, "S1");

        // Once their utterance finalizes the marker clears, and they stay
        // visible through segment activity.
        let _ = b.push_final_segment(0, 100, "hi".into(), None, None, Some("S1"));
        b.set_active_partial_label(None);
        let after = b.snapshot_speakers_for_ui();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].label, "S1");
    }

    #[test]
    fn snapshot_speakers_for_ui_hides_anonymous_zero_segment_rows() {
        let b = LiveTranscriptBuffer::new("m-ui-filter".into());
        // Real cluster with a final segment — visible.
        let _ = b.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        // Proactively created cluster with no segment, no name, no profile —
        // internal bookkeeping, hidden from the UI and the flush document.
        assert!(b.ensure_speaker_row_for_label("S2"));
        // Zero-segment but recognised cluster — visible (real identity).
        assert!(b.ensure_speaker_row_for_label("S3"));
        assert!(b.apply_voice_profile_recognition_for_label(
            "S3",
            "vp-bob",
            "Bob",
            VoiceProfileRecognitionSource::WireLabel,
        ));

        let all = b.snapshot_speakers();
        assert_eq!(all.len(), 3, "raw snapshot keeps every row");
        let ui = b.snapshot_speakers_for_ui();
        assert_eq!(ui.len(), 2, "UI snapshot drops the anonymous ghost");
        assert!(ui.iter().any(|s| s.label == "S1"));
        assert!(ui.iter().any(|s| s.label == "S3"));
        assert!(!ui.iter().any(|s| s.label == "S2"));
    }

    #[test]
    fn pending_identifiers_merge_and_drain_on_rename() {
        let b = LiveTranscriptBuffer::new("m-pend".into());
        let (row, _) =
            b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));
        assert!(
            b.merge_pending_identifiers_for_label("S1", &["id-a".into(), "id-a".into()])
                .changed
        );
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
        // User-reported regression: when the user reassigns a single line from
        // anonymous "S1" to a new speaker "Bob", future words tagged "S1"
        // should resolve to Bob — without overwriting past segments and
        // without erasing the old S1 row (other past lines may still belong
        // to it).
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

        // Past segment keeps its original speaker_id.
        assert_eq!(
            b.snapshot_segments()[0].speaker_id.as_deref(),
            Some(old_id.as_str()),
            "already-landed segments must not be rewritten"
        );
        // Old anonymous S1 row stays in the speaker map so past segments still
        // resolve to something the UI can render.
        let snapshot = b.snapshot_speakers();
        assert!(
            snapshot.iter().any(|s| s.id == old_id),
            "old anonymous cluster row must remain addressable so past lines render"
        );
        assert!(
            snapshot.iter().any(|s| s.id == "sp-bob"),
            "target speaker must be in the snapshot for future lines to render"
        );

        // New words tagged S1 go to Bob via the future-redirect overlay.
        let (second, _) = b.push_final_segment(600, 1000, "new".into(), None, None, Some("S1"));
        assert_eq!(second.speaker_id.as_deref(), Some("sp-bob"));

        // A second future S1 word also goes to Bob (route is sticky).
        let (third, _) = b.push_final_segment(1000, 1500, "later".into(), None, None, Some("S1"));
        assert_eq!(third.speaker_id.as_deref(), Some("sp-bob"));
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

    #[test]
    fn jaccard_similarity_identical_sets() {
        let a = vec!["print-1".into(), "print-2".into(), "print-3".into()];
        let b = vec!["print-1".into(), "print-2".into(), "print-3".into()];
        assert!((jaccard_similarity(&a, &b) - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn jaccard_similarity_no_overlap() {
        let a = vec!["print-1".into(), "print-2".into()];
        let b = vec!["print-3".into(), "print-4".into()];
        assert!((jaccard_similarity(&a, &b) - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn jaccard_similarity_partial_overlap() {
        let a = vec!["print-1".into(), "print-2".into(), "print-3".into()];
        let b = vec!["print-1".into(), "print-4".into(), "print-5".into()];
        // intersection = {print-1}, union = {print-1, print-2, print-3, print-4, print-5}
        // similarity = 1/5 = 0.2
        assert!((jaccard_similarity(&a, &b) - 0.2).abs() < 0.01);
    }

    #[test]
    fn merge_identifiers_forks_on_low_jaccard_similarity() {
        let b = LiveTranscriptBuffer::new("m-jaccard".into());
        let _ = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));

        // First SpeakersResult: accumulate 5 identifiers
        let first_prints: Vec<String> = (1..=5).map(|i| format!("print-{}", i)).collect();
        let result1 = b.merge_pending_identifiers_for_label("S1", &first_prints);
        assert!(result1.changed);
        assert!(result1.forked_to_label.is_none());

        // Second SpeakersResult: 5 completely different identifiers (Jaccard = 0.0)
        let second_prints: Vec<String> = (6..=10).map(|i| format!("print-{}", i)).collect();
        let result2 = b.merge_pending_identifiers_for_label("S1", &second_prints);
        assert!(
            result2.forked_to_label.is_some(),
            "should fork due to zero similarity"
        );

        // The forked label should be S2
        assert_eq!(result2.forked_to_label, Some("S2".to_string()));
    }

    #[test]
    fn merge_identifiers_allows_high_jaccard_similarity() {
        let b = LiveTranscriptBuffer::new("m-jaccard-ok".into());
        let _ = b.push_final_segment(0, 100, "a".into(), Some("en".into()), None, Some("S1"));

        // First SpeakersResult: accumulate identifiers
        let first_prints: Vec<String> = (1..=5).map(|i| format!("print-{}", i)).collect();
        let result1 = b.merge_pending_identifiers_for_label("S1", &first_prints);
        assert!(result1.changed);

        // Second SpeakersResult: high overlap (4 out of 5 same, 1 new)
        // Jaccard = 4/6 = 0.667 (above 0.3 threshold)
        let second_prints: Vec<String> = (1..=4)
            .map(|i| format!("print-{}", i))
            .chain(vec!["print-6".into()])
            .collect();
        let result2 = b.merge_pending_identifiers_for_label("S1", &second_prints);
        assert!(result2.changed);
        assert!(
            result2.forked_to_label.is_none(),
            "should not fork due to high similarity"
        );
    }
}
