//! Real end-to-end live sessions against real vendors (LUM-0191 / LUM-0192).
//!
//! Everything else in this repository measures one layer: the offline DER
//! harness scores clustering, the latency probes time a websocket, the replay
//! drives the worker with synthetic finals. None of them answers the question
//! the owner actually asks — *what does a meeting look like in this app, on this
//! vendor, right now*.
//!
//! This does. It starts the production streamer through the same
//! `TranscriptionHandle` the app uses, against the real vendor endpoint, feeding
//! a labelled fixture into a real `AudioRingBuffer` at true realtime pace, with
//! a real acoustic tap, a real `LiveTranscriptBuffer` and the real speaker
//! engine behind it. What comes out is the transcript the product would have
//! shown, and it is scored against the fixture's exact truth.
//!
//! Every leg is `#[ignore]`d, because each run spends the owner's money. Spend
//! needs a positive signal from the operator ([`vendor_key`]); a leg that was
//! asked for and cannot find its key **panics**, because at that point the run
//! was requested explicitly and a green summary that measured nothing is worse
//! than a red one.

#[path = "live_vendor_reliability.rs"]
mod live_vendor_reliability;

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::{Emitter, Listener};

use crate::audio::AudioRingBuffer;
use crate::cloud::types::LiveCredentialRenewal;
use crate::db::DbHandle;
use crate::ipc::settings::LiveTranscriptUplinkSettings;
use crate::live_transcript_buffer::{LiveTranscriptBuffer, SonioxBoundaryPipelineSnapshot};

pub(super) const RATE: u32 = 16_000;
/// The whole labelled fixture: four readers of 8.000 s each. [`fixture_seconds`]
/// asserts the fixture is at least as long as it is asked for, so this constant
/// cannot drift away from the audio without a failure.
/// Capture frames per production heartbeat tick. The recording heartbeat heals
/// adjacent unattributed fragments every 10 s; capture frames land at the
/// mixer-observed cadence, so this many frames is that same interval (LUM-0240).
const CAPTURE_HEARTBEAT_FRAMES: usize = 42;
const SESSION_SECONDS: usize = 32;

/// What production waits for between "the streamer stopped" and "read the
/// roster": `ipc/recording.rs:424-430`. Same value, because the harness claims
/// to report what the product would have shown. Cited again on
/// [`settle_acoustic`], which must stay the same span.
const ACOUSTIC_DRAIN_TIMEOUT: Duration = Duration::from_secs(45);

/// Versioned, privacy-safe evidence written beside the legacy meeting capture.
///
/// The existing row and roster files remain unchanged because several baseline
/// readers consume them directly. The ledger is an additive manifest/event
/// stream and is written last, so its presence means the other files from that
/// generation were written first.
const MEETING_EVIDENCE_SCHEMA_VERSION: u32 = 2;
const MEETING_FIXTURE_ID: &str = "ami-es2004a-720-840";
const MEETING_FIXTURE_PCM_SHA256: &str =
    "e7bdcba69cb93fda0af8cbe38bdcb5738472efc3dd244837b5cf5e9affd881a3";
const MEETING_FIXTURE_SAMPLES: usize = 1_920_000;
const MEETING_FIXTURE_DURATION_MS: u64 = 120_000;
/// LUM-0234: registry values for [`paused_meeting_fixture`], the naturally
/// paused, late-entering-speaker fixture that lets the Soniox and ElevenLabs
/// row-sequence legs contain the event they exist to observe. Pinned from
/// `docs/project/testing/labelled-audio-fixture-registry.md`.
const PAUSED_MEETING_FIXTURE_ID: &str = "paused-meeting-late-entry";
const PAUSED_MEETING_FIXTURE_PCM_SHA256: &str =
    "ad492addb810574da47859d288c89dee21d09283050511733b6ed2319587e37b";
const PAUSED_MEETING_FIXTURE_SAMPLES: usize = 1_681_600;
const PAUSED_MEETING_FIXTURE_DURATION_MS: u64 = 105_100;
const EVIDENCE_BARRIER_EVENT: &str = "transcript-evidence-barrier";
const EVIDENCE_BARRIER_SENTINEL: &str = "ordered-transcript-events-drained-v1";
const MAX_LEDGER_EVENTS: usize = 20_000;
const MAX_EVENT_TEXT_TOKENS: usize = 96;
const MAX_SESSION_LOCAL_TOKENS: usize = 8_192;
const MAX_EVENT_PAYLOAD_BYTES: usize = 64 * 1024;
const MAX_RAW_IDENTIFIER_BYTES: usize = 256;
const MAX_PARTIAL_FINAL_HANDOFF_MS: u64 = 15_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct CaptureCapability {
    measurable: bool,
    reason: String,
}

impl CaptureCapability {
    fn measured(reason: impl Into<String>) -> Self {
        Self {
            measurable: true,
            reason: reason.into(),
        }
    }

    fn unmeasured(reason: impl Into<String>) -> Self {
        Self {
            measurable: false,
            reason: reason.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct MeetingCaptureCapabilities {
    partial_to_final_handoff: CaptureCapability,
    late_attribution: CaptureCapability,
    displayed_unknown_dwell: CaptureCapability,
    asr_recalled_short_interjection_ownership: CaptureCapability,
    provider_boundary_evidence: CaptureCapability,
    local_acoustic_evidence: CaptureCapability,
    stable_turn_membership: CaptureCapability,
    boundary_pipeline_observability: CaptureCapability,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct MeetingEvidenceCounts {
    events: usize,
    partials: usize,
    finals: usize,
    frames: usize,
    late_attributions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct MeetingEvidenceLedger {
    schema_version: u32,
    vendor: String,
    generation_id: String,
    fixture: MeetingFixtureAttestation,
    events_truncated: bool,
    dropped_events: usize,
    invalid_payloads: usize,
    event_delivery_barrier: EventDeliveryBarrier,
    artifacts: MeetingEvidenceArtifacts,
    counts: MeetingEvidenceCounts,
    capabilities: MeetingCaptureCapabilities,
    boundary_pipeline: Option<SonioxBoundaryPipelineSnapshot>,
    #[serde(default)]
    row_memberships: Vec<RowMembershipEvidence>,
    events: Vec<MeetingEvidenceEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct RowMembershipEvidence {
    row_token: String,
    turn_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct MeetingEvidenceArtifacts {
    rows: ArtifactEvidence,
    speaker_frames: ArtifactEvidence,
    speakers: ArtifactEvidence,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ArtifactEvidence {
    file: String,
    sha256: String,
    bytes: usize,
    frame_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct MeetingFixtureAttestation {
    id: String,
    pcm_sha256: String,
    sample_format: String,
    sample_rate_hz: u32,
    channels: u16,
    samples: usize,
    duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct EventDeliveryBarrier {
    event: String,
    sentinel: String,
    stream_joined: bool,
    observed_after_join: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sequence: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct MeetingEvidenceEvent {
    sequence: u64,
    elapsed_ms: u64,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    frame_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    text_tokens: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    text_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    speaker_token: Option<String>,
    /// Optional until the backend membership unit wires it. Readers must not
    /// infer it from `speaker_token`, because owner changes are chrome and turn
    /// membership is immutable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner_provenance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider_turn_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    local_candidate_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    local_candidate_result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assignment_reason: Option<String>,
}

const fn is_false(value: &bool) -> bool {
    !*value
}

impl MeetingEvidenceEvent {
    fn empty(kind: &str, elapsed_ms: u64) -> Self {
        Self {
            sequence: 0,
            elapsed_ms,
            kind: kind.to_string(),
            frame_index: None,
            start_ms: None,
            end_ms: None,
            text_tokens: Vec::new(),
            text_truncated: false,
            row_token: None,
            speaker_token: None,
            turn_key: None,
            owner_token: None,
            owner_provenance: None,
            provider_turn_token: None,
            local_candidate_token: None,
            local_candidate_result: None,
            assignment_reason: None,
        }
    }
}

#[derive(Default)]
struct SessionTokeniser {
    values: HashMap<String, String>,
    counters: HashMap<char, usize>,
    exhausted: bool,
    rejected: bool,
}

impl SessionTokeniser {
    /// Replace a provider/local identifier with an opaque token that is useful
    /// only inside this capture. The reverse map is deliberately never
    /// serialized, so wire labels, UUIDs, profile ids, and names cannot leak
    /// through the evidence file.
    fn opaque(&mut self, namespace: char, raw: Option<&str>) -> Option<String> {
        let raw = raw?.trim();
        if raw.is_empty() {
            return None;
        }
        if raw.len() > MAX_RAW_IDENTIFIER_BYTES {
            self.rejected = true;
            return None;
        }
        let key = format!("{namespace}\0{raw}");
        if let Some(token) = self.values.get(&key) {
            return Some(token.clone());
        }
        if self.values.len() >= MAX_SESSION_LOCAL_TOKENS {
            self.exhausted = true;
            return None;
        }
        let next = self.counters.entry(namespace).or_insert(0);
        *next += 1;
        let token = format!("{namespace}{next:04}");
        self.values.insert(key, token.clone());
        Some(token)
    }

    fn existing(&self, namespace: char, raw: &str) -> Option<&str> {
        if raw.is_empty() || raw.len() > MAX_RAW_IDENTIFIER_BYTES {
            return None;
        }
        self.values
            .get(&format!("{namespace}\0{raw}"))
            .map(String::as_str)
    }

    fn text_tokens(&mut self, text: &str) -> (Vec<String>, bool) {
        let mut tokens = Vec::with_capacity(MAX_EVENT_TEXT_TOKENS);
        let mut truncated = false;
        for (index, word) in text
            .split_whitespace()
            .take(MAX_EVENT_TEXT_TOKENS + 1)
            .enumerate()
        {
            if index == MAX_EVENT_TEXT_TOKENS {
                truncated = true;
                break;
            }
            let mut normalized = String::new();
            for ch in word.chars() {
                if ch.is_alphanumeric() || ch == '\'' {
                    if normalized.chars().count() >= 64 {
                        truncated = true;
                        break;
                    }
                    normalized.extend(ch.to_lowercase());
                }
            }
            if normalized.is_empty() {
                continue;
            }
            if let Some(token) = self.opaque('w', Some(&normalized)) {
                tokens.push(token);
            } else {
                truncated = true;
            }
        }
        (tokens, truncated)
    }
}

struct MeetingEvidenceState {
    next_sequence: u64,
    events: Vec<MeetingEvidenceEvent>,
    tokeniser: SessionTokeniser,
    dropped_events: usize,
    invalid_payloads: usize,
    stream_joined: bool,
    barrier_sequence: Option<u64>,
}

impl Default for MeetingEvidenceState {
    fn default() -> Self {
        Self {
            next_sequence: 0,
            events: Vec::new(),
            tokeniser: SessionTokeniser::default(),
            dropped_events: 0,
            invalid_payloads: 0,
            stream_joined: false,
            barrier_sequence: None,
        }
    }
}

#[derive(Clone)]
struct MeetingEvidenceRecorder {
    started: Instant,
    state: Arc<Mutex<MeetingEvidenceState>>,
    _listener_cleanup: Arc<ListenerCleanup>,
}

struct ListenerCleanup {
    action: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Drop for ListenerCleanup {
    fn drop(&mut self) {
        if let Some(action) = self
            .action
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            action();
        }
    }
}

impl MeetingEvidenceRecorder {
    fn attach<R: tauri::Runtime>(app: &tauri::AppHandle<R>, meeting_id: &str) -> Self {
        let meeting_id = meeting_id.to_string();
        let started = Instant::now();
        let state = Arc::new(Mutex::new(MeetingEvidenceState::default()));
        let mut listener_ids = Vec::new();
        for (event_name, kind) in [
            ("transcript-partial", "partial"),
            ("transcript-segment", "final"),
            (EVIDENCE_BARRIER_EVENT, "barrier"),
        ] {
            let sink_state = Arc::clone(&state);
            let sink_meeting_id = meeting_id.clone();
            listener_ids.push(app.listen(event_name, move |event| {
                record_payload(
                    &sink_state,
                    started,
                    &sink_meeting_id,
                    kind,
                    event.payload(),
                );
            }));
        }
        let cleanup_app = app.clone();
        Self {
            started,
            state,
            _listener_cleanup: Arc::new(ListenerCleanup {
                action: Mutex::new(Some(Box::new(move || {
                    for id in listener_ids {
                        cleanup_app.unlisten(id);
                    }
                }))),
            }),
        }
    }

    fn record_frame(&self) {
        self.with_state(|state, elapsed_ms| state.record_frame(elapsed_ms));
    }

    fn mark_stream_joined(&self) {
        self.with_state(|state, _| state.stream_joined = true);
    }

    fn ledger(
        &self,
        vendor: &str,
        generation_id: &str,
        fixture: &MeetingFixtureAttestation,
        artifacts: MeetingEvidenceArtifacts,
        frames: &[Vec<crate::db::TranscriptSegmentRow>],
        speaker_frames: &[Vec<crate::db::SpeakerRow>],
        boundary_pipeline: Option<SonioxBoundaryPipelineSnapshot>,
        acoustic_settled: bool,
    ) -> MeetingEvidenceLedger {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.build_ledger(
            vendor,
            generation_id,
            fixture,
            artifacts,
            frames,
            speaker_frames,
            boundary_pipeline,
            acoustic_settled,
        )
    }

    fn with_state(&self, f: impl FnOnce(&mut MeetingEvidenceState, u64)) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let observed = self.started.elapsed().as_millis() as u64;
        let elapsed_ms = state
            .events
            .last()
            .map_or(observed, |last| observed.max(last.elapsed_ms));
        f(&mut state, elapsed_ms);
    }
}

fn record_payload(
    state: &Arc<Mutex<MeetingEvidenceState>>,
    started: Instant,
    meeting_id: &str,
    kind: &str,
    payload: &str,
) {
    if payload.len() > MAX_EVENT_PAYLOAD_BYTES {
        state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .invalid_payloads += 1;
        return;
    }
    let Ok(value) = serde_json::from_str::<Value>(payload) else {
        state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .invalid_payloads += 1;
        return;
    };
    if json_str(&value, &["meeting_id", "meetingId"]) != Some(meeting_id) {
        return;
    }
    let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
    let observed = started.elapsed().as_millis() as u64;
    let elapsed_ms = state
        .events
        .last()
        .map_or(observed, |last| observed.max(last.elapsed_ms));
    state.record_wire_event(kind, &value, elapsed_ms);
}

impl MeetingEvidenceState {
    fn push(&mut self, mut event: MeetingEvidenceEvent) {
        if self.events.len() >= MAX_LEDGER_EVENTS {
            self.dropped_events += 1;
            return;
        }
        event.sequence = self.next_sequence;
        self.next_sequence += 1;
        self.events.push(event);
    }

    fn record_wire_event(&mut self, kind: &str, value: &Value, elapsed_ms: u64) {
        if kind == "barrier" {
            if self.barrier_sequence.is_some()
                || !self.stream_joined
                || json_str(value, &["sentinel"]) != Some(EVIDENCE_BARRIER_SENTINEL)
            {
                self.invalid_payloads += 1;
                return;
            }
            let sequence = self.next_sequence;
            self.push(MeetingEvidenceEvent::empty("barrier", elapsed_ms));
            self.barrier_sequence = Some(sequence);
            return;
        }
        if self.barrier_sequence.is_some() {
            self.invalid_payloads += 1;
            return;
        }

        let (text_tokens, text_truncated) = self
            .tokeniser
            .text_tokens(json_str(value, &["text"]).unwrap_or_default());
        let (owner_provenance, bad_owner_provenance) = scrub_signal(
            json_str(value, &["owner_provenance", "ownerProvenance"]),
            OWNER_PROVENANCE_VALUES,
        );
        let (local_candidate_result, bad_candidate_result) = scrub_signal(
            json_str(value, &["local_candidate_result", "localCandidateResult"]),
            LOCAL_CANDIDATE_RESULT_VALUES,
        );
        let (assignment_reason, bad_assignment_reason) = scrub_signal(
            json_str(value, &["assignment_reason", "assignmentReason"]),
            ASSIGNMENT_REASON_VALUES,
        );
        self.invalid_payloads +=
            usize::from(bad_owner_provenance || bad_candidate_result || bad_assignment_reason);
        let event = MeetingEvidenceEvent {
            sequence: 0,
            elapsed_ms,
            kind: kind.to_string(),
            frame_index: None,
            start_ms: json_i64(value, &["start_ms", "startMs"]),
            end_ms: json_i64(value, &["end_ms", "endMs"]),
            text_tokens,
            text_truncated,
            row_token: self
                .tokeniser
                .opaque('r', json_str(value, &["id", "row_id", "rowId"])),
            speaker_token: self
                .tokeniser
                .opaque('s', json_str(value, &["speaker_id", "speakerId"])),
            turn_key: self
                .tokeniser
                .opaque('t', json_str(value, &["turn_key", "turnKey"])),
            owner_token: self
                .tokeniser
                .opaque('o', json_str(value, &["owner_id", "ownerId"])),
            owner_provenance,
            provider_turn_token: self.tokeniser.opaque(
                'p',
                json_str(value, &["provider_turn_token", "providerTurnToken"]),
            ),
            local_candidate_token: self.tokeniser.opaque(
                'c',
                json_str(value, &["local_candidate_id", "localCandidateId"]),
            ),
            local_candidate_result,
            assignment_reason,
        };
        self.push(event);
    }

    fn record_frame(&mut self, elapsed_ms: u64) {
        let frame_index = self
            .events
            .iter()
            .filter(|event| event.kind == "frame")
            .count();
        let mut event = MeetingEvidenceEvent::empty("frame", elapsed_ms);
        event.frame_index = Some(frame_index);
        self.push(event);
    }

    fn build_ledger(
        &self,
        vendor: &str,
        generation_id: &str,
        fixture: &MeetingFixtureAttestation,
        artifacts: MeetingEvidenceArtifacts,
        frames: &[Vec<crate::db::TranscriptSegmentRow>],
        speaker_frames: &[Vec<crate::db::SpeakerRow>],
        boundary_pipeline: Option<SonioxBoundaryPipelineSnapshot>,
        acoustic_settled: bool,
    ) -> MeetingEvidenceLedger {
        let row_values = frames
            .iter()
            .map(|frame| {
                frame
                    .iter()
                    .map(|row| serde_json::to_value(row).unwrap_or(Value::Null))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let speaker_values = speaker_frames
            .iter()
            .map(|frame| {
                frame
                    .iter()
                    .map(|speaker| serde_json::to_value(speaker).unwrap_or(Value::Null))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        self.build_ledger_values(
            vendor,
            generation_id,
            fixture,
            artifacts,
            &row_values,
            &speaker_values,
            boundary_pipeline,
            acoustic_settled,
        )
    }

    fn build_ledger_values(
        &self,
        vendor: &str,
        generation_id: &str,
        fixture: &MeetingFixtureAttestation,
        artifacts: MeetingEvidenceArtifacts,
        frames: &[Vec<Value>],
        speaker_frames: &[Vec<Value>],
        boundary_pipeline: Option<SonioxBoundaryPipelineSnapshot>,
        acoustic_settled: bool,
    ) -> MeetingEvidenceLedger {
        let boundary_pipeline = (vendor == "soniox" && acoustic_settled)
            .then_some(boundary_pipeline)
            .flatten();
        let partials = self
            .events
            .iter()
            .filter(|event| event.kind == "partial")
            .count();
        let finals = self
            .events
            .iter()
            .filter(|event| event.kind == "final")
            .count();
        let frame_events = self
            .events
            .iter()
            .filter(|event| event.kind == "frame")
            .collect::<Vec<_>>();
        let frame_count = frame_events.len();
        let complete = self.dropped_events == 0
            && self.invalid_payloads == 0
            && !self.tokeniser.exhausted
            && !self.tokeniser.rejected;
        let barrier_observed = self.stream_joined && self.barrier_sequence.is_some();
        let ordered = self.events.windows(2).all(|pair| {
            pair[1].sequence == pair[0].sequence + 1 && pair[1].elapsed_ms >= pair[0].elapsed_ms
        });
        let handoff_pair = self.events.iter().enumerate().any(|(index, partial)| {
            partial.kind == "partial"
                && self.events[index + 1..]
                    .iter()
                    .any(|final_event| correlated_handoff(partial, final_event))
        });

        let mut previous_owners: HashMap<String, Option<String>> = HashMap::new();
        let mut late_attributions = 0;
        for frame in frames {
            for row in frame {
                let Some(row_id) = json_str(row, &["id", "row_id", "rowId"]) else {
                    continue;
                };
                if row_id.len() > MAX_RAW_IDENTIFIER_BYTES {
                    continue;
                }
                let owner = json_str(row, &["owner_id", "ownerId"])
                    .or_else(|| json_str(row, &["speaker_id", "speakerId"]))
                    .filter(|value| value.len() <= MAX_RAW_IDENTIFIER_BYTES)
                    .map(str::to_string);
                if let Some(before) = previous_owners.get(row_id) {
                    if before != &owner && (before.is_none() || owner.is_some()) {
                        late_attributions += 1;
                    }
                }
                previous_owners.insert(row_id.to_string(), owner);
            }
        }

        let ordered_frame_refs = frame_events
            .iter()
            .enumerate()
            .all(|(index, event)| event.frame_index == Some(index));
        let aligned_rows = frame_count > 1 && frame_count == frames.len() && ordered_frame_refs;
        let aligned_roster = aligned_rows && frame_count == speaker_frames.len();
        let frame_rows = frames.iter().flatten().collect::<Vec<_>>();
        let mut raw_membership: HashMap<String, String> = HashMap::new();
        let mut token_membership: HashMap<String, String> = HashMap::new();
        let mut immutable_membership = !frame_rows.is_empty() && aligned_rows && finals > 0;
        for row in &frame_rows {
            let Some(row_id) = json_str(row, &["id", "row_id", "rowId"]) else {
                immutable_membership = false;
                continue;
            };
            let Some(turn_key) = json_str(row, &["turn_key", "turnKey"]) else {
                immutable_membership = false;
                continue;
            };
            if row_id.len() > MAX_RAW_IDENTIFIER_BYTES
                || turn_key.len() > MAX_RAW_IDENTIFIER_BYTES
                || raw_membership
                    .get(row_id)
                    .is_some_and(|previous| previous != turn_key)
            {
                immutable_membership = false;
                continue;
            }
            raw_membership.insert(row_id.to_string(), turn_key.to_string());
            match (
                self.tokeniser.existing('r', row_id),
                self.tokeniser.existing('t', turn_key),
            ) {
                (Some(row_token), Some(turn_token)) => {
                    token_membership.insert(row_token.to_string(), turn_token.to_string());
                }
                _ => immutable_membership = false,
            }
        }
        let finals_agree = finals > 0
            && self
                .events
                .iter()
                .filter(|event| event.kind == "final")
                .all(|event| match (&event.row_token, &event.turn_key) {
                    (Some(row), Some(turn)) => token_membership.get(row) == Some(turn),
                    _ => false,
                });
        let stable_turns = immutable_membership && finals_agree;
        let mut row_memberships = token_membership
            .into_iter()
            .map(|(row_token, turn_key)| RowMembershipEvidence {
                row_token,
                turn_key,
            })
            .collect::<Vec<_>>();
        row_memberships.sort_by(|left, right| left.row_token.cmp(&right.row_token));
        let provenance = !frame_rows.is_empty()
            && frame_rows.iter().all(|row| {
                signal_allowed(
                    json_str(row, &["owner_provenance", "ownerProvenance"]),
                    OWNER_PROVENANCE_VALUES,
                ) || signal_allowed(
                    json_str(row, &["assignment_reason", "assignmentReason"]),
                    ASSIGNMENT_REASON_VALUES,
                )
            });
        let provider_boundaries = self
            .events
            .iter()
            .any(|event| event.provider_turn_token.is_some())
            || frame_rows.iter().any(|row| {
                json_str(row, &["provider_turn_token", "providerTurnToken"])
                    .is_some_and(|value| value.len() <= MAX_RAW_IDENTIFIER_BYTES)
            });
        let local_acoustic = self.events.iter().any(|event| {
            event.local_candidate_token.is_some() || event.local_candidate_result.is_some()
        }) || frame_rows.iter().any(|row| {
            json_str(row, &["local_candidate_id", "localCandidateId"])
                .is_some_and(|value| value.len() <= MAX_RAW_IDENTIFIER_BYTES)
                || signal_allowed(
                    json_str(row, &["local_candidate_result", "localCandidateResult"]),
                    LOCAL_CANDIDATE_RESULT_VALUES,
                )
        });

        let complete_reason = if complete && ordered {
            None
        } else {
            Some(format!(
                "ledger incomplete: ordered={ordered}, dropped_events={}, invalid_payloads={}, token_space_exhausted={}",
                self.dropped_events, self.invalid_payloads, self.tokeniser.exhausted
            ))
        };
        let event_complete_reason = complete_reason.clone().or_else(|| {
            (!barrier_observed).then(|| {
                "ordered transcript event barrier was not observed after stream join".to_string()
            })
        });
        let capabilities = MeetingCaptureCapabilities {
            partial_to_final_handoff: if let Some(reason) = &event_complete_reason {
                CaptureCapability::unmeasured(reason.clone())
            } else if handoff_pair {
                CaptureCapability::measured(format!(
                    "ordered ledger contains a correlated partial/final pair within {MAX_PARTIAL_FINAL_HANDOFF_MS} ms"
                ))
            } else {
                CaptureCapability::unmeasured(format!(
                    "needs an ordered token-overlapping partial/final pair within {MAX_PARTIAL_FINAL_HANDOFF_MS} ms with an equal nonempty turn_key; captured {partials} partial(s) and {finals} final(s)"
                ))
            },
            late_attribution: if let Some(reason) = &complete_reason {
                CaptureCapability::unmeasured(reason.clone())
            } else if !aligned_rows {
                CaptureCapability::unmeasured(format!(
                    "needs at least two ordered frame references aligned with the row artifact; ledger_frames={frame_count}, row_frames={}",
                    frames.len()
                ))
            } else if late_attributions > 0 {
                CaptureCapability::measured(format!(
                    "{late_attributions} captured row owner/speaker transition(s)"
                ))
            } else {
                CaptureCapability::unmeasured(
                    "no captured row changed from unresolved to owned or between owners",
                )
            },
            displayed_unknown_dwell: if let Some(reason) = &complete_reason {
                CaptureCapability::unmeasured(reason.clone())
            } else if aligned_roster {
                CaptureCapability::measured(format!(
                    "{frame_count} ordered row frames align with a roster snapshot at each instant"
                ))
            } else {
                CaptureCapability::unmeasured(format!(
                    "needs at least two ordered frame references aligned with both artifacts; ledger_frames={frame_count}, row_frames={}, roster_frames={}",
                    frames.len(), speaker_frames.len()
                ))
            },
            stable_turn_membership: if let Some(reason) = &complete_reason {
                CaptureCapability::unmeasured(reason.clone())
            } else if let Some(reason) = &event_complete_reason {
                CaptureCapability::unmeasured(reason.clone())
            } else if stable_turns {
                CaptureCapability::measured(
                    "finals exist, each row id keeps one turn_key, and final row/turn tokens agree",
                )
            } else {
                CaptureCapability::unmeasured(
                    "needs finals plus immutable row-id/turn-key membership and final row-token/turn-key agreement",
                )
            },
            boundary_pipeline_observability: if vendor != "soniox" {
                CaptureCapability::unmeasured(
                    "boundary pipeline counters apply only to settled Soniox sessions",
                )
            } else if let Some(reason) = &event_complete_reason {
                CaptureCapability::unmeasured(reason.clone())
            } else if !acoustic_settled {
                CaptureCapability::unmeasured(
                    "the acoustic settlement barrier did not complete",
                )
            } else if let Some(snapshot) = boundary_pipeline {
                if snapshot.terminally_accounted() {
                    CaptureCapability::measured(
                        "all accepted Soniox boundary queue, inference, plan, and commit work is terminally accounted",
                    )
                } else if snapshot.valid() {
                    CaptureCapability::unmeasured(
                        "accepted Soniox boundary work remains outstanding at publication",
                    )
                } else {
                    CaptureCapability::unmeasured(
                        "Soniox boundary counter conservation is invalid",
                    )
                }
            } else {
                CaptureCapability::unmeasured(
                    "no settled Soniox boundary counter snapshot was published",
                )
            },
            asr_recalled_short_interjection_ownership: CaptureCapability::unmeasured(format!(
                "truth-backed TypeScript scorer must observe a nonzero ASR-recalled 1-3 s denominator; producer prerequisites: barrier={barrier_observed}, aligned_roster={aligned_roster}, stable_turns={stable_turns}, provenance={provenance}"
            )),
            provider_boundary_evidence: if let Some(reason) = &event_complete_reason {
                CaptureCapability::unmeasured(reason.clone())
            } else if provider_boundaries {
                CaptureCapability::measured(
                    "at least one scrubbed session-local provider turn token",
                )
            } else {
                CaptureCapability::unmeasured(
                    "no provider_turn_token was emitted (valid for vendors without diarization)",
                )
            },
            local_acoustic_evidence: if let Some(reason) = &event_complete_reason {
                CaptureCapability::unmeasured(reason.clone())
            } else if local_acoustic {
                CaptureCapability::measured(
                    "at least one local acoustic candidate or result was captured",
                )
            } else {
                CaptureCapability::unmeasured(
                    "no local_candidate_id/local_candidate_result was emitted",
                )
            },
        };

        MeetingEvidenceLedger {
            schema_version: MEETING_EVIDENCE_SCHEMA_VERSION,
            vendor: safe_vendor(vendor).to_string(),
            generation_id: generation_id.to_string(),
            fixture: fixture.clone(),
            events_truncated: !complete,
            dropped_events: self.dropped_events,
            invalid_payloads: self.invalid_payloads,
            event_delivery_barrier: EventDeliveryBarrier {
                event: EVIDENCE_BARRIER_EVENT.to_string(),
                sentinel: EVIDENCE_BARRIER_SENTINEL.to_string(),
                stream_joined: self.stream_joined,
                observed_after_join: barrier_observed,
                sequence: self.barrier_sequence,
            },
            counts: MeetingEvidenceCounts {
                events: self.events.len(),
                partials,
                finals,
                frames: frame_count,
                late_attributions,
            },
            artifacts,
            capabilities,
            boundary_pipeline,
            row_memberships,
            events: self.events.clone(),
        }
    }
}

fn correlated_handoff(partial: &MeetingEvidenceEvent, final_event: &MeetingEvidenceEvent) -> bool {
    if final_event.kind != "final"
        || partial.text_tokens.is_empty()
        || final_event.text_tokens.is_empty()
        || final_event.elapsed_ms < partial.elapsed_ms
        || final_event.elapsed_ms - partial.elapsed_ms > MAX_PARTIAL_FINAL_HANDOFF_MS
    {
        return false;
    }
    if !matches!(
        (&partial.turn_key, &final_event.turn_key),
        (Some(partial_turn), Some(final_turn)) if partial_turn == final_turn
    ) {
        return false;
    }

    let prefix = partial
        .text_tokens
        .iter()
        .zip(&final_event.text_tokens)
        .take_while(|(left, right)| left == right)
        .count();
    let shorter = partial.text_tokens.len().min(final_event.text_tokens.len());
    let mut remaining = HashMap::<&str, usize>::new();
    for token in &final_event.text_tokens {
        *remaining.entry(token).or_default() += 1;
    }
    let overlap = partial.text_tokens.iter().fold(0, |matched, token| {
        let Some(count) = remaining.get_mut(token.as_str()) else {
            return matched;
        };
        if *count == 0 {
            matched
        } else {
            *count -= 1;
            matched + 1
        }
    });
    let needed = shorter.min(2);
    prefix >= needed || (overlap >= needed && overlap * 3 >= shorter.max(1) * 2)
}

fn json_str<'a>(value: &'a Value, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|name| value.get(*name).and_then(Value::as_str))
}

fn json_i64(value: &Value, names: &[&str]) -> Option<i64> {
    names
        .iter()
        .find_map(|name| value.get(*name).and_then(Value::as_i64))
        // A malformed provider timestamp must not make an unbounded artefact.
        .map(|number| number.clamp(-60_000, 600_000))
}

const OWNER_PROVENANCE_VALUES: &[&str] = &[
    "unresolved",
    "provider",
    "provider_unique_anchor",
    "local",
    "local_strict_coverage",
    "local_fallback",
    "profile_match",
    "manual",
];
const LOCAL_CANDIDATE_RESULT_VALUES: &[&str] = &[
    "supported",
    "rejected",
    "ambiguous",
    "unavailable",
    "pending",
];
const ASSIGNMENT_REASON_VALUES: &[&str] = &[
    "unresolved",
    "provider_boundary",
    "provider_acoustic_agreement",
    "local_strict_coverage",
    "local_overlap",
    "stable_turn_membership",
    "manual",
];

fn scrub_signal(raw: Option<&str>, allowed: &[&str]) -> (Option<String>, bool) {
    let Some(raw) = raw else { return (None, false) };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (None, false);
    }
    if trimmed.len() <= 64 {
        let normalized = trimmed.to_ascii_lowercase();
        if allowed.contains(&normalized.as_str()) {
            return (Some(normalized), false);
        }
    }
    (Some("unrecognized".to_string()), true)
}

fn signal_allowed(raw: Option<&str>, allowed: &[&str]) -> bool {
    matches!(scrub_signal(raw, allowed), (Some(_), false))
}

fn safe_vendor(vendor: &str) -> &'static str {
    match vendor {
        "speechmatics" => "speechmatics",
        "soniox" => "soniox",
        "elevenlabs" => "elevenlabs",
        _ => "unrecognized",
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Format-and-digest contract shared by every registered fixture loader.
///
/// Pure, so the contract is testable with no file on disk. The digest error
/// names only the EXPECTED value: the path may hold something other than the
/// registered fixture, and a sha256 of a private recording is a fingerprint
/// that would otherwise land in CI output and run logs.
fn attest_registered_pcm(
    fixture_id: &str,
    expected_samples: usize,
    expected_sha256: &str,
    spec: hound::WavSpec,
    samples: usize,
    pcm_sha256: &str,
) -> Result<(), String> {
    if spec.channels != 1
        || spec.sample_rate != RATE
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
        || samples != expected_samples
    {
        return Err(format!(
            "registered {fixture_id} fixture format mismatch: channels={}, rate={}, bits={}, \
             format={:?}, samples={} (registry wants {expected_samples} samples, mono, {RATE} Hz, \
             16-bit PCM)",
            spec.channels, spec.sample_rate, spec.bits_per_sample, spec.sample_format, samples
        ));
    }
    if pcm_sha256 != expected_sha256 {
        return Err(format!(
            "registered {fixture_id} fixture PCM digest mismatch (registry expects \
             {expected_sha256})"
        ));
    }
    Ok(())
}

fn attest_meeting_fixture(
    spec: hound::WavSpec,
    samples: usize,
    pcm_sha256: &str,
) -> Result<MeetingFixtureAttestation, String> {
    attest_registered_pcm(
        "AMI",
        MEETING_FIXTURE_SAMPLES,
        MEETING_FIXTURE_PCM_SHA256,
        spec,
        samples,
        pcm_sha256,
    )?;
    Ok(MeetingFixtureAttestation {
        id: MEETING_FIXTURE_ID.to_string(),
        pcm_sha256: pcm_sha256.to_string(),
        sample_format: "pcm_s16le".to_string(),
        sample_rate_hz: RATE,
        channels: 1,
        samples,
        duration_ms: MEETING_FIXTURE_DURATION_MS,
    })
}

fn private_capture_directory(dir: &Path) -> std::io::Result<()> {
    fn unsafe_path() -> std::io::Error {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe meeting evidence storage boundary",
        )
    }

    fn ensure_directory(path: &Path) -> std::io::Result<()> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
                    return Err(unsafe_path());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut builder = std::fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(path)?;
                let metadata = std::fs::symlink_metadata(path)?;
                if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
                    return Err(unsafe_path());
                }
            }
            Err(error) => return Err(error),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    if dir.file_name().and_then(|name| name.to_str()) != Some("live-sequence") {
        return Err(unsafe_path());
    }
    let qa_dir = dir.parent().ok_or_else(unsafe_path)?;
    if qa_dir.file_name().and_then(|name| name.to_str()) != Some(".qa-fixtures") {
        return Err(unsafe_path());
    }
    let project_dir = qa_dir.parent().ok_or_else(unsafe_path)?;
    let project_metadata = std::fs::symlink_metadata(project_dir)?;
    if project_metadata.file_type().is_symlink() || !project_metadata.file_type().is_dir() {
        return Err(unsafe_path());
    }
    ensure_directory(qa_dir)?;
    ensure_directory(dir)?;
    Ok(())
}

fn ensure_regular_or_absent(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.file_type().is_symlink() && metadata.file_type().is_file() => {
            Ok(())
        }
        Ok(_) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe meeting evidence file type",
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn ensure_absent(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "meeting evidence generation file already exists",
        )),
        Err(error) => Err(error),
    }
}

fn ensure_capture_parent(path: &Path) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "meeting evidence file has no capture directory",
        )
    })?;
    private_capture_directory(parent)
}

fn write_private_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    ensure_capture_parent(path)?;
    ensure_absent(path)?;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn generation_file(vendor: &str, generation_id: &str, suffix: &str) -> std::io::Result<String> {
    if safe_vendor(vendor) != vendor
        || generation_id.len() != 32
        || !generation_id.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe vendor or generation id",
        ));
    }
    Ok(format!("{vendor}-meeting-{generation_id}-{suffix}.json"))
}

fn write_artifact(
    dir: &Path,
    file: String,
    bytes: &[u8],
    frame_count: usize,
) -> std::io::Result<ArtifactEvidence> {
    write_private_new(&dir.join(&file), bytes)?;
    Ok(ArtifactEvidence {
        file,
        sha256: sha256_hex(bytes),
        bytes: bytes.len(),
        frame_count,
    })
}

fn stage_generation_artifacts(
    dir: &Path,
    vendor: &str,
    generation_id: &str,
    rows: (&[u8], usize),
    speaker_frames: (&[u8], usize),
    speakers: &[u8],
) -> std::io::Result<MeetingEvidenceArtifacts> {
    private_capture_directory(dir)?;
    Ok(MeetingEvidenceArtifacts {
        rows: write_artifact(
            dir,
            generation_file(vendor, generation_id, "rows")?,
            rows.0,
            rows.1,
        )?,
        speaker_frames: write_artifact(
            dir,
            generation_file(vendor, generation_id, "speaker-frames")?,
            speaker_frames.0,
            speaker_frames.1,
        )?,
        speakers: write_artifact(
            dir,
            generation_file(vendor, generation_id, "speakers")?,
            speakers,
            1,
        )?,
    })
}

fn publish_generation_manifest(
    dir: &Path,
    vendor: &str,
    generation_id: &str,
    bytes: &[u8],
) -> std::io::Result<PathBuf> {
    generation_file(vendor, generation_id, "manifest")?;
    private_capture_directory(dir)?;
    let final_path = dir.join(format!("{vendor}-meeting-evidence.json"));
    let temp_path = dir.join(format!(".{vendor}-meeting-evidence-{generation_id}.tmp"));
    ensure_regular_or_absent(&final_path)?;
    write_private_new(&temp_path, bytes)?;
    ensure_regular_or_absent(&final_path)?;
    std::fs::rename(&temp_path, &final_path)?;
    Ok(final_path)
}

fn test_fixture_attestation() -> MeetingFixtureAttestation {
    attest_meeting_fixture(
        hound::WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
        MEETING_FIXTURE_SAMPLES,
        MEETING_FIXTURE_PCM_SHA256,
    )
    .expect("registered fixture contract")
}

fn test_artifacts(frame_count: usize) -> MeetingEvidenceArtifacts {
    let artifact = |suffix: &str, frames| ArtifactEvidence {
        file: format!("soniox-meeting-00000000000000000000000000000000-{suffix}.json"),
        sha256: "0".repeat(64),
        bytes: 2,
        frame_count: frames,
    };
    MeetingEvidenceArtifacts {
        rows: artifact("rows", frame_count),
        speaker_frames: artifact("speaker-frames", frame_count),
        speakers: artifact("speakers", 1),
    }
}

fn test_ledger(
    state: &MeetingEvidenceState,
    frames: &[Vec<Value>],
    speaker_frames: &[Vec<Value>],
) -> MeetingEvidenceLedger {
    state.build_ledger_values(
        "soniox",
        "00000000000000000000000000000000",
        &test_fixture_attestation(),
        test_artifacts(frames.len()),
        frames,
        speaker_frames,
        None,
        false,
    )
}

fn test_ledger_with_boundary(
    state: &MeetingEvidenceState,
    vendor: &str,
    boundary_pipeline: Option<SonioxBoundaryPipelineSnapshot>,
    acoustic_settled: bool,
) -> MeetingEvidenceLedger {
    state.build_ledger_values(
        vendor,
        "00000000000000000000000000000000",
        &test_fixture_attestation(),
        test_artifacts(0),
        &[],
        &[],
        boundary_pipeline,
        acoustic_settled,
    )
}

#[test]
fn meeting_evidence_uses_only_bounded_session_local_tokens() {
    let mut state = MeetingEvidenceState::default();
    let long_tail = (0..120)
        .map(|index| format!("word{index}"))
        .collect::<Vec<_>>()
        .join(" ");
    state.record_wire_event(
        "partial",
        &serde_json::json!({
            "meeting_id": "synthetic-meeting",
            "text": format!("private-looking phrase {long_tail}"),
            "start_ms": 100,
            "end_ms": 900,
            "speaker_id": "speaker-private-uuid",
            "turn_key": "turn-private-key",
            "owner_id": "owner-private-uuid",
            "owner_provenance": "provider_unique_anchor",
            "provider_turn_token": "vendor-private-label",
            "local_candidate_id": "candidate-private-uuid",
            "local_candidate_result": "supported",
            "assignment_reason": "provider_acoustic_agreement"
        }),
        10,
    );
    let ledger = test_ledger(&state, &[], &[]);
    let json = serde_json::to_string(&ledger).expect("serialize evidence ledger");

    for forbidden in [
        "private-looking",
        "speaker-private-uuid",
        "turn-private-key",
        "owner-private-uuid",
        "vendor-private-label",
        "candidate-private-uuid",
    ] {
        assert!(
            !json.contains(forbidden),
            "raw provider/user material leaked into the evidence ledger: {forbidden}"
        );
    }
    let event = &ledger.events[0];
    assert_eq!(event.text_tokens.len(), MAX_EVENT_TEXT_TOKENS);
    assert!(
        event.text_truncated,
        "the bounded text lane must announce truncation"
    );
    assert_eq!(event.speaker_token.as_deref(), Some("s0001"));
    assert_eq!(event.turn_key.as_deref(), Some("t0001"));
    assert_eq!(event.owner_token.as_deref(), Some("o0001"));
    assert_eq!(event.provider_turn_token.as_deref(), Some("p0001"));
    assert_eq!(event.local_candidate_token.as_deref(), Some("c0001"));
    assert_eq!(
        event.owner_provenance.as_deref(),
        Some("provider_unique_anchor")
    );
}

#[test]
fn final_labels_sidecar_carries_the_providers_token_for_a_labelled_final() {
    let mut state = MeetingEvidenceState::default();
    state.record_wire_event(
        "final",
        &serde_json::json!({
            "meeting_id": "synthetic-meeting",
            "id": "row-1",
            "text": "hello there",
            "start_ms": 1_000,
            "end_ms": 2_000,
            "provider_turn_token": "vendor-label-a",
        }),
        10,
    );
    let ledger = test_ledger(&state, &[], &[]);

    let labels =
        final_labels_from_ledger_events(&ledger.events).expect("well-formed ledger events");

    assert_eq!(labels.len(), 1, "one final produced one label entry");
    assert_eq!(labels[0].start_ms, 1_000);
    assert_eq!(labels[0].end_ms, 2_000);
    assert_eq!(
        labels[0].provider_token.as_deref(),
        Some("p0001"),
        "the labelled final's own scoped provider token lands on its entry"
    );
}

#[test]
fn final_labels_sidecar_records_an_unlabelled_final_as_absent_not_empty() {
    let mut state = MeetingEvidenceState::default();
    state.record_wire_event(
        "final",
        &serde_json::json!({
            "meeting_id": "synthetic-meeting",
            "id": "row-2",
            "text": "no diarization on this one",
            "start_ms": 3_000,
            "end_ms": 4_000,
        }),
        10,
    );
    let ledger = test_ledger(&state, &[], &[]);

    let labels =
        final_labels_from_ledger_events(&ledger.events).expect("well-formed ledger events");

    assert_eq!(labels.len(), 1, "the unlabelled final still gets an entry");
    assert_eq!(
        labels[0].provider_token, None,
        "no vendor token means the entry records None, not a fabricated one"
    );
    let json = serde_json::to_value(&labels[0]).expect("serialize final-label entry");
    assert_eq!(
        json["provider_token"],
        serde_json::Value::Null,
        "absence must serialize as null, never as an empty string"
    );
}

#[test]
fn final_labels_sidecar_refuses_rather_than_drops_a_final_missing_its_span() {
    // `record_wire_event` never produces a "final" with no start_ms/end_ms; this
    // is the invariant-broke case the doc comment describes, built directly
    // rather than through the recorder because the recorder cannot produce it.
    let events = vec![MeetingEvidenceEvent::empty("final", 0)];

    let result = final_labels_from_ledger_events(&events);

    assert!(
        result.is_err(),
        "a final with no span must refuse the whole sidecar, not silently drop just that entry"
    );
}

#[test]
fn meeting_evidence_capabilities_require_the_lane_they_claim() {
    let mut state = MeetingEvidenceState::default();
    state.record_wire_event(
        "partial",
        &serde_json::json!({
            "text": "brief reply",
            "start_ms": 1_000,
            "end_ms": 1_800,
            "turn_key": "turn-a"
        }),
        100,
    );
    state.record_wire_event(
        "final",
        &serde_json::json!({
            "id": "row-a",
            "text": "brief reply",
            "start_ms": 1_000,
            "end_ms": 1_800,
            "turn_key": "turn-a"
        }),
        200,
    );
    state.record_frame(240);
    state.record_frame(480);
    state.stream_joined = true;
    state.record_wire_event(
        "barrier",
        &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
        500,
    );
    let row_frames = vec![
        vec![serde_json::json!({
            "id": "row-a",
            "start_ms": 1_000,
            "end_ms": 1_800,
            "speaker_id": null,
            "turn_key": "turn-a",
            "owner_id": null,
            "owner_provenance": "unresolved"
        })],
        vec![serde_json::json!({
            "id": "row-a",
            "start_ms": 1_000,
            "end_ms": 1_800,
            "speaker_id": "speaker-a",
            "turn_key": "turn-a",
            "owner_id": "speaker-a",
            "owner_provenance": "local_strict_coverage"
        })],
    ];
    let speaker_frames = vec![
        Vec::new(),
        vec![serde_json::json!({
            "id": "speaker-a",
            "match_source": "local"
        })],
    ];

    let ledger = test_ledger(&state, &row_frames, &speaker_frames);
    assert!(ledger.capabilities.partial_to_final_handoff.measurable);
    assert!(ledger.capabilities.late_attribution.measurable);
    assert!(ledger.capabilities.displayed_unknown_dwell.measurable);
    assert!(ledger.capabilities.stable_turn_membership.measurable);
    assert_eq!(
        ledger.row_memberships,
        vec![RowMembershipEvidence {
            row_token: "r0001".to_string(),
            turn_key: "t0001".to_string(),
        }]
    );
    assert!(
        !ledger
            .capabilities
            .asr_recalled_short_interjection_ownership
            .measurable
    );
    assert_eq!(ledger.counts.late_attributions, 1);

    let ledger = test_ledger(&state, &row_frames, &[]);
    assert!(
        !ledger.capabilities.displayed_unknown_dwell.measurable,
        "removing the frame roster must make displayed Unknown dwell unmeasured"
    );
    assert!(
        !ledger
            .capabilities
            .asr_recalled_short_interjection_ownership
            .measurable,
        "the interjection ownership lane must not survive a missing roster"
    );

    let mut changed_membership = row_frames.clone();
    changed_membership[1][0]["turn_key"] = Value::String("turn-b".to_string());
    let ledger = test_ledger(&state, &changed_membership, &speaker_frames);
    assert!(
        !ledger.capabilities.stable_turn_membership.measurable,
        "one row id changing turn_key must invalidate stable membership"
    );
}

#[test]
fn meeting_evidence_terminal_capture_maps_stop_tail_finals_before_the_barrier() {
    use std::cell::RefCell;

    let state = RefCell::new(MeetingEvidenceState::default());
    let order = RefCell::new(Vec::new());
    let terminal_rows = (0..62)
        .map(|index| {
            serde_json::json!({
                "id": format!("row-{index:04}"),
                "start_ms": index * 100,
                "end_ms": index * 100 + 80,
                "speaker_id": "speaker-a",
                "turn_key": format!("turn-{index:032x}"),
                "owner_id": "speaker-a",
                "owner_provenance": "local_strict_coverage"
            })
        })
        .collect::<Vec<_>>();
    for index in 0..59 {
        state.borrow_mut().record_wire_event(
            "final",
            &serde_json::json!({
                "id": format!("row-{index:04}"),
                "text": format!("word {index}"),
                "turn_key": format!("turn-{index:032x}")
            }),
            index as u64,
        );
    }
    state.borrow_mut().record_frame(100);
    let mut row_frames = vec![terminal_rows[..59].to_vec()];
    let terminal_roster = vec![serde_json::json!({
        "id": "speaker-a",
        "match_source": "local"
    })];
    let mut speaker_frames = vec![terminal_roster.clone()];

    let settled = finalize_meeting_capture(
        "soniox",
        || {
            order.borrow_mut().push("stop_and_join");
            for index in 59..62 {
                state.borrow_mut().record_wire_event(
                    "final",
                    &serde_json::json!({
                        "id": format!("row-{index:04}"),
                        "text": format!("word {index}"),
                        "turn_key": format!("turn-{index:032x}")
                    }),
                    200 + index as u64,
                );
            }
        },
        || {
            order.borrow_mut().push("settle_acoustic");
            true
        },
        || {
            order.borrow_mut().push("terminal_snapshot");
            (terminal_rows.clone(), terminal_roster.clone())
        },
        |terminal_rows, terminal_speakers| {
            order.borrow_mut().push("append_terminal_frame");
            row_frames.push(terminal_rows);
            speaker_frames.push(terminal_speakers);
        },
        || {
            order.borrow_mut().push("record_frame");
            state.borrow_mut().record_frame(300);
        },
        || {
            order.borrow_mut().push("mark_stream_joined");
            state.borrow_mut().stream_joined = true;
        },
        || {
            order.borrow_mut().push("ordered_barrier");
            state.borrow_mut().record_wire_event(
                "barrier",
                &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
                400,
            );
            true
        },
    );

    assert!(settled);
    assert_eq!(
        *order.borrow(),
        [
            "stop_and_join",
            "settle_acoustic",
            "terminal_snapshot",
            "append_terminal_frame",
            "record_frame",
            "mark_stream_joined",
            "ordered_barrier",
        ]
    );
    assert_eq!(row_frames.len(), 2);
    assert_eq!(speaker_frames.len(), 2);
    assert_eq!(row_frames.last().map(Vec::len), Some(62));
    assert_eq!(speaker_frames.last(), Some(&terminal_roster));

    let ledger = test_ledger(&state.borrow(), &row_frames, &speaker_frames);
    assert_eq!(ledger.counts.finals, 62);
    assert_eq!(ledger.row_memberships.len(), 62);
    assert!(ledger.capabilities.stable_turn_membership.measurable);
    let terminal_frame_sequence = ledger
        .events
        .iter()
        .find(|event| event.kind == "frame" && event.frame_index == Some(1))
        .map(|event| event.sequence)
        .expect("terminal frame reference");
    assert!(
        ledger
            .event_delivery_barrier
            .sequence
            .is_some_and(|sequence| sequence > terminal_frame_sequence),
        "the unique ordered barrier must follow the terminal row/roster frame"
    );
}

#[test]
fn meeting_evidence_boundary_pipeline_v2_rejects_hostile_or_impossible_totals() {
    let valid = serde_json::to_value(SonioxBoundaryPipelineSnapshot::default())
        .expect("serialize fixed boundary counters");
    assert!(SonioxBoundaryPipelineSnapshot::from_json_value(&valid).is_some());
    assert!(valid
        .as_object()
        .expect("fixed counter object")
        .values()
        .all(Value::is_u64));

    let mut unknown = valid.clone();
    unknown.as_object_mut().expect("counter object").insert(
        "identity".to_string(),
        Value::String("forbidden".to_string()),
    );
    assert!(SonioxBoundaryPipelineSnapshot::from_json_value(&unknown).is_none());

    for hostile in [
        Value::String("0".to_string()),
        serde_json::json!(0.5),
        serde_json::json!(-1),
        serde_json::json!(2_000_001),
        serde_json::json!([0]),
    ] {
        let mut mutation = valid.clone();
        mutation["queue_dropped"] = hostile;
        assert!(SonioxBoundaryPipelineSnapshot::from_json_value(&mutation).is_none());
    }

    let mut impossible_queue = valid.clone();
    impossible_queue["queue_offered"] = serde_json::json!(1);
    assert!(SonioxBoundaryPipelineSnapshot::from_json_value(&impossible_queue).is_none());

    let mut impossible_commit = valid.clone();
    impossible_commit["commits_attempted"] = serde_json::json!(1);
    assert!(SonioxBoundaryPipelineSnapshot::from_json_value(&impossible_commit).is_none());

    let mut impossible_swaps = valid;
    for key in [
        "admitted",
        "queue_offered",
        "queue_accepted",
        "jobs_consumed_current",
        "inference_entered",
        "inference_with_embeddings",
        "plans_offered",
        "plans_accepted",
        "plans_completed",
        "commits_attempted",
        "commits_succeeded",
    ] {
        impossible_swaps[key] = serde_json::json!(1);
    }
    impossible_swaps["committed_row_swaps"] = serde_json::json!(65);
    assert!(SonioxBoundaryPipelineSnapshot::from_json_value(&impossible_swaps).is_none());
}

#[test]
fn meeting_evidence_boundary_pipeline_requires_settled_terminal_soniox_accounting() {
    let mut state = MeetingEvidenceState::default();
    state.stream_joined = true;
    state.record_wire_event(
        "barrier",
        &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
        1,
    );

    let terminal = SonioxBoundaryPipelineSnapshot::default();
    let measured = test_ledger_with_boundary(&state, "soniox", Some(terminal), true);
    assert_eq!(measured.schema_version, 2);
    assert_eq!(measured.boundary_pipeline, Some(terminal));
    assert!(
        measured
            .capabilities
            .boundary_pipeline_observability
            .measurable
    );

    let mut outstanding = terminal;
    outstanding.admitted = 1;
    outstanding.queue_offered = 1;
    outstanding.queue_accepted = 1;
    assert!(outstanding.valid());
    assert!(!outstanding.terminally_accounted());
    let unmeasured = test_ledger_with_boundary(&state, "soniox", Some(outstanding), true);
    assert_eq!(unmeasured.boundary_pipeline, Some(outstanding));
    assert!(
        !unmeasured
            .capabilities
            .boundary_pipeline_observability
            .measurable
    );

    let unsettled = test_ledger_with_boundary(&state, "soniox", Some(terminal), false);
    assert_eq!(unsettled.boundary_pipeline, None);
    assert!(
        !unsettled
            .capabilities
            .boundary_pipeline_observability
            .measurable
    );

    let other_vendor = test_ledger_with_boundary(&state, "speechmatics", Some(terminal), true);
    assert_eq!(other_vendor.boundary_pipeline, None);
    assert!(
        !other_vendor
            .capabilities
            .boundary_pipeline_observability
            .measurable
    );
}

#[test]
fn meeting_evidence_boundary_pipeline_review_rejects_outstanding_candidate_as_terminal() {
    let mut state = MeetingEvidenceState::default();
    state.stream_joined = true;
    state.record_wire_event(
        "barrier",
        &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
        1,
    );

    let snapshot = SonioxBoundaryPipelineSnapshot {
        candidate_recorded: 1,
        ..SonioxBoundaryPipelineSnapshot::default()
    };
    assert!(snapshot.valid());
    assert!(!snapshot.terminally_accounted());
    let ledger = test_ledger_with_boundary(&state, "soniox", Some(snapshot), true);
    assert_eq!(ledger.boundary_pipeline, Some(snapshot));
    assert!(
        !ledger
            .capabilities
            .boundary_pipeline_observability
            .measurable
    );
}

#[test]
fn meeting_evidence_boundary_pipeline_review_rejects_outstanding_deferred_admission_as_terminal() {
    let mut state = MeetingEvidenceState::default();
    state.stream_joined = true;
    state.record_wire_event(
        "barrier",
        &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
        1,
    );

    let snapshot = SonioxBoundaryPipelineSnapshot {
        admitted: 1,
        admitted_deferred: 1,
        ..SonioxBoundaryPipelineSnapshot::default()
    };
    assert!(snapshot.valid());
    assert!(!snapshot.terminally_accounted());
    let ledger = test_ledger_with_boundary(&state, "soniox", Some(snapshot), true);
    assert_eq!(ledger.boundary_pipeline, Some(snapshot));
    assert!(
        !ledger
            .capabilities
            .boundary_pipeline_observability
            .measurable
    );
}

#[test]
fn meeting_evidence_boundary_pipeline_review_accepts_one_inference_with_one_stale_retry() {
    let mut state = MeetingEvidenceState::default();
    state.stream_joined = true;
    state.record_wire_event(
        "barrier",
        &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
        1,
    );

    let snapshot = SonioxBoundaryPipelineSnapshot {
        admitted: 1,
        queue_offered: 1,
        queue_accepted: 1,
        jobs_consumed_current: 1,
        inference_entered: 1,
        inference_with_embeddings: 1,
        plans_offered: 2,
        plans_accepted: 2,
        plans_completed: 2,
        commits_attempted: 2,
        commits_succeeded: 1,
        commit_stale_retries: 1,
        committed_row_swaps: 1,
        ..SonioxBoundaryPipelineSnapshot::default()
    };
    assert!(snapshot.valid());
    assert!(snapshot.terminally_accounted());
    let ledger = test_ledger_with_boundary(&state, "soniox", Some(snapshot), true);
    assert_eq!(ledger.boundary_pipeline, Some(snapshot));
    assert!(
        ledger
            .capabilities
            .boundary_pipeline_observability
            .measurable
    );
}

#[test]
fn meeting_evidence_unrelated_partial_and_final_events_do_not_measure_a_handoff() {
    let mut state = MeetingEvidenceState::default();
    state.record_wire_event(
        "partial",
        &serde_json::json!({ "text": "red apple", "turn_key": "turn-a" }),
        100,
    );
    state.record_wire_event(
        "final",
        &serde_json::json!({ "text": "blue sky", "turn_key": "turn-a" }),
        200,
    );

    state.stream_joined = true;
    state.record_wire_event(
        "barrier",
        &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
        300,
    );
    let ledger = test_ledger(&state, &[], &[]);
    assert!(
        !ledger.capabilities.partial_to_final_handoff.measurable,
        "unrelated tokenized events must not make the handoff lane measurable"
    );
}

#[test]
fn meeting_evidence_handoff_rejects_keyless_common_tokens_and_mismatched_keys() {
    for (partial_key, final_key) in [(None, None), (Some("turn-a"), Some("turn-b"))] {
        let mut state = MeetingEvidenceState::default();
        state.record_wire_event(
            "partial",
            &serde_json::json!({ "text": "yes yes", "turn_key": partial_key }),
            100,
        );
        state.record_wire_event(
            "final",
            &serde_json::json!({ "text": "yes no", "turn_key": final_key }),
            200,
        );
        state.stream_joined = true;
        state.record_wire_event(
            "barrier",
            &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
            300,
        );
        assert!(
            !test_ledger(&state, &[], &[])
                .capabilities
                .partial_to_final_handoff
                .measurable
        );
    }
}

#[test]
fn meeting_evidence_barrier_must_be_correct_and_after_join() {
    let mut missing = MeetingEvidenceState::default();
    missing.record_wire_event(
        "partial",
        &serde_json::json!({ "text": "brief reply", "turn_key": "turn-a" }),
        100,
    );
    missing.record_wire_event(
        "final",
        &serde_json::json!({ "text": "brief reply", "turn_key": "turn-a" }),
        200,
    );
    assert!(
        !test_ledger(&missing, &[], &[])
            .capabilities
            .partial_to_final_handoff
            .measurable
    );

    for (joined, sentinel) in [(false, EVIDENCE_BARRIER_SENTINEL), (true, "wrong")] {
        let mut state = MeetingEvidenceState::default();
        state.stream_joined = joined;
        state.record_wire_event("barrier", &serde_json::json!({ "sentinel": sentinel }), 10);
        assert_eq!(state.barrier_sequence, None);
        assert_eq!(state.invalid_payloads, 1);
    }

    let mut terminal = MeetingEvidenceState::default();
    terminal.record_wire_event(
        "partial",
        &serde_json::json!({ "text": "brief reply", "turn_key": "turn-a" }),
        100,
    );
    terminal.record_wire_event(
        "final",
        &serde_json::json!({ "text": "brief reply", "turn_key": "turn-a" }),
        200,
    );
    terminal.stream_joined = true;
    terminal.record_wire_event(
        "barrier",
        &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
        300,
    );
    let accepted_events = terminal.events.len();
    terminal.record_wire_event(
        "barrier",
        &serde_json::json!({ "sentinel": EVIDENCE_BARRIER_SENTINEL }),
        310,
    );
    terminal.record_wire_event(
        "final",
        &serde_json::json!({ "text": "too late", "turn_key": "turn-a" }),
        320,
    );
    assert_eq!(terminal.events.len(), accepted_events);
    assert_eq!(
        terminal
            .events
            .iter()
            .filter(|event| event.kind == "barrier")
            .count(),
        1
    );
    assert_eq!(terminal.invalid_payloads, 2);
    assert!(
        !test_ledger(&terminal, &[], &[])
            .capabilities
            .partial_to_final_handoff
            .measurable
    );
}

#[test]
fn meeting_evidence_rejects_unbounded_and_non_allowlisted_payload_fields() {
    let mut state = MeetingEvidenceState::default();
    state.record_wire_event(
        "final",
        &serde_json::json!({
            "text": "safe",
            "owner_provenance": "Alice",
            "assignment_reason": "sk_live_secret",
            "id": "x".repeat(MAX_RAW_IDENTIFIER_BYTES + 1)
        }),
        10,
    );
    let event = &state.events[0];
    assert_eq!(event.owner_provenance.as_deref(), Some("unrecognized"));
    assert_eq!(event.assignment_reason.as_deref(), Some("unrecognized"));
    assert_eq!(event.row_token, None);
    assert!(state.invalid_payloads > 0);
    assert!(state.tokeniser.rejected);

    let shared = Arc::new(Mutex::new(MeetingEvidenceState::default()));
    record_payload(
        &shared,
        Instant::now(),
        "meeting",
        "partial",
        &"x".repeat(MAX_EVENT_PAYLOAD_BYTES + 1),
    );
    assert_eq!(
        shared
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .invalid_payloads,
        1
    );
}

#[test]
fn meeting_evidence_fixture_attestation_rejects_any_contract_mutation() {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    assert!(
        attest_meeting_fixture(spec, MEETING_FIXTURE_SAMPLES, MEETING_FIXTURE_PCM_SHA256).is_ok()
    );
    assert!(attest_meeting_fixture(
        spec,
        MEETING_FIXTURE_SAMPLES - 1,
        MEETING_FIXTURE_PCM_SHA256
    )
    .is_err());
    let private_digest = "0".repeat(64);
    let digest_error = attest_meeting_fixture(spec, MEETING_FIXTURE_SAMPLES, &private_digest)
        .expect_err("mutated digest must fail closed");
    assert!(digest_error.contains("PCM digest mismatch"));
    // The supplied digest may fingerprint a private file sitting at the
    // fixture path; only the registry's expected value may be echoed.
    assert!(!digest_error.contains(&private_digest));
    assert!(digest_error.contains(MEETING_FIXTURE_PCM_SHA256));

    // The paused-meeting fixture shares the same contract through the same
    // predicate, testable with no file on disk (LUM-0234 review).
    assert!(attest_registered_pcm(
        PAUSED_MEETING_FIXTURE_ID,
        PAUSED_MEETING_FIXTURE_SAMPLES,
        PAUSED_MEETING_FIXTURE_PCM_SHA256,
        spec,
        PAUSED_MEETING_FIXTURE_SAMPLES,
        PAUSED_MEETING_FIXTURE_PCM_SHA256
    )
    .is_ok());
    assert!(attest_registered_pcm(
        PAUSED_MEETING_FIXTURE_ID,
        PAUSED_MEETING_FIXTURE_SAMPLES,
        PAUSED_MEETING_FIXTURE_PCM_SHA256,
        spec,
        PAUSED_MEETING_FIXTURE_SAMPLES - 1,
        PAUSED_MEETING_FIXTURE_PCM_SHA256
    )
    .is_err());
    let paused_digest_error = attest_registered_pcm(
        PAUSED_MEETING_FIXTURE_ID,
        PAUSED_MEETING_FIXTURE_SAMPLES,
        PAUSED_MEETING_FIXTURE_PCM_SHA256,
        spec,
        PAUSED_MEETING_FIXTURE_SAMPLES,
        &private_digest,
    )
    .expect_err("mutated paused digest must fail closed");
    assert!(!paused_digest_error.contains(&private_digest));
}

#[test]
fn meeting_evidence_failed_generation_keeps_old_manifest_and_artifacts() {
    let root = std::env::temp_dir().join(format!("lumen-evidence-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).expect("create synthetic project root");
    let dir = root.join(".qa-fixtures/live-sequence");
    let old_generation = "11111111111111111111111111111111";
    let old = stage_generation_artifacts(
        &dir,
        "soniox",
        old_generation,
        (b"[[1]]", 1),
        (b"[[]]", 1),
        b"[]",
    )
    .expect("stage old generation");
    let manifest_path = publish_generation_manifest(&dir, "soniox", old_generation, b"old")
        .expect("publish old manifest");
    let old_rows = std::fs::read(dir.join(&old.rows.file)).expect("old rows");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&manifest_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(dir.join(&old.rows.file))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    let next_generation = "22222222222222222222222222222222";
    let collision =
        dir.join(generation_file("soniox", next_generation, "speaker-frames").expect("safe name"));
    write_private_new(&collision, b"collision").expect("create staged collision");
    assert!(stage_generation_artifacts(
        &dir,
        "soniox",
        next_generation,
        (b"[[2]]", 1),
        (b"[[]]", 1),
        b"[]",
    )
    .is_err());
    assert_eq!(std::fs::read(&manifest_path).expect("manifest"), b"old");
    assert_eq!(
        std::fs::read(dir.join(old.rows.file)).expect("old rows"),
        old_rows
    );
    std::fs::remove_dir_all(&root).expect("remove synthetic evidence project");
}

#[cfg(unix)]
#[test]
fn meeting_evidence_storage_rejects_symlinked_boundaries_and_files() {
    use std::os::unix::fs::symlink;

    let marker = b"private-looking-target-content";

    let root = std::env::temp_dir().join(format!("lumen-evidence-qa-{}", uuid::Uuid::new_v4()));
    let target = root.join("outside");
    std::fs::create_dir_all(&target).expect("create synthetic outside directory");
    std::fs::write(target.join("marker"), marker).expect("write synthetic target marker");
    symlink(&target, root.join(".qa-fixtures")).expect("link qa boundary");
    let error = private_capture_directory(&root.join(".qa-fixtures/live-sequence"))
        .expect_err("symlinked qa boundary must fail");
    assert_eq!(
        error.to_string(),
        "unsafe meeting evidence storage boundary"
    );
    assert_eq!(std::fs::read(target.join("marker")).unwrap(), marker);
    std::fs::remove_file(root.join(".qa-fixtures")).expect("remove qa symlink");
    std::fs::remove_dir_all(&root).expect("remove qa test root");

    let root = std::env::temp_dir().join(format!("lumen-evidence-live-{}", uuid::Uuid::new_v4()));
    let qa = root.join(".qa-fixtures");
    let target = root.join("outside");
    std::fs::create_dir_all(&qa).expect("create qa directory");
    std::fs::create_dir(&target).expect("create live target");
    std::fs::write(target.join("marker"), marker).expect("write live target marker");
    symlink(&target, qa.join("live-sequence")).expect("link live boundary");
    assert!(private_capture_directory(&qa.join("live-sequence")).is_err());
    assert_eq!(std::fs::read(target.join("marker")).unwrap(), marker);
    std::fs::remove_file(qa.join("live-sequence")).expect("remove live symlink");
    std::fs::remove_dir_all(&root).expect("remove live test root");

    let root = std::env::temp_dir().join(format!("lumen-evidence-files-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).expect("create file test root");
    let dir = root.join(".qa-fixtures/live-sequence");
    private_capture_directory(&dir).expect("create safe capture directory");
    let target = root.join("outside-target");
    std::fs::write(&target, marker).expect("write file target marker");
    let manifest = dir.join("soniox-meeting-evidence.json");
    symlink(&target, &manifest).expect("link manifest target");
    let publish_error = publish_generation_manifest(
        &dir,
        "soniox",
        "11111111111111111111111111111111",
        b"manifest",
    )
    .expect_err("symlinked manifest must fail");
    assert!(!publish_error
        .to_string()
        .contains(root.to_string_lossy().as_ref()));
    assert_eq!(std::fs::read(&target).unwrap(), marker);
    std::fs::remove_file(&manifest).expect("remove manifest symlink");

    let artifact = dir.join(
        generation_file("soniox", "22222222222222222222222222222222", "rows")
            .expect("safe artifact name"),
    );
    symlink(&target, &artifact).expect("link artifact target");
    let artifact_error = write_artifact(
        &dir,
        artifact.file_name().unwrap().to_str().unwrap().to_string(),
        b"[]",
        1,
    )
    .expect_err("symlinked artifact must fail");
    assert!(!artifact_error
        .to_string()
        .contains(root.to_string_lossy().as_ref()));
    assert_eq!(std::fs::read(&target).unwrap(), marker);
    std::fs::remove_file(&artifact).expect("remove artifact symlink");
    std::fs::remove_dir_all(&root).expect("remove file test root");
}

#[test]
fn meeting_evidence_events_are_backward_readable_without_membership_fields() {
    let event: MeetingEvidenceEvent = serde_json::from_value(serde_json::json!({
        "sequence": 0,
        "elapsed_ms": 20,
        "kind": "partial",
        "start_ms": 0,
        "end_ms": 200,
        "text_tokens": ["w0001"]
    }))
    .expect("legacy event without membership fields remains readable");

    assert_eq!(event.turn_key, None);
    assert_eq!(event.owner_token, None);
    assert_eq!(event.owner_provenance, None);
    assert_eq!(event.provider_turn_token, None);
}

#[test]
fn meeting_evidence_attach_clones_defer_then_unregister_real_listeners() {
    let app = tauri::test::mock_app();
    let recorder = MeetingEvidenceRecorder::attach(app.handle(), "listener-test");
    let state = Arc::clone(&recorder.state);
    let clone = recorder.clone();
    app.emit(
        "transcript-partial",
        serde_json::json!({ "meeting_id": "listener-test", "text": "one" }),
    )
    .expect("emit first event");
    assert_eq!(state.lock().unwrap().events.len(), 1);
    drop(recorder);
    app.emit(
        "transcript-partial",
        serde_json::json!({ "meeting_id": "listener-test", "text": "two" }),
    )
    .expect("emit while clone remains");
    assert_eq!(state.lock().unwrap().events.len(), 2);
    drop(clone);
    app.emit(
        "transcript-partial",
        serde_json::json!({ "meeting_id": "listener-test", "text": "three" }),
    )
    .expect("emit after cleanup");
    assert_eq!(state.lock().unwrap().events.len(), 2);
}

pub(super) fn uplink() -> LiveTranscriptUplinkSettings {
    LiveTranscriptUplinkSettings {
        skip_to_live_enabled: false,
        max_ring_seconds: 4.0,
        skip_after_seconds: 1.0,
        skip_keep_ms: 2_000,
    }
}

/// Opt-in for the dotenv fallback. Spending the owner's money is an
/// entitlement, and an entitlement needs a positive signal — not the mere
/// presence of a file that every populated dev tree has.
const SPEND_OPT_IN: &str = "LUMEN_LIVE_VENDOR_LEGS";

/// The dotenv files this repository already loads, in the order
/// `scripts/lib/load-dotenv.sh` loads them: later files override earlier ones.
const DOTENV_FILES: [&str; 3] = [".env", "apps/desktop/.env", "apps/desktop/src-tauri/.env"];

/// The vendor key for `name`, from the process environment or — only when the
/// paid legs have been explicitly enabled — from this repository's dotenv files.
///
/// The thin wrapper: it supplies the real environment and the real file paths to
/// [`resolve_vendor_key`], which holds the decision and is what the tests drive.
/// Keeping the two apart is deliberate — the rule below decides whether money is
/// spent, and a rule that can only be exercised by mutating the process
/// environment is a rule nothing tests.
///
/// The value is returned, never printed, and never put into the process
/// environment, so it cannot leak into a child's `/proc` view. Vendor text that
/// might quote it back is scrubbed before printing —
/// [`super::live_vendor_conditions`].
pub(super) fn vendor_key(name: &str) -> Option<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let files: Vec<PathBuf> = DOTENV_FILES
        .iter()
        .map(|relative| root.join(relative))
        .collect();
    resolve_vendor_key(|key| std::env::var(key).ok(), &files, name)
}

/// The spend rule itself: environment first, dotenv files only on an explicit
/// opt-in.
///
/// Precedence, and why each step is what it is:
///
/// * A non-empty `name` in `env_lookup` wins: that is the operator speaking
///   directly.
/// * An **empty** `name` in `env_lookup` means *this vendor is off*, and stops
///   there. `LUMEN_SONIOX_API_KEY= cargo test … -- --ignored` is the ordinary
///   way to disable one vendor, and a fallback that read the file anyway would
///   spend money against an explicit instruction not to.
/// * **Every** source requires `LUMEN_LIVE_VENDOR_LEGS=1`, the exported
///   environment included, so a bare `cargo test -- --ignored` on a dev machine
///   cannot bill the owner unprompted however their shell is set up. Gating the
///   files alone left the commoner path open: a key exported for a probe or by
///   a shell rc was consent enough, and nothing on the command line said money
///   was about to be spent.
/// * The file fallback exists at all because the documented procedure ("with
///   the three vendor keys already loaded securely in the environment") assumes
///   a shell that can export them, and a session whose permission layer refuses
///   shell substitution cannot.
/// * Among the files, the last one that assigns `name` wins, and a final
///   assignment to nothing disables the key rather than falling back to an
///   earlier file.
///
/// Each file is *parsed* exactly as `scripts/lib/load-dotenv.sh` parses it —
/// `export KEY=value` accepted, exactly one surrounding quote pair stripped,
/// comments and blank lines skipped, the last assignment in a file winning even
/// when it is blank — and the files are read in the same order. A harness that
/// authenticates with a different value than every other tool here is a trap:
/// its only symptom is an auth rejection.
///
/// Precedence against the environment is **not** the shell loader's, and the
/// difference is intentional. The script `export`s every assignment
/// unconditionally (`load-dotenv.sh:37-38`), so a file overwrites a variable the
/// operator had already exported; here the environment wins and an empty
/// environment value stops the lookup dead. A tool that loads a dotenv file is
/// doing what it was asked to do; a test harness that spends money must not
/// override the operator's own instruction not to.
fn resolve_vendor_key(
    env_lookup: impl Fn(&str) -> Option<String>,
    files: &[PathBuf],
    name: &str,
) -> Option<String> {
    let from_env = match env_lookup(name) {
        // Set but empty: explicitly disabled. Do not fall through to the file,
        // and do not let the opt-in below revive it.
        Some(value) if value.is_empty() => return None,
        other => other,
    };
    // The opt-in gates *every* source, not only the files. It used to gate the
    // files alone, which meant an operator who had exported a vendor key for
    // some other reason — a probe, a previous session, a shell rc — billed all
    // twelve legs from a bare `cargo test -- --ignored` with no statement of
    // intent anywhere on the command line. Two independent switches must be
    // thrown to spend money: `--ignored`, and this.
    if env_lookup(SPEND_OPT_IN).as_deref() != Some("1") {
        return None;
    }
    if let Some(from_env) = from_env {
        return Some(from_env);
    }
    let mut resolved: Option<String> = None;
    for path in files {
        if let Some(value) = dotenv_value(path, name) {
            resolved = Some(value);
        }
    }
    resolved.filter(|value| !value.is_empty())
}

/// The last assignment of `name` in one dotenv file, or `None` when the file
/// has none (or does not exist).
///
/// An assignment to nothing returns `Some("")` rather than `None`, so that a
/// blanked last line overrides both an earlier line and an earlier file — the
/// shell loader's behaviour, and the one an operator disabling a key expects.
fn dotenv_value(path: &Path, name: &str) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut found = None;
    // Line by line rather than `read_to_string`: every other secret in the file
    // is none of this process's business and need not be resident in its heap.
    for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // `export KEY=value` is an assignment to `KEY`, not to `export KEY`.
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != name {
            continue;
        }
        // No early exit on an empty value: the last assignment wins even when
        // it is blank, because blanking the last line is how a key is disabled.
        found = Some(strip_one_quote_pair(value.trim()).to_string());
    }
    found
}

/// Strip exactly one matching pair of surrounding quotes, as the shell loader
/// does. `trim_matches` would take any number of either quote from either end,
/// so it truncates a secret that legitimately ends in `"` or `'`.
fn strip_one_quote_pair(value: &str) -> &str {
    for quote in ['"', '\''] {
        if value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote) {
            return &value[1..value.len() - 1];
        }
    }
    value
}

/// The key for a leg that has already been asked for by name.
///
/// These legs are `#[ignore]`d, so reaching this function means an operator
/// typed `--ignored`. A missing key is then operator error, not a reason to
/// succeed: printing `skip:` and returning leaves cargo exiting zero on a run
/// that measured nothing, which is the exact shape of false evidence this
/// harness exists to remove.
pub(super) fn require_vendor_key(name: &str) -> String {
    vendor_key(name).unwrap_or_else(|| {
        panic!(
            "{}",
            missing_key_message(name, std::env::var(SPEND_OPT_IN).ok().as_deref())
        )
    })
}

/// Why the key could not be found, in the operator's own terms.
///
/// `opt_in` is what the process environment holds for [`SPEND_OPT_IN`] —
/// `None` for unset, `Some(value)` otherwise — and the message quotes it back.
/// The rule accepts the exact string `1` and nothing else, so
/// `LUMEN_LIVE_VENDOR_LEGS=true` disables the file fallback while looking to the
/// operator like it enabled it. A panic that names only the variable sends them
/// to check a file that was never read; one that names the value they set ends
/// the search on the first line.
///
/// Separate from the panic so it can be read by a test without mutating the
/// process environment every other test in this binary shares.
fn missing_key_message(name: &str, opt_in: Option<&str>) -> String {
    let opt_in_state = match opt_in {
        Some("1") => format!(
            "{SPEND_OPT_IN}=1, so the environment and the {DOTENV_FILES:?} fallback were both \
             consulted and neither held a value"
        ),
        Some(other) => format!(
            "{SPEND_OPT_IN} is set to {other:?}, which is not the exact string \"1\", so no \
             source was consulted — not the dotenv files, and not an exported key either"
        ),
        None => format!(
            "{SPEND_OPT_IN} is unset, so no source was consulted — an exported key is not \
             consent to spend on its own"
        ),
    };
    format!(
        "{name} is not available, so this paid leg cannot run. Set {SPEND_OPT_IN}=1 and either \
         export {name} or put it in one of {DOTENV_FILES:?} — {opt_in_state}. An empty {name} in \
         the environment means the vendor is deliberately disabled; deselect the leg instead of \
         running it."
    )
}

/// Four committed CC BY 4.0 readers in turn — a labelled multi-speaker meeting
/// with exact truth, not a single continuous voice.
fn fixture() -> (Vec<i16>, usize) {
    fixture_seconds(SESSION_SECONDS)
}

/// The same labelled fixture, truncated to `seconds`. Vendor spend scales with
/// session length, so the condition legs buy a shorter slice of the identical
/// audio rather than a different recording — same truth, same readers, same
/// turn order, so their numbers stay comparable with the baseline legs.
///
/// A fixture shorter than `seconds` is a failure, not a shorter session:
/// `truncate` is a no-op on a vector that is already short, so without the
/// assertion below a leg asking for more audio than exists would quietly stream
/// less and report the length it asked for.
///
/// The truth count is derived from where the truncation lands, not from the
/// number of files read. The readers are concatenated, so a slice shorter than
/// the whole fixture simply does not contain the later ones — returning 4 for a
/// 20 s slice would hand every gate a truth it can never reach and make
/// `durable <= truth` pass on a roster that is one participant too large.
pub(super) fn fixture_seconds(seconds: usize) -> (Vec<i16>, usize) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/audio/librispeech");
    let readers = ["1089.wav", "1188.wav", "121.wav", "1221.wav"];
    let mut pcm: Vec<i16> = Vec::new();
    let mut reader_starts: Vec<usize> = Vec::with_capacity(readers.len());
    for name in readers {
        reader_starts.push(pcm.len());
        let mut reader = hound::WavReader::open(root.join(name)).expect("open fixture");
        assert_eq!(reader.spec().sample_rate, RATE, "fixture rate");
        pcm.extend(reader.samples::<i16>().map(|s| s.expect("pcm")));
    }
    let wanted = seconds * RATE as usize;
    assert!(
        pcm.len() >= wanted,
        "the fixture holds {:.1}s of audio but {seconds}s was asked for; a session cannot be \
         longer than its recording, and reporting the requested length would be a lie",
        pcm.len() as f64 / f64::from(RATE),
    );
    pcm.truncate(wanted);
    let truth_speakers = reader_starts
        .iter()
        .filter(|start| **start < wanted)
        .count();
    (pcm, truth_speakers)
}

/// Feed the ring at true realtime pace, exactly as the mixer would.
///
/// Bursting would let a vendor batch the whole meeting and report numbers no
/// user will ever see; the point of this harness is the timing.
pub(super) fn feed_realtime(ring: &Arc<AudioRingBuffer>, pcm: &[i16]) {
    feed_realtime_observed(ring, pcm, |_| {});
}

/// As [`feed_realtime`], calling `observe` every 250 ms of fed audio.
///
/// The final state of a session cannot show the defect users actually report:
/// words appearing under one speaker and moving to another line once
/// attribution resolves. That is a property of the *sequence* of snapshots, so
/// capturing it needs a hook while the audio is still being fed (LUM-0202).
pub(super) fn feed_realtime_observed(
    ring: &Arc<AudioRingBuffer>,
    pcm: &[i16],
    mut observe: impl FnMut(Duration),
) {
    let tick = RATE as usize / 50; // 20 ms, the mixer's cadence
    let started = Instant::now();
    for (index, chunk) in pcm.chunks(tick).enumerate() {
        ring.push(chunk);
        if index % 12 == 11 {
            observe(started.elapsed());
        }
        let target = Duration::from_millis(((index + 1) * 20) as u64);
        if let Some(wait) = target.checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    observe(started.elapsed());
}

/// Wait for the acoustic queue exactly as production does before reading the
/// roster (`ipc/recording.rs:424-430`), and report whether it settled.
///
/// A buffer that is still working reads low: queued embedding jobs are not yet
/// applied, `acoustic_finalized` stays false, which keeps the
/// `settled_before_ms` watermark active in `snapshot_speakers_for_ui_limited`
/// and discards evidence near the end of the session. Every gate in these legs
/// is one-sided in the direction undercounting helps
/// (`engine_speakers == 0`, `durable_speakers <= truth`), so an unsettled buffer
/// biases all of them toward passing.
///
/// Which is why the return value is not advisory. A timeout re-enters that bias
/// through the back door — the numbers below become a lower bound, every gate
/// passes more easily on a lower bound, and the leg reports `ok` having measured
/// nothing. Callers must fail on `false`; a printed warning beside a green leg
/// is exactly the shape of false evidence this harness exists to remove.
#[must_use]
pub(super) fn settle_acoustic(live_buffer: &Arc<LiveTranscriptBuffer>) -> bool {
    let settled = live_buffer.drain_embedding_pipeline(ACOUSTIC_DRAIN_TIMEOUT);
    if !settled {
        println!(
            "[live-drain] acoustic pipeline did not settle within {ACOUSTIC_DRAIN_TIMEOUT:?}; \
             the speaker numbers below are a lower bound and this leg measured nothing"
        );
    }
    settled
}

/// What the product would have shown, summarised.
pub(super) struct SessionOutcome {
    pub(super) rows: usize,
    pub(super) characters: usize,
    pub(super) unattributed_rows: usize,
    pub(super) durable_speakers: usize,
    /// Clusters the **engine** holds, before the UI projection drops the ones
    /// that own no committed row (`snapshot_speakers` vs
    /// `snapshot_speakers_for_ui`). On a session that commits nothing the
    /// projected count is zero by construction, so this is the only number that
    /// can see a participant minted from noise.
    pub(super) engine_speakers: usize,
    /// Audio the send loop **took from the ring**, from the turn tap
    /// (`live_transcript_buffer.rs:759-771`). Zero means the send loop never
    /// ran, which every "nothing was invented" claim here depends on not being
    /// the case.
    ///
    /// This is the tap clock, and production's own field docs say what it
    /// cannot do: it advances when a chunk leaves the ring, *before* it is
    /// written, so on its own it cannot separate "the send loop never read from
    /// the ring" from "the send loop read from the ring and the socket refused
    /// the bytes". Read it as evidence the harness reached the uplink, not as
    /// evidence the vendor received anything. For that, see
    /// [`Self::uplink_wire_audio_ms`].
    pub(super) sent_audio_ms: i64,
    /// Audio the vendor socket **accepted**, counted after the flush that
    /// carried it returned Ok (`live_transcript_buffer.rs:77-88`). This is the
    /// wire clock, and the only number in this struct that can say the bytes
    /// left the machine.
    ///
    /// `None` means no uplink reported one, which is not the same as zero: only
    /// `soniox.rs:824` (direct) and `relay.rs:657` (managed) record it.
    /// Speechmatics and ElevenLabs never populate it, so a leg on those vendors
    /// has the tap clock and nothing better.
    pub(super) uplink_wire_audio_ms: Option<i64>,
    /// Audio the send loop could not hand to the vendor in time. Printed on
    /// every leg because `sent_audio_ms` says nothing about it, and a leg that
    /// lost a third of its audio measured a third less than it claims.
    pub(super) dropped_audio_ms: i64,
    /// Whether the embedding worker thread started and whether it actually
    /// loaded the ONNX model (`embedding_worker.rs:533`, `:556`).
    ///
    /// `worker_loop` acquires the model at startup and, when the download or the
    /// load fails, logs a warning and **returns** — the session then runs with
    /// no acoustic speaker evidence at all. Every speaker gate in these legs
    /// reads zero in that state and passes vacuously, so these two flags are
    /// what separates "the engine invented nobody" from "there was no engine".
    pub(super) worker_started: bool,
    pub(super) embedder_loaded: bool,
    /// Whether [`settle_acoustic`] drained the pipeline within its timeout. When
    /// false every speaker number below is a lower bound.
    pub(super) acoustic_settled: bool,
    /// Wall clock from the first sample entering the ring to the streamer having
    /// stopped, sampled by the caller.
    ///
    /// **Not first-row latency.** It measures no row's arrival, so no reading of
    /// it can be reported as one; per-row arrival and naming times come from
    /// `LUMEN_LIVE_TEXT_OUT` (LUM-0309) or the meeting legs' evidence capture, and
    /// the direct protocol probe measures vendor partial/final timing. It is here because a
    /// session that ended far short of the audio it fed is otherwise invisible.
    /// Sampled by the caller so that the acoustic drain and the error-settle
    /// wait — harness bookkeeping — stay outside the reported duration.
    pub(super) session_elapsed: Duration,
}

/// Read what the product would have shown.
///
/// `session_elapsed` and `acoustic_settled` are passed in rather than measured
/// here: the caller is the only one that knows when the session stopped and
/// whether the drain it ran came back clean, and everything between that moment
/// and this call — the acoustic drain, the error-settle wait — is harness
/// bookkeeping that has no business inside a reported duration.
pub(super) fn observe(
    live_buffer: &Arc<LiveTranscriptBuffer>,
    session_elapsed: Duration,
    acoustic_settled: bool,
) -> SessionOutcome {
    let acoustic = live_buffer.acoustic_diagnostics();
    let evidence = live_buffer.stream_evidence_snapshot();
    let segments = live_buffer.snapshot_segments();
    // LUM-0309: each row's words, span, arrival and naming time, so a vendor setting that
    // finishes lines sooner can be scored for speed and word errors. Only when asked.
    if let Ok(path) = std::env::var("LUMEN_LIVE_TEXT_OUT") {
        let rows: Vec<Value> = segments
            .iter()
            .map(|row| {
                serde_json::json!({
                    "start_ms": row.start_ms,
                    "end_ms": row.end_ms,
                    "text": row.text,
                    "created_at": row.created_at,
                    "speaker_updated_at": row.speaker_updated_at,
                    "named": row.speaker_id.is_some(),
                })
            })
            .collect();
        std::fs::write(&path, serde_json::to_vec(&rows).expect("rows as JSON"))
            .expect("write LUMEN_LIVE_TEXT_OUT");
    }
    let speakers = live_buffer.snapshot_speakers_for_ui();
    let durable_speakers = speakers
        .iter()
        .filter(|speaker| speaker.match_source != "provisional")
        .count();
    let unattributed_rows = segments
        .iter()
        .filter(|row| row.speaker_id.is_none())
        .count();
    SessionOutcome {
        engine_speakers: live_buffer.snapshot_speakers().len(),
        sent_audio_ms: evidence.sent_audio_ms.unwrap_or(0),
        uplink_wire_audio_ms: evidence.uplink_wire_audio_ms,
        dropped_audio_ms: evidence.dropped_audio_ms,
        worker_started: acoustic.worker_started,
        embedder_loaded: acoustic.embedder_loaded,
        acoustic_settled,
        rows: segments.len(),
        // Row count alone cannot show whether the tail of a session survived:
        // vendors segment at very different granularities, and losing the last
        // seconds of speech can leave the count unchanged (LUM-0201). Characters
        // are what the user actually loses.
        characters: segments.iter().map(|row| row.text.chars().count()).sum(),
        unattributed_rows,
        durable_speakers,
        session_elapsed,
    }
}

/// The numbers, then the evidence that they mean anything.
///
/// The second line is not decoration. `engine_speakers=0` reads identically on a
/// machine whose embedding model never loaded and on a machine whose engine
/// correctly declined to invent anyone; `sent_audio_ms=30000` reads identically
/// on a socket that accepted every byte and on one that refused them all. The
/// flags and the wire clock are what separate those pairs, so they are printed
/// beside every leg's numbers whether the leg gates on them or not.
pub(super) fn report(vendor: &str, outcome: &SessionOutcome, truth_speakers: usize) {
    println!(
        "[live {vendor}] rows={} characters={} unattributed={} durable_speakers={}/{} \
         engine_speakers={} sent_audio_ms={} session_elapsed={:?}",
        outcome.rows,
        outcome.characters,
        outcome.unattributed_rows,
        outcome.durable_speakers,
        truth_speakers,
        outcome.engine_speakers,
        outcome.sent_audio_ms,
        outcome.session_elapsed,
    );
    println!(
        "[live-evidence {vendor}] worker_started={} embedder_loaded={} acoustic_settled={} \
         uplink_wire_audio_ms={} dropped_audio_ms={}",
        outcome.worker_started,
        outcome.embedder_loaded,
        outcome.acoustic_settled,
        // "not reported" and "zero" are different facts: Speechmatics and
        // ElevenLabs never record a wire clock, so printing 0 for them would
        // read as a delivery failure that did not happen.
        outcome
            .uplink_wire_audio_ms
            .map_or_else(|| "not-reported".to_string(), |ms| ms.to_string()),
        outcome.dropped_audio_ms,
    );
}

/// The two facts that decide whether a leg's speaker numbers mean anything at
/// all. Every leg in both files calls this, before reading any gate.
///
/// * **The acoustic engine was alive.** `worker_loop` acquires the ONNX model at
///   startup and, if the download or the load fails, logs a warning and returns
///   (`embedding_worker.rs:536-554`). On a fresh machine, on a metered network,
///   or on any run where that download times out, the session then holds no
///   embedder — `engine_speakers` is 0 and `durable_speakers` is 0, every gate
///   in these legs passes, and nine paid sessions certify nothing. The warning
///   goes to a `log` facade that has no sink in a test binary, so nothing else
///   would ever mention it.
/// * **The pipeline settled.** An unsettled drain leaves the same numbers as a
///   lower bound, and every gate here passes more easily on a lower bound.
///
/// `worker_started` is printed but not asserted: `embedder_loaded` implies it
/// (the flag is set later in the same function), so asserting both would only
/// duplicate the failure. It is on the line because a `worker_started=false`
/// beside `embedder_loaded=false` says the thread never spawned, which is a
/// different repair from a model that failed to download.
pub(super) fn assert_acoustic_engine_was_alive(label: &str, outcome: &SessionOutcome) {
    assert!(
        outcome.acoustic_settled,
        "{label}: the acoustic pipeline did not settle within {ACOUSTIC_DRAIN_TIMEOUT:?}, so every \
         speaker number this leg reports is a lower bound and each of its gates passes more easily \
         on one — this leg measured nothing"
    );
    assert!(
        outcome.embedder_loaded,
        "{label}: the embedding model never loaded (worker_started={}), so the local acoustic \
         engine could not originate a speaker however it behaved. engine_speakers={} and \
         durable_speakers={} are properties of a missing model, not of the product — check the \
         model download in ~/.lumen/models before reading anything else in this run",
        outcome.worker_started, outcome.engine_speakers, outcome.durable_speakers,
    );
}

/// Nothing in this crate installs a logger for tests, and the adapters log
/// their diagnostics through `log::info!` — so in this lane those lines were
/// silently dropped, including the LUM-0227 token whitespace shape answer a
/// live Soniox leg exists to read. Install a plain stderr logger once per
/// process; another test's logger (e.g. the capturing one in `ipc::recording`)
/// winning the race is fine, it captures the same lines.
fn install_leg_logger() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        struct StderrLogger;
        impl log::Log for StderrLogger {
            fn enabled(&self, metadata: &log::Metadata) -> bool {
                metadata.level() <= log::Level::Info
            }
            fn log(&self, record: &log::Record) {
                if self.enabled(record.metadata()) {
                    eprintln!("{}: {}", record.level(), record.args());
                }
            }
            fn flush(&self) {}
        }
        let _ = log::set_boxed_logger(Box::new(StderrLogger));
        log::set_max_level(log::LevelFilter::Info);
    });
}

/// Which vendor a shared leg should open. LUM-0286.
pub(super) enum VendorStart {
    Soniox,
    Speechmatics,
    ElevenLabs,
}

/// Stream `pcm` to a real vendor and hand back the buffer holding the rows it
/// emitted (LUM-0286).
///
/// The existing legs in this module and in `live_vendor_conditions` each build
/// their own scaffold and then summarise into `SessionOutcome`, which is the
/// right shape for the absence-gates they assert. Row-anchored attribution
/// needs the rows themselves — their bounds are its whole input — so this
/// returns the buffer rather than a summary.
///
/// The acoustic pipeline is drained before returning. A leg that read the rows
/// while the embedder was still behind would be measuring a race.
pub(super) fn run_vendor_for_row_attribution(
    meeting: &str,
    api_key: String,
    pcm: &[i16],
    vendor: VendorStart,
) -> Arc<LiveTranscriptBuffer> {
    let (ring, live_buffer, db) = session_scaffold(meeting);
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    let started = match vendor {
        VendorStart::Soniox => handle.start_soniox(
            app.handle().clone(),
            meeting.to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            uplink(),
            None,
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        ),
        // Each vendor's own start signature, copied from the existing legs in
        // `live_vendor_conditions` rather than re-derived: the tuning arguments
        // in the middle of the Speechmatics call are the shipped defaults, and
        // a leg that quietly passed different ones would be measuring a
        // configuration nobody runs.
        VendorStart::Speechmatics => handle.start_speechmatics(
            app.handle().clone(),
            meeting.to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            String::new(),
            "enhanced".to_string(),
            0.7,
            "speed".to_string(),
            0.5,
            8,
            uplink(),
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        ),
        VendorStart::ElevenLabs => handle.start_elevenlabs(
            app.handle().clone(),
            meeting.to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            super::elevenlabs::ElevenLabsAuth::ApiKey(api_key),
            None,
            uplink(),
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        ),
    };
    started.expect("vendor streamer started");
    feed_realtime(&ring, pcm);
    handle.stop_and_join();
    if !settle_acoustic(&live_buffer) {
        // Said out loud rather than swallowed: rows read while the embedder is
        // still behind are a race, and a leg that scored them would be
        // measuring timing rather than attribution.
        println!(
            "[row-attribution] acoustic pipeline did not settle — rows below are a lower bound"
        );
    }
    live_buffer
}

pub(super) fn session_scaffold(
    meeting: &str,
) -> (
    Arc<AudioRingBuffer>,
    Arc<LiveTranscriptBuffer>,
    Arc<DbHandle>,
) {
    session_scaffold_with_mode(meeting, true)
}

fn session_scaffold_with_mode(
    meeting: &str,
    local_first: bool,
) -> (
    Arc<AudioRingBuffer>,
    Arc<LiveTranscriptBuffer>,
    Arc<DbHandle>,
) {
    install_leg_logger();
    let ring = Arc::new(AudioRingBuffer::new());
    // `LUMEN_ACOUSTIC_MATCH_THRESHOLD` reaches a real recording through
    // `audio::mod`, which these legs bypass — so the harness could not measure
    // the one number it was being used to argue about. Every published claim
    // about a threshold came from the offline sweep, which has no promotion or
    // durability gate, and the live path's asymmetry between merging (visible:
    // "15 readers became 13") and over-splitting (assumed hidden, actually
    // rendered as "Unknown speaker" rows) is exactly what made 0.55 look safe.
    // Same variable, same precedence, so a leg can be re-run at any candidate.
    let live_buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        meeting.into(),
        std::env::var("LUMEN_ACOUSTIC_MATCH_THRESHOLD")
            .ok()
            .and_then(|raw| raw.trim().parse::<f32>().ok())
            .unwrap_or(crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH),
        crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
    live_buffer.set_local_first(local_first);
    let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
        RATE,
        (SESSION_SECONDS * 2) as u32,
    ));
    ring.set_turn_tap(Arc::clone(&tap));
    live_buffer.attach_turn_tap(Arc::clone(&tap));
    // The same steps `audio::mod` performs when a real recording starts.
    // Without them the acoustic engine never runs and every row comes back
    // unattributed — which looks exactly like a catastrophic product defect and
    // is really a harness that forgot to start the worker.
    let embedding_sender = crate::speaker_engine::embedding_worker::spawn_embedding_worker(
        Arc::downgrade(&live_buffer),
        Arc::clone(&tap),
    );
    live_buffer.attach_embedding_pipeline(embedding_sender);
    crate::speaker_engine::embedding_worker::spawn_local_context_scheduler(
        Arc::downgrade(&live_buffer),
        Arc::clone(&tap),
    );
    // And the third, since live row attribution: in local-first mode these
    // legs run the live row attributor, which owns row speakers as in a real
    // recording (`LUMEN_LIVE_ROW_ATTRIBUTION=0` measures the grid writers
    // instead). The model is loaded here, before any audio, so the first
    // final is already the attributor's; a recording loads it on the
    // attributor's own thread instead.
    if local_first && crate::speaker_engine::live_rows::runtime::enabled() {
        let embedder = crate::speaker_engine::embedder::ensure_embedding_model_available()
            .and_then(|path| crate::speaker_engine::embedder::SpeakerEmbedder::load(&path))
            .expect("live row attributor needs the embedding model");
        assert!(
            crate::speaker_engine::live_rows::runtime::spawn_with_embedder(
                &live_buffer,
                tap,
                embedder
            ),
            "live row attributor did not start"
        );
    }
    let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
    (ring, live_buffer, db)
}

// ---------------------------------------------------------------------------
// Offline guards for the harness itself — cheap, non-ignored, no vendor.
//
// Every value below is synthetic. A real key is never written to a temp file,
// never printed, and never asserted against.
// ---------------------------------------------------------------------------

/// A synthetic dotenv file that removes itself, readable only by its owner.
///
/// Two properties, and neither is about today's contents — every value written
/// here is synthetic and no real key is ever put in one. This is the helper the
/// next person reaches for when a dotenv case needs covering, and that case may
/// not be synthetic:
///
/// * **0600.** `fs::write` creates at the process umask (0644 on a normal box)
///   in a directory that is world-traversable on Linux, so the file is readable
///   by every account on the machine for as long as it exists.
/// * **Cleanup on the failure path.** Removal in `Drop` runs when an assertion
///   panics, which is precisely the run that used to leave the file behind.
struct SyntheticDotenv {
    path: PathBuf,
}

impl SyntheticDotenv {
    fn path(&self) -> &PathBuf {
        &self.path
    }
}

impl Drop for SyntheticDotenv {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn write_dotenv(body: &str) -> SyntheticDotenv {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!("lumen-dotenv-{}.env", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Set at creation, not after: a chmod afterwards leaves a window in
        // which the file exists at the umask and already holds its contents.
        options.mode(0o600);
    }
    let mut file = options.open(&path).expect("create synthetic dotenv");
    file.write_all(body.as_bytes())
        .expect("write synthetic dotenv");
    SyntheticDotenv { path }
}

#[test]
fn fixture_is_exactly_as_long_as_the_session_claims_to_be() {
    let (pcm, truth_speakers) = fixture();
    assert_eq!(
        pcm.len(),
        SESSION_SECONDS * RATE as usize,
        "SESSION_SECONDS must describe the audio the legs that stream fixture() actually get — \
         the two paused-fixture row-sequence legs (LUM-0234) intentionally stream longer audio"
    );
    assert_eq!(truth_speakers, 4);
}

#[test]
#[should_panic(expected = "a session cannot be longer than its recording")]
fn asking_for_more_audio_than_the_fixture_holds_is_a_failure_not_a_short_session() {
    let _ = fixture_seconds(SESSION_SECONDS + 1);
}

#[test]
fn truth_speakers_counts_only_the_readers_a_slice_actually_contains() {
    // The readers are 8.000 s each and concatenated, so a 20 s slice ends inside
    // the third and the fourth reader is simply not in the audio. Reporting 4
    // there would hand `durable_speakers <= truth_speakers` a ceiling one
    // participant above the truth, which is the shape of the defect that gate
    // exists to catch.
    assert_eq!(fixture_seconds(8).1, 1);
    assert_eq!(fixture_seconds(20).1, 3);
    assert_eq!(fixture_seconds(24).1, 3, "reader four starts at 24.0s");
    assert_eq!(fixture_seconds(25).1, 4);
    assert_eq!(fixture_seconds(SESSION_SECONDS).1, 4);
}

/// Environment stub for [`resolve_vendor_key`]: `Some("")` is a variable that is
/// set and empty, `None` is one that is not set at all. The distinction is the
/// whole spend rule, and `std::env` cannot express it in a test without mutating
/// state every other test in this binary shares.
fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    move |wanted| {
        pairs
            .iter()
            .find(|(key, _)| key == wanted)
            .map(|(_, value)| value.clone())
    }
}

#[test]
fn an_empty_vendor_variable_disables_the_vendor_and_the_file_is_not_consulted() {
    // `LUMEN_SONIOX_API_KEY= cargo test … -- --ignored` is how one vendor is
    // deselected. Falling through to a populated .env would bill the owner for
    // the one leg they explicitly turned off.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-from-file\n");
    let resolved = resolve_vendor_key(
        env_of(&[("LUMEN_TEST_KEY", ""), (SPEND_OPT_IN, "1")]),
        std::slice::from_ref(dotenv.path()),
        "LUMEN_TEST_KEY",
    );
    assert_eq!(
        resolved, None,
        "an empty vendor variable means off, whatever the file holds"
    );
}

#[test]
fn without_the_spend_opt_in_the_dotenv_files_are_never_read() {
    // Every populated dev tree has these files. Their presence is not consent to
    // spend, so a bare `cargo test -- --ignored` must find no key.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-from-file\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        ),
        None,
        "the file must not be read without {SPEND_OPT_IN}=1"
    );
    assert_eq!(
        resolve_vendor_key(
            env_of(&[(SPEND_OPT_IN, "1")]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        )
        .as_deref(),
        Some("synthetic-from-file"),
        "with the opt-in, the same file is the fallback it exists to be"
    );
}

#[test]
fn an_exported_key_still_needs_the_spend_opt_in() {
    // The gap this closes: a key exported for some other reason — a probe, an
    // earlier session, a shell rc — used to be sufficient on its own, so a bare
    // `cargo test -- --ignored` billed every leg with no statement of intent
    // anywhere. Delete the opt-in check and this is the assertion that fails.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-from-file\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[("LUMEN_TEST_KEY", "synthetic-from-env")]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        ),
        None,
        "an exported key without {SPEND_OPT_IN}=1 must not start a paid session"
    );
    assert_eq!(
        resolve_vendor_key(
            env_of(&[
                ("LUMEN_TEST_KEY", "synthetic-from-env"),
                (SPEND_OPT_IN, "1")
            ]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        )
        .as_deref(),
        Some("synthetic-from-env"),
        "with both switches thrown, the exported key is the one used"
    );
}

#[test]
fn a_later_dotenv_file_overrides_an_earlier_one() {
    // The shell loader's order, and the one an operator expects when the desktop
    // .env is there to override the repo root's.
    let earlier = write_dotenv("LUMEN_TEST_KEY=synthetic-root\n");
    let later = write_dotenv("LUMEN_TEST_KEY=synthetic-desktop\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[(SPEND_OPT_IN, "1")]),
            &[earlier.path().clone(), later.path().clone()],
            "LUMEN_TEST_KEY"
        )
        .as_deref(),
        Some("synthetic-desktop"),
    );
    // And a blanked assignment in the later file disables the key rather than
    // resurrecting the earlier file's value.
    let blanked = write_dotenv("LUMEN_TEST_KEY=\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[(SPEND_OPT_IN, "1")]),
            &[earlier.path().clone(), blanked.path().clone()],
            "LUMEN_TEST_KEY"
        ),
        None,
    );
}

#[test]
fn a_non_empty_environment_value_wins_over_the_files() {
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-from-file\n");
    assert_eq!(
        resolve_vendor_key(
            env_of(&[
                ("LUMEN_TEST_KEY", "synthetic-from-env"),
                (SPEND_OPT_IN, "1")
            ]),
            std::slice::from_ref(dotenv.path()),
            "LUMEN_TEST_KEY"
        )
        .as_deref(),
        Some("synthetic-from-env"),
        "the operator speaking directly outranks a file"
    );
}

#[test]
fn dotenv_reader_accepts_export_and_strips_one_quote_pair() {
    let dotenv = write_dotenv(concat!(
        "# a comment mentioning LUMEN_TEST_KEY=not-this\n",
        "LUMEN_TEST_KEY_SUFFIX=wrong-key\n",
        "PREFIX_LUMEN_TEST_KEY=wrong-key\n",
        "export LUMEN_TEST_KEY=\"synthetic-value\"\n",
    ));
    assert_eq!(
        dotenv_value(dotenv.path(), "LUMEN_TEST_KEY").as_deref(),
        Some("synthetic-value"),
        "`export KEY=` and one quote pair are what the shell loader accepts"
    );
}

#[test]
fn dotenv_reader_keeps_a_value_that_ends_in_a_quote() {
    // `trim_matches(['"', '\''])` ate every quote at both ends, silently
    // truncating any secret whose own last character is a quote.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=\"'synthetic'\"\n");
    assert_eq!(
        dotenv_value(dotenv.path(), "LUMEN_TEST_KEY").as_deref(),
        Some("'synthetic'"),
        "exactly one pair comes off, as in scripts/lib/load-dotenv.sh"
    );
}

#[test]
fn dotenv_reader_honours_a_blanked_last_assignment() {
    // Blanking the last line is how an operator disables a key. Resurrecting the
    // earlier line would authenticate with a value the operator just revoked.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-old\nLUMEN_TEST_KEY=\n");
    assert_eq!(
        dotenv_value(dotenv.path(), "LUMEN_TEST_KEY").as_deref(),
        Some(""),
        "the last assignment wins even when it is empty"
    );
}

#[test]
fn dotenv_reader_returns_none_for_an_absent_key_or_file() {
    let dotenv = write_dotenv("OTHER_KEY=synthetic-value\n");
    let path = dotenv.path().clone();
    assert_eq!(dotenv_value(&path, "LUMEN_TEST_KEY"), None);
    drop(dotenv);
    assert_eq!(dotenv_value(&path, "LUMEN_TEST_KEY"), None);
}

#[test]
fn a_synthetic_dotenv_is_owner_only_and_does_not_outlive_a_failing_test() {
    // The file is a stand-in for one holding a real key: readable by every
    // account on the box until it is removed, and removed only if the test that
    // wrote it reached its last line.
    let dotenv = write_dotenv("LUMEN_TEST_KEY=synthetic-value\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dotenv.path())
            .expect("stat synthetic dotenv")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o600,
            "a synthetic dotenv must not be group- or world-readable, got {mode:o}"
        );
    }
    drop(dotenv);

    // The leak is a *failing* test, not a passing one: cleanup that sits after
    // the assertions never runs on the path that matters.
    let mut probe: Option<PathBuf> = None;
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let guard = write_dotenv("LUMEN_TEST_KEY=synthetic-value\n");
        probe = Some(guard.path().clone());
        assert!(guard.path().exists(), "the probe file was never written");
        panic!("synthetic failure while a dotenv is on disk");
    }));
    assert!(unwound.is_err(), "the probe was supposed to panic");
    let probe = probe.expect("the probe wrote a file before panicking");
    assert!(
        !probe.exists(),
        "a panicking test left a dotenv behind: {}",
        probe.display()
    );
}

#[test]
fn the_missing_key_panic_names_the_opt_in_value_it_saw() {
    // `=true` is the plausible wrong value: it disables every source while
    // reading, to whoever typed it, like it enabled them.
    let truthy = missing_key_message("LUMEN_TEST_KEY", Some("true"));
    assert!(
        truthy.contains("\"true\"") && truthy.contains("no source was consulted"),
        "the panic must name the value it saw and say nothing was read: {truthy}"
    );
    let unset = missing_key_message("LUMEN_TEST_KEY", None);
    assert!(
        unset.contains("is unset") && unset.contains("no source was consulted"),
        "an unset opt-in is a different repair from a wrong one: {unset}"
    );
    let enabled = missing_key_message("LUMEN_TEST_KEY", Some("1"));
    assert!(
        enabled.contains("neither held a value"),
        "with the opt-in on, the files were read and the key is genuinely absent: {enabled}"
    );
    // The value is quoted back, so a key must never be passed as one.
    assert!(enabled.contains("LUMEN_TEST_KEY"));
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LiveRelayTicket {
    ticket: String,
    wss_url: String,
    vendor: String,
    speaker_identity_source: String,
}

fn read_live_relay_ticket(path: &Path, mode: &str) -> Result<LiveRelayTicket, &'static str> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| "relay ticket file unavailable")?;
    if !metadata.file_type().is_file() || metadata.len() > 16_384 {
        return Err("relay ticket must be a bounded regular file");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o777 != 0o600 {
            return Err("relay ticket file requires mode 0600");
        }
    }
    let bytes = std::fs::read(path).map_err(|_| "relay ticket file unreadable")?;
    let ticket: LiveRelayTicket =
        serde_json::from_slice(&bytes).map_err(|_| "relay ticket shape invalid")?;
    let url = reqwest::Url::parse(&ticket.wss_url).map_err(|_| "relay URL invalid")?;
    let loopback = url
        .host_str()
        .and_then(|host| {
            host.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .ok()
        })
        .is_some_and(|ip| ip.is_loopback());
    if !loopback
        || !matches!(url.scheme(), "ws" | "wss")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "headless relay ticket requires a local relay URL without embedded credentials",
        );
    }
    if ticket.vendor != "assemblyai"
        || ticket.speaker_identity_source != mode
        || ticket.ticket.is_empty()
        || ticket.ticket.len() > 8192
    {
        return Err("relay ticket provider, mode or token invalid");
    }
    Ok(ticket)
}

#[test]
fn live_relay_ticket_validates_file_provider_mode_and_redacts_errors() {
    let body = serde_json::json!({"ticket":"synthetic-only", "wssUrl":"ws://127.0.0.1:8790/live-relay",
        "vendor":"assemblyai", "speakerIdentitySource":"local"});
    let file = write_dotenv(&body.to_string());
    assert!(read_live_relay_ticket(file.path(), "local").is_ok());
    assert!(read_live_relay_ticket(file.path(), "vendor").is_err());
    let remote = write_dotenv(&body.to_string().replace("127.0.0.1", "example.com"));
    assert!(read_live_relay_ticket(remote.path(), "local").is_err());
    let malformed = write_dotenv("synthetic-secret-invalid-json");
    assert_eq!(
        read_live_relay_ticket(malformed.path(), "local").err(),
        Some("relay ticket shape invalid")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            read_live_relay_ticket(file.path(), "local").err(),
            Some("relay ticket file requires mode 0600")
        );
    }
}

fn assemblyai_relay_session(local_first: bool) {
    assert_eq!(
        std::env::var(SPEND_OPT_IN).as_deref(),
        Ok("1"),
        "live relay requires explicit spend opt-in"
    );
    let mode = if local_first { "local" } else { "vendor" };
    let name = format!("assemblyai-relay-{mode}");
    let (pcm, truth_speakers) = fixture();
    assert!(pcm.iter().any(|sample| *sample != 0), "fixture is silent");
    let (ring, live_buffer, db) = session_scaffold_with_mode(&name, local_first);
    let ticket_path =
        std::env::var_os("LUMEN_LIVE_RELAY_TICKET_FILE").expect("set LUMEN_LIVE_RELAY_TICKET_FILE");
    let ticket = read_live_relay_ticket(Path::new(&ticket_path), mode)
        .unwrap_or_else(|reason| panic!("{reason}"));
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_relay(
            app.handle().clone(),
            name.clone(),
            Arc::clone(&ring),
            RATE,
            ticket.wss_url,
            ticket.ticket,
            ticket.vendor,
            uplink(),
            db,
            Some(Arc::clone(&live_buffer)),
        )
        .expect("relay streamer started");
    let mut frames = Vec::new();
    let mut speaker_frames = Vec::new();
    let started = Instant::now();
    feed_realtime_observed(&ring, &pcm, |_| {
        frames.push(live_buffer.snapshot_segments());
        speaker_frames.push(live_buffer.snapshot_speakers_for_ui());
    });
    let before_stop_diagnostic = live_buffer.late_boundary_diagnostic_for_test();
    handle.stop_and_join();
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(&live_buffer);
    frames.push(live_buffer.snapshot_segments());
    speaker_frames.push(live_buffer.snapshot_speakers_for_ui());
    let outcome = observe(&live_buffer, session_elapsed, acoustic_settled);
    let evidence = live_buffer.stream_evidence_snapshot();
    let terminal_diagnostic = live_buffer.late_boundary_diagnostic_for_test();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.qa-fixtures/live-sequence");
    let generation = uuid::Uuid::new_v4().simple().to_string();
    let path = dir.join(format!("{name}-{generation}.json"));
    let capture = serde_json::json!({"schemaVersion":2,"lane":"headless_native_core", "vendor":"assemblyai",
        "speakerIdentitySource":mode, "fixture":"librispeech-baseline-32s", "sampleRate":RATE,
        "samples":pcm.len(), "truthSpeakers":truth_speakers, "frames":frames, "speakerFrames":speaker_frames,
        "completionState":evidence.completion_state,"sentAudioMs":outcome.sent_audio_ms,
        "wireAudioMs":outcome.uplink_wire_audio_ms,"droppedAudioMs":outcome.dropped_audio_ms,
        "embedderLoaded":outcome.embedder_loaded,"acousticSettled":outcome.acoustic_settled,
        "beforeStopBoundaryDiagnostic":before_stop_diagnostic,"terminalBoundaryDiagnostic":terminal_diagnostic});
    write_private_new(&path, &serde_json::to_vec(&capture).unwrap())
        .expect("write synthetic relay capture");
    println!(
        "[live {name}] headless native core capture {}",
        path.display()
    );
    report(&name, &outcome, truth_speakers);
    assert_acoustic_engine_was_alive(&name, &outcome);
    assert!(outcome.sent_audio_ms > 0 && outcome.uplink_wire_audio_ms.is_some_and(|ms| ms > 0));
    assert!(
        outcome.rows > 0 && outcome.characters > 0,
        "relay produced no text"
    );
    assert_eq!(
        evidence.completion_state, "complete",
        "relay did not finish cleanly"
    );
    assert_eq!(outcome.dropped_audio_ms, 0, "relay shed fixture audio");
    // A fresh socket must start without alias bindings from the measured one.
    // This checks identity isolation only; it makes no claim about DER or WER.
    let next_epoch = live_buffer.begin_vendor_epoch("assemblyai");
    for first in b'A'..=b'Z' {
        let labels = std::iter::once(char::from(first).to_string()).chain(
            (b'A'..=b'Z').map(|second| format!("{}{}", char::from(first), char::from(second))),
        );
        for label in labels {
            let alias =
                LiveTranscriptBuffer::vendor_identity_label(Some(&next_epoch), Some(&label))
                    .unwrap();
            assert!(
                live_buffer.speaker_id_by_label(&alias).is_none(),
                "fresh epoch reused a provider identity"
            );
        }
    }
}

#[test]
#[ignore = "real AssemblyAI relay local mode — requires spend opt-in and a fresh 0600 ticket file"]
fn assemblyai_relay_live_session_local() {
    assemblyai_relay_session(true);
}

#[test]
#[ignore = "real AssemblyAI relay vendor mode — requires spend opt-in and a fresh 0600 ticket file"]
fn assemblyai_relay_live_session_vendor() {
    assemblyai_relay_session(false);
}

#[test]
#[ignore = "real Soniox session — set LUMEN_SONIOX_API_KEY and run with --ignored"]
fn soniox_live_session() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-soniox");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_soniox(
            app.handle().clone(),
            "live-soniox".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            uplink(),
            soniox_endpointing_for_leg(),
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("soniox streamer started");

    if let Ok(path) = std::env::var("LUMEN_LIVE_TEXT_OUT") {
        // LUM-0309: when the audio started, on the rows' own clock, so each row's
        // arrival and naming can be measured against the end of its words.
        std::fs::write(format!("{path}.start"), crate::db::now_ms().to_string())
            .expect("write the feed start");
    }
    let started = Instant::now();
    feed_realtime(&ring, &pcm);
    handle.stop_and_join();
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(&live_buffer);

    let outcome = observe(&live_buffer, session_elapsed, acoustic_settled);
    report("soniox", &outcome, truth_speakers);
    assert_acoustic_engine_was_alive("soniox", &outcome);
    assert!(
        outcome.rows > 0,
        "Soniox produced no transcript rows at all"
    );
}

#[test]
#[ignore = "real Speechmatics session — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
fn speechmatics_live_session() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-speechmatics");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_speechmatics(
            app.handle().clone(),
            "live-speechmatics".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            String::new(),
            "enhanced".to_string(),
            0.7,
            "speed".to_string(),
            0.5,
            8,
            uplink(),
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("speechmatics streamer started");

    let started = Instant::now();
    feed_realtime(&ring, &pcm);
    handle.stop_and_join();
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(&live_buffer);

    let outcome = observe(&live_buffer, session_elapsed, acoustic_settled);
    report("speechmatics", &outcome, truth_speakers);
    assert_acoustic_engine_was_alive("speechmatics", &outcome);
    assert!(
        outcome.rows > 0,
        "Speechmatics produced no transcript rows at all"
    );
}

#[test]
#[ignore = "real ElevenLabs session — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
fn elevenlabs_live_session() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-elevenlabs");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_elevenlabs(
            app.handle().clone(),
            "live-elevenlabs".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            super::elevenlabs::ElevenLabsAuth::ApiKey(api_key),
            None,
            uplink(),
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("elevenlabs streamer started");

    let started = Instant::now();
    feed_realtime(&ring, &pcm);
    handle.stop_and_join();
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(&live_buffer);

    let outcome = observe(&live_buffer, session_elapsed, acoustic_settled);
    report("elevenlabs", &outcome, truth_speakers);
    assert_acoustic_engine_was_alive("elevenlabs", &outcome);
    // Deliberately not asserted on row count: ElevenLabs commits on detected
    // pauses, and this fixture is near-continuous read speech, so an empty
    // transcript here is a property of the fixture as much as the vendor. The
    // number is the point; a false gate would not be.
}

/// LUM-0202, against real vendors rather than the simulator.
///
/// The defect is not visible in a session's final state. It is that words appear
/// under one speaker and then move to the line above once attribution resolves —
/// a property of the *sequence* of snapshots, which is why every green result
/// before this one failed to contradict the report.
///
/// **One leg per vendor, because "fixed on Speechmatics" is not "fixed".** The
/// three commit on unrelated rules — Speechmatics settles a final about 2 s
/// behind the audio, Soniox about 6 s, ElevenLabs only on a detected pause — so
/// even identical audio would produce three different row sequences and the
/// caption path meets a different problem in each. It is not identical audio
/// any more: Speechmatics stays on the continuous reader fixture (`fixture()`),
/// while Soniox and ElevenLabs stream [`paused_meeting_fixture`] (LUM-0234),
/// because on continuous audio neither could ever produce the post-draw
/// resolution [`assert_capture_can_answer_the_question`] requires — a fixture
/// change, not a change to what any leg asserts.
///
/// This records the row list every ~250 ms of a real session and writes it where
/// the frontend suite can replay it. Row *placement* is a frontend question and
/// `apps/desktop/src/lib/realVendorReflow.test.ts` answers it from these
/// captures; what is asserted here is what the Rust side can see without the
/// grouping rules.
fn run_row_sequence_leg(
    vendor: &str,
    fixture_id: &str,
    ring: &Arc<AudioRingBuffer>,
    pcm: &[i16],
    live_buffer: &Arc<LiveTranscriptBuffer>,
    handle: &Arc<super::TranscriptionHandle>,
    truth_speakers: usize,
) {
    // Each frame is the whole row list as the UI would poll it.
    let frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::TranscriptSegmentRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    // The roster AS IT WAS at each frame, not just at the end. Resolving a
    // caption label needs to know which clusters were promoted *then*: with only
    // the final roster, every frame gets labelled with end-of-meeting knowledge,
    // so a row that read "Unknown speaker" for ninety seconds scores clean. That
    // is the gap the owner's Soniox session found and this capture could not.
    let speaker_frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::SpeakerRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let capture = Arc::clone(&frames);
    let capture_speakers = Arc::clone(&speaker_frames);
    let buffer_for_capture = Arc::clone(live_buffer);
    let started = Instant::now();
    feed_realtime_observed(ring, pcm, move |_elapsed| {
        capture
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(buffer_for_capture.snapshot_segments());
        capture_speakers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(buffer_for_capture.snapshot_speakers_for_ui());
    });
    handle.stop_and_join();
    let session_elapsed = started.elapsed();
    let acoustic_settled = settle_acoustic(live_buffer);
    let mut frames = std::mem::take(&mut *frames.lock().unwrap_or_else(|error| error.into_inner()));
    frames.push(live_buffer.snapshot_segments());

    let outcome = observe(live_buffer, session_elapsed, acoustic_settled);
    report(vendor, &outcome, truth_speakers);
    // The same liveness proof every other leg takes before reading a gate. A
    // session whose embedder never loaded resolves no speaker at all, and a
    // capture holding no speaker resolution cannot contradict the report however
    // clean its replay looks.
    assert_acoustic_engine_was_alive(vendor, &outcome);

    let resolutions = count_speaker_changes(&frames);
    println!(
        "[live {vendor} sequence] frames={} final_rows={} speaker_resolutions={}",
        frames.len(),
        frames.last().map_or(0, Vec::len),
        resolutions,
    );

    // Written before the assertions on purpose: this is a paid session, and a
    // red leg is exactly when someone needs to look at what the vendor actually
    // sent.
    write_sequence_capture(vendor, fixture_id, &frames);
    assert_no_committed_row_was_rewritten(vendor, &frames, live_buffer);
    assert_capture_can_answer_the_question(vendor, &frames, resolutions);
}

/// Words remain permanent across ownership changes and proven lossless splits.
fn assert_no_committed_row_was_rewritten(
    vendor: &str,
    frames: &[Vec<crate::db::TranscriptSegmentRow>],
    buffer: &LiveTranscriptBuffer,
) {
    for pair in frames.windows(2) {
        for (index, before) in pair[0].iter().enumerate() {
            let Some(after) = pair[1].iter().find(|row| row.id == before.id) else {
                panic!(
                    "{vendor}: row {} disappeared from the transcript",
                    before.id
                );
            };
            assert!(
                before.text == after.text
                    || frame_preserves_split_words(
                        before,
                        &pair[0],
                        &pair[1],
                        buffer.has_lossless_boundary_receipt(before),
                    ),
                "{vendor}: row {index} ({}) had its words rewritten after commit",
                before.id
            );
        }
    }
}

fn frame_preserves_split_words(
    source: &crate::db::TranscriptSegmentRow,
    previous: &[crate::db::TranscriptSegmentRow],
    next: &[crate::db::TranscriptSegmentRow],
    has_receipt: bool,
) -> bool {
    if !has_receipt {
        return false;
    }
    let Some(first) = next.iter().position(|row| row.id == source.id) else {
        return false;
    };
    let Some(last) = next[first..]
        .iter()
        .position(|row| row.end_ms == source.end_ms)
    else {
        return false;
    };
    let children = &next[first..=first + last];
    if children.len() < 2
        || children[0].id != source.id
        || children[0].start_ms != source.start_ms
        || children.last().unwrap().end_ms != source.end_ms
    {
        return false;
    }
    let mut ids = std::collections::HashSet::new();
    for child in children {
        if child.end_ms <= child.start_ms
            || !ids.insert(child.id.as_str())
            || (child.id != source.id && previous.iter().any(|row| row.id == child.id))
        {
            return false;
        }
    }
    children
        .windows(2)
        .all(|pair| pair[0].end_ms == pair[1].start_ms)
        && children
            .iter()
            .map(|row| row.text.as_str())
            .collect::<String>()
            == source.text
}

/// A clean sequence proves nothing unless the sequence contains the events that
/// produce the reported defect: at least two rows for words to move between, and
/// at least one row whose speaker resolved after it was drawn.
///
/// Failing here is the honest reading of "this leg measured nothing". The
/// alternative — passing on a one-row capture — is a paid session that certifies
/// the fixture rather than the product, which is the failure this harness has
/// hit repeatedly.
fn assert_capture_can_answer_the_question(
    vendor: &str,
    frames: &[Vec<crate::db::TranscriptSegmentRow>],
    resolutions: usize,
) {
    let rows = frames.last().map_or(0, Vec::len);
    // LUM-0234: a vendor whose every row arrives with its speaker already
    // resolved has no later resolution to observe — nothing was ever pending,
    // so nothing could jump. Measured on the paused-meeting fixture, which was
    // built specifically to force late evidence, Soniox still resolves every
    // row at draw; failing a paid leg because attribution was too good is the
    // wrong signal. This stays a failure when any row was ever visible without
    // a speaker, because then the capture SHOULD contain its resolution.
    let ever_unattributed = frames.iter().flatten().any(|row| row.speaker_id.is_none());
    if resolutions == 0 && !ever_unattributed && rows > 1 {
        println!(
            "[live {vendor} sequence] no late attribution occurred, and none was needed: every one \
             of the {rows} row(s) was drawn with its speaker already resolved (LUM-0234)"
        );
        return;
    }
    assert!(
        rows > 1 && resolutions > 0,
        "{vendor}: the capture holds {rows} row(s) and {resolutions} speaker resolution(s), so it \
         cannot contain the reported jump and a clean replay of it would certify nothing. A vendor \
         that commits only on a detected pause produces exactly this on near-continuous read \
         speech — the fixture is the first suspect, not the caption path"
    );
}

#[cfg(test)]
fn sequence_row(id: &str, speaker: Option<&str>) -> crate::db::TranscriptSegmentRow {
    crate::db::TranscriptSegmentRow {
        presentation: None,
        id: id.to_string(),
        meeting_id: "m".to_string(),
        start_ms: 0,
        end_ms: 1000,
        text: "words".to_string(),
        language: None,
        confidence: None,
        speaker_id: speaker.map(str::to_string),
        turn_key: None,
        speaker_updated_at: None,
        speaker_update_reason: None,
        created_at: 0,
    }
}

#[test]
fn sequence_frames_accept_only_receipted_lossless_partitions() {
    let mut source = sequence_row("source", Some("a"));
    source.text = "Alpha bêta.".into();
    let previous = vec![source.clone()];
    let mut first = source.clone();
    first.end_ms = 400;
    first.text = "Alpha ".into();
    let mut second = sequence_row("child", Some("b"));
    second.start_ms = 400;
    second.text = "bêta.".into();
    let next = vec![first, second];
    assert!(frame_preserves_split_words(&source, &previous, &next, true));
    assert!(!frame_preserves_split_words(
        &source, &previous, &next, false
    ));

    let mut changed_words = next.clone();
    changed_words[1].text = "beta.".into();
    let mut gap = next.clone();
    gap[1].start_ms += 1;
    let mut wrong_bounds = next.clone();
    wrong_bounds[1].end_ms += 1;
    let mut wrong_parent = next.clone();
    wrong_parent[0].id = "replacement".into();
    let mut duplicate_ids = next.clone();
    duplicate_ids[1].id = source.id.clone();
    let mut reversed = next.clone();
    reversed.reverse();
    for invalid in [
        changed_words,
        gap,
        wrong_bounds,
        wrong_parent,
        duplicate_ids,
        reversed,
    ] {
        assert!(!frame_preserves_split_words(
            &source, &previous, &invalid, true
        ));
    }
    let mut borrowed_previous = previous.clone();
    borrowed_previous.push(next[1].clone());
    assert!(!frame_preserves_split_words(
        &source,
        &borrowed_previous,
        &next,
        true
    ));
}

#[test]
fn sequence_capture_checks_real_shared_splits_and_each_intermediate_frame() {
    use crate::db::TranscriptLexicalEvidenceJson;
    use crate::live_transcript_buffer::{LocalRangeEvidence, TurnEvidence};

    let buffer = LiveTranscriptBuffer::new("sequence-lossless".into());
    buffer.set_local_first(true);
    let evidence = TurnEvidence {
        epoch: buffer.begin_vendor_epoch("speechmatics"),
        provider_token: Some("speaker_1".into()),
        local_evidence: LocalRangeEvidence::None,
        continues_previous_word: false,
    };
    for (start, words) in [(0, ["Alpha", "bêta."]), (2_000, ["Gamma", "delta."])] {
        let lexical = words
            .iter()
            .enumerate()
            .map(|(i, word)| TranscriptLexicalEvidenceJson {
                text: (*word).into(),
                start_ms: start + i as i64 * 1_000,
                end_ms: start + (i as i64 + 1) * 1_000,
                score: Some(0.9),
            })
            .collect();
        buffer.push_final_segment_with_turn_evidence(
            start,
            start + 2_000,
            words.join(" "),
            None,
            None,
            Some("speaker_1"),
            lexical,
            Some(&evidence),
        );
    }
    let before = buffer.snapshot_segments();
    assert_eq!(before[0].turn_key, before[1].turn_key);
    for (axis, start, end) in [(0, 0, 1_000), (1, 1_000, 3_000), (2, 3_000, 4_000)] {
        let mut voice = vec![0.0; 256];
        voice[axis] = 1.0;
        let owner = if axis == 0 {
            buffer.assign_turn_acoustically(&voice)
        } else {
            buffer.originate_pending_voice(&voice)
        }
        .unwrap();
        buffer.record_local_speaker_segment(start, end, owner);
    }
    assert_eq!(buffer.repair_late_acoustic_boundaries().added_rows, 2);
    let after = buffer.snapshot_segments();
    assert_ne!(before[1].turn_key, after[2].turn_key);
    assert_no_committed_row_was_rewritten("synthetic", &[before.clone(), after.clone()], &buffer);

    let mut corrupted = after.clone();
    corrupted[1].text = "changed".into();
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert_no_committed_row_was_rewritten(
            "synthetic",
            &[before.clone(), corrupted, after.clone()],
            &buffer,
        );
    }))
    .is_err());
    let mut disappeared = after.clone();
    disappeared.remove(0);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert_no_committed_row_was_rewritten("synthetic", &[before, disappeared], &buffer);
    }))
    .is_err());
    assert_no_committed_row_was_rewritten("synthetic", &[after.clone(), after], &buffer);
}

#[test]
fn zero_resolutions_pass_only_when_no_row_was_ever_unattributed() {
    // The LUM-0234 exemption: everything resolved at draw is a loud pass...
    let all_resolved = vec![
        vec![sequence_row("a", Some("s1"))],
        vec![sequence_row("a", Some("s1")), sequence_row("b", Some("s2"))],
    ];
    assert_capture_can_answer_the_question("vendor", &all_resolved, 0);

    // ...but a row that was EVER visible without a speaker means the capture
    // should have contained its resolution, and zero resolutions stays red.
    let had_pending = vec![
        vec![sequence_row("a", None)],
        vec![sequence_row("a", None), sequence_row("b", Some("s2"))],
    ];
    let refused = std::panic::catch_unwind(|| {
        assert_capture_can_answer_the_question("vendor", &had_pending, 0)
    });
    assert!(
        refused.is_err(),
        "an ever-unattributed row with zero resolutions must still fail the leg"
    );

    // And a capture with real resolutions passes exactly as before.
    assert_capture_can_answer_the_question("vendor", &had_pending, 3);
}

/// How many rows changed speaker between consecutive frames — the event that
/// makes the reported jump possible at all. Zero would mean the capture cannot
/// answer the question, so the leg says so rather than passing quietly.
fn count_speaker_changes(frames: &[Vec<crate::db::TranscriptSegmentRow>]) -> usize {
    let mut changes = 0;
    for pair in frames.windows(2) {
        for before in &pair[0] {
            if let Some(after) = pair[1].iter().find(|row| row.id == before.id) {
                if before.speaker_id != after.speaker_id {
                    changes += 1;
                }
            }
        }
    }
    changes
}

/// Write the capture where the frontend suite can replay it, one file per
/// vendor. Ignored by git — it is evidence for one run, not a committed fixture.
fn write_sequence_capture(
    vendor: &str,
    fixture_id: &str,
    frames: &[Vec<crate::db::TranscriptSegmentRow>],
) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let dir = root.join(".qa-fixtures/live-sequence");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let json = serde_json::to_string(frames).unwrap_or_default();
    let path = dir.join(format!("{vendor}-rows.json"));
    if std::fs::write(&path, json).is_ok() {
        println!(
            "[live {vendor} sequence] capture written to {}",
            path.display()
        );
    }
    // Which fixture produced this capture decides what questions it can answer
    // (LUM-0234), and stdout is gone when the terminal is. A stale capture on
    // disk must carry its own provenance.
    let sidecar = dir.join(format!("{vendor}-rows.fixture.json"));
    let _ = std::fs::write(
        &sidecar,
        serde_json::json!({ "fixture": fixture_id }).to_string(),
    );
}

#[test]
#[ignore = "real Speechmatics session — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
fn speechmatics_row_sequence_never_rewrites_a_committed_row() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
    let (pcm, truth_speakers) = fixture();
    let (ring, live_buffer, db) = session_scaffold("live-speechmatics-sequence");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_speechmatics(
            app.handle().clone(),
            "live-speechmatics-sequence".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            String::new(),
            "enhanced".to_string(),
            0.7,
            "speed".to_string(),
            0.5,
            8,
            uplink(),
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("speechmatics streamer started");

    run_row_sequence_leg(
        "speechmatics",
        "four-reader-continuous-32s",
        &ring,
        &pcm,
        &live_buffer,
        &handle,
        truth_speakers,
    );
}

#[test]
#[ignore = "real Soniox session — set LUMEN_SONIOX_API_KEY and run with --ignored"]
fn soniox_row_sequence_never_rewrites_a_committed_row() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
    // LUM-0234: continuous audio (`fixture()`) always settles before draw on this
    // vendor, so no capture on it could ever contain a post-draw resolution. The
    // paused fixture makes real inter-turn silence the norm instead.
    let (pcm, truth_speakers) = paused_meeting_fixture();
    let (ring, live_buffer, db) = session_scaffold("live-soniox-sequence");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_soniox(
            app.handle().clone(),
            "live-soniox-sequence".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            uplink(),
            None,
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("soniox streamer started");

    run_row_sequence_leg(
        "soniox",
        PAUSED_MEETING_FIXTURE_ID,
        &ring,
        &pcm,
        &live_buffer,
        &handle,
        truth_speakers,
    );
}

#[test]
#[ignore = "real ElevenLabs session — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
fn elevenlabs_row_sequence_never_rewrites_a_committed_row() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
    // LUM-0234: ElevenLabs commits only on a detected pause, so the continuous
    // fixture (`fixture()`) starves this leg of rows. The paused fixture gives
    // it >= 27 pause-bounded turns to commit instead.
    let (pcm, truth_speakers) = paused_meeting_fixture();
    let (ring, live_buffer, db) = session_scaffold("live-elevenlabs-sequence");
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_elevenlabs(
            app.handle().clone(),
            "live-elevenlabs-sequence".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            super::elevenlabs::ElevenLabsAuth::ApiKey(api_key),
            None,
            uplink(),
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("elevenlabs streamer started");

    run_row_sequence_leg(
        "elevenlabs",
        PAUSED_MEETING_FIXTURE_ID,
        &ring,
        &pcm,
        &live_buffer,
        &handle,
        truth_speakers,
    );
}

/// The AMI meeting slice, and why the reader fixture cannot replace it.
///
/// `fixture()` concatenates four LibriSpeech readers end to end: one voice at a
/// time, long turns, a clean boundary between each. Every caption capture in
/// this run used it, and it is structurally incapable of showing what the owner
/// kept reporting — a speaker change mishandled, or an opening left
/// unattributed — because it barely has speaker changes and has no short turns
/// at all.
///
/// This slice has 36 segments across 4 speakers in 120 s: **23 speaker changes,
/// and 21 of the 36 turns under two seconds**. Attribution needs one to two
/// seconds of a new voice (LUM-0192), so most of these turns are shorter than
/// the engine's own latency. That is the shape LUM-0206 lives in.
///
/// Built by `scripts/speaker-harness.sh`, which downloads and cuts it. Absent
/// means "run the harness first", not "skip quietly".
pub(super) fn ami_meeting_fixture() -> (Vec<i16>, usize, MeetingFixtureAttestation) {
    let path = std::env::temp_dir()
        .join("lumen-speaker-harness")
        .join("ami-es2004a-720-840.wav");
    assert!(
        path.is_file(),
        "the registered AMI meeting slice is missing. Run `bash scripts/speaker-harness.sh` once to \
         build it — this leg deliberately refuses to fall back to the reader fixture, which cannot \
         show the defect it exists to measure."
    );
    let mut reader = hound::WavReader::open(&path).expect("open AMI fixture");
    let spec = reader.spec();
    let pcm: Vec<i16> = reader.samples::<i16>().map(|s| s.expect("pcm")).collect();
    let mut pcm_bytes = Vec::with_capacity(pcm.len() * 2);
    for sample in &pcm {
        pcm_bytes.extend_from_slice(&sample.to_le_bytes());
    }
    let digest = sha256_hex(&pcm_bytes);
    let attestation = attest_meeting_fixture(spec, pcm.len(), &digest).unwrap_or_else(|reason| {
        panic!("refusing to send an unattested meeting fixture: {reason}")
    });
    (pcm, 4, attestation)
}

/// LUM-0234: the naturally paused, late-entering-speaker meeting fixture that
/// lets the Soniox and ElevenLabs row-sequence legs contain the event
/// [`assert_capture_can_answer_the_question`] requires.
///
/// `fixture()` is 32 s of four LibriSpeech readers with no silence between
/// them. On that shape ElevenLabs (which commits a final only on a detected
/// pause) produces too few rows, and Soniox (which settles ~6 s behind
/// continuous audio) resolves every row's speaker before the row is ever
/// drawn — so neither vendor's row-sequence leg can ever observe a post-draw
/// resolution, whatever the product does. This fixture makes both events
/// certain by construction: 27 turns, each followed by >= 800 ms of real
/// silence (every gap clears both the VAD-commit floor and
/// `FINALIZE_ADJACENCY_GAP_MS`, so no row can inherit a speaker through the
/// stop-tail heal instead of earning one), with two speakers who first appear
/// as sub-embed-floor utterances 400 ms before a 4 s acoustic context
/// boundary and are not promotable for tens of seconds afterwards. Full
/// design and evidence:
/// `.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/findings/lum0234-fixtures.md`.
///
/// Built by `node scripts/transcription-qa/build-paused-meeting-fixture.mjs`,
/// which is deterministic and refuses to write unless every guarantee it makes
/// measures true in the produced audio. Absent means "run that build once",
/// not "fall back to the continuous fixture" — that fallback is exactly the
/// shape of the defect LUM-0234 exists to fix, so this function does not
/// attempt it.
///
/// Attested the same way as [`ami_meeting_fixture`]: the decoded PCM is
/// checksummed against the registry
/// (`docs/project/testing/labelled-audio-fixture-registry.md`) before a single
/// byte reaches a vendor, so a drifted or hand-edited fixture panics here
/// rather than spending money on a session that would certify nothing.
fn paused_meeting_fixture() -> (Vec<i16>, usize) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.qa-fixtures/generated/paused-meeting-late-entry-v1.wav");
    assert!(
        path.is_file(),
        "the registered paused-meeting fixture is missing at {}. Run `node \
         scripts/transcription-qa/build-paused-meeting-fixture.mjs` once to build it — this leg \
         deliberately refuses to fall back to the continuous reader fixture, which is exactly what \
         cannot show the event LUM-0234 exists to measure.",
        path.display()
    );
    let mut reader = hound::WavReader::open(&path).expect("open paused-meeting fixture");
    let spec = reader.spec();
    let pcm: Vec<i16> = reader.samples::<i16>().map(|s| s.expect("pcm")).collect();
    let mut pcm_bytes = Vec::with_capacity(pcm.len() * 2);
    for sample in &pcm {
        pcm_bytes.extend_from_slice(&sample.to_le_bytes());
    }
    let digest = sha256_hex(&pcm_bytes);
    if let Err(mismatch) = attest_registered_pcm(
        PAUSED_MEETING_FIXTURE_ID,
        PAUSED_MEETING_FIXTURE_SAMPLES,
        PAUSED_MEETING_FIXTURE_PCM_SHA256,
        spec,
        pcm.len(),
        &digest,
    ) {
        panic!(
            "refusing to spend on a drifted paused-meeting fixture: {mismatch} \
             (docs/project/testing/labelled-audio-fixture-registry.md) — rebuild with `node \
             scripts/transcription-qa/build-paused-meeting-fixture.mjs` and re-register if this is \
             an intentional new version"
        );
    }
    println!(
        "[fixture {PAUSED_MEETING_FIXTURE_ID}] attested {} samples ({} ms) against the registry, \
         pcm_sha256={digest}",
        pcm.len(),
        PAUSED_MEETING_FIXTURE_DURATION_MS,
    );
    (pcm, 4)
}

/// Provider-free public-audio probe for the Soniox advisory boundary lane.
///
/// This intentionally exercises only the label-free production boundary
/// pipeline. It never opens a socket, reads a vendor key, or serializes meeting
/// evidence. The public fixture and locally cached acoustic models are
/// checksum-attested before any worker is started.
#[test]
#[ignore = "registered public AMI PCM + cached local ONNX models; provider-free explicit lane"]
fn soniox_public_ami_pcm_boundary_probe() {
    crate::speaker_engine::embedding_worker::preflight_public_boundary_probe_environment_for_test();
    let (pcm, truth_speakers, _fixture_attestation) = ami_meeting_fixture();
    assert!(truth_speakers == 4, "registered AMI speaker count changed");
    let models =
        crate::speaker_engine::embedding_worker::attest_cached_public_boundary_models_for_test();

    let targets = crate::speaker_engine::embedding_worker::public_ami_boundary_targets_for_test();
    let mut outcomes = [Vec::with_capacity(3), Vec::with_capacity(3)];
    for _ in 0..3 {
        for (index, target) in targets.into_iter().enumerate() {
            let outcome =
                crate::speaker_engine::embedding_worker::run_public_ami_boundary_target_for_test(
                    &pcm, &models, target,
                );
            crate::speaker_engine::embedding_worker::assert_public_ami_boundary_outcome_for_test(
                &outcome,
            );
            outcomes[index].push(outcome);
        }
    }
    for outcomes in outcomes {
        assert!(outcomes[0] == outcomes[1], "public AMI repetition diverged");
        assert!(outcomes[0] == outcomes[2], "public AMI repetition diverged");
        crate::speaker_engine::embedding_worker::report_public_ami_boundary_outcome_for_test(
            &outcomes[0],
        );
    }
}

/// LUM-0206: what happens to a new speaker's opening words in a real meeting.
///
/// Records the row list every ~250 ms while feeding the AMI slice, then reports
/// the thing the owner sees: rows that are still unattributed when the session
/// ends, and rows whose speaker never resolved after first appearing.
///
/// Measurement, not a gate. The number it prints is the size of the defect, and
/// a fix has to move it.
#[test]
#[ignore = "real Speechmatics session on the AMI meeting slice — set LUMEN_SPEECHMATICS_API_KEY and LUMEN_LIVE_VENDOR_LEGS=1"]
fn speechmatics_meeting_attribution_of_turn_openings() {
    let api_key = require_vendor_key("LUMEN_SPEECHMATICS_API_KEY");
    let (pcm, truth_speakers, fixture) = ami_meeting_fixture();
    let (ring, live_buffer, db) = session_scaffold("live-speechmatics-meeting");
    let app = tauri::test::mock_app();
    let evidence = MeetingEvidenceRecorder::attach(app.handle(), "live-speechmatics-meeting");
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_speechmatics(
            app.handle().clone(),
            "live-speechmatics-meeting".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            String::new(),
            "enhanced".to_string(),
            0.7,
            "speed".to_string(),
            0.5,
            8,
            uplink(),
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("speechmatics streamer started");
    meeting_capture_after_start(
        "speechmatics",
        &handle,
        &ring,
        &pcm,
        &live_buffer,
        truth_speakers,
        &evidence,
        &fixture,
        app.handle(),
    );
}

/// One vendor final's diarization-label evidence: whatever the vendor told
/// this final's `TurnEvidence.provider_token` was, scoped and opacified
/// exactly the way the `transcript-segment` wire event's `provider_turn_token`
/// already is (`LiveTranscriptBuffer::provider_turn_evidence_token`) — equal
/// tokens mean "the vendor asserts the same speaker" and nothing else
/// (LUM-0055: never an identity, never a name, not even in a gitignored local
/// fixture).
///
/// Additive and versioned by generation, the same way the row/speaker-frame
/// artifacts are: written beside them as
/// `<vendor>-meeting-<generation_id>-final-labels.json`. A capture generated
/// before this file existed simply has none, and a reader must treat that as
/// *absent*, never as every final having carried no label.
///
/// `(start_ms, end_ms)` is the only key a reader has. It inherits
/// `json_i64`'s `[-60_000, 600_000]` clamp, so on a capture longer than ten
/// minutes every final past that point shares the same clamped `end_ms` and
/// the pair stops being unique. Every fixture this repository replays today
/// is well inside that bound.
#[derive(Debug, Serialize, PartialEq)]
struct FinalLabelEntry {
    start_ms: i64,
    end_ms: i64,
    /// `None` — serialized as JSON `null`, never `""` — when this final
    /// carried no vendor label, when the raw label was rejected for
    /// exceeding `MAX_RAW_IDENTIFIER_BYTES`, or when the session-local token
    /// space (`MAX_SESSION_LOCAL_TOKENS`, shared with the `w` word
    /// namespace) was exhausted: `SessionTokeniser::opaque` returns `None`
    /// in all three cases, and only the first one is "the vendor said
    /// nothing" — the three are not distinguishable from this file alone.
    /// Still, "the vendor said nothing" and "the vendor said an empty
    /// string" are different claims and must stay distinguishable from each
    /// other on disk.
    ///
    /// Tokens are epoch-scoped: equal tokens mean the vendor asserted the
    /// same speaker, but unequal tokens do **not** mean different speakers —
    /// a reconnect opens a new epoch, and the same speaker can get a
    /// different token in it. A consumer that counts distinct tokens as
    /// distinct speakers will over-count.
    provider_token: Option<String>,
}

/// Recover each final's label evidence from the ledger the recorder already
/// built.
///
/// This is the narrowest tap available: every final that reached the
/// `transcript-segment` wire event is already a `kind == "final"` entry in
/// `ledger.events`, and `provider_turn_token` already carries exactly the
/// evidence this sidecar exists to persist — no vendor adapter, no
/// `TurnEvidence` call site, and no wire payload needs to change to get it.
///
/// Refuses (`Err`) rather than silently dropping a final whose ledger event
/// is missing `start_ms`/`end_ms`: nothing in `record_wire_event` produces
/// one today, so seeing one here means that invariant broke, and a sidecar
/// quietly missing one final would misalign every position-keyed reader
/// after it in the file — worse than this generation simply carrying no
/// sidecar at all, which every reader already tolerates. See
/// [`write_final_labels_sidecar`], which is best-effort for exactly this
/// reason.
fn final_labels_from_ledger_events(
    events: &[MeetingEvidenceEvent],
) -> Result<Vec<FinalLabelEntry>, String> {
    events
        .iter()
        .filter(|event| event.kind == "final")
        .map(|event| {
            let start_ms = event
                .start_ms
                .ok_or("a final ledger event is missing start_ms")?;
            let end_ms = event
                .end_ms
                .ok_or("a final ledger event is missing end_ms")?;
            Ok(FinalLabelEntry {
                start_ms,
                end_ms,
                provider_token: event.provider_turn_token.clone(),
            })
        })
        .collect()
}

/// Stage the per-final label sidecar for one capture generation.
///
/// Written before [`publish_generation_manifest`], exactly like the row and
/// speaker-frame artifacts: the ledger's publication is proof this file
/// already exists too. Deliberately not listed in [`MeetingEvidenceArtifacts`]
/// — extending that struct's exact key set would ripple into every existing
/// manifest reader (schema-versioned, `hasExactlyKeys`-checked) for a file
/// today's readers do not yet consume. The generation id in its own name is
/// what keeps it scoped to this run: the immutable, create-new write below
/// can never silently overwrite a sibling generation's labels.
///
/// Best-effort, unlike its neighbours: a paid vendor session — this module's
/// own header notes it "spends the owner's money" — must never lose its
/// manifest because this optional sidecar could not be written. Any failure
/// here is logged and swallowed; `stage_generation_artifacts` and
/// `publish_generation_manifest` stay fatal on purpose, because the rows,
/// speakers, and manifest are not optional the way this file is.
fn write_final_labels_sidecar(
    dir: &Path,
    vendor: &str,
    generation_id: &str,
    events: &[MeetingEvidenceEvent],
) {
    if let Err(error) = try_write_final_labels_sidecar(dir, vendor, generation_id, events) {
        eprintln!(
            "[live {vendor} meeting] final-labels sidecar not written for generation \
             {generation_id}: {error} — non-fatal, the capture's manifest still publishes"
        );
    }
}

fn try_write_final_labels_sidecar(
    dir: &Path,
    vendor: &str,
    generation_id: &str,
    events: &[MeetingEvidenceEvent],
) -> Result<(), String> {
    let labels = final_labels_from_ledger_events(events)?;
    let bytes = serde_json::to_vec(&labels).map_err(|error| error.to_string())?;
    let file = generation_file(vendor, generation_id, "final-labels")
        .map_err(|error| error.to_string())?;
    write_private_new(&dir.join(&file), &bytes).map_err(|error| error.to_string())
}

/// Capture for the frontend replay: the rows a reader saw, and the speaker list
/// that decides what each row is *called*.
///
/// One writer, because two drifted. The Speechmatics leg had its own copy of
/// this — the sibling comment below says so, and predicted the drift — so when
/// the speaker list was added to the shared helper, the Speechmatics capture
/// silently kept writing rows only, and a paid run produced a file that still
/// could not answer the question it was run to answer.
///
/// The speaker list is the point. Rows alone cannot express the reported
/// defect: a row whose cluster was never promoted carries a perfectly ordinary
/// `speaker_id` and still renders "Unknown speaker", because
/// `speakerCaptionName` resolves an unpromoted cluster to that sentinel. A
/// replay holding only segments can measure "no row has a null speaker" — which
/// is a different claim from "no reader sees Unknown", and the second one is
/// the report.
fn write_meeting_capture(
    vendor: &str,
    frames: &[Vec<crate::db::TranscriptSegmentRow>],
    speaker_frames: &[Vec<crate::db::SpeakerRow>],
    evidence: &MeetingEvidenceRecorder,
    fixture: &MeetingFixtureAttestation,
    boundary_pipeline: Option<SonioxBoundaryPipelineSnapshot>,
    acoustic_settled: bool,
) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let dir = root.join(".qa-fixtures/live-sequence");
    let speakers = speaker_frames
        .last()
        .expect("terminal meeting speaker roster frame");
    let rows_bytes = serde_json::to_vec(frames).expect("serialize meeting row frames");
    let speaker_frame_bytes =
        serde_json::to_vec(speaker_frames).expect("serialize meeting speaker frames");
    let speaker_bytes =
        serde_json::to_vec(&speakers).expect("serialize final meeting speaker roster");
    let generation_id = uuid::Uuid::new_v4().simple().to_string();
    let artifacts = stage_generation_artifacts(
        &dir,
        vendor,
        &generation_id,
        (&rows_bytes, frames.len()),
        (&speaker_frame_bytes, speaker_frames.len()),
        &speaker_bytes,
    )
    .expect("stage immutable meeting capture generation");
    let ledger = evidence.ledger(
        vendor,
        &generation_id,
        fixture,
        artifacts,
        frames,
        speaker_frames,
        boundary_pipeline,
        acoustic_settled,
    );
    write_final_labels_sidecar(&dir, vendor, &generation_id, &ledger.events);
    let ledger_bytes = serde_json::to_vec(&ledger).expect("serialize meeting evidence ledger");
    publish_generation_manifest(&dir, vendor, &generation_id, &ledger_bytes)
        .expect("atomically publish meeting evidence manifest");
    println!(
        "[live {vendor} meeting] generation {} with {} ordered evidence event(s) published as {vendor}-meeting-evidence.json",
        generation_id,
        ledger.events.len()
    );
    for (name, capability) in [
        (
            "partial_to_final_handoff",
            &ledger.capabilities.partial_to_final_handoff,
        ),
        ("late_attribution", &ledger.capabilities.late_attribution),
        (
            "displayed_unknown_dwell",
            &ledger.capabilities.displayed_unknown_dwell,
        ),
        (
            "asr_recalled_short_interjection_ownership",
            &ledger
                .capabilities
                .asr_recalled_short_interjection_ownership,
        ),
    ] {
        println!(
            "[live {vendor} meeting capability] {name}={} — {}",
            if capability.measurable {
                "MEASURED"
            } else {
                "UNMEASURED"
            },
            capability.reason,
        );
    }
}

/// Close a paid meeting capture at one ordered, evidence-complete boundary.
///
/// Stop-tail finals are joined before the acoustic queue settles. The terminal
/// row and roster snapshots are then appended as one logical frame and recorded
/// in the ledger before the stream-joined mark allows the unique barrier. A
/// caller may publish only after this helper returns.
#[allow(clippy::too_many_arguments)]
fn finalize_meeting_capture<TRow, TSpeaker>(
    vendor: &str,
    stop_and_join: impl FnOnce(),
    settle_acoustic: impl FnOnce() -> bool,
    terminal_snapshot: impl FnOnce() -> (Vec<TRow>, Vec<TSpeaker>),
    append_terminal_frame: impl FnOnce(Vec<TRow>, Vec<TSpeaker>),
    record_frame: impl FnOnce(),
    mark_stream_joined: impl FnOnce(),
    emit_ordered_barrier: impl FnOnce() -> bool,
) -> bool {
    stop_and_join();
    let acoustic_settled = settle_acoustic();
    let (terminal_rows, terminal_speakers) = terminal_snapshot();
    append_terminal_frame(terminal_rows, terminal_speakers);
    record_frame();
    mark_stream_joined();
    assert!(
        emit_ordered_barrier(),
        "{vendor} ordered transcript-event barrier timed out after terminal capture"
    );
    acoustic_settled
}

/// The meeting-capture body shared by all three vendors.
fn meeting_capture_after_start<R: tauri::Runtime>(
    vendor: &str,
    handle: &Arc<super::TranscriptionHandle>,
    ring: &Arc<AudioRingBuffer>,
    pcm: &[i16],
    live_buffer: &Arc<LiveTranscriptBuffer>,
    truth_speakers: usize,
    evidence: &MeetingEvidenceRecorder,
    fixture: &MeetingFixtureAttestation,
    app: &tauri::AppHandle<R>,
) {
    let frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::TranscriptSegmentRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    // The roster AS IT WAS at each frame, not just at the end. Resolving a
    // caption label needs to know which clusters were promoted *then*: with only
    // the final roster, every frame gets labelled with end-of-meeting knowledge,
    // so a row that read "Unknown speaker" for ninety seconds scores clean. That
    // is the gap the owner's live Soniox session found and this capture could
    // not — the gate was measuring the end of a meeting, not the experience of
    // sitting through one.
    let speaker_frames: Arc<std::sync::Mutex<Vec<Vec<crate::db::SpeakerRow>>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let capture = Arc::clone(&frames);
    let capture_speakers = Arc::clone(&speaker_frames);
    let buffer_for_capture = Arc::clone(live_buffer);
    let evidence_for_capture = evidence.clone();
    let started = Instant::now();
    // Production heals adjacent unattributed fragments on the recording
    // heartbeat's 10 s branch (`ipc/recording.rs`), not only at stop. A capture
    // that never runs it records rows the shipping app would already have
    // named, and every dwell measured from those frames is the dwell of a
    // pipeline nobody ships. Frames here land at the capture cadence, so 42 of
    // them is that same 10 s (LUM-0240).
    let mut frames_since_heartbeat = 0usize;
    feed_realtime_observed(ring, pcm, move |_| {
        frames_since_heartbeat += 1;
        if frames_since_heartbeat >= CAPTURE_HEARTBEAT_FRAMES {
            frames_since_heartbeat = 0;
            buffer_for_capture.finalize_adjacent_unattributed_fragments();
        }
        let row_frame = buffer_for_capture.snapshot_segments();
        let speaker_frame = buffer_for_capture.snapshot_speakers_for_ui();
        evidence_for_capture.record_frame();
        capture
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(row_frame);
        capture_speakers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(speaker_frame);
    });
    let mut session_elapsed = None;
    let acoustic_settled = finalize_meeting_capture(
        vendor,
        || {
            handle.stop_and_join();
            session_elapsed = Some(started.elapsed());
        },
        || settle_acoustic(live_buffer),
        || {
            // The two passes production runs when a meeting is saved, in its
            // order (`db/mod.rs` flush_live_transcript_buffer), after the
            // acoustic queue has settled and before the terminal snapshot.
            // Without them this capture's last frame is the buffer BEFORE the
            // repairs, so an assertion about what the reader sees "once the
            // meeting has ended" was being scored against a state no reader
            // ever reaches (LUM-0240).
            let provider_correlated = live_buffer.finalize_provider_correlated_fragments();
            let healed = live_buffer.finalize_adjacent_unattributed_fragments();
            println!(
                "[live {vendor} meeting] stop-time repair: {provider_correlated} provider-correlated, {healed} adjacent"
            );
            // LUM-0279, on the terminal rows a reader actually keeps. Unlike the
            // free legs, this fixture's text is real speech with real
            // punctuation, so the count means what the ticket says it means.
            println!(
                "[live {vendor} meeting] mid-sentence owner changes: {}",
                crate::export::mid_sentence_owner_changes(&live_buffer.snapshot_segments())
            );
            (
                live_buffer.snapshot_segments(),
                live_buffer.snapshot_speakers_for_ui(),
            )
        },
        |terminal_rows, terminal_speakers| {
            frames
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(terminal_rows);
            speaker_frames
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(terminal_speakers);
        },
        || evidence.record_frame(),
        || evidence.mark_stream_joined(),
        || {
            super::live_common::emit_ordered_barrier(
                app,
                live_buffer,
                EVIDENCE_BARRIER_EVENT,
                serde_json::json!({
                    "meeting_id": format!("live-{vendor}-meeting"),
                    "sentinel": EVIDENCE_BARRIER_SENTINEL,
                }),
                Duration::from_secs(5),
            )
        },
    );
    let session_elapsed = session_elapsed.expect("meeting streamer stop timestamp");
    let outcome = observe(live_buffer, session_elapsed, acoustic_settled);
    let label = format!("{vendor}-meeting");
    report(&label, &outcome, truth_speakers);
    assert_acoustic_engine_was_alive(&label, &outcome);

    let frames = frames.lock().unwrap_or_else(|error| error.into_inner());
    let speaker_frames = speaker_frames
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let final_rows = frames.last().expect("terminal meeting row frame");
    let unattributed = final_rows
        .iter()
        .filter(|row| row.speaker_id.is_none())
        .count();
    let clusters = final_rows
        .iter()
        .filter_map(|row| row.speaker_id.as_deref())
        .collect::<std::collections::HashSet<_>>()
        .len();

    println!(
        "[live {vendor} meeting] rows={} unattributed={} distinct_clusters={} \
         durable_speakers={}/{} frames={}",
        final_rows.len(),
        unattributed,
        clusters,
        outcome.durable_speakers,
        truth_speakers,
        frames.len(),
    );
    assert!(
        final_rows.len() > 1,
        "{vendor} produced no meeting transcript to measure"
    );

    let boundary_pipeline = (vendor == "soniox" && acoustic_settled)
        .then(|| live_buffer.soniox_boundary_pipeline_snapshot());
    write_meeting_capture(
        vendor,
        &frames,
        &speaker_frames,
        evidence,
        fixture,
        boundary_pipeline,
        acoustic_settled,
    );
}

/// LUM-0309: the Soniox endpoint policy a meeting leg runs with, from
/// `LUMEN_LIVE_SONIOX_ENDPOINTING`. Unset keeps the own-key path's (none: endpoint
/// detection off); `managed` is the policy a managed session receives today
/// (`DEFAULT_SONIOX_ENDPOINTING` in `@lumen/shared-contracts`); `aggressive` is a faster
/// setting (level 3, sensitivity 0.6, at most 500 ms).
fn soniox_endpointing_for_leg() -> Option<crate::cloud::types::SonioxEndpointing> {
    let policy = |level, sensitivity, max_delay_ms| crate::cloud::types::SonioxEndpointing {
        enabled: true,
        latency_adjustment_level: level,
        sensitivity,
        max_delay_ms,
    };
    match std::env::var("LUMEN_LIVE_SONIOX_ENDPOINTING")
        .ok()
        .as_deref()
    {
        None => None,
        Some("managed") => Some(policy(2, 0.3, 1_500)),
        Some("aggressive") => Some(policy(3, 0.6, 500)),
        Some(other) => panic!("LUMEN_LIVE_SONIOX_ENDPOINTING: unknown policy {other:?}"),
    }
}

/// LUM-0206 on Soniox. The owner asked for all three vendors and only
/// Speechmatics had been driven against meeting audio.
#[test]
#[ignore = "real Soniox session on the AMI meeting slice — set LUMEN_SONIOX_API_KEY and LUMEN_LIVE_VENDOR_LEGS=1"]
fn soniox_meeting_attribution_of_turn_openings() {
    let api_key = require_vendor_key("LUMEN_SONIOX_API_KEY");
    let (pcm, truth_speakers, fixture) = ami_meeting_fixture();
    let (ring, live_buffer, db) = session_scaffold("live-soniox-meeting");
    let app = tauri::test::mock_app();
    let evidence = MeetingEvidenceRecorder::attach(app.handle(), "live-soniox-meeting");
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_soniox(
            app.handle().clone(),
            "live-soniox-meeting".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            api_key,
            None,
            uplink(),
            soniox_endpointing_for_leg(),
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("soniox streamer started");
    meeting_capture_after_start(
        "soniox",
        &handle,
        &ring,
        &pcm,
        &live_buffer,
        truth_speakers,
        &evidence,
        &fixture,
        app.handle(),
    );
}

/// LUM-0206 on ElevenLabs. It commits on detected pauses, so a meeting with 23
/// speaker changes is a far better test of it than the reader fixture, which
/// has almost none.
#[test]
#[ignore = "real ElevenLabs session on the AMI meeting slice — set LUMEN_ELEVENLABS_API_KEY and LUMEN_LIVE_VENDOR_LEGS=1"]
fn elevenlabs_meeting_attribution_of_turn_openings() {
    let api_key = require_vendor_key("LUMEN_ELEVENLABS_API_KEY");
    if let Ok(secs) = std::env::var("LUMEN_LIVE_ELEVENLABS_VAD_SILENCE_SECS") {
        let secs: f64 = secs
            .parse()
            .expect("LUMEN_LIVE_ELEVENLABS_VAD_SILENCE_SECS is seconds");
        super::elevenlabs::VAD_SILENCE_SECS_FOR_TEST
            .set(secs)
            .expect("the VAD silence is set once per test process");
    }
    let (pcm, truth_speakers, fixture) = ami_meeting_fixture();
    let (ring, live_buffer, db) = session_scaffold("live-elevenlabs-meeting");
    let app = tauri::test::mock_app();
    let evidence = MeetingEvidenceRecorder::attach(app.handle(), "live-elevenlabs-meeting");
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_elevenlabs(
            app.handle().clone(),
            "live-elevenlabs-meeting".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            super::elevenlabs::ElevenLabsAuth::ApiKey(api_key),
            None,
            uplink(),
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("elevenlabs streamer started");
    meeting_capture_after_start(
        "elevenlabs",
        &handle,
        &ring,
        &pcm,
        &live_buffer,
        truth_speakers,
        &evidence,
        &fixture,
        app.handle(),
    );
}
