//! Background embedding worker (LUM-0055 live wiring).
//!
//! Providers commit finals on the websocket receive loop — embedding there
//! would add 30-80 ms of CPU inference to the hot path. Instead
//! `LiveTranscriptBuffer::push_final_segment` enqueues a [`TurnJob`] on a
//! bounded channel and this worker (one std thread per recording session)
//! slices the turn's PCM out of the [`TurnAudioTap`], embeds it, and feeds
//! [`SpeakerEngine::observe_turn_embedding`] — which folds centroids, forks
//! vendor-merged labels (D-SPK-1), and powers the library confidence gate
//! (D-SPK-2) plus correction negatives (LUM-0025).
//!
//! Failure posture: this feature is strictly additive. Missing model, failed
//! download, evicted audio, short/quiet turns — all degrade to "no acoustic
//! evidence", never to a blocked transcript path.

mod source_correction;

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

#[cfg(test)]
use std::sync::mpsc::TryRecvError;

#[cfg(test)]
use sha2::{Digest, Sha256};

use tauri::{AppHandle, Emitter};

#[cfg(test)]
use crate::live_transcript_buffer::{
    BoundaryStability, LocalRangeEvidence, SonioxBoundaryPipelineSnapshot, TurnEvidence,
    VendorEpoch, DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
};
use crate::live_transcript_buffer::{
    LiveTranscriptBuffer, PlannerBudget, SonioxBoundaryPipelineCounter,
};
use crate::speaker_engine::FixedBoundaryEmbedding;

/// Liveness telemetry for the acoustic engine (LUM-0073c), shared between the
/// worker thread and the buffer so the UI can show whether the pipeline is
/// actually running on-device — the answer to "is speaker ID even active here?".
/// All fields are written by the worker thread; readers take a snapshot.
pub struct AcousticEngineStatus {
    pub worker_started: AtomicBool,
    pub embedder_loaded: AtomicBool,
    pub segmenter_loaded: AtomicBool,
    pub turns_embedded: AtomicU64,
    /// Turns the engine could NOT embed because the tap had no audio for the
    /// vendor's timestamp range (LUM-0073c). High relative to `turns_embedded`
    /// means the tap clock and the vendor's segment times disagree — the acoustic
    /// engine is starved and identity silently falls back to vendor labels. This
    /// is the tell for the Soniox-relay path.
    pub extract_misses: AtomicU64,
    /// Lag (ms) between the tap's stream position and the vendor's most recent
    /// finalized segment end — i.e. how far behind the live captions are
    /// (LUM-0090). Small + stable on a healthy direct path; multi-second spikes
    /// indicate that captions have fallen materially behind capture.
    pub last_stream_lag_ms: AtomicI64,
    /// Worst lag seen this session. When this climbs and STAYS high (rather
    /// than a transient spike that recovers), it is the relay-hop clock desync
    /// (LUM-0089 / LUM-0091): the vendor's segment clock has fallen behind the
    /// tap, so `extract_range_ms` reads the wrong (earlier) window and the
    /// acoustic engine is fed a poisoned embedding — a SILENT misattribution
    /// that `extract_misses` never catches (the window still exists, it is just
    /// the wrong audio). `-1` = no final measured yet.
    pub max_stream_lag_ms: AtomicI64,
    /// Transport/finalization ARRIVAL lag (ms) of the most recent committed
    /// final, measured at `push_final_segment` time and INDEPENDENT of the
    /// on-device embedding worker (LUM-0090). Unlike `last_stream_lag_ms` (a
    /// worker gauge sampled only when a turn is actually embedded — after the
    /// bounded job queue, extract, and the ≥1.2s embed floor), this fires for
    /// EVERY final of EVERY vendor at commit. It uses the same tap stream clock
    /// as the vendors' segment timestamps, so it is an exact pre-worker split:
    /// arrival ≈ worker lag ⇒ the delay is upstream (vendor finalization /
    /// relay / uplink); worker lag ≫ arrival ⇒ on-device embedding backlog.
    /// `-1` = no final committed with a tap clock yet.
    pub last_arrival_lag_ms: AtomicI64,
    /// Worst arrival lag this session (ms). Climbs-and-plateaus = a growing
    /// vendor-finalization deficit (the owner's ~42s), visible before the worker.
    pub max_arrival_lag_ms: AtomicI64,
}

/// Point-in-time view of [`AcousticEngineStatus`] for IPC / UI.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcousticDiagnostics {
    /// The embedding worker thread started (false = never spawned).
    pub worker_started: bool,
    /// The ResNet34 embedding model loaded successfully.
    pub embedder_loaded: bool,
    /// The pyannote segmentation model loaded (degrades to whole-turn if false).
    pub segmenter_loaded: bool,
    /// Turns successfully embedded so far this session.
    pub turns_embedded: u64,
    /// Turns dropped because the tap had no audio for the vendor's timestamps
    /// (tap-clock vs vendor-clock disagreement — the Soniox-relay symptom).
    pub extract_misses: u64,
    /// Live caption lag (ms): tap stream position − most recent vendor final end
    /// (LUM-0090). `-1` until the first final is measured.
    pub last_stream_lag_ms: i64,
    /// Worst caption lag this session (ms). Sustained high = the Soniox relay
    /// clock desync behind cross-vendor identity + turn mislabels (LUM-0089 /
    /// LUM-0091); a one-off spike that recovers is transient vendor latency.
    pub max_stream_lag_ms: i64,
    /// Transport/finalization ARRIVAL lag (ms) of the most recent final, measured
    /// at commit with the tap stream clock and independent of the embedding
    /// worker (LUM-0090). `-1` until the first final commits while a tap clock is
    /// attached. Compare to `last_stream_lag_ms` to localize the hop (upstream
    /// vendor/relay vs on-device backlog).
    pub last_arrival_lag_ms: i64,
    /// Worst arrival lag this session (ms). A climbing-then-plateaued max is a
    /// vendor-finalization deficit. `-1` until first final.
    pub max_arrival_lag_ms: i64,
    /// Enrolled voice-library profiles loaded into the engine at session start.
    pub voices_loaded: usize,
}

impl Default for AcousticEngineStatus {
    fn default() -> Self {
        Self {
            worker_started: AtomicBool::new(false),
            embedder_loaded: AtomicBool::new(false),
            segmenter_loaded: AtomicBool::new(false),
            turns_embedded: AtomicU64::new(0),
            extract_misses: AtomicU64::new(0),
            // -1 = "no final measured yet" (0 is a real perfect-lag reading).
            last_stream_lag_ms: AtomicI64::new(-1),
            max_stream_lag_ms: AtomicI64::new(-1),
            last_arrival_lag_ms: AtomicI64::new(-1),
            max_arrival_lag_ms: AtomicI64::new(-1),
        }
    }
}

impl AcousticEngineStatus {
    pub fn snapshot(&self, voices_loaded: usize) -> AcousticDiagnostics {
        AcousticDiagnostics {
            worker_started: self.worker_started.load(Ordering::Relaxed),
            embedder_loaded: self.embedder_loaded.load(Ordering::Relaxed),
            segmenter_loaded: self.segmenter_loaded.load(Ordering::Relaxed),
            turns_embedded: self.turns_embedded.load(Ordering::Relaxed),
            extract_misses: self.extract_misses.load(Ordering::Relaxed),
            last_stream_lag_ms: self.last_stream_lag_ms.load(Ordering::Relaxed),
            max_stream_lag_ms: self.max_stream_lag_ms.load(Ordering::Relaxed),
            last_arrival_lag_ms: self.last_arrival_lag_ms.load(Ordering::Relaxed),
            max_arrival_lag_ms: self.max_arrival_lag_ms.load(Ordering::Relaxed),
            voices_loaded,
        }
    }

    /// Record the tap-vs-vendor lag for one final. Kept here (not inline in the
    /// worker) so it is unit-testable without the ONNX models or an audio tap.
    /// `stream_end_ms` is the tap's stream position; `vendor_end_ms` is the
    /// final's reported end. Negative lags (a final ahead of the tap — clock
    /// skew or a very fresh final) are clamped to 0 so they never mask a real
    /// positive drift in the max.
    pub fn record_stream_lag(&self, stream_end_ms: i64, vendor_end_ms: i64) {
        let lag = (stream_end_ms - vendor_end_ms).max(0);
        self.last_stream_lag_ms.store(lag, Ordering::Relaxed);
        self.max_stream_lag_ms.fetch_max(lag, Ordering::Relaxed);
    }

    /// Record the transport/finalization ARRIVAL lag for one committed final.
    /// `stream_end_ms_at_commit` is the tap's stream position at the exact
    /// moment `push_final_segment` commits the vendor final. The tap is fed when
    /// audio is drained to the STT uplink, so this is the same clock as the
    /// vendor's stream-relative `final_end_ms` and needs no wall-clock estimate.
    ///
    /// This is the per-hop split LUM-0090 needs: it fires before the embedding
    /// worker and for every final of every vendor, isolating vendor/relay/uplink
    /// finalization delay from on-device embedding backlog (which only
    /// `record_stream_lag`, sampled after the bounded job queue, can add on top).
    /// Returns the lag in ms (clamped ≥0).
    pub fn record_arrival_lag(&self, stream_end_ms_at_commit: i64, final_end_ms: i64) -> i64 {
        let lag = (stream_end_ms_at_commit - final_end_ms).max(0);
        self.last_arrival_lag_ms.store(lag, Ordering::Relaxed);
        self.max_arrival_lag_ms.fetch_max(lag, Ordering::Relaxed);
        lag
    }
}

use super::embedder::{ensure_embedding_model_available, SpeakerEmbedder};
use super::segmentation::{self, PyannoteSegmenter};
use super::turn_audio::TurnAudioTap;

/// App handle used to refresh the speaker strip when acoustic recognition
/// (LUM-0064) names a cluster off the embedding worker thread (which has no
/// streamer `AppHandle` of its own). Registered once at startup.
static SPEAKER_EVENT_APP: OnceLock<AppHandle> = OnceLock::new();

#[cfg(test)]
struct BoundaryApplyTestBarrier {
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

#[cfg(test)]
static BOUNDARY_APPLY_TEST_BARRIER: std::sync::Mutex<Option<BoundaryApplyTestBarrier>> =
    std::sync::Mutex::new(None);

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub(crate) enum BoundaryPlanningPause {
    AfterEngineProjection,
    AfterRowChunk,
    AfterTimelineChunk,
}

#[cfg(test)]
struct BoundaryPlanningTestBarrier {
    meeting_id: String,
    stage: BoundaryPlanningPause,
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

#[cfg(test)]
static BOUNDARY_PLANNING_TEST_BARRIER: std::sync::Mutex<Option<BoundaryPlanningTestBarrier>> =
    std::sync::Mutex::new(None);

#[cfg(test)]
#[must_use = "keep the scoped owner alive until the planner race assertions finish"]
struct BoundaryPlanningTestOwner {
    _owner: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
impl Drop for BoundaryPlanningTestOwner {
    fn drop(&mut self) {
        // Also retire hooks that were never reached, including panic paths.
        BOUNDARY_PLANNING_TEST_BARRIER
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
    }
}

#[cfg(test)]
/// Installs the barrier and hands back the owner that makes it safe to use.
///
/// The returned owner is not decorative: `BOUNDARY_PLANNING_TEST_BARRIER` is one
/// global slot, so a concurrent install overwrites this test's barrier and drops
/// its `entered` sender — the waiting test then sees `Disconnected`, not a
/// timeout, which reads as a product deadlock rather than as two tests
/// colliding. Holding the owner for the test body is what prevents that, and
/// returning it from here is what stops anyone forgetting to.
fn install_boundary_planning_test_barrier(
    meeting_id: &str,
    stage: BoundaryPlanningPause,
) -> (
    mpsc::Receiver<()>,
    mpsc::Sender<()>,
    BoundaryPlanningTestOwner,
) {
    // Serialize only tests using this one hook. The planner and stop/teardown
    // threads inside each test remain concurrent, with their original gates.
    let owner = crate::sync_util::test_boundary_planner_lock();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *BOUNDARY_PLANNING_TEST_BARRIER
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some(BoundaryPlanningTestBarrier {
        meeting_id: meeting_id.to_string(),
        stage,
        entered: entered_tx,
        release: release_rx,
    });
    (
        entered_rx,
        release_tx,
        BoundaryPlanningTestOwner { _owner: owner },
    )
}

#[cfg(test)]
pub(crate) fn pause_boundary_planning_for_test(
    meeting_id: &str,
    stage: BoundaryPlanningPause,
    cancelled: &dyn crate::live_transcript_buffer::BoundaryCancellation,
) -> bool {
    let barrier = {
        let mut slot = BOUNDARY_PLANNING_TEST_BARRIER
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if slot
            .as_ref()
            .is_some_and(|barrier| barrier.meeting_id == meeting_id && barrier.stage == stage)
        {
            slot.take()
        } else {
            None
        }
    };
    if let Some(barrier) = barrier {
        let _ = barrier.entered.send(());
        loop {
            if cancelled.cancelled() {
                return true;
            }
            match barrier.release.recv_timeout(Duration::from_millis(2)) {
                Ok(()) => return cancelled.cancelled(),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return cancelled.cancelled(),
            }
        }
    }
    cancelled.cancelled()
}

#[cfg(test)]
fn install_boundary_apply_test_barrier(entered: mpsc::Sender<()>, release: mpsc::Receiver<()>) {
    *BOUNDARY_APPLY_TEST_BARRIER
        .lock()
        .unwrap_or_else(|error| error.into_inner()) =
        Some(BoundaryApplyTestBarrier { entered, release });
}

#[cfg(test)]
fn pause_after_boundary_apply_check_for_test() {
    let barrier = BOUNDARY_APPLY_TEST_BARRIER
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    if let Some(barrier) = barrier {
        let _ = barrier.entered.send(());
        let _ = barrier.release.recv();
    }
}

/// Register the app handle for worker-side `speaker-updated` events.
pub fn register_speaker_event_emitter(app: AppHandle) {
    let _ = SPEAKER_EVENT_APP.set(app);
}

pub(crate) fn emit_boundary_advisory_now(
    kind: crate::transcription::live_common::BoundaryAdvisory,
    buffer: &LiveTranscriptBuffer,
) -> bool {
    let meeting_id = buffer.meeting_id();
    if meeting_id.is_empty() || meeting_id.len() > 64 || !meeting_id.is_ascii() {
        return false;
    }
    let event = match kind {
        crate::transcription::live_common::BoundaryAdvisory::SpeakerUpdated => "speaker-updated",
        crate::transcription::live_common::BoundaryAdvisory::SpeakerHeal => "speaker-heal",
    };
    SPEAKER_EVENT_APP
        .get()
        .is_some_and(|app| app.emit(event, meeting_id.to_string()).is_ok())
}

fn emit_speaker_updated(buffer: &LiveTranscriptBuffer) {
    if let Some(app) = SPEAKER_EVENT_APP.get() {
        let _ = crate::transcription::live_common::emit_ordered_lossless(
            app,
            Some(buffer),
            "speaker-updated",
            buffer.meeting_id().to_string(),
        );
    }
}

/// Distinct from `speaker-updated` (which is throttled by the frontend while
/// live — LUM-0101 G1). This fires when existing transcript rows actually change
/// speaker: either two clusters merged or rolling local-first evidence replaced
/// provisional vendor attribution. The frontend always polls on this event so
/// already-rendered rows heal in place instead of staying wrong until stop.
fn emit_speaker_heal(buffer: &LiveTranscriptBuffer) {
    if let Some(app) = SPEAKER_EVENT_APP.get() {
        let _ = crate::transcription::live_common::emit_ordered_lossless(
            app,
            Some(buffer),
            "speaker-heal",
            buffer.meeting_id().to_string(),
        );
    }
}

/// Notifications are published after recognition has finished, including a
/// withdrawal, which the engine reports as `None` rather than a naming event.
#[derive(Default, Debug)]
pub(crate) struct AcousticSpeakerUpdates {
    updated: bool,
    healed: bool,
}

impl AcousticSpeakerUpdates {
    fn publish(self, buffer: &LiveTranscriptBuffer) {
        if self.updated {
            emit_speaker_updated(buffer);
        }
        if self.healed {
            emit_speaker_heal(buffer);
        }
    }
}

/// Acoustic evidence arrives on its own clock. A vendor final may arrive after
/// this context has passed, so row reassignment cannot schedule recognition.
fn recognize_acoustic_clusters(
    buffer: &LiveTranscriptBuffer,
    clusters: impl IntoIterator<Item = String>,
) -> AcousticSpeakerUpdates {
    // Save labels before recognition can merge any of the clusters. Looking up
    // those aliases immediately before each attempt follows the surviving
    // cluster without creating a replacement for an orphaned id.
    let labels: Vec<_> = clusters
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| buffer.diarization_label_for_speaker_id(&id))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut updates = AcousticSpeakerUpdates::default();
    for label in labels {
        let Some(cluster) = buffer.speaker_id_by_label(&label) else {
            continue;
        };
        if !seen.insert(cluster.clone()) {
            continue;
        }
        // None can mean a name was withdrawn. Publish after all attempts even
        // when none returned a new name, so clients cannot retain the old name.
        updates.updated = true;
        if let Some(recognition) = buffer.try_acoustic_recognition_for_cluster(&cluster) {
            updates.healed |= recognition.merged.is_some();
        }
    }
    updates
}

pub(crate) fn finish_local_acoustic_context(
    buffer: &LiveTranscriptBuffer,
    start_ms: i64,
    end_ms: i64,
    touched: impl IntoIterator<Item = String>,
) -> AcousticSpeakerUpdates {
    let boundary = buffer.repair_late_acoustic_boundaries();
    let (owners, reassigned) =
        buffer.attribute_segments_to_local_speakers_in_range(start_ms, end_ms);
    let provider_reassigned = buffer.reconcile_provider_fragments_in_range(start_ms, end_ms);
    // Retain recognition for row owners recovered by this sweep, including
    // those whose evidence came from an earlier context.
    let mut updates = recognize_acoustic_clusters(buffer, touched.into_iter().chain(owners));
    updates.updated |= provider_reassigned > 0;
    updates.healed |=
        reassigned > 0 || provider_reassigned > 0 || boundary.repaired_memberships > 0;
    if buffer.consolidate_local_first_speaker_clusters() {
        updates.updated = true;
        updates.healed = true;
    }
    updates
}

/// A voice seen once, clearly new, not yet allowed to exist (LUM-0244).
///
/// The engine's pending-voice list remembers the *embedding*; the worker
/// remembers the *span* too, so that when the second sighting originates the
/// voice, the first sighting's rows can be re-pointed to the new cluster
/// instead of reading "Unknown speaker" for the rest of the meeting. Bounded
/// like the engine's own pending list — a meeting with more genuinely new
/// voices than this in flight at once is not a meeting, it is a crowd.
const MAX_PENDING_FIRST_SIGHTINGS: usize = 8;

struct PendingFirstSighting {
    embedding: Vec<f32>,
    start_ms: i64,
    end_ms: i64,
}

/// Take the remembered first sighting this embedding corroborates, if any.
/// The band is the engine's own corroboration band: a floor because two
/// sightings of one person must actually resemble each other, a ceiling
/// because they must not resemble each other *too* much (room tone matches
/// itself perfectly — LUM-0204).
fn take_corroborating_sighting(
    pending: &mut Vec<PendingFirstSighting>,
    embedding: &[f32],
) -> Option<PendingFirstSighting> {
    let index = pending.iter().position(|sighting| {
        sighting.embedding.len() == embedding.len()
            && (crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
                ..crate::speaker_engine::gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION)
                .contains(&crate::speaker_engine::gates::cosine_similarity(
                    &sighting.embedding,
                    embedding,
                ))
    })?;
    Some(pending.remove(index))
}

fn remember_first_sighting(
    pending: &mut Vec<PendingFirstSighting>,
    sighting: PendingFirstSighting,
) {
    if pending.len() >= MAX_PENDING_FIRST_SIGHTINGS {
        pending.remove(0);
    }
    pending.push(sighting);
}

/// Give every remembered first sighting its record (LUM-0244, stop-time
/// only): fold it into the voice it turns out to match, or originate when it
/// is clearly distinct, then record its span and re-point its rows. A
/// phantom sighting still cannot promote — one short span and one
/// observation clears no promotion bar — so draining cannot resurrect the
/// over-splitting the gate exists to prevent.
///
/// Scope note: the span record and row re-point run on the local acoustic
/// timeline, so they exist only in the local-first lane (the compiled
/// default). In the vendor-authority rollback lane the cluster is still
/// created/matched, but its rows are bound by that lane's own dominant-turn
/// mechanism, and `attribute_segments_to_local_speakers_in_range` is a no-op
/// there by its own early return.
fn drain_pending_first_sightings(
    buf: &Arc<LiveTranscriptBuffer>,
    pending: &mut Vec<PendingFirstSighting>,
) {
    if pending.is_empty() {
        AcousticSpeakerUpdates {
            updated: false,
            healed: buf
                .repair_terminal_acoustic_boundaries()
                .repaired_memberships
                > 0,
        }
        .publish(buf);
        return;
    }
    let total = pending.len();
    // Decide every sighting against the SAME roster state. Evaluating and
    // folding in one loop lets each fold pull the centroid toward the folded
    // sighting, so the next sighting clears the bar against a centroid the
    // previous fold moved — a merge attractor (measured: three band
    // sightings cascaded into one cluster). Decisions frozen first, applied
    // after: the roster the drain reasons about is the roster the meeting
    // actually ended with.
    enum DrainDecision {
        Fold(String),
        Originate,
        Skip,
    }
    let decisions: Vec<DrainDecision> = pending
        .iter()
        .map(|sighting| {
            // Fold only at the single-observation identity bar, and originate
            // only when the sighting is clearly distinct from everyone.
            // Between the two — the [0.30, 0.60) band — the honest end state
            // is rows that stay unattributed: folding there would merge this
            // sighting's person into somebody else's cluster and teach their
            // centroid the merger, which is exactly the wrong-name outcome
            // the decided trade exists to avoid. The nearest-cosine lookup
            // must gate the originate call too, because
            // `originate_pending_voice`'s own match path folds at the
            // ordinary 0.40 bar — fine for the engine's contract, too weak
            // for stop-time.
            match buf.nearest_cluster_cosine(&sighting.embedding) {
                Some((matched, cosine))
                    if cosine
                        >= crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH =>
                {
                    DrainDecision::Fold(matched)
                }
                Some((_, cosine))
                    if cosine < crate::speaker_engine::gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT =>
                {
                    DrainDecision::Originate
                }
                Some(_) => DrainDecision::Skip,
                None => DrainDecision::Originate,
            }
        })
        .collect();
    let mut assigned = 0usize;
    let mut touched = Vec::new();
    let mut reassigned_any = false;
    for (sighting, decision) in pending.drain(..).zip(decisions) {
        let id = match decision {
            DrainDecision::Fold(matched) => buf
                .attach_embedding_to_cluster(&matched, &sighting.embedding, true)
                .then_some(matched),
            DrainDecision::Originate => buf.originate_pending_voice(&sighting.embedding),
            DrainDecision::Skip => None,
        };
        let Some(id) = id else {
            continue;
        };
        assigned += 1;
        touched.push(id.clone());
        buf.record_local_speaker_segment(sighting.start_ms, sighting.end_ms, id.clone());
        let (_clusters, reassigned) =
            buf.attribute_segments_to_local_speakers_in_range(sighting.start_ms, sighting.end_ms);
        reassigned_any |= reassigned > 0;
    }
    log::info!(
        "[speaker-engine] stop-time drain: {assigned}/{total} remembered first sighting(s) recorded, {} refused (gray zone or unusable)",
        total - assigned
    );
    let mut updates = recognize_acoustic_clusters(buf, touched);
    // Repair is a required side effect even when a sighting assigned a row.
    updates.healed |= buf
        .repair_terminal_acoustic_boundaries()
        .repaired_memberships
        > 0;
    updates.healed |= reassigned_any;
    updates.publish(buf);
}

/// One committed final segment to embed.
#[derive(Debug, Clone)]
pub struct TurnJob {
    /// Epoch-scoped engine alias for the vendor diarization label, or empty
    /// when the vendor gave none (the turn is then clustered acoustically and
    /// bound back by `segment_id`). Legacy callers may use unscoped labels.
    pub label: String,
    /// The committed segment this turn belongs to (for label-less late binding).
    pub segment_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

/// A Soniox change-position hint after central lifecycle/rate validation.
/// Provider labels are intentionally absent: this schedules local PCM work,
/// never provider-authored participant identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalBoundaryJob {
    pub boundary_epoch: u64,
    pub generation: u64,
    pub observation_sequence: u64,
    pub start_ms: i64,
    pub cut_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone)]
pub enum AcousticJob {
    VendorTurn(TurnJob),
    LocalCadence { end_ms: i64 },
    LocalBoundary(LocalBoundaryJob),
}

impl AcousticJob {
    #[cfg(test)]
    pub(crate) fn acoustic_span(&self, cadence_ms: i64, tap_end_ms: i64) -> (i64, i64) {
        match self {
            Self::VendorTurn(job) => (job.start_ms.min(tap_end_ms), job.end_ms.min(tap_end_ms)),
            Self::LocalCadence { end_ms } => {
                let end_ms = (*end_ms).min(tap_end_ms);
                (local_context_start_ms(end_ms, cadence_ms), end_ms)
            }
            Self::LocalBoundary(job) => (job.start_ms, job.end_ms),
        }
    }
}

/// A stop-time drain barrier is queued after all accepted jobs. The worker
/// acknowledges it only after it has applied the preceding acoustic evidence,
/// so persistence cannot race speaker assignment.
enum EmbeddingWorkerMessage {
    Job(TurnJob),
    LocalCadence {
        end_ms: i64,
    },
    /// Stop-time only (LUM-0244): give every remembered first sighting its
    /// record before the acoustic drain barrier acks — see
    /// `drain_pending_first_sightings`. Travels on the normal FIFO so every
    /// queued context lands first.
    FinalizePendingSightings,
    Drain(mpsc::Sender<()>),
}

/// Stop-time tail work travels on a separate one-slot queue so it cannot sit
/// behind every historical rolling context. The regular queue remains FIFO for
/// the rest of the session; this only guarantees that the last spoken turn is
/// attributed before a bounded finalization timeout persists the transcript.
enum PriorityEmbeddingWorkerMessage {
    Tail(AcousticJob, mpsc::Sender<()>),
}

// The boundary result deliberately owns one fixed, bounded plan. Boxing this
// selector variant would add an allocation on every completed hint solely to
// reduce the enum's stack size; the per-session serial worker has ample stack.
#[allow(clippy::large_enum_variant)]
enum WorkerInput {
    Normal(EmbeddingWorkerMessage),
    Priority(PriorityEmbeddingWorkerMessage),
    Boundary(LocalBoundaryJob),
    BoundaryPlan(BoundaryPlanningResult),
}

/// Prefer a stop-time tail job at the next inference boundary, but do not spin
/// while the regular queue is empty. A short timeout makes the priority lane
/// responsive without adding a hot-path wake-up to normal captioning.
#[cfg(test)]
fn receive_next_work(
    rx: &Receiver<EmbeddingWorkerMessage>,
    priority_rx: &Receiver<PriorityEmbeddingWorkerMessage>,
    boundary_rx: &Receiver<LocalBoundaryJob>,
) -> Option<WorkerInput> {
    loop {
        match priority_rx.try_recv() {
            Ok(message) => return Some(WorkerInput::Priority(message)),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
        }
        match rx.try_recv() {
            Ok(message) => return Some(WorkerInput::Normal(message)),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
        }
        match boundary_rx.try_recv() {
            Ok(job) => return Some(WorkerInput::Boundary(job)),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
        }
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(message) => return Some(WorkerInput::Normal(message)),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                if let Ok(message) = priority_rx.try_recv() {
                    return Some(WorkerInput::Priority(message));
                }
                return boundary_rx.try_recv().ok().map(WorkerInput::Boundary);
            }
        }
    }
}

fn receive_next_work_or_plan(
    rx: &Receiver<EmbeddingWorkerMessage>,
    priority_rx: &Receiver<PriorityEmbeddingWorkerMessage>,
    boundary_rx: &Receiver<LocalBoundaryJob>,
    plan_rx: &Receiver<BoundaryPlanningResult>,
) -> Option<WorkerInput> {
    loop {
        if let Ok(message) = priority_rx.try_recv() {
            return Some(WorkerInput::Priority(message));
        }
        if let Ok(message) = rx.try_recv() {
            return Some(WorkerInput::Normal(message));
        }
        if let Ok(result) = plan_rx.try_recv() {
            return Some(WorkerInput::BoundaryPlan(result));
        }
        if let Ok(job) = boundary_rx.try_recv() {
            return Some(WorkerInput::Boundary(job));
        }
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(message) => return Some(WorkerInput::Normal(message)),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                if let Ok(message) = priority_rx.try_recv() {
                    return Some(WorkerInput::Priority(message));
                }
                if let Ok(result) = plan_rx.try_recv() {
                    return Some(WorkerInput::BoundaryPlan(result));
                }
                return boundary_rx.try_recv().ok().map(WorkerInput::Boundary);
            }
        }
    }
}

fn acknowledge_pending_drains(acks: &mut Vec<mpsc::Sender<()>>) {
    for done in acks.drain(..) {
        let _ = done.send(());
    }
}

/// Bounded queue: a burst beyond this simply drops the oldest evidence
/// opportunity (turns keep arriving; centroids converge regardless).
const JOB_QUEUE_CAP: usize = 64;
const BOUNDARY_JOB_QUEUE_CAP: usize = 4;

/// Choose the beginning of one audio-clock local context. The context span is
/// deliberately the same as its signed cadence: with the shipping 4 s value,
/// the 4–8 s context is wholly on the outgoing side of an 8 s handoff and the
/// 8–12 s context is wholly on the incoming side. A previous hard-coded 8 s
/// trailing window overlapped both contexts, letting one wide provider final
/// make the previous voice dominate the new speaker's opening words.
///
/// Keeping this derived from the existing, session-frozen control-plane value
/// also means operators do not need to tune a hidden second duration. The
/// buffer validates the cadence to the 2–8 s supported range before it reaches
/// the worker.
fn local_context_start_ms(context_end_ms: i64, cadence_ms: i64) -> i64 {
    context_end_ms.saturating_sub(cadence_ms.max(1)).max(0)
}

/// The start the worker actually uses for a `LocalCadence` job (LUM-0192
/// review finding 1 on commit `530516dc`): `seed_end_ms`
/// (`LiveTranscriptBuffer::local_context_seed_end_ms`) when a genuine seed
/// was claimed for this session and `context_end_ms` is exactly the first
/// on-grid tick, so that context tiles against the seed instead of nesting
/// it; [`local_context_start_ms`] unchanged otherwise. `seed_end_ms` is
/// `i64::MIN` (never tiles) when no seed was ever claimed on this buffer —
/// the 2 s operator minimum, where the seed collapses into the grid's own
/// first tick, or a session where some other claim happened to land on that
/// exact frontier value first.
///
/// An exact-value check, not a general "the previous context was off-grid"
/// rule, for the same reason `LiveTranscriptBuffer::claim_local_context_end`'s
/// gate exception is one: `seed_end_ms` is recorded once for the whole
/// session, only when the seed transition genuinely happened, so it cannot
/// fire for some unrelated pair of claims that merely land close together
/// elsewhere in a session.
fn local_cadence_start_ms(context_end_ms: i64, cadence_ms: i64, seed_end_ms: i64) -> i64 {
    if context_end_ms == cadence_ms && seed_end_ms != i64::MIN && seed_end_ms < cadence_ms {
        seed_end_ms
    } else {
        local_context_start_ms(context_end_ms, cadence_ms)
    }
}

/// The audio-clock scheduler only enqueues at the session's configured cadence
/// (normally 4 s). Polling is deliberately lightweight: the expensive work is
/// still bounded by the worker's job queue and happens off the capture thread.
const LOCAL_CONTEXT_SCHEDULER_POLL: Duration = Duration::from_millis(50);

/// How much earlier than a full cadence tick the very FIRST local acoustic
/// context is allowed to land (LUM-0192 cause 3: "time-to-first-name is
/// bounded below by the context cadence"). Until the first context completes
/// there is no acoustic evidence at all for whoever is speaking, so a
/// newly started recording spent a full `advance_ms` — 4 s at the shipping
/// default — with every word unattributed by construction, purely because
/// the clock had not ticked yet.
///
/// Fixed at 2 s rather than a fraction of the configured cadence. It mirrors
/// `MIN_LOCAL_CONTEXT_ADVANCE_MS` in `live_transcript_buffer.rs` — an
/// operator can already run the WHOLE meeting at this width — so this reuses
/// an existing, shipped setting rather than inventing a new one. That is
/// narrower than "no new window-quality regime", and it is worth stating the
/// risk plainly rather than asserting equivalence:
///
/// - This repository's own measurement of that width is weaker, not the
///   same: `DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`'s own doc records "the captured
///   20-reader audio-clock gate resolves 20/20 at 4 s; 2 s resolved 18/20
///   while increasing work". A 2 s context is a measurably worse context.
/// - The session's first context is not an ordinary one — it is the one
///   that mints the first cluster, and a short window minting a cluster from
///   too little signal is exactly how LUM-0206 produced a participant who
///   was never in the meeting: measured on the AMI slice, four real people
///   produced six clusters, and the three spurious ones held 1.6-2.8 s each
///   (see the sub-turn grouping comment later in this file's `worker_loop`).
/// - The first context is not restricted to match-only evidence. Checked,
///   not assumed: an unpadded turn (`SpeakerTurn::is_padded()` false) goes
///   through `assign_turn_acoustically`, which may originate a cluster, same
///   as a first solo turn at any other cadence tick — a 2 s context with
///   continuous speech is not padded. That is necessary (someone has to be
///   the first cluster) and is not a new door this change opens, but it does
///   mean the weaker width above is not fenced off from origination.
///
/// The mitigation that does apply unconditionally: the embedder's own
/// silence gate (`embedder.rs`'s `EMBED_SILENCE_FLOOR_RMS` check inside
/// `embed_turn_16k`) refuses to embed audio too quiet to carry a voice
/// signature, so a meeting that opens with silence cannot mint a phantom
/// cluster from noise. Beyond that this is a stated risk, not a measured
/// defect — no lane this change touches can measure a phantom-cluster rate
/// specifically on meeting-opening speech, because the offline harness never
/// constructs this clock and the harness-facing replay mirrors it instead of
/// calling it (see the LUM-0192 ticket). It would be falsified by a fixture
/// scoring cluster count at real meetings' true openings across enough
/// recordings to be more than anecdote, and confirmed by the same fixture
/// showing an elevated spurious-cluster rate specifically in a session's
/// first ~2 s versus its steady state. Not built here; named so the next
/// reader does not have to re-derive it.
///
/// An operator who has already turned the cadence dial down to the 2 s floor
/// sees no earlier tick at all (`.min(advance_ms)` below): there is nothing
/// earlier left to give them, so the feature is inert exactly where it would
/// otherwise have to invent a context shorter than the product ever runs.
pub(crate) const EARLY_FIRST_CONTEXT_MS: i64 = 2_000;

/// Produces local acoustic context endpoints from the audio stream clock: one
/// early seed, then the ordinary cadence grid, untouched. Vendor finals are
/// deliberately not part of this clock: they can arrive late and span a
/// speaker handoff.
///
/// The first endpoint lands at [`EARLY_FIRST_CONTEXT_MS`] (LUM-0192 cause 3).
/// Every endpoint after that is exactly `advance_ms`, `2*advance_ms`,
/// `3*advance_ms`, … — the SAME absolute grid this clock would produce with
/// no seed at all, not that grid re-based from the seed. An earlier version
/// re-seeded the whole recurrence instead (seed, seed+advance, seed+2*advance,
/// …): every gap stayed uniform, but every later tick's absolute time shifted
/// earlier by `advance_ms - EARLY_FIRST_CONTEXT_MS`. A live capture then
/// measured the cost of that shift directly: a speaker active only inside one
/// un-shifted grid slot (e.g. 110.4–113.8 s, sampled by the un-shifted
/// 108–112 s AND 112–116 s contexts) was sampled by a single *different*
/// shifted context instead (110–114 s), losing the second independent
/// acoustic corroboration a promotion decision needed and leaving them
/// "Unknown speaker" for the rest of the meeting. Every on-grid tick must
/// stay at its un-shifted absolute time for every voice to see exactly the
/// on-grid evidence it always did; only the addition of the early seed is
/// new.
///
/// The seed and the first on-grid tick are not always a full cadence apart —
/// at the shipping 4 s default they are `advance_ms - EARLY_FIRST_CONTEXT_MS`
/// = 2 s apart — which [`crate::live_transcript_buffer::LiveTranscriptBuffer`]'s
/// claim frontier accepts as the one named exception to its usual
/// full-cadence spacing rule (see that function's doc), or its cursor would
/// move past that tick and permanently uncover
/// `[EARLY_FIRST_CONTEXT_MS, advance_ms)`. [`local_context_start_ms`] alone
/// derives a context's start purely from its own end and the cadence, never
/// from the previous context's end, so it would make the first on-grid
/// window (`[0, advance_ms)`) a strict superset of the seed's own window
/// (`[0, EARLY_FIRST_CONTEXT_MS)`) — embedding, and TEACHING, the session's
/// opening span twice, which can reach
/// `gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY` from one uninterrupted
/// stretch of speech (review finding 1 on commit `530516dc`). [`local_cadence_start_ms`]
/// is what the worker actually calls for a `LocalCadence` job: it starts the
/// first on-grid context at the seed's own end
/// (`LiveTranscriptBuffer::local_context_seed_end_ms`) instead, so the two
/// windows tile — `[0, EARLY_FIRST_CONTEXT_MS)`, then
/// `[EARLY_FIRST_CONTEXT_MS, advance_ms)` — and every context after the first
/// on-grid tick tiles exactly as it always did (see the tests below).
///
/// `pub(crate)` so there is exactly one seed and one recurrence for this
/// schedule. `speaker_rederivation::engine_replay::EngineReplay` — the
/// shipped "work out this meeting's speakers again" feature — constructs
/// this same type rather than a second, hand-rolled copy.
#[derive(Debug, Clone)]
pub(crate) struct LocalContextClock {
    advance_ms: i64,
    /// The one off-grid tick this clock ever produces. `Some` until
    /// `due_through` has returned it once, then `None` forever; already
    /// `None` from construction when the configured cadence is at the 2 s
    /// floor, where the seed collapses into the grid's own first tick and
    /// there is nothing early left to give.
    pending_seed_ms: Option<i64>,
    /// The next ON-grid tick: always a multiple of `advance_ms`, starting at
    /// `advance_ms` itself and stepping by `advance_ms` on every claim. This
    /// field alone is the entire pre-LUM-0192 recurrence, untouched by the
    /// seed above — restoring it exactly, independent of the seed, is what
    /// fixes the phase-shift regression a reseeded version of this clock
    /// caused.
    next_grid_end_ms: i64,
}

impl LocalContextClock {
    pub(crate) fn new(advance_ms: i64) -> Self {
        let advance_ms = advance_ms.max(1);
        // Never later than a full cadence tick, and never earlier than
        // session start; at the operator's minimum configured cadence the
        // two bounds meet, `seed_ms < advance_ms` is false, and there is no
        // separate seed at all — exactly today's un-shifted behaviour.
        let seed_ms = EARLY_FIRST_CONTEXT_MS.min(advance_ms);
        let pending_seed_ms = (seed_ms < advance_ms).then_some(seed_ms);
        Self {
            advance_ms,
            pending_seed_ms,
            next_grid_end_ms: advance_ms,
        }
    }

    pub(crate) fn due_through(&mut self, stream_end_ms: i64) -> Vec<i64> {
        let mut due = Vec::new();
        // The seed, when it exists at all, is always earlier than every
        // on-grid tick (`pending_seed_ms` is only ever `Some` when strictly
        // less than `advance_ms <= next_grid_end_ms`), so pushing it first
        // keeps this vector ascending, exactly as every caller — the CAS
        // claim frontier included — requires.
        if let Some(seed_ms) = self.pending_seed_ms {
            if seed_ms <= stream_end_ms {
                due.push(seed_ms);
                self.pending_seed_ms = None;
            }
        }
        while self.next_grid_end_ms <= stream_end_ms {
            due.push(self.next_grid_end_ms);
            self.next_grid_end_ms = self.next_grid_end_ms.saturating_add(self.advance_ms);
        }
        due
    }
}

fn pump_local_context_clock_once(
    live_buffer: &LiveTranscriptBuffer,
    clock: &mut LocalContextClock,
    stream_end_ms: i64,
) {
    // Preserve the frozen cadence exactly: every due normal context is offered
    // before the lower-priority boundary lane is woken by the same clock tick.
    for context_end_ms in clock.due_through(stream_end_ms) {
        let _ = live_buffer.enqueue_local_context_at(context_end_ms);
    }
    let _ = live_buffer.pump_ready_soniox_boundaries(stream_end_ms);
}

/// Handle stored on the live buffer; `try_send` so the transcript hot path
/// can never block on embedding backpressure.
#[derive(Clone)]
pub struct EmbeddingJobSender {
    tx: SyncSender<EmbeddingWorkerMessage>,
    priority_tx: SyncSender<PriorityEmbeddingWorkerMessage>,
    boundary_tx: SyncSender<LocalBoundaryJob>,
}

impl EmbeddingJobSender {
    pub fn enqueue(&self, job: TurnJob) {
        match self.tx.try_send(EmbeddingWorkerMessage::Job(job)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                log::debug!("[speaker-embedder] job queue full — dropping turn");
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    pub fn enqueue_local_cadence(&self, end_ms: i64) {
        match self
            .tx
            .try_send(EmbeddingWorkerMessage::LocalCadence { end_ms })
        {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                log::debug!("[speaker-embedder] job queue full — dropping cadence context");
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// Stop-time only (LUM-0244): ask the worker to record every remembered
    /// first sighting, on the normal FIFO so every queued context lands
    /// first. Callers follow with `drain(...)` to wait for completion. Like
    /// the drain barrier itself, a full queue is retried to the deadline —
    /// silently dropping this message would flip `acoustic_finalized` while
    /// the promotion snapshot never sees the sightings.
    pub fn finalize_pending_sightings(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            match self
                .tx
                .try_send(EmbeddingWorkerMessage::FinalizePendingSightings)
            {
                Ok(()) => return true,
                Err(TrySendError::Full(_)) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(TrySendError::Full(_)) => {
                    log::warn!(
                        "[speaker-embedder] finalize-pending-sightings timed out while enqueueing"
                    );
                    return false;
                }
                Err(TrySendError::Disconnected(_)) => return false,
            }
        }
    }

    /// Boundary work owns a separate low-priority four-job lane. Saturation
    /// drops the incoming hint and cannot consume cadence or stop-tail slots.
    pub fn enqueue_boundary(&self, job: LocalBoundaryJob) -> bool {
        match self.boundary_tx.try_send(job) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
        }
    }

    /// Process the last captured local context ahead of stale regular work.
    /// This is used only during stop/finalize, after captioning has stopped.
    /// The acknowledgement means the tail itself is applied; callers can then
    /// separately wait for the normal FIFO drain with their remaining budget.
    pub fn prioritize_tail(&self, job: AcousticJob, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let (done_tx, done_rx) = mpsc::channel();
        let mut message = PriorityEmbeddingWorkerMessage::Tail(job, done_tx);
        loop {
            match self.priority_tx.try_send(message) {
                Ok(()) => break,
                Err(TrySendError::Full(returned)) if Instant::now() < deadline => {
                    message = returned;
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(TrySendError::Full(_)) => {
                    log::warn!(
                        "[speaker-embedder] final tail priority queue timed out while enqueueing"
                    );
                    return false;
                }
                Err(TrySendError::Disconnected(_)) => return false,
            }
        }

        match done_rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(()) => true,
            Err(_) => {
                log::warn!(
                    "[speaker-embedder] final tail priority job timed out after {:?}",
                    timeout
                );
                false
            }
        }
    }

    /// Background-finalize only: wait until every job accepted before this
    /// call has been processed. The live caption path remains non-blocking.
    pub fn drain(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let (done_tx, done_rx) = mpsc::channel();
        loop {
            match self
                .tx
                .try_send(EmbeddingWorkerMessage::Drain(done_tx.clone()))
            {
                Ok(()) => break,
                Err(TrySendError::Full(_)) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(TrySendError::Full(_)) => {
                    log::warn!(
                        "[speaker-embedder] final acoustic drain timed out while enqueueing barrier"
                    );
                    return false;
                }
                Err(TrySendError::Disconnected(_)) => return false,
            }
        }

        match done_rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(()) => true,
            Err(_) => {
                log::warn!(
                    "[speaker-embedder] final acoustic drain timed out after {:?}",
                    timeout
                );
                false
            }
        }
    }
}

/// Holds the receiving end of a test job channel and reports what the live
/// buffer actually enqueued.
#[cfg(test)]
pub(crate) struct CapturedJobs {
    rx: Receiver<EmbeddingWorkerMessage>,
    // Kept alive so `EmbeddingJobSender::prioritize_tail` sees a connected
    // channel rather than a disconnect that reads as "worker gone".
    _priority_rx: Receiver<PriorityEmbeddingWorkerMessage>,
    boundary_rx: Receiver<LocalBoundaryJob>,
}

#[cfg(test)]
impl CapturedJobs {
    /// Every `TurnJob` accepted so far, oldest first. Drain barriers are
    /// ignored — they are bookkeeping, not scheduled acoustic work.
    pub(crate) fn drain(&self) -> Vec<TurnJob> {
        let mut jobs = Vec::new();
        while let Ok(message) = self.rx.try_recv() {
            match message {
                EmbeddingWorkerMessage::Job(job) => jobs.push(job),
                EmbeddingWorkerMessage::LocalCadence { end_ms } => jobs.push(TurnJob {
                    label: String::new(),
                    segment_id: String::new(),
                    start_ms: 0,
                    end_ms,
                }),
                EmbeddingWorkerMessage::Drain(_)
                | EmbeddingWorkerMessage::FinalizePendingSightings => {}
            }
        }
        jobs
    }

    pub(crate) fn drain_boundaries(&self) -> Vec<LocalBoundaryJob> {
        let mut jobs = Vec::new();
        while let Ok(job) = self.boundary_rx.try_recv() {
            jobs.push(job);
        }
        jobs
    }
}

/// A job sender with no worker behind it, for tests that need to count the
/// acoustic work a session schedules rather than perform it.
///
/// The queue is deliberately far deeper than `JOB_QUEUE_CAP` (64), because
/// `enqueue` is `try_send` and drops **silently** when full: a saturated queue
/// makes an over-scheduling regression read as exactly the expected count, so
/// the test would go green on the bug (LUM-0163).
///
/// **That hazard is real but does not bind the only current caller, and an
/// earlier version of this comment implied it did.** Measured: the 60 s fixture
/// in `one_minute_of_audio_schedules_exactly_the_cadence_grid_of_contexts`
/// schedules 16 contexts (the LUM-0192 early seed plus the 15-context
/// un-shifted grid), and 42 pre-LUM-0163-fix — both under 64, and even a
/// doubling of the fixed count is only 32. Shrinking this channel to
/// `JOB_QUEUE_CAP` and re-running that test leaves it **green**, so the extra
/// depth buys nothing today. Saturation starts at 64 contexts = the seed plus
/// 63 on-grid ticks = **252 s** of audio at the 4 s cadence, so the depth is
/// here for fixtures longer than that, which is the realistic direction for
/// this test to grow.
#[cfg(test)]
pub(crate) fn test_job_channel() -> (EmbeddingJobSender, CapturedJobs) {
    let (tx, rx) = std::sync::mpsc::sync_channel::<EmbeddingWorkerMessage>(JOB_QUEUE_CAP * 64);
    let (priority_tx, _priority_rx) =
        std::sync::mpsc::sync_channel::<PriorityEmbeddingWorkerMessage>(1);
    let (boundary_tx, boundary_rx) =
        std::sync::mpsc::sync_channel::<LocalBoundaryJob>(BOUNDARY_JOB_QUEUE_CAP);
    (
        EmbeddingJobSender {
            tx,
            priority_tx,
            boundary_tx,
        },
        CapturedJobs {
            rx,
            _priority_rx,
            boundary_rx,
        },
    )
}

/// Spawn the embedding worker for one recording session. Returns the job
/// sender to attach to the live buffer. The worker exits when the sender
/// side disconnects or the live buffer is dropped.
pub fn spawn_embedding_worker(
    buffer: Weak<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
) -> EmbeddingJobSender {
    let (tx, rx) = std::sync::mpsc::sync_channel::<EmbeddingWorkerMessage>(JOB_QUEUE_CAP);
    let (priority_tx, priority_rx) =
        std::sync::mpsc::sync_channel::<PriorityEmbeddingWorkerMessage>(1);
    let (boundary_tx, boundary_rx) =
        std::sync::mpsc::sync_channel::<LocalBoundaryJob>(BOUNDARY_JOB_QUEUE_CAP);
    let handle = EmbeddingJobSender {
        tx,
        priority_tx,
        boundary_tx,
    };
    std::thread::Builder::new()
        .name("lumen-speaker-embedder".into())
        .spawn(move || {
            worker_loop(
                buffer,
                tap,
                rx,
                priority_rx,
                boundary_rx,
                WorkerModelSource::Production,
            )
        })
        .map(|_| ())
        .unwrap_or_else(|e| {
            log::warn!("[speaker-embedder] failed to spawn worker thread: {e}");
        });
    handle
}

/// Schedule local-first acoustic contexts directly from audio supplied to the
/// STT stream. This closes the live gap where a vendor's first final arrives
/// only after a rapid speaker change: prior code had no acoustic window for
/// the outgoing speaker, so both turns were attributed to the incoming voice.
///
/// The clock's first tick lands early (LUM-0192 cause 3, see
/// [`EARLY_FIRST_CONTEXT_MS`]), so the first speaker of a session no longer
/// waits a full cadence for the first acoustic evidence to exist at all.
///
/// The scheduler is started only by the live audio path, after the buffer has
/// attached its worker sender. It holds no strong buffer reference, so it exits
/// automatically with the recording and does not affect offline/evaluation
/// callers that construct an embedding worker directly.
pub fn spawn_local_context_scheduler(buffer: Weak<LiveTranscriptBuffer>, tap: Arc<TurnAudioTap>) {
    let Some(live_buffer) = buffer.upgrade() else {
        return;
    };
    if !live_buffer.local_first() {
        return;
    }
    // From this point the audio clock exclusively owns local contexts. Set the
    // guard before the worker thread starts so a concurrently arriving vendor
    // final cannot phase-shift the cadence frontier.
    live_buffer.activate_audio_clock_contexts();
    let cadence_ms = live_buffer.local_context_advance_ms();
    drop(live_buffer);

    if let Err(e) = std::thread::Builder::new()
        .name("lumen-local-speaker-clock".into())
        .spawn(move || {
            let mut clock = LocalContextClock::new(cadence_ms);
            loop {
                let stream_end_ms = tap.stream_end_ms();
                let Some(live_buffer) = buffer.upgrade() else {
                    return;
                };
                pump_local_context_clock_once(&live_buffer, &mut clock, stream_end_ms);
                drop(live_buffer);
                std::thread::sleep(LOCAL_CONTEXT_SCHEDULER_POLL);
            }
        })
    {
        log::warn!("[speaker-embedder] local context scheduler did not start: {e}");
    }
}

enum WorkerModelSource {
    Production,
    #[cfg(test)]
    Attested {
        models: PublicBoundaryModelsAttested,
        startup: SyncSender<Result<(), &'static str>>,
        worker_exited: Arc<AtomicBool>,
        planner_exited: Arc<AtomicBool>,
    },
}

struct ThreadExitFlag(Option<Arc<AtomicBool>>);

impl Drop for ThreadExitFlag {
    fn drop(&mut self) {
        if let Some(exited) = &self.0 {
            exited.store(true, Ordering::Release);
        }
    }
}

fn worker_loop(
    buffer: Weak<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
    rx: Receiver<EmbeddingWorkerMessage>,
    priority_rx: Receiver<PriorityEmbeddingWorkerMessage>,
    boundary_rx: Receiver<LocalBoundaryJob>,
    model_source: WorkerModelSource,
) {
    let worker_exit = match &model_source {
        WorkerModelSource::Production => None,
        #[cfg(test)]
        WorkerModelSource::Attested { worker_exited, .. } => Some(Arc::clone(worker_exited)),
    };
    let _worker_exit = ThreadExitFlag(worker_exit);
    // Liveness telemetry (LUM-0073c): grab the shared status once at start so
    // the UI can tell "acoustic engine active" from "never loaded" even when
    // model acquisition fails below and the worker exits early.
    let status = buffer.upgrade().map(|b| b.acoustic_status_arc());
    if let Some(s) = &status {
        s.worker_started.store(true, Ordering::Relaxed);
    }
    // Production retains its degrade-not-fail downloader path. The registered
    // public/offline probe has a distinct cfg(test) branch that consumes a
    // non-empty attestation token, rechecks it, and directly loads only those
    // paths; that branch has no `ensure_*` or downloader callsite.
    let (embedder, segmenter, boundary_planner) = match model_source {
        WorkerModelSource::Production => {
            let model_path = match ensure_embedding_model_available() {
                Ok(p) => p,
                Err(e) => {
                    log::warn!(
                        "[speaker-embedder] embedding model unavailable — session continues \
                         without acoustic speaker evidence: {e}"
                    );
                    return;
                }
            };
            let embedder = match SpeakerEmbedder::load(&model_path) {
                Ok(e) => e,
                Err(e) => {
                    log::warn!("[speaker-embedder] failed to load embedding model: {e}");
                    return;
                }
            };
            if let Some(s) = &status {
                s.embedder_loaded.store(true, Ordering::Relaxed);
            }
            log::info!("[speaker-embedder] acoustic speaker engine active");

            // Speaker-aware segmentation (LUM-0068): split each vendor turn
            // into single-speaker sub-turns. Production continues to degrade
            // to whole-turn embedding when segmentation is unavailable.
            let segmenter = match segmentation::ensure_segmentation_model_available()
                .and_then(|p| PyannoteSegmenter::load(&p))
            {
                Ok(s) => {
                    log::info!("[speaker-embedder] speaker-aware segmentation active");
                    if let Some(st) = &status {
                        st.segmenter_loaded.store(true, Ordering::Relaxed);
                    }
                    Some(s)
                }
                Err(e) => {
                    log::warn!(
                        "[speaker-embedder] segmentation unavailable — embedding whole vendor \
                         turns (vendor-boundary fallback): {e}"
                    );
                    None
                }
            };
            let boundary_planner =
                spawn_joinable_boundary_planner(buffer.clone(), None).without_join();
            (embedder, segmenter, boundary_planner)
        }
        #[cfg(test)]
        WorkerModelSource::Attested {
            models,
            startup,
            planner_exited,
            ..
        } => {
            let boundary_planner =
                spawn_joinable_boundary_planner(buffer.clone(), Some(planner_exited));
            let acquired = acquire_attested_public_boundary_models_with(
                models,
                |embedding_path, segmentation_path| {
                    let embedder = SpeakerEmbedder::load(embedding_path).map_err(|_| ())?;
                    let segmenter = PyannoteSegmenter::load(segmentation_path).map_err(|_| ())?;
                    Ok::<_, ()>((embedder, segmenter))
                },
            );
            let (embedder, segmenter) = match acquired {
                Ok(models) => models,
                Err(message) => {
                    let _ = startup.send(Err(message));
                    return;
                }
            };
            if let Some(s) = &status {
                s.embedder_loaded.store(true, Ordering::Release);
                s.segmenter_loaded.store(true, Ordering::Release);
            }
            let _ = startup.send(Ok(()));
            (embedder, Some(segmenter), boundary_planner)
        }
    };
    let mut consecutive_errors = 0u32;
    // First sightings of voices that have not yet earned a cluster
    // (LUM-0244). Session-scoped: a voice's second sighting usually arrives
    // one or two contexts after its first, and this list is what lets the
    // first sighting's rows heal when the voice is finally born.
    let mut pending_first_sightings: Vec<PendingFirstSighting> = Vec::new();
    let mut source_corrections = source_correction::SourceCorrections::default();
    while let Some(input) =
        receive_next_work_or_plan(&rx, &priority_rx, &boundary_rx, boundary_planner.results())
    {
        if let WorkerInput::BoundaryPlan(result) = input {
            boundary_planner.sender().release_result_slot();
            let Some(buf) = buffer.upgrade() else {
                break;
            };
            debug_assert!(result.plan.planner_bytes <= 8 * 1024 * 1024);
            debug_assert!(result.plan.primitive_visits <= 800_000);
            record_boundary_commit_attempt(&buf);
            match buf.commit_soniox_boundary_plan(result.plan) {
                Ok(receipt) => {
                    record_boundary_commit_outcome(
                        &buf,
                        BoundaryCommitCounterOutcome::Succeeded(receipt.row_swaps),
                    );
                    debug_assert!(receipt.operation_count <= 2);
                    debug_assert!(receipt.row_swaps <= 64);
                    debug_assert!(receipt.attempt <= 1);
                    // Allocating text/ledger repair stays outside the sealed commit.
                    let late_repaired =
                        buf.repair_late_acoustic_boundaries().repaired_memberships > 0;
                    let advisory_current = buf
                        .turn_tap_stream_end_for_boundary_planner()
                        .is_some_and(|clock_ms| {
                            buf.is_soniox_boundary_job_current(&result.job, clock_ms)
                        });
                    if advisory_current && receipt.notify_updated {
                        crate::transcription::live_common::submit_boundary_advisory(
                            crate::transcription::live_common::BoundaryAdvisory::SpeakerUpdated,
                            result.job.generation,
                            Arc::downgrade(&buf),
                        );
                    }
                    if advisory_current && (receipt.notify_heal || late_repaired) {
                        crate::transcription::live_common::submit_boundary_advisory(
                            crate::transcription::live_common::BoundaryAdvisory::SpeakerHeal,
                            result.job.generation,
                            Arc::downgrade(&buf),
                        );
                    }
                }
                Err(crate::live_transcript_buffer::SonioxBoundaryCommitError::Stale)
                    if result.attempt == 0 =>
                {
                    record_boundary_commit_outcome(&buf, BoundaryCommitCounterOutcome::StaleRetry);
                    let _ = boundary_planner
                        .sender()
                        .try_submit(BoundaryPlanningRequest {
                            job: result.job,
                            inferred: result.retry_inferred,
                            attempt: 1,
                            cancellation: result.cancellation,
                            budget: None,
                            #[cfg(test)]
                            planner_byte_limit: result.planner_byte_limit,
                        });
                }
                Err(_) => {
                    record_boundary_commit_outcome(&buf, BoundaryCommitCounterOutcome::Rejected);
                }
            }
            continue;
        }
        let (first, mut pending_drain_acks) = match input {
            WorkerInput::Normal(EmbeddingWorkerMessage::Job(job)) => {
                (AcousticJob::VendorTurn(job), Vec::new())
            }
            WorkerInput::Normal(EmbeddingWorkerMessage::LocalCadence { end_ms }) => {
                (AcousticJob::LocalCadence { end_ms }, Vec::new())
            }
            WorkerInput::Normal(EmbeddingWorkerMessage::Drain(done)) => {
                let _ = done.send(());
                continue;
            }
            WorkerInput::Normal(EmbeddingWorkerMessage::FinalizePendingSightings) => {
                // Stop-time (LUM-0244): FIFO-ordered after every queued
                // context, followed by the drain barrier the caller waits on.
                if let Some(buf) = buffer.upgrade() {
                    drain_pending_first_sightings(&buf, &mut pending_first_sightings);
                    source_corrections.finish_stop(&buf, &tap, (&embedder, segmenter.as_ref()));
                }
                continue;
            }
            WorkerInput::Priority(PriorityEmbeddingWorkerMessage::Tail(job, done)) => {
                (job, vec![done])
            }
            WorkerInput::Boundary(job) => (AcousticJob::LocalBoundary(job), Vec::new()),
            WorkerInput::BoundaryPlan(_) => unreachable!("handled before acoustic dispatch"),
        };
        let Some(buf) = buffer.upgrade() else {
            // A caller may be synchronously waiting for a final tail context
            // while the session is being torn down.  Do not strand that wait
            // until its timeout when the worker can no longer make progress.
            acknowledge_pending_drains(&mut pending_drain_acks);
            break; // session torn down
        };
        if let AcousticJob::LocalBoundary(job) = first {
            process_local_boundary_job(
                &buf,
                &tap,
                segmenter.as_ref(),
                &embedder,
                job,
                status.as_deref(),
                boundary_planner.sender(),
            );
            acknowledge_pending_drains(&mut pending_drain_acks);
            continue;
        }
        // In vendor-authority mode, retaining only the freshest queued turn is
        // safe: each vendor-labelled final is self-contained and stale acoustic
        // evidence cannot change caption text. In local-first mode that policy
        // was destructive: each job represents the next point on a bounded
        // acoustic timeline, so skipping jobs creates an uncovered time range.
        // That exact gap produced the reproducible 8/20-speaker high-card
        // failure: whole speakers had no local segment and remained forever
        // "Identifying". Process every deliberately coalesced local context in
        // chronological order; the 4 s scheduler cadence bounds this work.
        let mut acoustic_job = first;
        let mut finalize_pending_after_job = false;
        if !buf.local_first() {
            let mut skipped = 0u32;
            while let Ok(message) = rx.try_recv() {
                match message {
                    EmbeddingWorkerMessage::Job(newer) => {
                        acoustic_job = AcousticJob::VendorTurn(newer);
                        skipped += 1;
                    }
                    EmbeddingWorkerMessage::LocalCadence { end_ms } => {
                        acoustic_job = AcousticJob::LocalCadence { end_ms };
                        skipped += 1;
                    }
                    EmbeddingWorkerMessage::FinalizePendingSightings => {
                        // Must run *after* the job being coalesced to, not
                        // before it — defer it to the end of this iteration.
                        finalize_pending_after_job = true;
                    }
                    EmbeddingWorkerMessage::Drain(done) => {
                        // Preserve FIFO semantics: acknowledge only after the
                        // latest vendor job that preceded this barrier lands.
                        pending_drain_acks.push(done);
                        break;
                    }
                }
            }
            if skipped > 0 {
                log::warn!(
                    "[speaker-embedder] embedding backlog: skipped {skipped} stale vendor turn(s) to stay live"
                );
            }
        }
        let job = match acoustic_job {
            AcousticJob::VendorTurn(job) => job,
            AcousticJob::LocalCadence { end_ms } => TurnJob {
                label: String::new(),
                segment_id: String::new(),
                start_ms: local_cadence_start_ms(
                    end_ms,
                    buf.local_context_advance_ms(),
                    buf.local_context_seed_end_ms(),
                ),
                end_ms,
            },
            AcousticJob::LocalBoundary(_) => unreachable!("boundary handled before normal work"),
        };
        // Provider timestamps may lead the captured PCM clock by a few
        // milliseconds (VoxConverse fuzfh: 12 ms). Clamp to audio that is
        // actually present instead of rejecting the whole window at the tail.
        // `job.start_ms` is already the right start for either job kind (the
        // vendor's own turn span, or `local_cadence_start_ms` above for a
        // cadence job); this only guards the tail clamp, it never recomputes
        // a local-first start from the clamped end — that recompute used to
        // silently discard the tiled seed-catch-up start (review finding 1
        // on commit `530516dc`), since `local_context_start_ms` alone cannot see it.
        let acoustic_end_ms = job.end_ms.min(tap.stream_end_ms());
        let acoustic_start_ms = job.start_ms.min(acoustic_end_ms);
        let Some(pcm) = tap.extract_range_ms(acoustic_start_ms, acoustic_end_ms) else {
            // Evicted or ahead of stream — evidence lost, not fatal. Counted so
            // the diagnostic can show a starved engine (tap-clock vs vendor-clock
            // disagreement, the Soniox-relay failure mode) instead of a silent
            // drop. Sampled to the log so a persistent mismatch is visible.
            if let Some(s) = &status {
                let n = s.extract_misses.fetch_add(1, Ordering::Relaxed) + 1;
                if n <= 3 || n % 25 == 0 {
                    log::warn!(
                        "[speaker-embedder] tap had no audio for {}..{}ms (miss #{n}) — \
                         acoustic engine starved; identity falls back to vendor labels",
                        acoustic_start_ms,
                        acoustic_end_ms
                    );
                }
            }
            if finalize_pending_after_job {
                drain_pending_first_sightings(&buf, &mut pending_first_sightings);
                source_corrections.finish_stop(&buf, &tap, (&embedder, segmenter.as_ref()));
            }
            acknowledge_pending_drains(&mut pending_drain_acks);
            continue;
        };
        // Caption-lag / clock-drift gauge (LUM-0090 / LUM-0089): how far the
        // tap has streamed past this final's end. Recorded on a hit (the tap
        // held the window) so a growing max means the vendor clock is falling
        // behind the tap — the relay desync, not just an evicted window.
        if let Some(s) = &status {
            let lag = tap.stream_end_ms().saturating_sub(job.end_ms).max(0);
            s.record_stream_lag(tap.stream_end_ms(), job.end_ms);
            // Surface caption latency in the console (LUM-0090): how far local
            // capture has advanced past the vendor's finalized position ≈ the
            // speech→caption delay. Logged when it exceeds ~2 s so an owner live
            // run pinpoints the lag without opening the diagnostics pill.
            if lag >= 2_000 {
                log::warn!(
                    "[speaker-embedder] caption lag {:.1}s (tap {}ms vs vendor final {}ms) — \
                     transcription is running behind live",
                    lag as f64 / 1000.0,
                    tap.stream_end_ms(),
                    job.end_ms
                );
            }
        }
        let pcm_16k = crate::audio::resample_to_16k(&pcm, tap.sample_rate());

        // Split the vendor turn into single-speaker sub-turns (LUM-0068). When
        // segmentation is off/empty, fall back to the whole turn = prior behavior.
        // `_with_origin`, because identity is being decided below and that is
        // exactly what the plain call drops.
        let whole_turn = crate::speaker_engine::segmentation::SegmentedTurn {
            turn: crate::speaker_engine::segmentation::SpeakerTurn {
                start: 0,
                end: pcm_16k.len(),
                embed_start: 0,
                embed_end: pcm_16k.len(),
                embed_crossed_speaker: false,
            },
            origin: crate::speaker_engine::segmentation::TurnOrigin {
                window: 0,
                local_speaker: 0,
            },
        };
        let ranges: Vec<crate::speaker_engine::segmentation::SegmentedTurn> = match &segmenter {
            Some(seg) => match seg.speaker_turn_spans_with_origin(&pcm_16k) {
                Ok(t) if !t.is_empty() => t,
                _ => vec![whole_turn],
            },
            None => vec![whole_turn],
        };
        // For a LABELLED vendor turn, only the dominant sub-turn may speak for
        // the label. When the segmenter finds several sub-turns it has, by
        // definition, found voices that are NOT the label's dominant talker
        // (an interjection, cross-talk); feeding those under the label
        // guaranteed a fork the moment segmentation worked correctly
        // (2026-07-10 field regression: a named speaker was re-pointed to
        // "Speaker N" mid-meeting). Label-less turns keep all sub-turns —
        // each is clustered acoustically on its own.
        let ranges: Vec<crate::speaker_engine::segmentation::SegmentedTurn> =
            if !job.label.is_empty() && ranges.len() > 1 {
                let plain: Vec<_> = ranges.iter().map(|segmented| segmented.turn).collect();
                dominant_turn(&plain)
                    .and_then(|winner| {
                        ranges
                            .iter()
                            .find(|segmented| segmented.turn == winner)
                            .copied()
                    })
                    .into_iter()
                    .collect()
            } else {
                ranges
            };

        // Embed each sub-turn and feed the engine. For a label-less vendor we
        // track the dominant (longest) sub-turn's cluster to bind onto the
        // transcript segment; for a labelled vendor each sub-turn refines the
        // label's cluster. Recognition + segment binding run once per job.
        let mut dominant: Option<(usize, String)> = None; // (samples, cluster_id)
        let mut label_forked = false;
        let mut had_embedding = false;
        let mut touched_clusters = std::collections::BTreeSet::new();
        let mut source_candidates = Vec::new();
        // Sub-turns the segmentation model has already put together.
        //
        // `speaker_turn_spans` assigns every run in this window a local speaker,
        // so it has *already decided* which of these sub-turns are one voice.
        // Clustering each one independently threw that away and asked the
        // embedder to re-derive it from two seconds of audio — which is how a
        // brief fragment beside a long turn ended up in a cluster of its own.
        // Measured on the AMI slice across all three vendors: four real people,
        // six clusters, of which the three extras held 1.6-2.8 s each. Two were
        // never promoted and rendered "Unknown speaker"; the third was promoted
        // and rendered as a participant who is not in the meeting (LUM-0206).
        //
        // So the group decides once, from its strongest member, and the rest
        // teach that cluster instead of voting on it.
        //
        // Membership is `same_speaker_as`, never a key rebuilt here. pyannote
        // renumbers its local speakers freely between windows, so index 1 in
        // window 3 and index 1 in window 4 are unrelated — that function
        // returns `None` across windows for exactly this reason, and
        // re-deriving the rule beside it is how the two drift apart. A job
        // holds a handful of sub-turns, so the linear scan costs nothing.
        let mut group_cluster: Vec<(crate::speaker_engine::segmentation::TurnOrigin, String)> =
            Vec::new();
        // Carries the embedding that decided each span so the buffer can keep
        // it for the stop-time re-clustering pass (LUM-0267). `Arc` because
        // this vector is drained into the buffer and the embedding is already
        // cloned for the pending-sighting list on the same iteration.
        let mut pending_spans: Vec<(i64, i64, String, std::sync::Arc<[f32]>)> = Vec::new();
        let ranges: Vec<crate::speaker_engine::segmentation::SegmentedTurn> =
            if job.label.is_empty() && ranges.len() > 1 {
                // Groups in the order they start; within a group, strongest first
                // (unpadded before padded, then longest) so its first member makes
                // the decision below.
                //
                // Ordering groups by their earliest turn, NOT by pyannote's speaker
                // index: that index is renumbered freely between windows and means
                // nothing on its own, so making it the primary sort would order the
                // engine's identity decisions — cluster creation, centroid folds,
                // the pending-voice corroboration queue — by a number with no
                // meaning. Earliest-start keeps those decisions in the time order
                // they have always happened in.
                let mut group_start: std::collections::HashMap<(usize, u8), usize> =
                    std::collections::HashMap::new();
                for segmented in &ranges {
                    let key = (segmented.origin.window, segmented.origin.local_speaker);
                    let entry = group_start.entry(key).or_insert(segmented.turn.start);
                    *entry = (*entry).min(segmented.turn.start);
                }
                let mut ordered = ranges.clone();
                ordered.sort_by_key(|segmented| {
                    let key = (segmented.origin.window, segmented.origin.local_speaker);
                    (
                        group_start
                            .get(&key)
                            .copied()
                            .unwrap_or(segmented.turn.start),
                        segmented.origin.local_speaker,
                        segmented.turn.is_padded(),
                        std::cmp::Reverse(segmented.turn.end.saturating_sub(segmented.turn.start)),
                    )
                });
                ordered
            } else {
                ranges
            };
        let Some(speaker_transition) = buf.begin_speaker_state_transition() else {
            if finalize_pending_after_job {
                drain_pending_first_sightings(&buf, &mut pending_first_sightings);
                source_corrections.finish_stop(&buf, &tap, (&embedder, segmenter.as_ref()));
            }
            acknowledge_pending_drains(&mut pending_drain_acks);
            continue;
        };
        if !buf.provider_revision_allows_job(&job.segment_id) {
            drop(speaker_transition);
            if finalize_pending_after_job {
                drain_pending_first_sightings(&buf, &mut pending_first_sightings);
                source_corrections.finish_stop(&buf, &tap, (&embedder, segmenter.as_ref()));
            }
            acknowledge_pending_drains(&mut pending_drain_acks);
            continue;
        }
        for segmented in &ranges {
            let turn = &segmented.turn;
            let (a, b) = (turn.start, turn.end.min(pcm_16k.len()));
            let embed_end = turn.embed_end.min(pcm_16k.len());
            if b <= a || embed_end <= turn.embed_start {
                continue;
            }
            match embedder.embed_turn_16k(&pcm_16k[turn.embed_start..embed_end]) {
                Ok(Some(embedding)) => {
                    consecutive_errors = 0;
                    had_embedding = true;
                    let sub_cluster = if job.label.is_empty() {
                        // Already decided for this local speaker in this window:
                        // fold the audio in and reuse the answer, so the group
                        // cannot split itself across clusters.
                        let already = group_cluster.iter().find(|(origin, _)| {
                            segmented.origin.same_speaker_as(*origin) == Some(true)
                        });
                        if let Some((_, id)) = already {
                            let id = id.clone();
                            // The group's verdict is a PRIOR, never an override.
                            //
                            // Ask this turn's own audio first: `attribute_turn_to_
                            // known_voice` matches an existing voice and can never
                            // originate one. If it recognises somebody, that is
                            // acoustic evidence about THIS audio and it wins —
                            // including when it names a different person from the
                            // group. pyannote resolves up to three speakers per
                            // window and is not always right about which run is
                            // whose; forcing every member onto the group's answer
                            // made a wrong grouping outrank a correct recognition,
                            // and speakers the engine used to identify correctly
                            // stopped being identified at all (owner report,
                            // 2026-08-07, Soniox).
                            //
                            // Only when this turn's audio says nothing — the short
                            // or padded fragment the grouping exists for — does the
                            // group answer for it.
                            //
                            // Either way the cluster learns only from audio that is
                            // mostly this speaker's: a padded window is partly the
                            // neighbours' voices, and folding it would trade one
                            // mislabelled row for a permanently dragged centroid
                            // (LUM-0192). That is why recognition and learning are
                            // two calls here. They used to be one on the recognised
                            // side — `attribute_turn_to_known_voice` folded its own
                            // match — so an unmatched padded fragment was protected
                            // while a *matched* one, the same borrowed audio, was
                            // folded into whoever it resembled.
                            //
                            // "Mostly", not "only": a non-padded turn may have
                            // survived brief interjections, so up to a bounded
                            // share of its frames (each stretch ≤ ~0.1 s, aggregate
                            // under a third even adversarially — segmentation.rs,
                            // MAX_SURVIVED_OVERLAP_FRAMES) can carry a second
                            // voice. Measured on AMI the centroid effect is nil
                            // (confusion flat); if that ever moves, the lever is
                            // carrying the overlapped share on the turn and
                            // refusing to teach above a threshold, not padding.
                            bind_same_window_group_turn(
                                &buf,
                                &embedding,
                                turn,
                                segmented.origin,
                                &group_cluster,
                                &id,
                            )
                        } else {
                            // A padded window is partly the neighbours' voices, so it
                            // may recognise someone but must not declare a new person
                            // (LUM-0192).
                            let decided = if turn.is_padded() {
                                // pyannote already told us, inside this same window,
                                // that a sibling now bound to a different cluster is
                                // NOT this speaker. A padded window borrows exactly
                                // that sibling's audio, so acoustic resemblance to
                                // their cluster is what padding produces by
                                // construction, not evidence about who this is.
                                //
                                // `acoustic_candidate_for_turn` additionally refuses
                                // the recognition attempt outright when the window
                                // crossed into a DIFFERENT local speaker's frames
                                // (LUM-0265) — the cannot-link origination door below
                                // is untouched, since it can only mint a NEW cluster,
                                // and only when pyannote's own verdict says so.
                                let candidate = acoustic_candidate_for_turn(&buf, &embedding, turn);
                                let refused = refuse_match_bound_to_a_cannot_link_sibling(
                                    candidate,
                                    segmented.origin,
                                    &group_cluster,
                                );
                                // Recognition found nobody it may keep — either
                                // no match at all, or only the sibling it must
                                // not borrow. Try the ORIGINATION door instead of
                                // giving up: when pyannote's own verdict for
                                // THIS turn, against a sibling already decided in
                                // this SAME window, is a genuine cannot-link,
                                // that verdict stands in for the second acoustic
                                // sighting `attribute_turn_to_known_voice` can
                                // never demand on its own (see the two "Known
                                // risk" paragraphs on `attribute_turn_with_
                                // cannot_link`'s doc comment before touching
                                // this). `cannot_link_verdict_from_group` can
                                // only ever produce `Some(false)` or `None` —
                                // never `Some(true)` — so this call site cannot
                                // spell a must-link or an absent opinion as a
                                // cannot-link.
                                //
                                // The retry re-runs the identical nearest-cluster
                                // search against `st.clusters`, which nothing
                                // between the two calls mutates, so a refused
                                // match resurfaces unchanged and must be refused
                                // again here — this is what stops a wrong
                                // recognition from slipping back in through the
                                // origination door rather than being redundant
                                // with the refusal above.
                                //
                                // Cluster state only, though: whenever this retry
                                // goes on to originate, `attribute_turn_to_
                                // known_voice` above has already reached
                                // `EngineState::corroborate_pending_voice` on
                                // this same embedding (same `distinct` verdict,
                                // its own `cannot_link` is hardcoded `false`) and
                                // pushed it onto `pending_voices`. The retry then
                                // originates through `cannot_link`, which
                                // short-circuits past the second
                                // `corroborate_pending_voice` call and never
                                // drains that push — this caller hits the
                                // "short-circuiting never drains the pending
                                // sighting" Known risk on `attribute_turn_with_
                                // cannot_link`'s doc comment on every cannot-link
                                // origination, not only sometimes.
                                refused.or_else(|| {
                                    attribute_padded_turn_via_cannot_link_door(
                                        &buf,
                                        &embedding,
                                        segmented.origin,
                                        &group_cluster,
                                    )
                                })
                            } else {
                                // LUM-0244: unpadded origination is gated on
                                // corroboration now — one odd window (a mixed
                                // boundary, a cough) no longer mints a phantom
                                // `A{n}` that lives for the rest of the
                                // meeting. A genuinely new voice speaks again
                                // one context later and originates then, and
                                // this first sighting's span is re-pointed to
                                // the cluster at that moment instead of
                                // staying "Unknown speaker" forever.
                                match assign_unpadded_group_turn(&buf, &embedding, segmented.origin, &group_cluster) {
                                    crate::speaker_engine::AcousticAssignment::Matched(id) => {
                                        Some(id)
                                    }
                                    crate::speaker_engine::AcousticAssignment::Originated(id) => {
                                        if let Some(sighting) =
                                            take_corroborating_sighting(
                                                &mut pending_first_sightings,
                                                &embedding,
                                            )
                                        {
                                            // The born cluster must not start
                                            // life at one observation when the
                                            // voice was already heard twice:
                                            // fold the corroborated first
                                            // sighting in, so the cluster
                                            // carries the same evidence it
                                            // would have had without the gate
                                            // — the authority-grade bars (and
                                            // the acoustically-distinct
                                            // promotion escape) measure it
                                            // fairly.
                                            attach_remembered_sighting(&buf, &id, &sighting);
                                        }
                                        Some(id)
                                    }
                                    crate::speaker_engine::AcousticAssignment::PendingFirstSighting => {
                                        remember_first_sighting(
                                            &mut pending_first_sightings,
                                            PendingFirstSighting {
                                                embedding: embedding.clone(),
                                                start_ms: acoustic_start_ms + (a as i64) / 16,
                                                end_ms: acoustic_start_ms + (b as i64) / 16,
                                            },
                                        );
                                        buf.record_unresolved_local_speaker_segment(
                                            acoustic_start_ms + (a as i64) / 16,
                                            acoustic_start_ms + (b as i64) / 16,
                                        );
                                        None
                                    }
                                    crate::speaker_engine::AcousticAssignment::Refused => {
                                        // The gray zone can never name this
                                        // speaker, but the segmenter and the
                                        // embedder agree someone spoke here —
                                        // the same unresolved marker the
                                        // padded neither-door path records.
                                        buf.record_unresolved_local_speaker_segment(
                                            acoustic_start_ms + (a as i64) / 16,
                                            acoustic_start_ms + (b as i64) / 16,
                                        );
                                        None
                                    }
                                }
                            };
                            if decided.is_none() && turn.is_padded() {
                                // Neither door named this speaker, but the
                                // segmenter and the embedder agree someone
                                // spoke here. Record that much rather than
                                // dropping the span outright — see
                                // `record_unresolved_local_speaker_segment`.
                                buf.record_unresolved_local_speaker_segment(
                                    acoustic_start_ms + (a as i64) / 16,
                                    acoustic_start_ms + (b as i64) / 16,
                                );
                            }
                            decided
                        }
                    } else {
                        source_correction::observe_labelled_source(
                            &buf,
                            &speaker_transition,
                            &job,
                            acoustic_start_ms,
                            turn,
                            &embedding,
                            &mut source_corrections,
                        )
                        .map(|o| {
                            if o.forked {
                                label_forked = true;
                            }
                            o.cluster_id
                        })
                    };
                    if let Some(cluster_id) = sub_cluster {
                        if turn.is_padded() && source_candidates.len() < MAX_PENDING_FIRST_SIGHTINGS
                        {
                            source_candidates.push((*turn, cluster_id.clone()));
                        }
                        if job.label.is_empty() {
                            remember_group_identity(
                                &mut group_cluster,
                                segmented.origin,
                                &cluster_id,
                            );
                        }
                        touched_clusters.insert(cluster_id.clone());
                        // Queue this single-speaker sub-turn for the local speaker
                        // timeline (LUM-0073a1) — the source of truth for
                        // local-first attribution (Track A). pcm_16k is 16 kHz, so
                        // sample_index / 16 = ms; offset by the job's absolute start.
                        //
                        // Queued, not written, because `local_speaker_at` breaks an
                        // overlap tie in favour of the newest observation. Deciding
                        // the group's cluster needs its strongest member first,
                        // which is not time order, and writing in that order would
                        // let a grouping detail move a tie. The flush below restores
                        // time order, which is what segmentation emits and what this
                        // has always recorded.
                        pending_spans.push((
                            acoustic_start_ms + (a as i64) / 16,
                            acoustic_start_ms + (b as i64) / 16,
                            cluster_id.clone(),
                            std::sync::Arc::from(embedding.as_slice()),
                        ));
                        if job.label.is_empty() {
                            let len = b - a;
                            if dominant.as_ref().is_none_or(|(l, _)| len > *l) {
                                dominant = Some((len, cluster_id));
                            }
                        }
                    }
                }
                Ok(None) => {} // too short / too quiet — by design
                Err(e) => {
                    consecutive_errors += 1;
                    if consecutive_errors <= 3 {
                        log::warn!("[speaker-embedder] embedding failed: {e}");
                    }
                    if consecutive_errors == 20 {
                        log::error!(
                            "[speaker-embedder] 20 consecutive embedding failures — \
                             disabling acoustic evidence for this session"
                        );
                        // These spans were earned before the embedder started
                        // failing, and this is the last chance to write them —
                        // the worker is about to stop for the session. Dropping
                        // them here would silently lose attribution that the
                        // pre-batching code had already recorded.
                        flush_spans(&buf, &mut pending_spans);
                        drop(speaker_transition);
                        if finalize_pending_after_job {
                            drain_pending_first_sightings(&buf, &mut pending_first_sightings);
                            source_corrections.finish_stop(
                                &buf,
                                &tap,
                                (&embedder, segmenter.as_ref()),
                            );
                        }
                        acknowledge_pending_drains(&mut pending_drain_acks);
                        return;
                    }
                }
            }
        }

        flush_spans(&buf, &mut pending_spans);
        drop(speaker_transition);

        if !had_embedding {
            if finalize_pending_after_job {
                drain_pending_first_sightings(&buf, &mut pending_first_sightings);
                source_corrections.finish_stop(&buf, &tap, (&embedder, segmenter.as_ref()));
            }
            acknowledge_pending_drains(&mut pending_drain_acks);
            continue;
        }
        if let Some(s) = &status {
            s.turns_embedded.fetch_add(1, Ordering::Relaxed);
        }

        // Local-first attribution (LUM-0073a2): one rolling acoustic window may
        // resolve several earlier short finals. Re-point every overlapping row
        // and name every acoustically touched cluster even when the vendor has
        // not committed its words yet. Publish only after the names settle.
        if buf.local_first() {
            finish_local_acoustic_context(
                &buf,
                acoustic_start_ms,
                acoustic_end_ms,
                touched_clusters,
            )
            .publish(&buf);
            source_corrections.finish_context(
                &buf,
                &tap,
                (&embedder, segmenter.as_ref()),
                acoustic_start_ms,
                &source_candidates,
            );
            if finalize_pending_after_job {
                drain_pending_first_sightings(&buf, &mut pending_first_sightings);
                source_corrections.finish_stop(&buf, &tap, (&embedder, segmenter.as_ref()));
            }
            acknowledge_pending_drains(&mut pending_drain_acks);
            continue;
        }

        // Bind + recognize once per job (LUM-0066 late binding preserved).
        let recognized = if job.label.is_empty() {
            // Label-less vendor (ElevenLabs): bind the dominant sub-turn's
            // acoustic cluster onto this transcript segment.
            if let Some((_, cluster_id)) = &dominant {
                if buf.assign_segment_speaker(&job.segment_id, cluster_id, "acoustic_cluster") {
                    emit_speaker_updated(&buf);
                }
                buf.try_acoustic_recognition_for_cluster(cluster_id)
            } else {
                None
            }
        } else {
            if label_forked {
                log::info!(
                    "[speaker-embedder] label '{}' forked acoustically at {}ms",
                    job.label,
                    job.start_ms
                );
            }
            buf.try_acoustic_recognition_for_label(&job.label)
        };
        // Vendor-agnostic acoustic recognition (LUM-0064): name the cluster when
        // its centroid confidently matches an enrolled voice.
        if let Some(rec) = recognized {
            log::info!(
                "[speaker-embedder] acoustically recognized '{}' (cos {:.3}){}",
                rec.name,
                rec.cosine,
                if rec.merged.is_some() {
                    " — healed a vendor re-label"
                } else {
                    ""
                }
            );
            emit_speaker_updated(&buf);
            if rec.merged.is_some() {
                emit_speaker_heal(&buf);
            }
        }

        // Acoustic consolidation (LUM-0070): vendors re-label one voice
        // mid-meeting (S1 → S2 → S4 around an interjection) and prints rarely
        // arrive for the new label. Now that this turn's embedding is folded,
        // fold together any clusters whose authority-grade centroids agree
        // they are one physical voice — the split heals as evidence lands.
        if buf.consolidate_speaker_clusters() {
            emit_speaker_updated(&buf);
            emit_speaker_heal(&buf);
        }
        source_corrections.finish_context(
            &buf,
            &tap,
            (&embedder, segmenter.as_ref()),
            acoustic_start_ms,
            &source_candidates,
        );
        if finalize_pending_after_job {
            drain_pending_first_sightings(&buf, &mut pending_first_sightings);
            source_corrections.finish_stop(&buf, &tap, (&embedder, segmenter.as_ref()));
        }
        acknowledge_pending_drains(&mut pending_drain_acks);
    }

    // Stop-time backstop (LUM-0244): if the session is being torn down without
    // a `FinalizePendingSightings` pass (app quit mid-meeting), the recorded
    // one-shot voices still get their record here. Normally the list is
    // already empty by the time the loop ends.
    if let Some(buf) = buffer.upgrade() {
        drain_pending_first_sightings(&buf, &mut pending_first_sightings);
        source_corrections.finish_stop(&buf, &tap, (&embedder, segmenter.as_ref()));
    }
}

#[derive(Debug, Clone, Copy)]
struct LocalBoundaryEmbedding {
    turn: crate::speaker_engine::segmentation::SpeakerTurn,
    embedding: FixedBoundaryEmbedding,
}

#[derive(Debug, Clone, Copy)]
struct BoundaryInputs {
    len: u8,
    values: [Option<LocalBoundaryEmbedding>; 2],
}

impl BoundaryInputs {
    fn new() -> Self {
        Self {
            len: 0,
            values: std::array::from_fn(|_| None),
        }
    }

    fn try_push(&mut self, value: LocalBoundaryEmbedding) -> bool {
        let index = self.len as usize;
        let Some(slot) = self.values.get_mut(index) else {
            return false;
        };
        *slot = Some(value);
        self.len += 1;
        true
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn len(&self) -> usize {
        self.len as usize
    }
}

#[derive(Clone)]
struct BoundaryPlanningRequest {
    job: LocalBoundaryJob,
    inferred: BoundaryInputs,
    attempt: u8,
    cancellation: crate::live_transcript_buffer::BoundaryPlanCancellation,
    budget: Option<PlannerBudget>,
    #[cfg(test)]
    planner_byte_limit: usize,
}

#[cfg(test)]
impl BoundaryPlanningRequest {
    fn owned_bytes_for_allocator_baseline(&self) -> usize {
        0
    }
}

struct BoundaryPlanningResult {
    job: LocalBoundaryJob,
    attempt: u8,
    plan: crate::live_transcript_buffer::SonioxBoundaryApplyPlan,
    retry_inferred: BoundaryInputs,
    cancellation: crate::live_transcript_buffer::BoundaryPlanCancellation,
    #[cfg(test)]
    helper_peak_live_bytes: usize,
    #[cfg(test)]
    planner_byte_limit: usize,
}

#[derive(Clone)]
struct BoundaryPlannerSender {
    input: SyncSender<BoundaryPlanningRequest>,
    occupied: Arc<AtomicBool>,
    observer: Weak<LiveTranscriptBuffer>,
}

impl BoundaryPlannerSender {
    fn record(&self, counter: SonioxBoundaryPipelineCounter) {
        if let Some(buffer) = self.observer.upgrade() {
            buffer.record_soniox_boundary_pipeline(counter, 1);
        }
    }

    fn try_submit(&self, mut request: BoundaryPlanningRequest) -> bool {
        self.record(SonioxBoundaryPipelineCounter::PlansOffered);
        #[cfg(test)]
        let limit = request.planner_byte_limit;
        #[cfg(not(test))]
        let limit = 8 * 1024 * 1024;
        let Some(request_and_retry_bytes) = std::mem::size_of::<BoundaryPlanningRequest>()
            .checked_add(std::mem::size_of::<BoundaryPlanningResult>())
            .and_then(|bytes| bytes.checked_add(2 * std::mem::size_of::<FixedBoundaryEmbedding>()))
            .and_then(|bytes| {
                bytes.checked_add(
                    2 * std::mem::size_of::<crate::live_transcript_buffer::SonioxBoundaryInference>(
                    ),
                )
            })
        else {
            self.record(SonioxBoundaryPipelineCounter::PlansRejected);
            return false;
        };
        let Ok(budget) =
            PlannerBudget::for_inputs(request.inferred.len(), limit, request_and_retry_bytes)
        else {
            self.record(SonioxBoundaryPipelineCounter::PlansRejected);
            return false;
        };
        request.budget = Some(budget);
        if self
            .occupied
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.record(SonioxBoundaryPipelineCounter::PlansRejected);
            return false;
        }
        if self.input.try_send(request).is_err() {
            self.occupied.store(false, Ordering::Release);
            self.record(SonioxBoundaryPipelineCounter::PlansRejected);
            return false;
        }
        self.record(SonioxBoundaryPipelineCounter::PlansAccepted);
        true
    }

    fn release_result_slot(&self) {
        self.occupied.store(false, Ordering::Release);
    }

    #[cfg(test)]
    fn is_occupied(&self) -> bool {
        self.occupied.load(Ordering::Acquire)
    }
}

fn boundary_inferences(
    job: &LocalBoundaryJob,
    inferred: &BoundaryInputs,
) -> [Option<crate::live_transcript_buffer::SonioxBoundaryInference>; 2] {
    inferred.values.map(|result| {
        result.map(
            |result| crate::live_transcript_buffer::SonioxBoundaryInference {
                start_ms: job.start_ms.saturating_add(result.turn.start as i64 / 16),
                end_ms: job.start_ms.saturating_add(result.turn.end as i64 / 16),
                embedding: result.embedding,
                padded: result.turn.is_padded(),
            },
        )
    })
}

fn plan_boundary_request(
    request: &BoundaryPlanningRequest,
    job: LocalBoundaryJob,
) -> Result<
    crate::live_transcript_buffer::SonioxBoundaryApplyPlan,
    crate::live_transcript_buffer::SonioxBoundaryCommitError,
> {
    let mut budget = request
        .budget
        .ok_or(crate::live_transcript_buffer::SonioxBoundaryCommitError::Capacity)?;
    budget.claim_inputs()?;
    let inferred = boundary_inferences(&request.job, &request.inferred);
    LiveTranscriptBuffer::plan_soniox_boundary_result_weak(
        &request.cancellation,
        job,
        inferred,
        request.attempt,
        budget,
    )
}

struct JoinableBoundaryPlanner {
    sender: Option<BoundaryPlannerSender>,
    results: Option<Receiver<BoundaryPlanningResult>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl JoinableBoundaryPlanner {
    fn sender(&self) -> &BoundaryPlannerSender {
        self.sender
            .as_ref()
            .expect("boundary planner sender present")
    }

    fn results(&self) -> &Receiver<BoundaryPlanningResult> {
        self.results
            .as_ref()
            .expect("boundary planner result receiver present")
    }

    fn without_join(mut self) -> Self {
        let _ = self.thread.take();
        self
    }

    #[cfg(test)]
    fn detach(mut self) -> (BoundaryPlannerSender, Receiver<BoundaryPlanningResult>) {
        let sender = self.sender.take().expect("boundary planner sender present");
        let results = self
            .results
            .take()
            .expect("boundary planner result receiver present");
        let _ = self.thread.take();
        (sender, results)
    }
}

impl Drop for JoinableBoundaryPlanner {
    fn drop(&mut self) {
        self.sender.take();
        self.results.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn spawn_joinable_boundary_planner(
    buffer: Weak<LiveTranscriptBuffer>,
    exit: Option<Arc<AtomicBool>>,
) -> JoinableBoundaryPlanner {
    let (input_tx, input_rx) = mpsc::sync_channel::<BoundaryPlanningRequest>(1);
    let (result_tx, result_rx) = mpsc::sync_channel::<BoundaryPlanningResult>(1);
    let occupied = Arc::new(AtomicBool::new(false));
    let helper_occupied = Arc::clone(&occupied);
    let sender_observer = buffer.clone();
    let helper_observer = buffer.clone();
    let thread = std::thread::Builder::new()
        .name("lumen-boundary-plan".to_string())
        .spawn(move || {
            let _exit = ThreadExitFlag(exit);
            while let Ok(request) = input_rx.recv() {
                let job = request.job.clone();
                #[cfg(test)]
                let (plan_result, helper_allocations) =
                    crate::live_transcript_buffer::boundary_commit_allocations::measure_detailed_with_live_baseline(
                        request.owned_bytes_for_allocator_baseline(),
                        || {
                            plan_boundary_request(&request, job.clone())
                        },
                    );
                #[cfg(not(test))]
                let plan_result = {
                    plan_boundary_request(&request, job.clone())
                };
                let Ok(plan) = plan_result else {
                    helper_occupied.store(false, Ordering::Release);
                    if let Some(session) = helper_observer.upgrade() {
                        session.record_soniox_boundary_pipeline(
                            SonioxBoundaryPipelineCounter::PlansFailed,
                            1,
                        );
                    }
                    if buffer.strong_count() == 0 {
                        return;
                    }
                    continue;
                };
                // The helper's upgrade is intentionally transient. If every
                // session owner disappeared while the bounded plan was in
                // flight, discard its biometric result and let the thread
                // release the final strong reference instead of publishing
                // into a torn-down session.
                let Some(session) = request.cancellation.upgrade_current() else {
                    helper_occupied.store(false, Ordering::Release);
                    if let Some(session) = helper_observer.upgrade() {
                        session.record_soniox_boundary_pipeline(
                            SonioxBoundaryPipelineCounter::PlansFailed,
                            1,
                        );
                    }
                    if buffer.strong_count() == 0 {
                        return;
                    }
                    continue;
                };
                let still_current = session.is_soniox_boundary_job_current(
                    &job,
                    session
                        .turn_tap_stream_end_for_boundary_planner()
                        .unwrap_or_default(),
                );
                drop(session);
                if !still_current {
                    helper_occupied.store(false, Ordering::Release);
                    if let Some(session) = helper_observer.upgrade() {
                        session.record_soniox_boundary_pipeline(
                            SonioxBoundaryPipelineCounter::PlansFailed,
                            1,
                        );
                    }
                    if buffer.strong_count() == 0 {
                        return;
                    }
                    continue;
                }
                if buffer.strong_count() == 0 {
                    helper_occupied.store(false, Ordering::Release);
                    return;
                }
                let result = BoundaryPlanningResult {
                    job,
                    attempt: request.attempt,
                    plan,
                    retry_inferred: request.inferred,
                    cancellation: request.cancellation,
                    #[cfg(test)]
                    helper_peak_live_bytes: helper_allocations.peak_live_bytes,
                    #[cfg(test)]
                    planner_byte_limit: request.planner_byte_limit,
                };
                if result_tx.try_send(result).is_err() {
                    helper_occupied.store(false, Ordering::Release);
                    if let Some(session) = helper_observer.upgrade() {
                        session.record_soniox_boundary_pipeline(
                            SonioxBoundaryPipelineCounter::PlansFailed,
                            1,
                        );
                    }
                    continue;
                }
                if let Some(session) = helper_observer.upgrade() {
                    session.record_soniox_boundary_pipeline(
                        SonioxBoundaryPipelineCounter::PlansCompleted,
                        1,
                    );
                }
            }
        })
        .ok();
    JoinableBoundaryPlanner {
        sender: Some(BoundaryPlannerSender {
            input: input_tx,
            occupied,
            observer: sender_observer,
        }),
        results: Some(result_rx),
        thread,
    }
}

#[cfg(test)]
fn spawn_boundary_planner(
    buffer: Weak<LiveTranscriptBuffer>,
) -> (BoundaryPlannerSender, Receiver<BoundaryPlanningResult>) {
    spawn_joinable_boundary_planner(buffer, None).detach()
}

/// Keep only PCM-derived evidence closest to the hinted cut: one run crossing
/// it, otherwise the nearest run on each side. This bounds each hint to one
/// segmenter call and no more than two embedding calls.
fn select_boundary_ranges(
    ranges: &[crate::speaker_engine::segmentation::SegmentedTurn],
    cut_sample: usize,
) -> Vec<crate::speaker_engine::segmentation::SegmentedTurn> {
    if let Some(crossing) = ranges
        .iter()
        .filter(|range| range.turn.start < cut_sample && range.turn.end > cut_sample)
        .max_by_key(|range| range.turn.end.saturating_sub(range.turn.start))
    {
        return vec![*crossing];
    }

    let left = ranges
        .iter()
        .filter(|range| range.turn.end <= cut_sample)
        .max_by_key(|range| range.turn.end);
    let right = ranges
        .iter()
        .filter(|range| range.turn.start >= cut_sample)
        .min_by_key(|range| range.turn.start);
    left.into_iter().chain(right).copied().collect()
}

fn process_local_boundary_job(
    buffer: &Arc<LiveTranscriptBuffer>,
    tap: &TurnAudioTap,
    segmenter: Option<&PyannoteSegmenter>,
    embedder: &SpeakerEmbedder,
    job: LocalBoundaryJob,
    status: Option<&AcousticEngineStatus>,
    boundary_plan_tx: &BoundaryPlannerSender,
) {
    let current = buffer.is_soniox_boundary_job_current(&job, tap.stream_end_ms());
    record_boundary_job_consumption(buffer, current);
    if !current {
        return;
    }
    buffer.record_soniox_boundary_pipeline(SonioxBoundaryPipelineCounter::InferenceEntered, 1);
    if !buffer.begin_soniox_boundary_native_call(job.boundary_epoch, job.generation) {
        buffer.record_soniox_boundary_pipeline(SonioxBoundaryPipelineCounter::InferenceError, 1);
        return;
    }
    let Some(pcm) = tap.extract_range_ms(job.start_ms, job.end_ms) else {
        buffer.end_soniox_boundary_native_call(job.boundary_epoch, job.generation);
        buffer.record_soniox_boundary_pipeline(SonioxBoundaryPipelineCounter::InferenceError, 1);
        if let Some(status) = status {
            status.extract_misses.fetch_add(1, Ordering::Relaxed);
        }
        return;
    };
    let pcm_16k = crate::audio::resample_to_16k(&pcm, tap.sample_rate());
    let whole_turn = crate::speaker_engine::segmentation::SegmentedTurn {
        turn: crate::speaker_engine::segmentation::SpeakerTurn {
            start: 0,
            end: pcm_16k.len(),
            embed_start: 0,
            embed_end: pcm_16k.len(),
            embed_crossed_speaker: false,
        },
        origin: crate::speaker_engine::segmentation::TurnOrigin {
            window: 0,
            local_speaker: 0,
        },
    };
    let mut had_error = false;
    let ranges = match segmenter {
        Some(segmenter) => match segmenter.speaker_turn_spans_with_origin(&pcm_16k) {
            Ok(ranges) if !ranges.is_empty() => ranges,
            Ok(_) => vec![whole_turn],
            Err(error) => {
                had_error = true;
                log::debug!("[speaker-embedder] local boundary segmentation failed: {error}");
                vec![whole_turn]
            }
        },
        None => vec![whole_turn],
    };
    buffer.end_soniox_boundary_native_call(job.boundary_epoch, job.generation);

    let relative_cut_samples = job
        .cut_ms
        .saturating_sub(job.start_ms)
        .saturating_mul(16)
        .clamp(0, pcm_16k.len() as i64) as usize;
    let ranges = select_boundary_ranges(&ranges, relative_cut_samples);
    let mut inferred = BoundaryInputs::new();
    for range in ranges.into_iter().take(2) {
        if !buffer.begin_soniox_boundary_native_call(job.boundary_epoch, job.generation) {
            record_boundary_inference_outcome(buffer, &inferred, true);
            return;
        }
        let embed_start = range.turn.embed_start.min(pcm_16k.len());
        let embed_end = range.turn.embed_end.min(pcm_16k.len());
        let result = if embed_end > embed_start {
            embedder.embed_turn_16k(&pcm_16k[embed_start..embed_end])
        } else {
            Ok(None)
        };
        buffer.end_soniox_boundary_native_call(job.boundary_epoch, job.generation);
        match result {
            Ok(Some(embedding)) => {
                if let Ok(embedding) = FixedBoundaryEmbedding::from_slice(&embedding) {
                    let _ = inferred.try_push(LocalBoundaryEmbedding {
                        turn: range.turn,
                        embedding,
                    });
                } else {
                    had_error = true;
                }
            }
            Ok(None) => {}
            Err(error) => {
                had_error = true;
                log::debug!("[speaker-embedder] local boundary embedding failed: {error}");
            }
        }
    }
    record_boundary_inference_outcome(buffer, &inferred, had_error);
    if inferred.is_empty() {
        return;
    }
    if !buffer.continue_soniox_boundary_apply(job.boundary_epoch, job.generation) {
        return;
    }
    let _ = status;
    let cancellation = buffer.boundary_plan_cancellation(job.generation);
    let _ = boundary_plan_tx.try_submit(BoundaryPlanningRequest {
        job,
        inferred,
        attempt: 0,
        cancellation,
        budget: None,
        #[cfg(test)]
        planner_byte_limit: 8 * 1024 * 1024,
    });
}

fn record_boundary_job_consumption(buffer: &LiveTranscriptBuffer, current: bool) {
    buffer.record_soniox_boundary_pipeline(
        if current {
            SonioxBoundaryPipelineCounter::JobsConsumedCurrent
        } else {
            SonioxBoundaryPipelineCounter::JobsConsumedStale
        },
        1,
    );
}

#[derive(Clone, Copy)]
enum BoundaryCommitCounterOutcome {
    Succeeded(usize),
    StaleRetry,
    Rejected,
}

fn record_boundary_commit_attempt(buffer: &LiveTranscriptBuffer) {
    buffer.record_soniox_boundary_pipeline(SonioxBoundaryPipelineCounter::CommitsAttempted, 1);
}

fn record_boundary_commit_outcome(
    buffer: &LiveTranscriptBuffer,
    outcome: BoundaryCommitCounterOutcome,
) {
    match outcome {
        BoundaryCommitCounterOutcome::Succeeded(row_swaps) => {
            buffer.record_soniox_boundary_pipeline(
                SonioxBoundaryPipelineCounter::CommitsSucceeded,
                1,
            );
            buffer.record_soniox_boundary_pipeline(
                SonioxBoundaryPipelineCounter::CommittedRowSwaps,
                u64::try_from(row_swaps).unwrap_or(u64::MAX),
            );
        }
        BoundaryCommitCounterOutcome::StaleRetry => buffer
            .record_soniox_boundary_pipeline(SonioxBoundaryPipelineCounter::CommitStaleRetries, 1),
        BoundaryCommitCounterOutcome::Rejected => buffer
            .record_soniox_boundary_pipeline(SonioxBoundaryPipelineCounter::CommitsRejected, 1),
    }
}

fn record_boundary_inference_outcome(
    buffer: &LiveTranscriptBuffer,
    inferred: &BoundaryInputs,
    had_error: bool,
) {
    let counter = if !inferred.is_empty() {
        SonioxBoundaryPipelineCounter::InferenceWithEmbeddings
    } else if had_error {
        SonioxBoundaryPipelineCounter::InferenceError
    } else {
        SonioxBoundaryPipelineCounter::InferenceEmpty
    };
    buffer.record_soniox_boundary_pipeline(counter, 1);
}

#[cfg(test)]
fn apply_and_publish_local_boundary_result(
    buffer: &Arc<LiveTranscriptBuffer>,
    job: &LocalBoundaryJob,
    inferred: Vec<LocalBoundaryEmbedding>,
    status: Option<&AcousticEngineStatus>,
) -> bool {
    apply_local_boundary_result(buffer, job, inferred, status)
}

#[cfg(test)]
fn apply_local_boundary_result(
    buffer: &Arc<LiveTranscriptBuffer>,
    job: &LocalBoundaryJob,
    inferred: Vec<LocalBoundaryEmbedding>,
    _status: Option<&AcousticEngineStatus>,
) -> bool {
    if !buffer.continue_soniox_boundary_apply(job.boundary_epoch, job.generation) {
        return false;
    }
    pause_after_boundary_apply_check_for_test();
    let inference = inferred
        .into_iter()
        .map(
            |result| crate::live_transcript_buffer::SonioxBoundaryInference {
                start_ms: job.start_ms.saturating_add(result.turn.start as i64 / 16),
                end_ms: job.start_ms.saturating_add(result.turn.end as i64 / 16),
                embedding: result.embedding,
                padded: result.turn.is_padded(),
            },
        )
        .collect();
    let cancelled = AtomicBool::new(false);
    let Ok(plan) = buffer.plan_soniox_boundary_result(job.clone(), inference, 0, &cancelled) else {
        return false;
    };
    let Ok(receipt) = buffer.commit_soniox_boundary_plan(plan) else {
        return false;
    };
    let late_repaired = buffer
        .repair_late_acoustic_boundaries()
        .repaired_memberships
        > 0;
    debug_assert!(receipt.operation_count <= 2);
    debug_assert!(receipt.row_swaps <= 64);
    debug_assert!(receipt.attempt <= 1);
    #[cfg(test)]
    if receipt.notify_updated || receipt.notify_heal || late_repaired {
        buffer.record_boundary_event_attempt_for_test();
    }
    true
}

#[cfg(test)]
fn boundary_planning_request_fixture(
    buffer: &Arc<LiveTranscriptBuffer>,
) -> BoundaryPlanningRequest {
    let job = buffer.atomic_boundary_job_fixture_for_test(64, 64);
    let cancellation = buffer.boundary_plan_cancellation(job.generation);
    BoundaryPlanningRequest {
        job,
        inferred: {
            let mut inputs = BoundaryInputs::new();
            let _ = inputs.try_push(LocalBoundaryEmbedding {
                turn: crate::speaker_engine::segmentation::SpeakerTurn {
                    start: 16_000,
                    end: 48_000,
                    embed_start: 16_000,
                    embed_end: 48_000,
                    embed_crossed_speaker: false,
                },
                embedding: FixedBoundaryEmbedding::from_slice(&{
                    let mut embedding = vec![0.0; 256];
                    embedding[0] = 1.0;
                    embedding
                })
                .expect("fixed test embedding"),
            });
            inputs
        },
        attempt: 0,
        cancellation,
        budget: None,
        planner_byte_limit: 8 * 1024 * 1024,
    }
}

#[cfg(test)]
struct PlannerLivenessObservation {
    tail_ack: Duration,
    fifo_ack: Duration,
    engine_lock_released_before_pause: bool,
    chunk_size: usize,
    planner_bytes: usize,
    primitive_visits: usize,
}

#[cfg(test)]
fn exercise_paused_planner_with_real_worker_for_test(
    stage: BoundaryPlanningPause,
) -> PlannerLivenessObservation {
    let meeting_id = format!("atomic-planner-{stage:?}");
    let buffer = Arc::new(LiveTranscriptBuffer::new(meeting_id));
    let request = boundary_planning_request_fixture(&buffer);
    let cancelled = AtomicBool::new(false);
    let metrics_plan = buffer
        .plan_soniox_boundary_result(
            request.job.clone(),
            boundary_inferences(&request.job, &request.inferred)
                .into_iter()
                .flatten()
                .collect(),
            request.attempt,
            &cancelled,
        )
        .expect("same bounded fixture has a measurable plan");
    let planner_bytes = metrics_plan.planner_bytes;
    let primitive_visits = metrics_plan.primitive_visits;
    drop(metrics_plan);
    let boundary_epoch = request.job.boundary_epoch;
    let generation = request.job.generation;
    let (entered, release, _barrier_owner) =
        install_boundary_planning_test_barrier(buffer.meeting_id(), stage);
    let (planner, plan_rx) = spawn_boundary_planner(Arc::downgrade(&buffer));

    let (tx, rx) = mpsc::sync_channel(4);
    let (priority_tx, priority_rx) = mpsc::sync_channel(1);
    let (_boundary_tx, boundary_rx) = mpsc::sync_channel(4);
    let sender = EmbeddingJobSender {
        tx,
        priority_tx,
        boundary_tx: _boundary_tx,
    };
    buffer.attach_embedding_pipeline(sender.clone());
    let worker_buffer = Arc::clone(&buffer);
    let worker = std::thread::spawn(move || loop {
        match receive_next_work_or_plan(&rx, &priority_rx, &boundary_rx, &plan_rx)
            .expect("real scheduler input")
        {
            WorkerInput::Priority(PriorityEmbeddingWorkerMessage::Tail(job, done)) => {
                let AcousticJob::LocalCadence { end_ms } = job else {
                    panic!("expected local tail")
                };
                let resolved = worker_buffer
                    .observe_partial_label("planner-tail-fixture")
                    .expect("tail engine write");
                let mut embedding = vec![0.0; 256];
                embedding[1] = 1.0;
                let _ = worker_buffer
                    .observe_turn_embedding_for_label("planner-tail-fixture", &embedding);
                worker_buffer.record_local_speaker_segment(
                    end_ms.saturating_sub(4_000),
                    end_ms,
                    resolved.cluster_id,
                );
                let _ = done.send(());
            }
            WorkerInput::Normal(EmbeddingWorkerMessage::Drain(done)) => {
                let _ = done.send(());
                break;
            }
            WorkerInput::Normal(EmbeddingWorkerMessage::FinalizePendingSightings) => {}
            WorkerInput::BoundaryPlan(_) => panic!("cancelled planner must not publish"),
            WorkerInput::Normal(
                EmbeddingWorkerMessage::Job(_) | EmbeddingWorkerMessage::LocalCadence { .. },
            )
            | WorkerInput::Boundary(_) => panic!("unexpected scheduler work"),
        }
    });

    assert!(planner.try_submit(request));
    entered
        .recv_timeout(Duration::from_secs(2))
        .expect("production planner reached lock-free pause");
    buffer.request_soniox_boundary_stop();

    let tail_started = Instant::now();
    let tail_applied = sender.prioritize_tail(
        AcousticJob::LocalCadence { end_ms: 8_000 },
        Duration::from_millis(250),
    );
    let tail_ack = tail_started.elapsed();
    let fifo_started = Instant::now();
    let fifo_applied = sender.drain(Duration::from_millis(250));
    let fifo_ack = fifo_started.elapsed();
    let after_tail = buffer.atomic_boundary_state_for_test();
    let later_native_denied = !buffer.begin_soniox_boundary_native_call(boundary_epoch, generation);

    let _ = release.send(());
    worker.join().expect("real scheduler worker");
    let helper_deadline = Instant::now() + Duration::from_secs(2);
    while planner.is_occupied() && Instant::now() < helper_deadline {
        std::thread::yield_now();
    }
    assert!(
        !planner.is_occupied(),
        "invalidated planner released its sole slot"
    );
    assert_eq!(buffer.atomic_boundary_state_for_test(), after_tail);
    assert_eq!(buffer.boundary_event_attempts_for_test(), 0);
    buffer.finish_soniox_boundary_stop();

    PlannerLivenessObservation {
        tail_ack,
        fifo_ack,
        engine_lock_released_before_pause: tail_applied && fifo_applied && later_native_denied,
        chunk_size: 64,
        planner_bytes,
        primitive_visits,
    }
}

#[cfg(test)]
static PUBLIC_BOUNDARY_SCRATCH_NONCE: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
const PUBLIC_BOUNDARY_MODEL_CHANGED: &str =
    "public boundary attested model file changed before direct load";

#[cfg(test)]
const PUBLIC_BOUNDARY_MODEL_DIRECT_LOAD_FAILED: &str =
    "public boundary attested models could not be loaded directly";

#[cfg(test)]
#[derive(Clone)]
struct PublicBoundaryModelAttestation {
    path: std::path::PathBuf,
    sha256: String,
}

/// Proof that both public acoustic-model cache entries were verified before a
/// public-PCM probe worker was allowed to start. Private fields bind the proof
/// to the checked paths and digests instead of acting as an empty permission
/// flag that could later fall through to a downloader.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct PublicBoundaryModelsAttested {
    embedding: PublicBoundaryModelAttestation,
    segmentation: PublicBoundaryModelAttestation,
}

#[cfg(test)]
fn attest_public_boundary_model_file(
    path: Option<std::path::PathBuf>,
    expected_sha256: &str,
    unavailable: &'static str,
    not_regular: &'static str,
    unreadable: &'static str,
    mismatch: &'static str,
) -> Result<PublicBoundaryModelAttestation, &'static str> {
    use std::io::Read as _;

    let path = path.ok_or(unavailable)?;
    let metadata = std::fs::symlink_metadata(&path).map_err(|_| not_regular)?;
    if !metadata.file_type().is_file() {
        return Err(not_regular);
    }
    let mut file = std::fs::File::open(&path).map_err(|_| unreadable)?;
    let mut digest = Sha256::new();
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut chunk).map_err(|_| unreadable)?;
        if read == 0 {
            break;
        }
        digest.update(&chunk[..read]);
    }
    let actual = format!("{:x}", digest.finalize());
    if actual != expected_sha256 {
        return Err(mismatch);
    }
    Ok(PublicBoundaryModelAttestation {
        path,
        sha256: expected_sha256.to_string(),
    })
}

#[cfg(test)]
fn revalidate_public_boundary_model_file(
    attestation: &PublicBoundaryModelAttestation,
) -> Result<std::path::PathBuf, &'static str> {
    attest_public_boundary_model_file(
        Some(attestation.path.clone()),
        &attestation.sha256,
        PUBLIC_BOUNDARY_MODEL_CHANGED,
        PUBLIC_BOUNDARY_MODEL_CHANGED,
        PUBLIC_BOUNDARY_MODEL_CHANGED,
        PUBLIC_BOUNDARY_MODEL_CHANGED,
    )
    .map(|checked| checked.path)
}

#[cfg(test)]
fn acquire_attested_public_boundary_models_with<T, E>(
    models: PublicBoundaryModelsAttested,
    load: impl FnOnce(&std::path::Path, &std::path::Path) -> Result<T, E>,
) -> Result<T, &'static str> {
    let embedding = revalidate_public_boundary_model_file(&models.embedding)?;
    let segmentation = revalidate_public_boundary_model_file(&models.segmentation)?;
    let loaded =
        load(&embedding, &segmentation).map_err(|_| PUBLIC_BOUNDARY_MODEL_DIRECT_LOAD_FAILED)?;
    revalidate_public_boundary_model_file(&models.embedding)?;
    revalidate_public_boundary_model_file(&models.segmentation)?;
    Ok(loaded)
}

#[cfg(test)]
fn attest_public_boundary_model_pair_for_test(
    embedding: &std::path::Path,
    embedding_sha256: &str,
    segmentation: &std::path::Path,
    segmentation_sha256: &str,
) -> Result<PublicBoundaryModelsAttested, &'static str> {
    Ok(PublicBoundaryModelsAttested {
        embedding: attest_public_boundary_model_file(
            Some(embedding.to_path_buf()),
            embedding_sha256,
            PUBLIC_BOUNDARY_MODEL_CHANGED,
            PUBLIC_BOUNDARY_MODEL_CHANGED,
            PUBLIC_BOUNDARY_MODEL_CHANGED,
            PUBLIC_BOUNDARY_MODEL_CHANGED,
        )?,
        segmentation: attest_public_boundary_model_file(
            Some(segmentation.to_path_buf()),
            segmentation_sha256,
            PUBLIC_BOUNDARY_MODEL_CHANGED,
            PUBLIC_BOUNDARY_MODEL_CHANGED,
            PUBLIC_BOUNDARY_MODEL_CHANGED,
            PUBLIC_BOUNDARY_MODEL_CHANGED,
        )?,
    })
}

#[cfg(test)]
fn acquire_attested_public_boundary_models_with_for_test<T, E>(
    models: PublicBoundaryModelsAttested,
    load: impl FnOnce(&std::path::Path, &std::path::Path) -> Result<T, E>,
) -> Result<T, &'static str> {
    acquire_attested_public_boundary_models_with(models, load)
}

#[cfg(test)]
fn validate_public_boundary_probe_environment(
    timeline_debug: Option<&std::ffi::OsStr>,
    onnx_ep: Option<&std::ffi::OsStr>,
) -> Result<(), &'static str> {
    if timeline_debug == Some(std::ffi::OsStr::new("1")) {
        return Err("public boundary probe requires speaker timeline debug logging disabled");
    }
    if onnx_ep.is_some() {
        return Err("public boundary probe requires the default CPU execution path");
    }
    Ok(())
}

#[cfg(test)]
fn validate_public_boundary_probe_environment_for_test(
    timeline_debug: Option<&std::ffi::OsStr>,
    onnx_ep: Option<&std::ffi::OsStr>,
) -> Result<(), &'static str> {
    validate_public_boundary_probe_environment(timeline_debug, onnx_ep)
}

/// Fail before fixture access, model attestation, or worker creation when an
/// ambient process setting would disclose timeline internals or select a
/// non-default execution provider. This reads but never mutates global state.
#[cfg(test)]
pub(crate) fn preflight_public_boundary_probe_environment_for_test() {
    let timeline_debug = std::env::var_os("LUMEN_DEBUG_SPEAKER_TIMELINE");
    let onnx_ep = std::env::var_os("LUMEN_ONNX_EP");
    validate_public_boundary_probe_environment(timeline_debug.as_deref(), onnx_ep.as_deref())
        .unwrap_or_else(|message| panic!("{message}"));
}

/// Attest the already-cached public WeSpeaker and pyannote models without
/// invoking either production downloader. Failure text is deliberately fixed:
/// no local path, digest, or I/O error may enter probe output.
#[cfg(test)]
pub(crate) fn attest_cached_public_boundary_models_for_test() -> PublicBoundaryModelsAttested {
    preflight_public_boundary_probe_environment_for_test();
    PublicBoundaryModelsAttested {
        embedding: attest_public_boundary_model_file(
            super::embedder::embedding_model_path(),
            super::embedder::EMBEDDING_MODEL_SHA256,
            "public boundary embedding model cache location unavailable",
            "public boundary embedding model is not a regular cached file",
            "public boundary embedding model cache is unreadable",
            "public boundary embedding model checksum mismatch",
        )
        .unwrap_or_else(|message| panic!("{message}")),
        segmentation: attest_public_boundary_model_file(
            super::segmentation::segmentation_model_path(),
            super::segmentation::SEG_MODEL_SHA256,
            "public boundary segmentation model cache location unavailable",
            "public boundary segmentation model is not a regular cached file",
            "public boundary segmentation model cache is unreadable",
            "public boundary segmentation model checksum mismatch",
        )
        .unwrap_or_else(|message| panic!("{message}")),
    }
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct PublicAmiRowSpan {
    start_ms: i64,
    end_ms: i64,
}

/// One pre-registered public AMI turn triplet. Deliberately has no `Debug`
/// implementation so fixture timestamps/cuts cannot accidentally enter test
/// output.
#[cfg(test)]
#[derive(Clone, Copy)]
pub(crate) struct PublicAmiBoundaryTarget {
    predecessor: PublicAmiRowSpan,
    target: PublicAmiRowSpan,
    successor: PublicAmiRowSpan,
    entry_cut_ms: i64,
    exit_cut_ms: i64,
    horizon_ms: i64,
}

#[cfg(test)]
pub(crate) fn public_ami_boundary_targets_for_test() -> [PublicAmiBoundaryTarget; 2] {
    [
        PublicAmiBoundaryTarget {
            predecessor: PublicAmiRowSpan {
                start_ms: 33_640,
                end_ms: 35_340,
            },
            target: PublicAmiRowSpan {
                start_ms: 35_640,
                end_ms: 37_620,
            },
            successor: PublicAmiRowSpan {
                start_ms: 37_740,
                end_ms: 39_740,
            },
            entry_cut_ms: 35_640,
            exit_cut_ms: 37_740,
            horizon_ms: 43_181,
        },
        PublicAmiBoundaryTarget {
            predecessor: PublicAmiRowSpan {
                start_ms: 94_300,
                end_ms: 96_240,
            },
            target: PublicAmiRowSpan {
                start_ms: 96_300,
                end_ms: 97_920,
            },
            successor: PublicAmiRowSpan {
                start_ms: 97_980,
                end_ms: 99_980,
            },
            entry_cut_ms: 96_300,
            exit_cut_ms: 97_980,
            horizon_ms: 104_366,
        },
    ]
}

/// Target ownership expressed only as a relation to the two neighbouring
/// public rows. Raw row, turn and cluster identifiers never leave the driver.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetOwnerRelation {
    Unresolved,
    SameAsPredecessor,
    SameAsSuccessor,
    SameAsBoth,
    DistinctFromBoth,
}

/// Privacy-safe result of one full public-PCM production-path repetition.
/// Every numeric field is one of the 26 checked Unit B counters.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PublicAmiBoundaryOutcome {
    pipeline_delta: SonioxBoundaryPipelineSnapshot,
    boundary_admitted: [bool; 2],
    relation_before: TargetOwnerRelation,
    relation_after: TargetOwnerRelation,
    immutable_keys_valid_distinct_unchanged: bool,
    neighbours_established: bool,
}

#[cfg(test)]
struct JoinablePublicBoundaryWorker {
    sender: EmbeddingJobSender,
    startup: Receiver<Result<(), &'static str>>,
    worker: std::thread::JoinHandle<()>,
    worker_exited: Arc<AtomicBool>,
    planner_exited: Arc<AtomicBool>,
}

#[cfg(test)]
struct PublicBoundaryProbeSession {
    buffer: Option<Arc<LiveTranscriptBuffer>>,
    worker: Option<JoinablePublicBoundaryWorker>,
}

#[cfg(test)]
impl PublicBoundaryProbeSession {
    fn new(buffer: Arc<LiveTranscriptBuffer>, worker: JoinablePublicBoundaryWorker) -> Self {
        buffer.attach_embedding_pipeline(worker.sender.clone());
        Self {
            buffer: Some(buffer),
            worker: Some(worker),
        }
    }

    fn buffer(&self) -> &LiveTranscriptBuffer {
        self.buffer
            .as_deref()
            .expect("public boundary buffer present")
    }

    fn sender(&self) -> &EmbeddingJobSender {
        &self
            .worker
            .as_ref()
            .expect("public boundary worker present")
            .sender
    }

    fn wait_for_startup(&self) -> Result<(), &'static str> {
        self.worker
            .as_ref()
            .expect("public boundary worker present")
            .startup
            .recv_timeout(Duration::from_secs(60))
            .map_err(|_| "public boundary worker startup did not complete")?
    }

    fn shutdown(&mut self) -> (bool, bool) {
        if let Some(buffer) = &self.buffer {
            buffer.request_soniox_boundary_stop();
            buffer.finish_soniox_boundary_stop();
        }
        let worker = self.worker.take();
        self.buffer.take();
        let Some(worker) = worker else {
            return (true, true);
        };
        let JoinablePublicBoundaryWorker {
            sender,
            startup,
            worker,
            worker_exited,
            planner_exited,
        } = worker;
        drop(sender);
        drop(startup);
        let joined = worker.join().is_ok();
        (
            joined && worker_exited.load(Ordering::Acquire),
            planner_exited.load(Ordering::Acquire),
        )
    }
}

#[cfg(test)]
impl Drop for PublicBoundaryProbeSession {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Test-only ownership of the unchanged production worker loop. Capacities are
/// exactly the shipped ones; the join handle makes teardown an observed event
/// instead of a sleep-based guess.
#[cfg(test)]
fn spawn_joinable_public_boundary_worker(
    buffer: Weak<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
    models: PublicBoundaryModelsAttested,
) -> JoinablePublicBoundaryWorker {
    let (tx, rx) = mpsc::sync_channel::<EmbeddingWorkerMessage>(JOB_QUEUE_CAP);
    let (priority_tx, priority_rx) = mpsc::sync_channel::<PriorityEmbeddingWorkerMessage>(1);
    let (boundary_tx, boundary_rx) = mpsc::sync_channel::<LocalBoundaryJob>(BOUNDARY_JOB_QUEUE_CAP);
    let sender = EmbeddingJobSender {
        tx,
        priority_tx,
        boundary_tx,
    };
    let (startup_tx, startup) = mpsc::sync_channel(1);
    let worker_exited = Arc::new(AtomicBool::new(false));
    let planner_exited = Arc::new(AtomicBool::new(false));
    let worker_exit = Arc::clone(&worker_exited);
    let planner_exit = Arc::clone(&planner_exited);
    let worker = std::thread::Builder::new()
        .name("lumen-public-boundary-probe".into())
        .spawn(move || {
            worker_loop(
                buffer,
                tap,
                rx,
                priority_rx,
                boundary_rx,
                WorkerModelSource::Attested {
                    models,
                    startup: startup_tx,
                    worker_exited: worker_exit,
                    planner_exited: planner_exit,
                },
            )
        })
        .expect("public boundary worker could not start");
    JoinablePublicBoundaryWorker {
        sender,
        startup,
        worker,
        worker_exited,
        planner_exited,
    }
}

#[cfg(test)]
fn exercise_public_boundary_post_spawn_failure_cleanup_for_test() -> (bool, bool) {
    let buffer = Arc::new(LiveTranscriptBuffer::new(
        "public-boundary-failure-cleanup".into(),
    ));
    let (tx, rx) = mpsc::sync_channel::<EmbeddingWorkerMessage>(JOB_QUEUE_CAP);
    let (priority_tx, priority_rx) = mpsc::sync_channel::<PriorityEmbeddingWorkerMessage>(1);
    let (boundary_tx, boundary_rx) = mpsc::sync_channel::<LocalBoundaryJob>(BOUNDARY_JOB_QUEUE_CAP);
    let sender = EmbeddingJobSender {
        tx,
        priority_tx,
        boundary_tx,
    };
    let (startup_tx, startup) = mpsc::sync_channel(1);
    startup_tx
        .send(Ok(()))
        .expect("publish synthetic worker startup");
    drop(startup_tx);
    let worker_exited = Arc::new(AtomicBool::new(false));
    let planner_exited = Arc::new(AtomicBool::new(false));
    let worker_exit = Arc::clone(&worker_exited);
    let planner_exit = Arc::clone(&planner_exited);
    let weak = Arc::downgrade(&buffer);
    let worker = std::thread::Builder::new()
        .name("lumen-public-boundary-cleanup-mutation".into())
        .spawn(move || {
            let _worker_exit = ThreadExitFlag(Some(worker_exit));
            let _planner = spawn_joinable_boundary_planner(weak, Some(planner_exit));
            let _ = rx.recv();
            drop(priority_rx);
            drop(boundary_rx);
        })
        .expect("spawn synthetic cleanup worker");
    let mut session = PublicBoundaryProbeSession::new(
        buffer,
        JoinablePublicBoundaryWorker {
            sender,
            startup,
            worker,
            worker_exited,
            planner_exited,
        },
    );
    let post_spawn_result: Result<(), &'static str> = Err("synthetic post-spawn failure");
    if post_spawn_result.is_err() {
        return session.shutdown();
    }
    unreachable!("failure cleanup mutation must stay on its error path")
}

#[cfg(test)]
fn public_boundary_relation(
    buffer: &LiveTranscriptBuffer,
    keys: &[String; 3],
) -> (TargetOwnerRelation, bool) {
    let rows = buffer.snapshot_segments();
    let owner = |key: &str| {
        rows.iter()
            .find(|row| row.turn_key.as_deref() == Some(key))
            .and_then(|row| row.speaker_id.as_deref())
    };
    let predecessor = owner(&keys[0]);
    let target = owner(&keys[1]);
    let successor = owner(&keys[2]);
    let neighbours_established = predecessor.is_some() && successor.is_some();
    let relation = match (predecessor, target, successor) {
        (_, None, _) | (None, _, _) | (_, _, None) => TargetOwnerRelation::Unresolved,
        (Some(predecessor), Some(target), Some(successor)) => {
            match (target == predecessor, target == successor) {
                (true, true) => TargetOwnerRelation::SameAsBoth,
                (true, false) => TargetOwnerRelation::SameAsPredecessor,
                (false, true) => TargetOwnerRelation::SameAsSuccessor,
                (false, false) => TargetOwnerRelation::DistinctFromBoth,
            }
        }
    };
    (relation, neighbours_established)
}

#[cfg(test)]
fn public_boundary_turn_key_is_valid(key: &str) -> bool {
    key.strip_prefix("turn-").is_some_and(|opaque| {
        opaque.len() == 32 && opaque.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

#[cfg(test)]
fn public_boundary_keys_unchanged(
    buffer: &LiveTranscriptBuffer,
    target: PublicAmiBoundaryTarget,
    keys: &[String; 3],
) -> bool {
    let rows = buffer.snapshot_segments();
    [target.predecessor, target.target, target.successor]
        .into_iter()
        .zip(keys)
        .all(|(span, key)| {
            rows.iter().any(|row| {
                row.start_ms == span.start_ms
                    && row.end_ms == span.end_ms
                    && row.turn_key.as_deref() == Some(key)
            })
        })
}

#[cfg(test)]
fn commit_public_boundary_rows_for_test(
    buffer: &LiveTranscriptBuffer,
    epoch: &VendorEpoch,
    target: PublicAmiBoundaryTarget,
) -> Result<[String; 3], &'static str> {
    let commit = |span: PublicAmiRowSpan, token: &str| {
        let evidence = TurnEvidence {
            epoch: epoch.clone(),
            provider_token: None,
            local_evidence: LocalRangeEvidence::None,
            continues_previous_word: false,
        };
        buffer
            .push_final_segment_with_turn_evidence(
                span.start_ms,
                span.end_ms,
                token.to_string(),
                None,
                None,
                None,
                Vec::new(),
                Some(&evidence),
            )
            .0
            .turn_key
            .ok_or("public boundary final did not receive a turn key")
    };

    let predecessor = commit(target.predecessor, "predecessor")?;
    buffer.close_epoch_turns(epoch, "provider_boundary");
    let target_row = commit(target.target, "target")?;
    buffer.close_epoch_turns(epoch, "provider_boundary");
    let successor = commit(target.successor, "successor")?;
    Ok([predecessor, target_row, successor])
}

#[cfg(test)]
fn assert_public_boundary_roster_has_no_authority(buffer: &LiveTranscriptBuffer) {
    assert!(
        public_boundary_roster_has_no_authority(buffer),
        "public boundary probe unexpectedly acquired name or profile authority"
    );
}

#[cfg(test)]
fn public_boundary_roster_has_no_authority(buffer: &LiveTranscriptBuffer) -> bool {
    buffer
        .snapshot_speakers_for_ui()
        .iter()
        .all(|speaker| speaker.name.is_none() && speaker.voice_profile_id.is_none())
}

#[cfg(test)]
fn public_boundary_probe_readiness_for_test(
    delta: SonioxBoundaryPipelineSnapshot,
    generation_current: bool,
) -> Result<bool, &'static str> {
    let expected_plan_offers = delta
        .inference_with_embeddings
        .checked_add(delta.commit_stale_retries);
    let ready = delta.inference_entered > 0
        && delta.terminally_accounted()
        && expected_plan_offers.is_some_and(|expected| delta.plans_offered == expected);
    if ready {
        return Ok(true);
    }
    if !generation_current {
        return Err("public boundary generation cancelled before pipeline completion");
    }
    Ok(false)
}

#[cfg(test)]
fn wait_for_public_boundary_pipeline_for_test(
    buffer: &LiveTranscriptBuffer,
    epoch: &VendorEpoch,
    generation: u64,
    before: SonioxBoundaryPipelineSnapshot,
) -> Result<SonioxBoundaryPipelineSnapshot, &'static str> {
    wait_for_public_boundary_pipeline_with_policy_for_test(
        buffer,
        epoch,
        generation,
        before,
        Duration::from_secs(120),
        Duration::from_millis(5),
    )
    .0
}

#[cfg(test)]
fn wait_for_public_boundary_pipeline_with_policy_for_test(
    buffer: &LiveTranscriptBuffer,
    epoch: &VendorEpoch,
    generation: u64,
    before: SonioxBoundaryPipelineSnapshot,
    timeout: Duration,
    sample_interval: Duration,
) -> (Result<SonioxBoundaryPipelineSnapshot, &'static str>, usize) {
    let deadline = Instant::now() + timeout;
    let sample_interval = sample_interval.max(Duration::from_millis(1));
    let mut samples = 0_usize;
    loop {
        samples = samples.saturating_add(1);
        let after = buffer.soniox_boundary_pipeline_snapshot_for_test();
        let Some(delta) = after.checked_delta_from(before) else {
            return (Err("public boundary counter delta underflowed"), samples);
        };
        let generation_current =
            buffer.active_soniox_boundary_generation(epoch) == Some(generation);
        match public_boundary_probe_readiness_for_test(delta, generation_current) {
            Ok(true) => return (Ok(delta), samples),
            Ok(false) => {}
            Err(message) => return (Err(message), samples),
        }
        let now = Instant::now();
        if now >= deadline {
            return (
                Err("public boundary pipeline did not reach probe readiness"),
                samples,
            );
        }
        std::thread::sleep(sample_interval.min(deadline.saturating_duration_since(now)));
    }
}

#[cfg(test)]
fn drive_public_ami_boundary_after_spawn(
    session: &PublicBoundaryProbeSession,
    tap: &TurnAudioTap,
    pcm: &[i16],
    epoch: &VendorEpoch,
    target: PublicAmiBoundaryTarget,
    keys: &[String; 3],
    keys_valid_distinct: bool,
) -> Result<PublicAmiBoundaryOutcome, &'static str> {
    session.wait_for_startup()?;
    let buffer = session.buffer();
    let status = buffer.acoustic_status_arc();
    if !status.worker_started.load(Ordering::Acquire)
        || !status.embedder_loaded.load(Ordering::Acquire)
        || !status.segmenter_loaded.load(Ordering::Acquire)
    {
        return Err("public boundary worker did not load both attested models");
    }

    let prefix_samples = usize::try_from(target.horizon_ms)
        .ok()
        .and_then(|milliseconds| milliseconds.checked_mul(16))
        .ok_or("public boundary horizon was invalid")?;
    if prefix_samples > pcm.len() {
        return Err("public boundary fixture was shorter than its registered horizon");
    }
    tap.push(&pcm[..prefix_samples]);
    if tap.stream_end_ms() != target.horizon_ms {
        return Err("public boundary audio clock did not reach its registered horizon");
    }
    buffer.activate_audio_clock_contexts();
    let mut clock = LocalContextClock::new(DEFAULT_LOCAL_CONTEXT_ADVANCE_MS);
    pump_local_context_clock_once(buffer, &mut clock, tap.stream_end_ms());
    if !session.sender().drain(Duration::from_secs(180)) {
        return Err("public boundary ordinary cadence FIFO did not drain");
    }
    if !public_boundary_roster_has_no_authority(buffer) {
        return Err("public boundary probe unexpectedly acquired name or profile authority");
    }

    let (relation_before, neighbours_established) = public_boundary_relation(buffer, keys);
    if !neighbours_established {
        return Err("public boundary neighbouring owners were not established");
    }
    let before = buffer.soniox_boundary_pipeline_snapshot_for_test();
    let boundary_generation = buffer
        .active_soniox_boundary_generation(epoch)
        .ok_or("public boundary generation was not current before observation")?;
    let boundary_admitted = [
        buffer.observe_soniox_boundary(epoch, 1, target.entry_cut_ms, BoundaryStability::Final),
        buffer.observe_soniox_boundary(epoch, 2, target.exit_cut_ms, BoundaryStability::Final),
    ];
    if boundary_admitted != [true, false] {
        return Err("public boundary paired-cut admission changed");
    }

    let pipeline_delta =
        wait_for_public_boundary_pipeline_for_test(buffer, epoch, boundary_generation, before)?;

    let (relation_after, neighbours_after) = public_boundary_relation(buffer, keys);
    if !neighbours_after {
        return Err("public boundary neighbouring owners were lost");
    }
    if !public_boundary_roster_has_no_authority(buffer) {
        return Err("public boundary probe unexpectedly acquired name or profile authority");
    }
    Ok(PublicAmiBoundaryOutcome {
        pipeline_delta,
        boundary_admitted,
        relation_before,
        relation_after,
        immutable_keys_valid_distinct_unchanged: keys_valid_distinct
            && public_boundary_keys_unchanged(buffer, target, keys),
        neighbours_established,
    })
}

/// Drive one public target through the real audio-clock cadence lane and the
/// real Soniox observe -> queue -> worker -> planner -> atomic-commit lane.
/// This function never serializes evidence and never opens a database, socket,
/// downloader, provider credential, or native UI path.
#[cfg(test)]
pub(crate) fn run_public_ami_boundary_target_for_test(
    pcm: &[i16],
    models: &PublicBoundaryModelsAttested,
    target: PublicAmiBoundaryTarget,
) -> PublicAmiBoundaryOutcome {
    let buffer = Arc::new(LiveTranscriptBuffer::with_settings(
        "public-ami-boundary-probe".into(),
        crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
    ));
    buffer.set_local_first(true);
    let tap = Arc::new(TurnAudioTap::new(16_000, 120));
    buffer.attach_turn_tap(Arc::clone(&tap));
    assert!(
        tap.stream_end_ms() == 0,
        "public boundary tap was not fresh"
    );
    let epoch = buffer.begin_vendor_epoch("soniox");
    assert!(
        buffer.activate_soniox_boundary_epoch(&epoch),
        "public boundary epoch activation failed"
    );

    let keys = commit_public_boundary_rows_for_test(&buffer, &epoch, target)
        .unwrap_or_else(|message| panic!("{message}"));
    let keys_valid_distinct = keys
        .iter()
        .all(|key| public_boundary_turn_key_is_valid(key))
        && keys[0] != keys[1]
        && keys[0] != keys[2]
        && keys[1] != keys[2];
    assert!(
        keys_valid_distinct,
        "public boundary final keys were invalid or non-distinct"
    );
    assert_public_boundary_roster_has_no_authority(&buffer);

    let worker = spawn_joinable_public_boundary_worker(
        Arc::downgrade(&buffer),
        Arc::clone(&tap),
        models.clone(),
    );
    let mut session = PublicBoundaryProbeSession::new(buffer, worker);
    let result = drive_public_ami_boundary_after_spawn(
        &session,
        &tap,
        pcm,
        &epoch,
        target,
        &keys,
        keys_valid_distinct,
    );
    let exits = session.shutdown();
    assert_eq!(
        exits,
        (true, true),
        "public boundary worker or boundary planner did not join"
    );
    result.unwrap_or_else(|message| panic!("{message}"))
}

#[cfg(test)]
fn checked_public_boundary_sum(values: &[u64]) -> u64 {
    values
        .iter()
        .try_fold(0_u64, |sum, value| sum.checked_add(*value))
        .expect("public boundary counter sum overflowed")
}

/// Assert only the registered checked 26-counter contract plus normalized
/// identifier-free ownership/key facts. Native inference may legitimately
/// produce embeddings, an empty result, or an error; each branch must close
/// its own downstream partition exactly.
#[cfg(test)]
pub(crate) fn assert_public_ami_boundary_outcome_for_test(outcome: &PublicAmiBoundaryOutcome) {
    let delta = outcome.pipeline_delta;
    assert!(delta.valid(), "public boundary counter delta was invalid");
    assert!(
        delta.terminally_accounted(),
        "public boundary counter delta was not terminal"
    );
    assert_eq!(outcome.boundary_admitted, [true, false]);
    assert!(outcome.immutable_keys_valid_distinct_unchanged);
    assert!(outcome.neighbours_established);
    assert_eq!(delta.candidate_recorded, 0);
    assert_eq!(delta.candidate_confirmed, 0);
    assert_eq!(delta.candidate_expired, 0);
    assert_eq!(delta.admission_rejected_rate, 1);
    assert_eq!(delta.admitted, 1);
    assert_eq!(delta.admitted_deferred, 0);
    assert_eq!(delta.deferred_expired, 0);
    assert_eq!(delta.queue_offered, 1);
    assert_eq!(delta.queue_accepted, 1);
    assert_eq!(delta.queue_dropped, 0);
    assert_eq!(delta.jobs_consumed_current, 1);
    assert_eq!(delta.jobs_consumed_stale, 0);
    assert_eq!(delta.inference_entered, 1);
    assert_eq!(
        checked_public_boundary_sum(&[
            delta.inference_with_embeddings,
            delta.inference_empty,
            delta.inference_error,
        ]),
        1
    );

    if delta.inference_with_embeddings == 1 {
        assert_eq!(delta.plans_offered, 1);
        assert_eq!(
            checked_public_boundary_sum(&[delta.plans_accepted, delta.plans_rejected]),
            1
        );
        if delta.plans_accepted == 1 {
            assert_eq!(
                checked_public_boundary_sum(&[delta.plans_completed, delta.plans_failed]),
                1
            );
            if delta.plans_completed == 1 {
                assert_eq!(delta.commits_attempted, 1);
                assert_eq!(
                    checked_public_boundary_sum(&[
                        delta.commits_succeeded,
                        delta.commit_stale_retries,
                        delta.commits_rejected,
                    ]),
                    1
                );
                assert_eq!(delta.commit_stale_retries, 0);
                assert!(delta.committed_row_swaps <= 64);
                if delta.commits_succeeded == 0 {
                    assert_eq!(delta.committed_row_swaps, 0);
                }
            } else {
                assert_eq!(delta.commits_attempted, 0);
                assert_eq!(delta.commits_succeeded, 0);
                assert_eq!(delta.commit_stale_retries, 0);
                assert_eq!(delta.commits_rejected, 0);
                assert_eq!(delta.committed_row_swaps, 0);
            }
        } else {
            assert_eq!(delta.plans_completed, 0);
            assert_eq!(delta.plans_failed, 0);
            assert_eq!(delta.commits_attempted, 0);
            assert_eq!(delta.commits_succeeded, 0);
            assert_eq!(delta.commit_stale_retries, 0);
            assert_eq!(delta.commits_rejected, 0);
            assert_eq!(delta.committed_row_swaps, 0);
        }
    } else {
        assert_eq!(delta.plans_offered, 0);
        assert_eq!(delta.plans_accepted, 0);
        assert_eq!(delta.plans_rejected, 0);
        assert_eq!(delta.plans_completed, 0);
        assert_eq!(delta.plans_failed, 0);
        assert_eq!(delta.commits_attempted, 0);
        assert_eq!(delta.commits_succeeded, 0);
        assert_eq!(delta.commit_stale_retries, 0);
        assert_eq!(delta.commits_rejected, 0);
        assert_eq!(delta.committed_row_swaps, 0);
    }
}

/// Emit only the identifier-free fields authorized for the public probe's
/// `--nocapture` lane. Key/roster integrity remains an assertion, not output.
#[cfg(test)]
pub(crate) fn report_public_ami_boundary_outcome_for_test(outcome: &PublicAmiBoundaryOutcome) {
    println!(
        "[soniox-public-ami-boundary] relation_before={:?} relation_after={:?} admitted={:?} counters={:?}",
        outcome.relation_before,
        outcome.relation_after,
        outcome.boundary_admitted,
        outcome.pipeline_delta,
    );
}

/// Write a job's local-speaker spans in time order, whatever order the identity
/// decisions were taken in.
///
/// Deciding a group's cluster needs its strongest member first, which is not
/// time order, and `local_speaker_at` breaks an overlap tie in favour of the
/// newest observation — so writing as we decide would let a grouping detail
/// move a tie. Segmentation emits turns in time order, which is what this has
/// always recorded; sorting here restores exactly that.
///
/// One function because there are two exits: the ordinary end of a job, and the
/// give-up return after twenty consecutive embedding failures, where these are
/// the last spans the session will ever record.
fn flush_spans(buf: &Arc<LiveTranscriptBuffer>, spans: &mut Vec<(i64, i64, String, Arc<[f32]>)>) {
    spans.sort_by_key(|(start_ms, end_ms, _, _)| (*start_ms, *end_ms));
    for (start_ms, end_ms, cluster_id, embedding) in spans.drain(..) {
        buf.record_local_speaker_segment_with_embedding(start_ms, end_ms, cluster_id, embedding);
    }
}

/// Longest sub-turn — the segment that carries the labelled talker's voice.
/// Ties break toward the earlier range (stable, deterministic).
/// Ranked by the speech a turn actually owns, never by its embedding window:
/// a padded one-second interjection must not tie with a real 1.2 s turn and
/// end up speaking for the vendor's label.
///
/// `max_by` keeps the LAST maximum on ties; reversing first resolves an
/// equal-length tie to the EARLIER turn.
pub(crate) fn dominant_turn(
    turns: &[crate::speaker_engine::segmentation::SpeakerTurn],
) -> Option<crate::speaker_engine::segmentation::SpeakerTurn> {
    turns
        .iter()
        .copied()
        .rev()
        .max_by(|a, b| (a.end.saturating_sub(a.start)).cmp(&(b.end.saturating_sub(b.start))))
}

/// Publish remembered evidence only after attachment succeeds. A refused old
/// sighting cannot invalidate the new current turn's independent assignment.
fn attach_remembered_sighting(
    buf: &LiveTranscriptBuffer,
    id: &str,
    sighting: &PendingFirstSighting,
) -> bool {
    if !buf.attach_embedding_to_cluster(id, &sighting.embedding, true) {
        buf.record_unresolved_local_speaker_segment(sighting.start_ms, sighting.end_ms);
        return false;
    }
    buf.record_local_speaker_segment(sighting.start_ms, sighting.end_ms, id.to_string());
    let (_, reassigned) =
        buf.attribute_segments_to_local_speakers_in_range(sighting.start_ms, sighting.end_ms);
    if reassigned > 0 {
        emit_speaker_heal(buf);
    }
    true
}

/// Preserve the first sibling as the group's prior and retain every accepted
/// override for later cannot-link exclusions. History is bounded by this job's
/// processed runs and stores each origin/cluster pair only once.
fn remember_group_identity(
    groups: &mut Vec<(segmentation::TurnOrigin, String)>,
    origin: segmentation::TurnOrigin,
    id: &str,
) {
    if !groups
        .iter()
        .any(|(seen, known)| *seen == origin && known == id)
    {
        groups.push((origin, id.to_string()));
    }
}

fn assign_unpadded_group_turn(
    buf: &LiveTranscriptBuffer,
    embedding: &[f32],
    origin: segmentation::TurnOrigin,
    groups: &[(segmentation::TurnOrigin, String)],
) -> crate::speaker_engine::AcousticAssignment {
    let excluded: Vec<&str> = groups
        .iter()
        .filter(|(sibling, _)| origin.same_speaker_as(*sibling) == Some(false))
        .map(|(_, id)| id.as_str())
        .collect();
    buf.assign_corroborated_excluding(embedding, &excluded)
}

/// Resolve a run with an independently established same-window sibling.
/// Contaminated embeddings may reuse that prior but never teach or veto it.
fn bind_same_window_group_turn(
    buf: &LiveTranscriptBuffer,
    embedding: &[f32],
    turn: &segmentation::SpeakerTurn,
    origin: segmentation::TurnOrigin,
    groups: &[(segmentation::TurnOrigin, String)],
    prior: &str,
) -> Option<String> {
    if !groups
        .iter()
        .any(|(sibling, id)| origin.same_speaker_as(*sibling) == Some(true) && id == prior)
    {
        return None;
    }
    let prior_conflicts = groups
        .iter()
        .any(|(sibling, id)| origin.same_speaker_as(*sibling) == Some(false) && id == prior);
    if turn.embed_crossed_speaker || window_is_mostly_borrowed(turn) {
        if prior_conflicts {
            return None;
        }
        return buf.bind_borrowed_sibling(prior).then(|| prior.to_string());
    }
    let candidate = refuse_match_bound_to_a_cannot_link_sibling(
        acoustic_candidate_for_turn(buf, embedding, turn),
        origin,
        groups,
    );
    if candidate.is_none() && prior_conflicts {
        return None;
    }
    let chosen = candidate.as_deref().unwrap_or(prior);
    buf.attach_embedding_to_cluster(chosen, embedding, !turn.is_padded())
        .then(|| chosen.to_string())
}

/// Whether a padded turn's own embedding is trustworthy enough to even
/// ATTEMPT acoustic recognition against the session's clusters (LUM-0265).
///
/// `segmentation::embedding_window` grows a short run's embedding window
/// preferring silence or this run's own local speaker, but when neither is
/// available on either side it falls back to a symmetric window with no mask
/// check — [`segmentation::SpeakerTurn::embed_crossed_speaker`] is `true`
/// exactly then. Such a window is not "this speaker plus a little padding";
/// it can be substantially a DIFFERENT local speaker's audio, so whichever
/// cluster it resembles most is what that contamination produces, not
/// evidence about who actually spoke here. Attempting recognition on it risks
/// exactly the defect the owner reported: a short chunk of one person's voice
/// gets embedded from audio that is mostly somebody else's, and matches that
/// somebody else.
///
/// Refuses the ATTEMPT outright rather than calling
/// `attribute_turn_to_known_voice` and hoping the match happens to be
/// correct: a wrong match here would look identical to a right one to every
/// caller. The turn is still not lost — the caller falls back to the group's
/// prior verdict (a sibling that did not need to borrow another voice) or, if
/// no prior verdict exists, to the pyannote-cannot-link origination door,
/// neither of which trusts this turn's own contaminated embedding either.
pub(crate) fn acoustic_candidate_for_turn(
    buf: &LiveTranscriptBuffer,
    embedding: &[f32],
    turn: &segmentation::SpeakerTurn,
) -> Option<String> {
    if turn.embed_crossed_speaker {
        return None;
    }
    if window_is_mostly_borrowed(turn) {
        return None;
    }
    buf.attribute_turn_to_known_voice(embedding)
}

/// True when more than [`MAX_BORROWED_FRACTION_FOR_IDENTITY`] of the embedding
/// window is not this turn's own speech.
///
/// Integer arithmetic, not a float comparison against the constant. A turn of
/// 12 800 samples in a 19 200-sample window is exactly a third borrowed, and
/// `1.0 - 12800.0 / 19200.0` is `0.33333333333333337` — a hair above `1/3`, so
/// the float form refused the very case the threshold was chosen to admit. The
/// samples are integers and the ratio is exact: `own/window < 2/3` is the same
/// question with no representation error.
pub(crate) fn window_is_mostly_borrowed(turn: &segmentation::SpeakerTurn) -> bool {
    let window = turn.embed_end.saturating_sub(turn.embed_start);
    if window == 0 {
        return false;
    }
    let own = turn.end.saturating_sub(turn.start).min(window);
    own * 3 < window * 2
}

/// The share of a turn's embedding window that is not this turn's own speech.
///
/// Reporting only — [`window_is_mostly_borrowed`] is what decides. `0.0` for an
/// unpadded turn; `0.5` means half of what the embedder saw belongs to whoever
/// spoke either side of it.
#[cfg(test)]
pub(crate) fn borrowed_window_fraction(turn: &segmentation::SpeakerTurn) -> f64 {
    let window = turn.embed_end.saturating_sub(turn.embed_start);
    if window == 0 {
        return 0.0;
    }
    let own = turn.end.saturating_sub(turn.start).min(window);
    1.0 - (own as f64 / window as f64)
}

/// How much of an embedding window may be borrowed before the turn stops being
/// allowed to decide identity on its own evidence (LUM-0267).
///
/// LUM-0265 added the guard above, which asks whether the window-growing walk
/// had to take frames pyannote's mask never approved. That is a different
/// question from *how much* was taken, and the two come apart precisely where
/// the mask is wrong — which is most of where it is wrong at all: 92% of
/// diarization error is missed speech, 86% of that overlap, on a corpus
/// carrying ~19% overlap. Missed speech, at the moment of borrowing, is
/// indistinguishable from silence that is safe to take.
///
/// Measured on committed LibriSpeech audio against a library of enrolled
/// voices (`library_recognition`, free and deterministic):
///
/// | borrowed | correct | named as the padding voice |
/// | --- | --- | --- |
/// | 8%  | 91.5% | 0 |
/// | 25% | 77.5% | 0 |
/// | 50% | 31.2% | **26%** |
///
/// The cliff sits between a quarter and a half. A third is inside the region
/// that measured clean and below the one that collapsed.
///
/// **This does not turn a turn into an "Unknown speaker" row.** Refusing here
/// returns the caller to `bind(id)` — the group's prior verdict, from a sibling
/// that did not need to borrow anyone. It reaches an unnamed row only when the
/// group has no verdict at all, which means an isolated run shorter than 0.8 s;
/// and there a refusal is the better failure, because a wrong name puts words
/// in somebody's mouth and an unnamed row does not. That asymmetry is already
/// why `MAX_WRONG_NAME_SHARE` is a tighter gate than
/// `MIN_CORRECTLY_NAMED_SHARE`.
#[cfg(test)]
pub(crate) const MAX_BORROWED_FRACTION_FOR_IDENTITY: f64 = 1.0 / 3.0;

/// Refuse an acoustic candidate that is a cluster this same job already
/// bound to a sibling turn pyannote says, inside this window, is a
/// DIFFERENT local speaker from the one being decided now.
///
/// A padded window's embedding is partly borrowed from a neighbour's own
/// audio (`segmentation::embedding_window`), so it can legitimately come out
/// closest to that neighbour's centroid for reasons that have nothing to do
/// with actually being them. `attribute_turn_to_known_voice` only sees a
/// vector and cannot tell the difference; `group_cluster` already holds
/// pyannote's own verdict for every sibling decided so far in this job, so a
/// genuine `Some(false)` against the candidate's own binding outranks the
/// resemblance.
///
/// Only ever removes a candidate, never invents one: with no conflicting
/// sibling — including a `None` (unrelated window, no opinion) or a
/// `Some(true)` (must-link, the opposite of what this checks for) — the
/// candidate passes through unchanged.
///
/// **Known limit: this is order-dependent, and deliberately so for now.**
/// `group_cluster` holds only siblings *already decided* in this job, and
/// groups are processed by earliest start, so a cannot-link sibling that
/// starts later is invisible when this turn is decided. Two turns pyannote
/// says are different people therefore get this protection only in the
/// direction later-turn-checks-earlier-turn. Making it symmetric means
/// deciding a whole group before binding any of it, which is a larger change
/// than the one this earns; a wrong name that survives because its conflicting
/// sibling had not been decided yet is a miss, not a regression, and the
/// refusal still cannot add one.
fn refuse_match_bound_to_a_cannot_link_sibling(
    candidate: Option<String>,
    origin: segmentation::TurnOrigin,
    group_cluster: &[(segmentation::TurnOrigin, String)],
) -> Option<String> {
    candidate.filter(|candidate| {
        !group_cluster.iter().any(|(sibling_origin, sibling_id)| {
            sibling_id == candidate && origin.same_speaker_as(*sibling_origin) == Some(false)
        })
    })
}

/// pyannote's own cannot-link verdict for `origin`, read as a positive signal
/// from the same evidence [`refuse_match_bound_to_a_cannot_link_sibling`]
/// reads as a refusal: a sibling already decided in this job's group, inside
/// the SAME window, that `origin` is a DIFFERENT local speaker from.
///
/// Only ever returns `Some(false)` or `None` — never `Some(true)`. This is
/// called exclusively from the branch where no sibling already decided for
/// `origin`'s own local speaker (the `already` search earlier in the loop,
/// keyed on `same_speaker_as() == Some(true)`); every sibling still reachable
/// here has therefore already shown `same_speaker_as() != Some(true)`, so a
/// must-link can never surface at this call site to be mistaken for a
/// cannot-link. The result is passed straight through to
/// [`crate::live_transcript_buffer::LiveTranscriptBuffer::
/// attribute_turn_with_cannot_link`] with no conversion of its own, per that
/// function's caller contract.
///
/// Same order-dependence as `refuse_match_bound_to_a_cannot_link_sibling`:
/// `group_cluster` holds only siblings already decided by earliest-start
/// order, so a conflicting sibling that has not been decided yet is invisible
/// here. A missed corroboration is a miss, not a wrong answer — this can only
/// ever return the segmenter's own verdict or abstain.
fn cannot_link_verdict_from_group(
    origin: segmentation::TurnOrigin,
    group_cluster: &[(segmentation::TurnOrigin, String)],
) -> Option<bool> {
    group_cluster.iter().find_map(|(sibling_origin, _)| {
        (origin.same_speaker_as(*sibling_origin) == Some(false)).then_some(false)
    })
}

/// The padded arm's retry once recognition-or-refusal found nobody
/// admissible: ask the ORIGINATION door for this window's own cannot-link
/// verdict instead of giving up, then refuse a SECOND time in case that door
/// re-admits the exact match the first refusal already excluded — recognition
/// inside [`crate::live_transcript_buffer::LiveTranscriptBuffer::
/// attribute_turn_with_cannot_link`] does not consult `cannot_link` at all, so
/// a candidate strong enough to match outright resurfaces unchanged and would
/// slip back in through this door if it were not refused again here.
///
/// Records the corroboration when a genuine origination survives both
/// refusals, so [`crate::live_transcript_buffer::LiveTranscriptBuffer::
/// cluster_is_acoustically_distinct`] can see it later — see
/// `record_cannot_link_corroboration`. Pulled out of `worker_loop`'s padded
/// arm so both refusal passes and the corroboration write have a call site a
/// test can exercise directly, not only the pure helpers they are built from.
fn attribute_padded_turn_via_cannot_link_door(
    buf: &LiveTranscriptBuffer,
    embedding: &[f32],
    origin: segmentation::TurnOrigin,
    group_cluster: &[(segmentation::TurnOrigin, String)],
) -> Option<String> {
    let cannot_link = cannot_link_verdict_from_group(origin, group_cluster);
    let originated = refuse_match_bound_to_a_cannot_link_sibling(
        buf.attribute_turn_with_cannot_link(embedding, cannot_link),
        origin,
        group_cluster,
    );
    if let Some(id) = &originated {
        buf.record_cannot_link_corroboration(id);
    }
    originated
}

#[cfg(test)]
mod worker_tests {
    use std::{
        ffi::OsStr,
        sync::{atomic::Ordering, mpsc, Arc, Mutex},
        time::{Duration, Instant},
    };

    use super::{
        acoustic_candidate_for_turn, apply_and_publish_local_boundary_result,
        assign_unpadded_group_turn, attach_remembered_sighting,
        attribute_padded_turn_via_cannot_link_door, bind_same_window_group_turn,
        borrowed_window_fraction, cannot_link_verdict_from_group, dominant_turn,
        drain_pending_first_sightings, finish_local_acoustic_context,
        install_boundary_apply_test_barrier, local_cadence_start_ms, local_context_start_ms,
        pump_local_context_clock_once, receive_next_work, record_boundary_commit_attempt,
        record_boundary_commit_outcome, record_boundary_inference_outcome,
        record_boundary_job_consumption, refuse_match_bound_to_a_cannot_link_sibling,
        remember_group_identity, select_boundary_ranges, test_job_channel, AcousticEngineStatus,
        AcousticJob, BoundaryCommitCounterOutcome, BoundaryInputs, EmbeddingJobSender,
        EmbeddingWorkerMessage, LocalBoundaryEmbedding, LocalBoundaryJob, LocalContextClock,
        PendingFirstSighting, PriorityEmbeddingWorkerMessage, TurnJob, WorkerInput,
        EARLY_FIRST_CONTEXT_MS, MAX_BORROWED_FRACTION_FOR_IDENTITY,
    };
    use crate::live_transcript_buffer::{
        BoundaryStability, LiveTranscriptBuffer, SonioxBoundaryPipelineCounter,
    };
    use crate::speaker_engine::segmentation::{SpeakerTurn, TurnOrigin};
    use crate::speaker_engine::turn_audio::TurnAudioTap;

    fn known_voice_buffer() -> (LiveTranscriptBuffer, String) {
        let buffer = LiveTranscriptBuffer::new("recognition-scheduling".into());
        buffer.set_local_first(true);
        let voice = vec![1.0, 0.0, 0.0, 0.0];
        buffer.load_profile_embeddings(vec![("profile-a".into(), voice.clone())]);
        buffer.load_profile_names(vec![("profile-a".into(), "Person A".into())]);
        let cluster = buffer.assign_turn_acoustically(&voice).unwrap();
        (buffer, cluster)
    }

    fn cluster_name(buffer: &LiveTranscriptBuffer, cluster: &str) -> Option<String> {
        buffer
            .snapshot_speakers()
            .into_iter()
            .find(|speaker| speaker.id == cluster)
            .and_then(|speaker| speaker.name)
    }

    #[test]
    fn late_final_does_not_delay_acoustic_library_recognition() {
        let (buffer, cluster) = known_voice_buffer();
        assert!(buffer.snapshot_segments().is_empty());
        buffer.record_local_speaker_segment(0, 4_000, cluster.clone());
        let updates = finish_local_acoustic_context(&buffer, 0, 4_000, [cluster.clone()]);
        assert_eq!(cluster_name(&buffer, &cluster).as_deref(), Some("Person A"));
        assert!(
            updates.updated,
            "publish the name after recognition completes"
        );
        let row = buffer
            .push_final_segment(0, 4_000, "synthetic words".into(), None, None, None)
            .0;
        assert_eq!(row.speaker_id.as_deref(), Some(cluster.as_str()));
        assert_eq!(cluster_name(&buffer, &cluster).as_deref(), Some("Person A"));
    }

    #[test]
    fn terminal_row_ownership_does_not_suppress_library_recognition() {
        let (buffer, cluster) = known_voice_buffer();
        let row = buffer
            .push_final_segment(0, 4_000, "synthetic words".into(), None, None, None)
            .0;
        assert!(buffer.assign_segment_speaker(&row.id, &cluster, "acoustic_cluster"));
        buffer.record_local_speaker_segment(0, 4_000, cluster.clone());
        let before = serde_json::to_value(buffer.snapshot_segments()).unwrap();
        let updates = finish_local_acoustic_context(&buffer, 0, 4_000, [cluster.clone()]);
        assert_eq!(cluster_name(&buffer, &cluster).as_deref(), Some("Person A"));
        assert!(updates.updated);
        assert_eq!(
            serde_json::to_value(buffer.snapshot_segments()).unwrap(),
            before
        );
    }

    #[test]
    fn acoustic_recognition_still_refuses_ambiguity_and_preserves_manual_names() {
        let (buffer, cluster) = known_voice_buffer();
        // Equally close, distinct profiles: the ordinary runner-up gate refuses.
        buffer.load_profile_embeddings(vec![
            ("profile-a".into(), vec![0.8, 0.6, 0.0, 0.0]),
            ("profile-b".into(), vec![0.8, -0.6, 0.0, 0.0]),
        ]);
        buffer.load_profile_names(vec![("profile-b".into(), "Person B".into())]);
        finish_local_acoustic_context(&buffer, 0, 4_000, [cluster.clone()]);
        assert_eq!(cluster_name(&buffer, &cluster), None);
        assert!(buffer
            .apply_speaker_name_if_in_buffer(&cluster, "Chosen name")
            .is_some());
        finish_local_acoustic_context(&buffer, 0, 4_000, [cluster.clone()]);
        assert_eq!(
            cluster_name(&buffer, &cluster).as_deref(),
            Some("Chosen name")
        );
    }

    #[test]
    fn acoustic_name_withdrawal_requests_publication_without_a_new_name() {
        let (buffer, cluster) = known_voice_buffer();
        assert!(buffer
            .try_acoustic_recognition_for_cluster(&cluster)
            .is_some());
        // A retained historical centroid can contradict its old automatic name.
        // Current attachment must refuse this mixture (covered separately).
        buffer.restore_historical_embedding_for_test(&cluster, vec![0.0, 1.0, 0.0, 0.0], 9);
        let updates = finish_local_acoustic_context(&buffer, 0, 4_000, [cluster.clone()]);
        assert_eq!(cluster_name(&buffer, &cluster), None);
        assert!(updates.updated, "withdrawal must also notify the frontend");
    }

    #[test]
    fn acoustic_recognition_merges_duplicate_owners_and_keeps_aliases_valid() {
        let (buffer, first) = known_voice_buffer();
        let second = buffer
            .observe_partial_label("other-label")
            .unwrap()
            .cluster_id;
        assert!(buffer.attach_embedding_to_cluster(&second, &[1.0, 0.0, 0.0, 0.0], true));
        let first_label = buffer.diarization_label_for_speaker_id(&first).unwrap();
        let row = buffer
            .push_final_segment(0, 4_000, "synthetic words".into(), None, None, None)
            .0;
        assert!(buffer.assign_segment_speaker(&row.id, &second, "acoustic_cluster"));
        buffer.record_local_speaker_segment(0, 4_000, second.clone());
        let updates = finish_local_acoustic_context(
            &buffer,
            0,
            4_000,
            [first.clone(), second.clone(), first],
        );
        assert!(updates.updated && updates.healed);
        let speakers = buffer.snapshot_speakers();
        assert_eq!(speakers.len(), 1);
        let survivor = &speakers[0];
        assert_eq!(survivor.name.as_deref(), Some("Person A"));
        assert_eq!(
            buffer.speaker_id_by_label(&first_label).as_deref(),
            Some(survivor.id.as_str())
        );
        assert_eq!(
            buffer.speaker_id_by_label("other-label").as_deref(),
            Some(survivor.id.as_str())
        );
        assert_eq!(
            buffer.snapshot_segments()[0].speaker_id.as_deref(),
            Some(survivor.id.as_str())
        );
        assert_eq!(
            buffer.local_speaker_at(0, 4_000).as_deref(),
            Some(survivor.id.as_str())
        );
    }

    #[test]
    fn incoming_rejected_remembered_sighting_keeps_the_current_turn_and_old_span_unresolved() {
        let buffer = LiveTranscriptBuffer::new("remembered-refusal".into());
        buffer.set_local_first(true);
        let a = vec![1.0, 0.0, 0.0, 0.0];
        let c = vec![0.7, 0.7141428, 0.0, 0.0];
        buffer.load_profile_embeddings(vec![("a".into(), a.clone()), ("c".into(), c.clone())]);
        let current = buffer.assign_turn_acoustically(&c).unwrap();
        buffer.record_local_speaker_segment(2000, 4000, current.clone());
        assert!(!attach_remembered_sighting(
            &buffer,
            &current,
            &PendingFirstSighting {
                embedding: a,
                start_ms: 0,
                end_ms: 2000
            }
        ));
        assert!(buffer.local_speaker_at(0, 2000).is_none());
        assert_eq!(buffer.local_speaker_at(2000, 4000), Some(current));
    }

    #[test]
    fn incoming_unpadded_cannot_link_corroborates_gray_zone_voice_without_library() {
        let a = vec![1.0, 0.0, 0.0, 0.0];
        let c1 = vec![0.52, 0.85416627, 0.0, 0.0];
        // A second independent observation in the existing corroboration band,
        // not an identical duplicate embedding (which cannot corroborate).
        let c2 = vec![0.52, 0.65, 0.5541661, 0.0];
        for relation in 0..3 {
            let buffer = LiveTranscriptBuffer::new(format!("gray-group-{relation}"));
            let aid = buffer.assign_turn_acoustically(&a).unwrap();
            let before = buffer.embedding_for_speaker(&aid);
            let first = TurnOrigin {
                window: 0,
                local_speaker: 1,
            };
            let incoming = match relation {
                0 => TurnOrigin {
                    window: 0,
                    local_speaker: 2,
                },
                1 => first,
                _ => TurnOrigin {
                    window: 1,
                    local_speaker: 2,
                },
            };
            let groups = vec![(first, aid.clone())];
            let one = assign_unpadded_group_turn(&buffer, &c1, incoming, &groups);
            let two = assign_unpadded_group_turn(&buffer, &c2, incoming, &groups);
            if relation == 0 {
                assert!(matches!(
                    one,
                    crate::speaker_engine::AcousticAssignment::PendingFirstSighting
                ));
                assert!(
                    matches!(two,crate::speaker_engine::AcousticAssignment::Originated(id) if id!=aid)
                );
                assert_eq!(buffer.embedding_for_speaker(&aid), before);
            } else {
                assert!(
                    matches!(one,crate::speaker_engine::AcousticAssignment::Matched(id) if id==aid)
                );
                assert!(
                    matches!(two,crate::speaker_engine::AcousticAssignment::Matched(id) if id==aid)
                );
            }
        }
    }

    #[test]
    fn incoming_same_group_override_is_excluded_for_later_other_groups_before_teaching() {
        let buffer = LiveTranscriptBuffer::new("group-history".into());
        let a = vec![1.0, 0.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0, 0.0];
        let aid = buffer.assign_turn_acoustically(&a).unwrap();
        let bid = buffer.assign_turn_acoustically(&b).unwrap();
        let first = TurnOrigin {
            window: 0,
            local_speaker: 1,
        };
        let other = TurnOrigin {
            window: 0,
            local_speaker: 2,
        };
        let clean = SpeakerTurn {
            start: 0,
            end: 16000,
            embed_start: 0,
            embed_end: 16000,
            embed_crossed_speaker: false,
        };
        let mut groups = vec![(first, aid.clone())];
        let override_id =
            bind_same_window_group_turn(&buffer, &b, &clean, first, &groups, &aid).unwrap();
        assert_eq!(override_id, bid);
        remember_group_identity(&mut groups, first, &override_id);
        remember_group_identity(&mut groups, first, &override_id);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].1, aid);
        let before = buffer.embedding_for_speaker(&bid);
        assert!(matches!(
            assign_unpadded_group_turn(&buffer, &b, other, &groups),
            crate::speaker_engine::AcousticAssignment::PendingFirstSighting
        ));
        assert_eq!(buffer.embedding_for_speaker(&bid), before);
    }

    #[test]
    fn incoming_refused_stop_drain_does_not_record_a_wrong_identity() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("refused-drain".into()));
        buffer.set_local_first(true);
        let a = vec![1.0, 0.0, 0.0, 0.0];
        let c = vec![0.7, 0.7141428, 0.0, 0.0];
        buffer.load_profile_embeddings(vec![("a".into(), a.clone()), ("c".into(), c.clone())]);
        buffer.load_profile_names(vec![
            ("a".into(), "Synthetic A".into()),
            ("c".into(), "Synthetic C".into()),
        ]);
        let id = buffer.assign_turn_acoustically(&a).unwrap();
        let mut pending = vec![PendingFirstSighting {
            embedding: c,
            start_ms: 0,
            end_ms: 2000,
        }];
        drain_pending_first_sightings(&buffer, &mut pending);
        assert!(buffer.local_speaker_at(0, 2000).is_none());
        assert_eq!(buffer.snapshot_speakers().len(), 1);
        assert!(buffer.attach_embedding_to_cluster(&id, &a, false));
    }

    #[test]
    fn incoming_contaminated_short_turn_reuses_only_an_actual_same_window_prior() {
        use crate::speaker_engine::segmentation::{SpeakerTurn, TurnOrigin};
        let buffer = LiveTranscriptBuffer::new("borrowed-prior".into());
        let a = vec![1.0, 0.0, 0.0, 0.0];
        let c = vec![0.6, 0.8, 0.0, 0.0];
        buffer.load_profile_embeddings(vec![("a".into(), a.clone()), ("c".into(), c.clone())]);
        let id = buffer.assign_turn_acoustically(&a).unwrap();
        let origin = TurnOrigin {
            window: 0,
            local_speaker: 1,
        };
        let groups = vec![(origin, id.clone())];
        for crossed in [false, true] {
            let turn = SpeakerTurn {
                start: 0,
                end: 4000,
                embed_start: 0,
                embed_end: 16000,
                embed_crossed_speaker: crossed,
            };
            assert_eq!(
                bind_same_window_group_turn(&buffer, &c, &turn, origin, &groups, &id),
                Some(id.clone())
            );
            assert_eq!(
                bind_same_window_group_turn(
                    &buffer,
                    &c,
                    &turn,
                    TurnOrigin {
                        window: 1,
                        ..origin
                    },
                    &groups,
                    &id
                ),
                None
            );
        }
        // A usable padded vector is still vetted, even though it cannot teach.
        let clean = SpeakerTurn {
            start: 0,
            end: 15000,
            embed_start: 0,
            embed_end: 16000,
            embed_crossed_speaker: false,
        };
        assert_eq!(
            bind_same_window_group_turn(&buffer, &c, &clean, origin, &groups, &id),
            None
        );
    }

    #[test]
    fn terminal_boundary_repair_runs_after_pending_sighting_reassigns_another_row() {
        use crate::db::TranscriptLexicalEvidenceJson;
        use crate::live_transcript_buffer::{LocalRangeEvidence, TurnEvidence};

        for pending_reassigns in [false, true] {
            let buffer = Arc::new(LiveTranscriptBuffer::new(
                "terminal-repair-after-reassign".into(),
            ));
            buffer.set_local_first(true);
            let epoch = buffer.begin_vendor_epoch("assemblyai");
            let evidence = TurnEvidence {
                epoch,
                provider_token: None,
                local_evidence: LocalRangeEvidence::None,
                continues_previous_word: false,
            };
            let mixed = buffer
                .push_final_segment_with_turn_evidence(
                    0,
                    4_000,
                    "Alpha beta.".into(),
                    None,
                    None,
                    None,
                    vec![
                        TranscriptLexicalEvidenceJson {
                            text: "Alpha".into(),
                            start_ms: 0,
                            end_ms: 2_000,
                            score: None,
                        },
                        TranscriptLexicalEvidenceJson {
                            text: "beta".into(),
                            start_ms: 2_000,
                            end_ms: 4_000,
                            score: None,
                        },
                    ],
                    Some(&evidence),
                )
                .0;
            let isolated = buffer
                .push_final_segment_with_turn_evidence(
                    5_000,
                    7_000,
                    "Another.".into(),
                    None,
                    None,
                    None,
                    vec![TranscriptLexicalEvidenceJson {
                        text: "Another".into(),
                        start_ms: 5_000,
                        end_ms: 7_000,
                        score: None,
                    }],
                    Some(&evidence),
                )
                .0;
            let mut a = vec![0.0; 256];
            a[0] = 1.0;
            let aid = buffer.assign_turn_acoustically(&a).unwrap();
            let mut b = vec![0.0; 256];
            b[1] = 1.0;
            let bid = buffer.originate_pending_voice(&b).unwrap();
            buffer.record_local_speaker_segment(0, 2_000, aid.clone());
            buffer.record_local_speaker_segment(2_000, 4_000, bid.clone());
            let mut pending = if pending_reassigns {
                vec![PendingFirstSighting {
                    embedding: a,
                    start_ms: 5_000,
                    end_ms: 7_000,
                }]
            } else {
                buffer.record_local_speaker_segment(5_000, 7_000, aid.clone());
                Vec::new()
            };
            assert!(isolated.speaker_id.is_none());
            buffer.request_soniox_boundary_stop();
            drain_pending_first_sightings(&buffer, &mut pending);
            let rows = buffer.snapshot_segments();
            if pending_reassigns {
                assert_eq!(
                    rows.iter()
                        .find(|row| row.id == isolated.id)
                        .unwrap()
                        .speaker_id
                        .as_deref(),
                    Some(aid.as_str()),
                    "the independent pending sighting must assign its own row"
                );
            }
            assert_eq!(rows.len(), 3, "terminal boundary repair must still split the separate mixed row when pending_reassigns={pending_reassigns}");
            assert_eq!(rows[0].id, mixed.id);
            assert_eq!(rows[0].speaker_id.as_deref(), Some(aid.as_str()));
            assert_eq!(rows[1].speaker_id.as_deref(), Some(bid.as_str()));
            assert_eq!(
                rows.iter().map(|row| row.text.as_str()).collect::<String>(),
                "Alpha beta.Another."
            );
        }
    }

    #[test]
    fn pending_sighting_drain_names_a_known_voice_without_transcript_rows() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("drain-recognition".into()));
        buffer.set_local_first(true);
        let voice = vec![1.0, 0.0, 0.0, 0.0];
        buffer.load_profile_embeddings(vec![("profile-a".into(), voice.clone())]);
        buffer.load_profile_names(vec![("profile-a".into(), "Person A".into())]);
        let mut pending = vec![PendingFirstSighting {
            embedding: voice,
            start_ms: 0,
            end_ms: 2_000,
        }];
        drain_pending_first_sightings(&buffer, &mut pending);
        assert!(pending.is_empty());
        let speakers = buffer.snapshot_speakers();
        assert_eq!(speakers.len(), 1);
        assert_eq!(speakers[0].name.as_deref(), Some("Person A"));
        assert_eq!(
            buffer.local_speaker_at(0, 2_000).as_deref(),
            Some(speakers[0].id.as_str())
        );
    }

    // --- LUM-0206/LUM-0161 cannot-link refusal (worker-level, no ONNX model
    // needed: `attribute_turn_to_known_voice` and `assign_turn_acoustically`
    // take raw embedding vectors directly, so a hand-built vector stands in
    // for a real embedder). See `refuse_match_bound_to_a_cannot_link_sibling`.

    /// LUM-0244: the stop-time drain folds a remembered sighting only at the
    /// single-observation identity bar, originates only when the sighting is
    /// clearly distinct, and leaves the band between them unattributed — the
    /// wrong-name merge the decided trade exists to avoid.
    #[test]
    fn the_stop_time_drain_folds_only_at_the_identity_bar_and_leaves_the_band_unknown() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("drain-fold-bar".into()));
        // Established voice A, set up through the legacy ungated path.
        let voice_a = vec![1.0f32, 0.0, 0.0, 0.0];
        let cluster_a = buffer
            .assign_turn_acoustically(&voice_a)
            .expect("cluster a");

        let mut pending = vec![
            // cos ≈ 0.85 vs A: at the identity bar — folds into A.
            PendingFirstSighting {
                embedding: vec![0.85, 0.527, 0.0, 0.0],
                start_ms: 0,
                end_ms: 1_000,
            },
            // cos = 0.5 vs A: the band — stays unattributed (no fold, no originate).
            PendingFirstSighting {
                embedding: vec![0.5, 0.866, 0.0, 0.0],
                start_ms: 2_000,
                end_ms: 3_000,
            },
            // cos ≈ 0.35 vs A: also the band — stays unattributed.
            PendingFirstSighting {
                embedding: vec![0.35, 0.937, 0.0, 0.0],
                start_ms: 4_000,
                end_ms: 5_000,
            },
            // Distinct from everyone: originates for the record.
            PendingFirstSighting {
                embedding: vec![0.0, 0.0, 1.0, 0.0],
                start_ms: 6_000,
                end_ms: 7_000,
            },
        ];
        drain_pending_first_sightings(&buffer, &mut pending);

        // Exactly two clusters exist: A, and the one the distinct sighting
        // earned. Neither band sighting became a person, and neither was
        // folded into A.
        let clusters = buffer.snapshot_speakers();
        assert_eq!(clusters.len(), 2, "A plus the distinct one-shot voice");
        let distinct_id = clusters
            .iter()
            .find(|row| row.id != cluster_a)
            .map(|row| row.id.clone())
            .expect("the distinct sighting originated");
        // The folded sighting's span belongs to A; the distinct sighting's to
        // the new cluster; the band sightings own no span at all.
        assert_eq!(
            buffer.local_speaker_at(0, 1_000).as_deref(),
            Some(cluster_a.as_str())
        );
        assert_eq!(
            buffer.local_speaker_at(6_000, 7_000).as_deref(),
            Some(distinct_id.as_str())
        );
        for (start, end) in [(2_000, 3_000), (4_000, 5_000)] {
            assert_ne!(
                buffer.local_speaker_at(start, end).as_deref(),
                Some(cluster_a.as_str()),
                "a band sighting must not be merged into A"
            );
        }
    }

    #[test]
    fn padded_match_is_refused_when_a_cannot_link_sibling_holds_the_cluster() {
        // pyannote's own verdict for this window: two different local
        // speakers (`Some(false)`) — the exact evidence the refusal exists
        // to use.
        let neighbour_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b010,
        };
        assert_eq!(this_origin.same_speaker_as(neighbour_origin), Some(false));

        let buffer = LiveTranscriptBuffer::new("m-cannot-link-refusal".into());
        // The neighbour's own (unpadded) audio establishes their cluster.
        let neighbour_embedding = vec![0.0625_f32; 256];
        let neighbour_cluster = buffer
            .assign_turn_acoustically(&neighbour_embedding)
            .expect("neighbour cluster");
        let group_cluster = vec![(neighbour_origin, neighbour_cluster.clone())];

        // A short run whose padded embedding window borrowed the
        // neighbour's audio, so it lands on the neighbour's centroid even
        // though pyannote says it is a different person.
        let padded_embedding = vec![0.0625_f32; 256];
        let unrefused = buffer.attribute_turn_to_known_voice(&padded_embedding);
        assert_eq!(
            unrefused,
            Some(neighbour_cluster),
            "the padded embedding must actually be closest to the neighbour \
             for this test to exercise the refusal rather than something else"
        );

        let decided =
            refuse_match_bound_to_a_cannot_link_sibling(unrefused, this_origin, &group_cluster);
        assert_eq!(
            decided, None,
            "a cannot-link sibling already holding this cluster must refuse the match"
        );
    }

    /// LUM-0265 (owner report: "John X's voice is detecting as John Y").
    ///
    /// This is the failure `acoustic_candidate_for_turn` exists to prevent,
    /// caught with no `group_cluster` / cannot-link evidence in play at all —
    /// unlike `padded_match_is_refused_when_a_cannot_link_sibling_holds_the_
    /// cluster` above, which needs pyannote's own cannot-link verdict to
    /// refuse the match. A turn whose embedding window had to cross into a
    /// different LOCAL speaker's frames (`embed_crossed_speaker`) must never
    /// even be offered to `attribute_turn_to_known_voice`, because the
    /// embedding genuinely, correctly resembles the neighbour it borrowed
    /// from — that is not a false alarm to be caught downstream, it is
    /// contamination the gate refuses to trust at the source.
    #[test]
    fn a_turn_that_crossed_into_a_different_speaker_is_never_offered_for_recognition() {
        let buffer = LiveTranscriptBuffer::new("m-crossed-speaker-refusal".into());
        // Establishes "John Y"'s cluster from clean, unpadded audio.
        let john_y_embedding = vec![0.0625_f32; 256];
        let john_y_cluster = buffer
            .assign_turn_acoustically(&john_y_embedding)
            .expect("john y cluster");

        // "John X"'s short turn: its padded embedding window is dominated by
        // John Y's audio (the exact shape `embedding_window`'s unmasked
        // fallback produces), so on its own merits it is closest to John Y.
        let john_x_padded_embedding = vec![0.0625_f32; 256];
        let unguarded = buffer.attribute_turn_to_known_voice(&john_x_padded_embedding);
        assert_eq!(
            unguarded,
            Some(john_y_cluster.clone()),
            "the padded embedding must actually be closest to John Y's cluster \
             for this test to exercise the fix rather than something else"
        );

        let turn = SpeakerTurn {
            start: 0,
            end: 8_000,
            embed_start: 0,
            embed_end: 19_200,
            embed_crossed_speaker: true,
        };
        let guarded = acoustic_candidate_for_turn(&buffer, &john_x_padded_embedding, &turn);
        assert_eq!(
            guarded, None,
            "a turn that crossed into a different speaker's frames must never \
             be named against the session's clusters, however closely its \
             contaminated embedding resembles one"
        );

        // The same embedding, from a turn that did NOT have to cross a
        // speaker boundary, is still trustworthy — the gate is targeted, not
        // a blanket refusal of every padded turn.
        //
        // LUM-0267 moved `end` from 8 000 to 12 800. At 8 000 this turn was 58%
        // borrowed, and the fraction guard added by that ticket now refuses it
        // for a separate and equally good reason — which would have made this
        // assertion pass for the wrong one. 12 800 is exactly a third borrowed:
        // still padded, still inside the region measured clean, so it isolates
        // the `embed_crossed_speaker` gate this test is about.
        let clean_turn = SpeakerTurn {
            embed_crossed_speaker: false,
            end: 12_800,
            ..turn
        };
        assert!(clean_turn.is_padded(), "still a padded window");
        assert_eq!(
            acoustic_candidate_for_turn(&buffer, &john_x_padded_embedding, &clean_turn),
            Some(john_y_cluster),
        );
    }

    /// LUM-0267: a window that is mostly somebody else does not get to decide.
    ///
    /// This asserted the opposite until the guard landed, and the number it
    /// asserted was the defect: `acoustic_candidate_for_turn` keyed only on
    /// `embed_crossed_speaker` — whether the walk took frames the mask never
    /// approved — and said nothing about *how much* was taken. The test
    /// directly above still relies on that distinction, and its `clean_turn` is
    /// 8 000 samples of speech in a 19 200-sample window: 58% borrowed, and
    /// still admitted, because nothing there crossed a speaker the mask knew
    /// about.
    ///
    /// Measured on the product path with committed audio
    /// (`library_recognition::the_fraction_guard_removes_wrong_names_from_the_product_path`):
    /// at half the window borrowed, 26 of 80 turns came back under another
    /// enrolled speaker's name. With the guard, none do.
    #[test]
    fn a_window_that_is_mostly_not_this_speaker_decides_nothing() {
        let buffer = LiveTranscriptBuffer::new("m-borrowed-fraction".into());
        let neighbour = vec![0.0625_f32; 256];
        let neighbour_cluster = buffer
            .assign_turn_acoustically(&neighbour)
            .expect("neighbour cluster");

        // 800 ms of real speech inside the 1 200 ms floor: a third borrowed,
        // every frame of it mask-approved, so `embed_crossed_speaker` is false
        // and the LUM-0265 guard has nothing to act on.
        let at_threshold = SpeakerTurn {
            start: 0,
            end: 12_800,
            embed_start: 0,
            embed_end: 19_200,
            embed_crossed_speaker: false,
        };
        assert!(
            (borrowed_window_fraction(&at_threshold) - MAX_BORROWED_FRACTION_FOR_IDENTITY).abs()
                < 0.01,
            "this turn is meant to sit exactly on the threshold"
        );
        assert_eq!(
            acoustic_candidate_for_turn(&buffer, &neighbour, &at_threshold),
            Some(neighbour_cluster.clone()),
            "the threshold is inclusive: a third borrowed still decides, because \
             that is the region measured clean"
        );

        // Half the window is somebody else. This is where identification
        // collapsed, and where a score threshold cannot help — see
        // `no_score_threshold_can_separate_a_half_borrowed_window`.
        let mostly_borrowed = SpeakerTurn {
            end: 9_600,
            ..at_threshold
        };
        assert!(borrowed_window_fraction(&mostly_borrowed) > MAX_BORROWED_FRACTION_FOR_IDENTITY);
        assert_eq!(
            acoustic_candidate_for_turn(&buffer, &neighbour, &mostly_borrowed),
            None,
            "a window that is mostly the neighbour's voice must not name the \
             neighbour, however closely it resembles them"
        );

        // And an ordinary unpadded turn is untouched: the guard is narrow.
        let clean = SpeakerTurn {
            end: 19_200,
            ..at_threshold
        };
        assert_eq!(borrowed_window_fraction(&clean), 0.0);
        assert_eq!(
            acoustic_candidate_for_turn(&buffer, &neighbour, &clean),
            Some(neighbour_cluster),
        );
    }

    /// LUM-0267: refusing is only safe because the row stays claimable.
    ///
    /// The fraction guard's whole defence is that declining to name somebody is
    /// cheaper than naming the wrong one. That holds only if a declined row can
    /// still be corrected, so this pins the two states a refusal can leave
    /// against the predicate the local boundary pass actually uses.
    ///
    /// Both are repairable, and a vendor-labelled row is not — which is why the
    /// guard is the right place for this and a change to vendor-first
    /// attribution would not be.
    #[test]
    fn every_state_a_refusal_can_leave_is_one_the_boundary_pass_revisits() {
        // No speaker at all: the padded arm's `record_unresolved_local_speaker_segment`
        // outcome, where the segmenter and embedder agree somebody spoke but
        // nobody was named.
        assert!(
            LiveTranscriptBuffer::row_is_repairable_for_test(false, None),
            "an unnamed row must stay claimable, or refusing would cost a name \
             permanently and the guard's trade would not hold"
        );

        // The group's prior verdict: what `bind(id)` writes when
        // `acoustic_candidate_for_turn` declines and the group already decided.
        assert!(LiveTranscriptBuffer::row_is_repairable_for_test(
            true,
            Some(crate::live_transcript_buffer::LOCAL_FIRST_WINDOW)
        ));

        // An already-corrected row can be corrected again.
        assert!(LiveTranscriptBuffer::row_is_repairable_for_test(
            true,
            Some(crate::live_transcript_buffer::LOCAL_FIRST_RELABEL)
        ));

        // And the boundary between "repair" and "override the owner's
        // configuration": a vendor-labelled row is left alone.
        assert!(
            !LiveTranscriptBuffer::row_is_repairable_for_test(true, Some("speechmatics_live")),
            "in vendor-first mode the vendor owns attribution by configuration; \
             overwriting it is an owner decision, not a repair"
        );
    }

    #[test]
    fn a_cannot_link_sibling_on_a_different_cluster_never_refuses_the_match() {
        // The narrow case that decides whether the refusal is targeted or
        // blunt: a genuine same-window cannot-link sibling exists, but it holds
        // a DIFFERENT cluster. "Somebody else in this window is not me" says
        // nothing about the cluster I matched, so the candidate must survive.
        // Drop the `sibling_id == candidate` conjunct and this is what goes red.
        //
        // This replaces an assertion that passed an empty sibling slice. That
        // one could not fail: `.any()` on an empty slice is false by Rust's
        // semantics, not by anything this function does, so it certified the
        // language rather than the code.
        let candidate = Some("cluster-x".to_string());
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let cannot_link_sibling = TurnOrigin {
            window: 0,
            local_speaker: 0b010,
        };
        assert_eq!(
            this_origin.same_speaker_as(cannot_link_sibling),
            Some(false),
            "fixture must be a genuine same-window cannot-link, or this proves nothing"
        );
        assert_eq!(
            refuse_match_bound_to_a_cannot_link_sibling(
                candidate.clone(),
                this_origin,
                &[(cannot_link_sibling, "cluster-y".to_string())],
            ),
            candidate,
            "a cannot-link sibling bound to another cluster must not refuse this one"
        );
    }

    #[test]
    fn a_must_link_sibling_never_refuses_the_match() {
        // Same local speaker in the same window is a MUST-link (`Some(true)`)
        // — the opposite of what this refusal looks for. A caller bug that
        // spelled must-link and cannot-link the same way would show up here.
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let sibling_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        assert_eq!(this_origin.same_speaker_as(sibling_origin), Some(true));
        let candidate = Some("cluster-x".to_string());
        let group_cluster = vec![(sibling_origin, "cluster-x".to_string())];
        assert_eq!(
            refuse_match_bound_to_a_cannot_link_sibling(
                candidate.clone(),
                this_origin,
                &group_cluster
            ),
            candidate
        );
    }

    #[test]
    fn a_different_window_sibling_never_refuses_the_match() {
        // Different windows carry no opinion (`None`) and must never be
        // treated as a cannot-link.
        let this_origin = TurnOrigin {
            window: 1,
            local_speaker: 0b001,
        };
        let sibling_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b010,
        };
        assert_eq!(this_origin.same_speaker_as(sibling_origin), None);
        let candidate = Some("cluster-x".to_string());
        let group_cluster = vec![(sibling_origin, "cluster-x".to_string())];
        assert_eq!(
            refuse_match_bound_to_a_cannot_link_sibling(
                candidate.clone(),
                this_origin,
                &group_cluster
            ),
            candidate
        );
    }

    // --- LUM-0206/LUM-0161 cannot-link origination (U2 half 2): the same
    // evidence `refuse_match_bound_to_a_cannot_link_sibling` reads as a
    // refusal, read here as the positive signal that unlocks
    // `attribute_turn_with_cannot_link`'s origination door.

    #[test]
    fn cannot_link_verdict_from_group_finds_a_genuine_same_window_cannot_link() {
        let sibling_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b010,
        };
        assert_eq!(this_origin.same_speaker_as(sibling_origin), Some(false));
        let group_cluster = vec![(sibling_origin, "cluster-x".to_string())];
        assert_eq!(
            cannot_link_verdict_from_group(this_origin, &group_cluster),
            Some(false)
        );
    }

    #[test]
    fn cannot_link_verdict_from_group_never_reports_a_must_link_as_a_cannot_link() {
        // Only a must-link sibling is present. If this ever returned
        // `Some(false)` here it would be spelling "same speaker" as "cannot
        // be the same speaker" — exactly the mistake the `Option<bool>`
        // signature exists to make unspellable.
        let sibling_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        assert_eq!(this_origin.same_speaker_as(sibling_origin), Some(true));
        let group_cluster = vec![(sibling_origin, "cluster-x".to_string())];
        assert_eq!(
            cannot_link_verdict_from_group(this_origin, &group_cluster),
            None
        );
    }

    #[test]
    fn cannot_link_verdict_from_group_ignores_a_different_window_sibling() {
        let sibling_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b010,
        };
        let this_origin = TurnOrigin {
            window: 1,
            local_speaker: 0b001,
        };
        assert_eq!(this_origin.same_speaker_as(sibling_origin), None);
        let group_cluster = vec![(sibling_origin, "cluster-x".to_string())];
        assert_eq!(
            cannot_link_verdict_from_group(this_origin, &group_cluster),
            None
        );
    }

    #[test]
    fn cannot_link_verdict_from_group_returns_none_for_an_empty_group() {
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        assert_eq!(cannot_link_verdict_from_group(this_origin, &[]), None);
    }

    #[test]
    fn cannot_link_verdict_from_group_finds_the_cannot_link_sibling_regardless_of_order() {
        // A must-link sibling (skipped) listed before the genuine cannot-link
        // sibling must not shadow it.
        let must_link_sibling = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let cannot_link_sibling = TurnOrigin {
            window: 0,
            local_speaker: 0b010,
        };
        let group_cluster = vec![
            (must_link_sibling, "cluster-same".to_string()),
            (cannot_link_sibling, "cluster-other".to_string()),
        ];
        assert_eq!(
            cannot_link_verdict_from_group(this_origin, &group_cluster),
            Some(false)
        );
    }

    // --- LUM-0206/LUM-0161 cannot-link origination (U3.1 repair): the
    // worker's own retry — both refusal passes and the corroboration write —
    // exercised through `attribute_padded_turn_via_cannot_link_door` rather
    // than only through the pure helpers it is built from. LUM-0206 review
    // (2026-08-12) found dropping either production line left the full suite
    // and both headless gates green.

    #[test]
    fn cannot_link_door_refuses_a_match_the_origination_call_alone_would_readmit() {
        // `attribute_turn_with_cannot_link` does not consult `cannot_link` at
        // all when the embedding is close enough to match outright — it
        // reaches the exact recognition path `attribute_turn_to_known_voice`
        // already tried. Without the retry's own refusal, this door would
        // silently readmit the match the first refusal excluded.
        let neighbour_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b010,
        };
        assert_eq!(this_origin.same_speaker_as(neighbour_origin), Some(false));

        let buffer = LiveTranscriptBuffer::new("m-cannot-link-door-refusal".into());
        let neighbour_embedding = vec![0.0625_f32; 256];
        let neighbour_cluster = buffer
            .assign_turn_acoustically(&neighbour_embedding)
            .expect("neighbour cluster");
        let group_cluster = vec![(neighbour_origin, neighbour_cluster.clone())];

        let padded_embedding = vec![0.0625_f32; 256];
        assert_eq!(
            buffer.attribute_turn_with_cannot_link(&padded_embedding, Some(false)),
            Some(neighbour_cluster),
            "the padded embedding must actually match the neighbour's cluster \
             directly for this test to exercise the second refusal rather than \
             something else"
        );

        assert_eq!(
            attribute_padded_turn_via_cannot_link_door(
                &buffer,
                &padded_embedding,
                this_origin,
                &group_cluster,
            ),
            None,
            "a cannot-link sibling already holding this cluster must be refused \
             again on the retry, not only on the first attempt"
        );
    }

    #[test]
    fn cannot_link_door_corroboration_clears_the_promotion_gate_on_one_embedding() {
        // A genuine origination through this door must leave the new cluster
        // able to clear `cluster_is_acoustically_distinct` on a single
        // embedding — the whole reason `record_cannot_link_corroboration`
        // exists (LUM-0103/LUM-0206). Observed through the buffer's own
        // public surface, the same way production would see it.
        let neighbour_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b001,
        };
        let this_origin = TurnOrigin {
            window: 0,
            local_speaker: 0b010,
        };
        assert_eq!(this_origin.same_speaker_as(neighbour_origin), Some(false));

        let buffer = LiveTranscriptBuffer::new("m-cannot-link-door-corroboration".into());
        let neighbour_cluster = buffer
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("neighbour cluster");
        let group_cluster = vec![(neighbour_origin, neighbour_cluster.clone())];
        // `cluster_is_acoustically_distinct` has nothing to compare against a
        // cluster with no other cluster carrying evidence — give the
        // neighbour a row too, so only the fresh cluster's own corroboration
        // (or its absence) decides the outcome below.
        let (neighbour_row, _) =
            buffer.push_final_segment(0, 400, "neighbour, own cluster".into(), None, None, None);
        assert!(buffer.assign_segment_speaker(
            &neighbour_row.id,
            &neighbour_cluster,
            "local_first"
        ));

        // Orthogonal to the neighbour: unmatched (well under the 0.40 match
        // floor) and acoustically distinct (well under the 0.30 distinctness
        // ceiling), so this can only succeed through the cannot-link door.
        let padded_embedding = vec![0.0_f32, 1.0, 0.0, 0.0];
        let originated = attribute_padded_turn_via_cannot_link_door(
            &buffer,
            &padded_embedding,
            this_origin,
            &group_cluster,
        );
        let new_cluster = originated.expect(
            "distinct evidence plus a genuine cannot-link verdict must originate \
             a fresh cluster",
        );
        assert_ne!(
            new_cluster, neighbour_cluster,
            "this must be a fresh cluster, not a re-hit on the neighbour's"
        );

        let (row, _) = buffer.push_final_segment(
            800,
            1_200,
            "brief, cannot-link door".into(),
            None,
            None,
            None,
        );
        assert!(buffer.assign_segment_speaker(&row.id, &new_cluster, "local_first"));

        let rows = buffer.snapshot_speakers_for_ui();
        let found = rows
            .iter()
            .find(|speaker| speaker.id == new_cluster)
            .unwrap_or_else(|| panic!("cluster {new_cluster} present in {rows:?}"));
        assert_ne!(
            found.match_source, "provisional",
            "one embedding through the cannot-link door must clear the \
             promotion gate — this is what `record_cannot_link_corroboration` \
             is for"
        );
    }

    #[test]
    fn public_boundary_rows_use_active_soniox_epoch_and_keep_distinct_immutable_keys() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("public-boundary-row-keys".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        assert!(buffer.activate_soniox_boundary_epoch(&epoch));
        let target = super::public_ami_boundary_targets_for_test()[0];

        let keys = super::commit_public_boundary_rows_for_test(&buffer, &epoch, target)
            .expect("three active-epoch rows");
        assert!(keys
            .iter()
            .all(|key| super::public_boundary_turn_key_is_valid(key)));
        assert!(keys[0] != keys[1] && keys[0] != keys[2] && keys[1] != keys[2]);

        let before = keys.clone();
        buffer.close_epoch_turns(&epoch, "provider_boundary");
        assert_eq!(keys, before, "closing an epoch must not rewrite row keys");
        assert!(super::public_boundary_keys_unchanged(
            &buffer, target, &keys
        ));
    }

    #[test]
    fn public_boundary_preflight_rejects_ambient_timeline_debug_with_fixed_text() {
        assert_eq!(
            super::validate_public_boundary_probe_environment_for_test(Some(OsStr::new("1")), None,),
            Err("public boundary probe requires speaker timeline debug logging disabled")
        );
        assert_eq!(
            super::validate_public_boundary_probe_environment_for_test(None, None),
            Ok(())
        );
        assert_eq!(
            super::validate_public_boundary_probe_environment_for_test(
                None,
                Some(OsStr::new("non-default")),
            ),
            Err("public boundary probe requires the default CPU execution path")
        );
    }

    #[test]
    fn public_boundary_attested_acquisition_fails_closed_after_missing_or_replaced_cache() {
        use sha2::{Digest, Sha256};
        use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

        let nonce = super::PUBLIC_BOUNDARY_SCRATCH_NONCE.fetch_add(1, AtomicOrdering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lumen-public-boundary-attestation-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&root).expect("create isolated scratch directory");
        let embedding = root.join("embedding.onnx");
        let segmentation = root.join("segmentation.onnx");
        std::fs::write(&embedding, b"attested-embedding").expect("write scratch embedding");
        std::fs::write(&segmentation, b"attested-segmentation")
            .expect("write scratch segmentation");
        let hash = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
        let missing_token = super::attest_public_boundary_model_pair_for_test(
            &embedding,
            &hash(b"attested-embedding"),
            &segmentation,
            &hash(b"attested-segmentation"),
        )
        .expect("synthetic attestation");
        std::fs::remove_file(&embedding).expect("remove attested scratch embedding");
        let direct_loads = AtomicUsize::new(0);
        let missing_result =
            super::acquire_attested_public_boundary_models_with_for_test(missing_token, |_, _| {
                direct_loads.fetch_add(1, AtomicOrdering::Relaxed);
                Ok::<(), ()>(())
            });
        assert_eq!(
            missing_result,
            Err("public boundary attested model file changed before direct load")
        );

        std::fs::write(&embedding, b"attested-embedding").expect("restore scratch embedding");
        let replaced_token = super::attest_public_boundary_model_pair_for_test(
            &embedding,
            &hash(b"attested-embedding"),
            &segmentation,
            &hash(b"attested-segmentation"),
        )
        .expect("second synthetic attestation");
        std::fs::write(&embedding, b"replaced-embedding").expect("replace scratch embedding");
        let replaced_result =
            super::acquire_attested_public_boundary_models_with_for_test(replaced_token, |_, _| {
                direct_loads.fetch_add(1, AtomicOrdering::Relaxed);
                Ok::<(), ()>(())
            });
        assert_eq!(
            replaced_result,
            Err("public boundary attested model file changed before direct load")
        );
        assert_eq!(direct_loads.load(AtomicOrdering::Relaxed), 0);

        let source = include_str!("embedding_worker.rs");
        let attested_arm = source
            .split("WorkerModelSource::Attested {")
            .nth(2)
            .and_then(|tail| tail.split("let mut consecutive_errors").next())
            .expect("attested worker acquisition arm");
        assert!(!attested_arm.contains("ensure_embedding_model_available"));
        assert!(!attested_arm.contains("ensure_segmentation_model_available"));
        assert!(!attested_arm.contains("reqwest"));
        std::fs::remove_dir_all(&root).expect("remove isolated scratch directory");
    }

    #[test]
    fn public_boundary_post_spawn_failure_joins_worker_and_boundary_planner() {
        let exits = super::exercise_public_boundary_post_spawn_failure_cleanup_for_test();
        assert_eq!(exits, (true, true));
    }

    #[test]
    fn public_boundary_readiness_waits_for_offer_and_classifies_generation_cancellation() {
        use crate::live_transcript_buffer::SonioxBoundaryPipelineSnapshot;

        let entered = SonioxBoundaryPipelineSnapshot {
            admitted: 1,
            queue_offered: 1,
            queue_accepted: 1,
            jobs_consumed_current: 1,
            inference_entered: 1,
            ..SonioxBoundaryPipelineSnapshot::default()
        };
        let post_inference_pre_offer = SonioxBoundaryPipelineSnapshot {
            inference_with_embeddings: 1,
            ..entered
        };
        assert!(post_inference_pre_offer.terminally_accounted());
        assert_eq!(
            super::public_boundary_probe_readiness_for_test(post_inference_pre_offer, true),
            Ok(false),
            "current embedding work must wait for its expected plan offer"
        );

        let non_embedding_terminal = SonioxBoundaryPipelineSnapshot {
            inference_empty: 1,
            ..entered
        };
        assert!(non_embedding_terminal.terminally_accounted());
        assert_eq!(
            super::public_boundary_probe_readiness_for_test(non_embedding_terminal, true),
            Ok(true),
            "empty inference is a closed non-embedding terminal"
        );
        let error_terminal = SonioxBoundaryPipelineSnapshot {
            inference_error: 1,
            ..entered
        };
        assert!(error_terminal.terminally_accounted());
        assert_eq!(
            super::public_boundary_probe_readiness_for_test(error_terminal, true),
            Ok(true),
            "failed inference is a closed non-embedding terminal"
        );

        let offered_and_closed = SonioxBoundaryPipelineSnapshot {
            inference_with_embeddings: 1,
            plans_offered: 1,
            plans_accepted: 1,
            plans_failed: 1,
            ..entered
        };
        assert!(offered_and_closed.terminally_accounted());
        assert_eq!(
            super::public_boundary_probe_readiness_for_test(offered_and_closed, true),
            Ok(true),
            "the expected offer and every downstream partition are closed"
        );

        let buffer = LiveTranscriptBuffer::new("public-boundary-cancel-readiness".into());
        let epoch = buffer.begin_vendor_epoch("soniox");
        assert!(buffer.activate_soniox_boundary_epoch(&epoch));
        let generation = buffer
            .active_soniox_boundary_generation(&epoch)
            .expect("active generation");
        buffer.request_soniox_boundary_stop();
        let generation_current =
            buffer.active_soniox_boundary_generation(&epoch) == Some(generation);
        assert!(!generation_current, "the real generation must be retired");
        assert_eq!(
            super::public_boundary_probe_readiness_for_test(
                post_inference_pre_offer,
                generation_current,
            ),
            Err("public boundary generation cancelled before pipeline completion")
        );
        buffer.finish_soniox_boundary_stop();
    }

    #[test]
    fn public_boundary_wait_backoff_bounds_stalled_samples_and_observes_prompt_readiness() {
        let stalled = Arc::new(LiveTranscriptBuffer::new(
            "public-boundary-stalled-wait".into(),
        ));
        let stalled_epoch = stalled.begin_vendor_epoch("soniox");
        assert!(stalled.activate_soniox_boundary_epoch(&stalled_epoch));
        let stalled_generation = stalled
            .active_soniox_boundary_generation(&stalled_epoch)
            .expect("active stalled generation");
        let stalled_before = stalled.soniox_boundary_pipeline_snapshot_for_test();
        let stalled_started = Instant::now();
        let (stalled_result, stalled_samples) =
            super::wait_for_public_boundary_pipeline_with_policy_for_test(
                &stalled,
                &stalled_epoch,
                stalled_generation,
                stalled_before,
                Duration::from_millis(25),
                Duration::from_millis(5),
            );
        let stalled_elapsed = stalled_started.elapsed();
        assert_eq!(
            stalled_result,
            Err("public boundary pipeline did not reach probe readiness")
        );
        assert!(
            stalled_samples <= 8,
            "stalled readiness exceeded its bounded samples/lock attempts"
        );
        assert!(
            stalled_elapsed >= Duration::from_millis(20),
            "stalled readiness returned without finite backoff"
        );
        stalled.request_soniox_boundary_stop();
        stalled.finish_soniox_boundary_stop();

        let ready = Arc::new(LiveTranscriptBuffer::new(
            "public-boundary-prompt-wait".into(),
        ));
        let ready_epoch = ready.begin_vendor_epoch("soniox");
        assert!(ready.activate_soniox_boundary_epoch(&ready_epoch));
        let ready_generation = ready
            .active_soniox_boundary_generation(&ready_epoch)
            .expect("active prompt generation");
        let ready_before = ready.soniox_boundary_pipeline_snapshot_for_test();
        let producer_buffer = Arc::clone(&ready);
        let producer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            for counter in [
                SonioxBoundaryPipelineCounter::Admitted,
                SonioxBoundaryPipelineCounter::QueueOffered,
                SonioxBoundaryPipelineCounter::QueueAccepted,
                SonioxBoundaryPipelineCounter::JobsConsumedCurrent,
                SonioxBoundaryPipelineCounter::InferenceEntered,
                SonioxBoundaryPipelineCounter::InferenceEmpty,
            ] {
                producer_buffer.record_soniox_boundary_pipeline(counter, 1);
            }
        });
        let ready_started = Instant::now();
        let (ready_result, ready_samples) =
            super::wait_for_public_boundary_pipeline_with_policy_for_test(
                &ready,
                &ready_epoch,
                ready_generation,
                ready_before,
                Duration::from_millis(250),
                Duration::from_millis(5),
            );
        let ready_elapsed = ready_started.elapsed();
        producer.join().expect("publish prompt terminal counters");
        assert_eq!(
            ready_result
                .expect("prompt terminal snapshot")
                .inference_empty,
            1
        );
        assert!(
            ready_samples <= 40,
            "prompt readiness exceeded its bounded samples/lock attempts"
        );
        assert!(
            ready_elapsed < Duration::from_millis(200),
            "prompt terminal readiness was not observed within the finite backoff budget"
        );
        ready.request_soniox_boundary_stop();
        ready.finish_soniox_boundary_stop();
    }

    #[test]
    fn planning_barrier_installations_keep_scoped_exclusive_ownership() {
        let first = super::install_boundary_planning_test_barrier(
            "barrier-owner-first",
            super::BoundaryPlanningPause::AfterEngineProjection,
        );
        let (started_tx, started_rx) = mpsc::channel();
        let (installed_tx, installed_rx) = mpsc::channel();
        let second = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            let owned = super::install_boundary_planning_test_barrier(
                "barrier-owner-second",
                super::BoundaryPlanningPause::AfterEngineProjection,
            );
            installed_tx.send(()).unwrap();
            drop(owned);
        });
        started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(
            matches!(
                installed_rx.recv_timeout(Duration::from_millis(50)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ),
            "a second test must not replace another test's installed pause hook"
        );
        assert!(
            matches!(first.0.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "the first test's sender must remain connected until its scoped owner releases it"
        );
        drop(first);
        installed_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("next test installs after the prior scoped owner drops");
        second.join().unwrap();
    }

    #[test]
    fn atomic_boundary_one_slot_input_and_result_are_bounded_and_generation_scoped() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("atomic-slots".into()));
        let request = super::boundary_planning_request_fixture(&buffer);
        let second = request.clone();
        let third = request.clone();
        let (entered, release, _barrier_owner) = super::install_boundary_planning_test_barrier(
            buffer.meeting_id(),
            super::BoundaryPlanningPause::AfterEngineProjection,
        );
        let (planner, result_rx) = super::spawn_boundary_planner(Arc::downgrade(&buffer));
        assert!(planner.try_submit(request));
        entered
            .recv_timeout(Duration::from_secs(2))
            .expect("claimed input paused");
        assert!(
            !planner.try_submit(second),
            "only one claimed input may exist"
        );
        release.send(()).expect("release claimed input");
        let result = result_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("one completion result");
        assert!(
            !planner.try_submit(third),
            "occupied result keeps the single planner slot claimed"
        );
        // LUM-0273: the planner publishes the result and *then* records the
        // completion, so a snapshot read at the instant the result arrives can
        // legitimately not count it yet. That is not a defect — these counters
        // are an at-rest measure, and the only production reader takes them
        // after the acoustic settlement barrier (`live_vendor_session.rs`:
        // "boundary pipeline counters apply only to settled Soniox sessions").
        // Asserting on the instant of arrival is what made this pass on an idle
        // laptop and fail under CI load. Wait for the completion to land; if it
        // never does, the assertions below still say so.
        let settle_by = Instant::now() + Duration::from_secs(2);
        let counts = loop {
            let counts = buffer.soniox_boundary_pipeline_snapshot_for_test();
            if counts.plans_completed == 1 || Instant::now() >= settle_by {
                break counts;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(counts.plans_offered, 3);
        assert_eq!(counts.plans_accepted, 1);
        assert_eq!(counts.plans_rejected, 2);
        assert_eq!(counts.plans_completed, 1);
        assert_eq!(counts.plans_failed, 0);
        planner.release_result_slot();
        buffer.request_soniox_boundary_stop();
        assert_eq!(result.job.generation, 1);
        assert!(!buffer.is_soniox_boundary_job_current(
            &result.job,
            buffer
                .turn_tap_stream_end_for_boundary_planner()
                .expect("fixture clock"),
        ));
    }

    #[test]
    fn boundary_pipeline_consumption_and_inference_outcomes_are_disjoint() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("boundary-outcomes".into()));
        record_boundary_job_consumption(&buffer, true);
        record_boundary_job_consumption(&buffer, false);

        let empty = BoundaryInputs::new();
        record_boundary_inference_outcome(&buffer, &empty, false);
        record_boundary_inference_outcome(&buffer, &empty, true);
        let with_embedding = super::boundary_planning_request_fixture(&buffer).inferred;
        record_boundary_inference_outcome(&buffer, &with_embedding, true);

        let counts = buffer.soniox_boundary_pipeline_snapshot_for_test();
        assert_eq!(counts.jobs_consumed_current, 1);
        assert_eq!(counts.jobs_consumed_stale, 1);
        assert_eq!(counts.inference_with_embeddings, 1);
        assert_eq!(counts.inference_empty, 1);
        assert_eq!(counts.inference_error, 1);
    }

    #[test]
    fn boundary_pipeline_commit_outcomes_partition_attempts_and_sum_row_swaps() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("boundary-commits".into()));
        for outcome in [
            BoundaryCommitCounterOutcome::Succeeded(3),
            BoundaryCommitCounterOutcome::StaleRetry,
            BoundaryCommitCounterOutcome::Rejected,
        ] {
            record_boundary_commit_attempt(&buffer);
            record_boundary_commit_outcome(&buffer, outcome);
        }

        let counts = buffer.soniox_boundary_pipeline_snapshot_for_test();
        assert_eq!(counts.commits_attempted, 3);
        assert_eq!(counts.commits_succeeded, 1);
        assert_eq!(counts.commit_stale_retries, 1);
        assert_eq!(counts.commits_rejected, 1);
        assert_eq!(counts.committed_row_swaps, 3);
    }

    #[test]
    fn production_boundary_helper_reservation_covers_request_retry_and_transient_peak() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("atomic-production-budget".into()));
        let (job, source) = buffer.atomic_boundary_max_planner_fixture_for_test();
        let source = source.into_iter().next().expect("maximum inference");
        let turn = SpeakerTurn {
            start: ((source.start_ms - job.start_ms) * 16) as usize,
            end: ((source.end_ms - job.start_ms) * 16) as usize,
            embed_start: ((source.start_ms - job.start_ms) * 16) as usize,
            embed_end: ((source.end_ms - job.start_ms) * 16) as usize,
            embed_crossed_speaker: false,
        };
        let mut inferred = super::BoundaryInputs::new();
        assert!(inferred.try_push(LocalBoundaryEmbedding {
            turn,
            embedding: source.embedding,
        }));
        assert!(inferred.try_push(LocalBoundaryEmbedding {
            turn,
            embedding: source.embedding,
        }));
        let request = super::BoundaryPlanningRequest {
            cancellation: buffer.boundary_plan_cancellation(job.generation),
            job,
            inferred,
            attempt: 0,
            budget: None,
            planner_byte_limit: 8 * 1024 * 1024,
        };
        let (planner, result_rx) = super::spawn_boundary_planner(Arc::downgrade(&buffer));
        assert!(planner.try_submit(request));
        let result = result_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("maximum production helper result");
        assert!(result.plan.planner_bytes <= 8 * 1024 * 1024);
        assert!(
            result.plan.planner_bytes >= result.helper_peak_live_bytes,
            "published reservation {} omitted the production helper peak {}",
            result.plan.planner_bytes,
            result.helper_peak_live_bytes,
        );
        let required = result.plan.planner_bytes;
        planner.release_result_slot();
        buffer.request_soniox_boundary_stop();

        let rejected_buffer = Arc::new(LiveTranscriptBuffer::new(
            "atomic-production-budget-rejected".into(),
        ));
        let (job, source) = rejected_buffer.atomic_boundary_max_planner_fixture_for_test();
        let source = source.into_iter().next().expect("maximum inference");
        let turn = SpeakerTurn {
            start: ((source.start_ms - job.start_ms) * 16) as usize,
            end: ((source.end_ms - job.start_ms) * 16) as usize,
            embed_start: ((source.start_ms - job.start_ms) * 16) as usize,
            embed_end: ((source.end_ms - job.start_ms) * 16) as usize,
            embed_crossed_speaker: false,
        };
        let mut inferred = super::BoundaryInputs::new();
        assert!(inferred.try_push(LocalBoundaryEmbedding {
            turn,
            embedding: source.embedding,
        }));
        assert!(inferred.try_push(LocalBoundaryEmbedding {
            turn,
            embedding: source.embedding,
        }));
        let request = super::BoundaryPlanningRequest {
            cancellation: rejected_buffer.boundary_plan_cancellation(job.generation),
            job,
            inferred,
            attempt: 0,
            budget: None,
            planner_byte_limit: required.saturating_sub(1),
        };
        let (rejected_planner, rejected_result_rx) =
            super::spawn_boundary_planner(Arc::downgrade(&rejected_buffer));
        let (accepted, allocations) =
            crate::live_transcript_buffer::boundary_commit_allocations::measure_detailed(|| {
                rejected_planner.try_submit(request)
            });
        assert!(!accepted);
        assert_eq!(allocations.allocations, 0);
        assert_eq!(allocations.deallocations, 0);
        assert_eq!(allocations.peak_live_bytes, 0);
        assert!(matches!(
            rejected_result_rx.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        assert!(!rejected_planner.is_occupied());
        rejected_buffer.request_soniox_boundary_stop();
    }

    #[test]
    fn paused_boundary_planner_releases_session_and_exits_after_teardown() {
        let mut worst_session_release = Duration::ZERO;
        let mut worst_helper_exit = Duration::ZERO;
        for stage in [
            super::BoundaryPlanningPause::AfterEngineProjection,
            super::BoundaryPlanningPause::AfterRowChunk,
            super::BoundaryPlanningPause::AfterTimelineChunk,
        ] {
            let buffer = Arc::new(LiveTranscriptBuffer::new(format!(
                "atomic-teardown-{stage:?}"
            )));
            let request = super::boundary_planning_request_fixture(&buffer);
            let disconnected_probe = request.clone();
            let weak = Arc::downgrade(&buffer);
            let (entered, release, _barrier_owner) =
                super::install_boundary_planning_test_barrier(buffer.meeting_id(), stage);
            let (planner, result_rx) = super::spawn_boundary_planner(weak.clone());
            assert!(planner.try_submit(request));
            entered
                .recv_timeout(Duration::from_secs(2))
                .expect("production planner reached the bounded pause");

            drop(buffer);
            let exit_started = Instant::now();
            while weak.strong_count() != 0 && exit_started.elapsed() <= Duration::from_millis(250) {
                std::thread::yield_now();
            }
            let released_while_paused = weak.strong_count() == 0;
            let _ = release.send(());
            while weak.strong_count() != 0 && exit_started.elapsed() <= Duration::from_millis(250) {
                std::thread::yield_now();
            }
            let session_release = exit_started.elapsed();
            worst_session_release = worst_session_release.max(session_release);
            assert_eq!(
                weak.strong_count(),
                0,
                "{stage:?} retained the session beyond the bounded planning contract"
            );
            assert!(session_release <= Duration::from_millis(250), "{stage:?}");
            assert!(
                released_while_paused,
                "{stage:?} retained a strong session Arc until the planning pause was released"
            );
            assert!(
                matches!(
                    result_rx.recv_timeout(Duration::from_millis(250)),
                    Err(mpsc::RecvTimeoutError::Disconnected)
                ),
                "{stage:?} helper must exit instead of publishing after teardown"
            );
            let helper_exit = exit_started.elapsed();
            worst_helper_exit = worst_helper_exit.max(helper_exit);
            assert!(helper_exit <= Duration::from_millis(250), "{stage:?}");
            assert!(!planner.is_occupied(), "{stage:?} left its slot claimed");
            assert!(
                !planner.try_submit(disconnected_probe),
                "{stage:?} left a detached helper input receiver alive"
            );
        }
        eprintln!(
            "AR1 teardown: max session release={}us max helper exit={}us",
            worst_session_release.as_micros(),
            worst_helper_exit.as_micros()
        );
    }

    #[test]
    fn paused_max_boundary_planner_is_cancelled_by_stop_and_reconnect_while_pause_is_held() {
        let mut all_cancelled_while_paused = true;
        for reconnect in [false, true] {
            let buffer = Arc::new(LiveTranscriptBuffer::new(format!(
                "atomic-live-cancel-{}",
                if reconnect { "reconnect" } else { "stop" }
            )));
            let request = super::boundary_planning_request_fixture(&buffer);
            let (entered, release, _barrier_owner) = super::install_boundary_planning_test_barrier(
                buffer.meeting_id(),
                super::BoundaryPlanningPause::AfterTimelineChunk,
            );
            let (planner, _result_rx) = super::spawn_boundary_planner(Arc::downgrade(&buffer));
            assert!(planner.try_submit(request));
            entered
                .recv_timeout(Duration::from_secs(2))
                .expect("production planner reached the final bounded pause");

            let cancelled_at = Instant::now();
            if reconnect {
                let epoch = buffer.begin_vendor_epoch("soniox");
                assert!(buffer.activate_soniox_boundary_epoch(&epoch));
            } else {
                buffer.request_soniox_boundary_stop();
            }
            while planner.is_occupied() && cancelled_at.elapsed() <= Duration::from_millis(250) {
                std::thread::yield_now();
            }
            let cancelled_while_paused = !planner.is_occupied();

            let _ = release.send(());
            let cleanup_deadline = Instant::now() + Duration::from_secs(2);
            while planner.is_occupied() && Instant::now() < cleanup_deadline {
                std::thread::yield_now();
            }
            if !reconnect {
                buffer.finish_soniox_boundary_stop();
            }
            eprintln!(
                "{} cancelled while paused: {cancelled_while_paused}",
                if reconnect { "reconnect" } else { "stop" }
            );
            all_cancelled_while_paused &= cancelled_while_paused;
        }
        assert!(
            all_cancelled_while_paused,
            "stop and reconnect must each cancel the in-flight planner within 250ms while its pause remains held"
        );
    }

    #[test]
    fn paused_engine_row_and_timeline_planning_do_not_delay_real_tail_or_fifo() {
        for stage in [
            super::BoundaryPlanningPause::AfterEngineProjection,
            super::BoundaryPlanningPause::AfterRowChunk,
            super::BoundaryPlanningPause::AfterTimelineChunk,
        ] {
            let observation = super::exercise_paused_planner_with_real_worker_for_test(stage);
            eprintln!(
                "{stage:?}: tail={}us fifo={}us planner_bytes={} visits={}",
                observation.tail_ack.as_micros(),
                observation.fifo_ack.as_micros(),
                observation.planner_bytes,
                observation.primitive_visits,
            );
            assert!(
                observation.tail_ack <= Duration::from_millis(250),
                "{stage:?}"
            );
            assert!(
                observation.fifo_ack <= Duration::from_millis(250),
                "{stage:?}"
            );
            assert!(observation.engine_lock_released_before_pause);
            assert!(observation.chunk_size <= 64);
            assert!(observation.planner_bytes <= 8 * 1024 * 1024);
            assert!(observation.primitive_visits <= 800_000);
        }
    }

    #[test]
    fn audio_clock_schedules_contexts_before_a_late_cross_speaker_final() {
        let mut clock = LocalContextClock::new(4_000);
        // Speechmatics can first finalize a broad 13.2 s span after a rapid
        // 8 s handoff. The outgoing speaker needs independent windows before
        // that final lands; scheduling only that final is the 16/20
        // regression. The grid carries one early seed (LUM-0192 cause 3) at
        // 2 s, then resumes the un-shifted 4 s cadence grid exactly where it
        // always ran — 2, 4, 8, 12, 16 s, not 2, 6, 10, 14, 18 s (an earlier
        // version of this clock re-seeded the whole recurrence from the 2 s
        // tick and shifted every later absolute time; see the type's doc for
        // the measured regression that caused). The steady-state gap
        // invariant itself is pinned separately by
        // `local_context_clock_keeps_every_later_gap_at_exactly_the_cadence`;
        // these two assertions carry this test's own story.
        assert_eq!(clock.due_through(3_999), vec![2_000]);
        assert_eq!(clock.due_through(13_200), vec![4_000, 8_000, 12_000]);
    }

    #[test]
    fn default_local_contexts_do_not_cross_an_eight_second_handoff() {
        // A labelled high-cardinality replay has one reader every eight
        // seconds. At the shipping 4 s cadence, the surrounding local
        // contexts must stay on their respective side of that handoff; an 8 s
        // trailing window would make the 8–12 s observation include old audio.
        assert_eq!(local_context_start_ms(4_000, 4_000), 0);
        assert_eq!(local_context_start_ms(8_000, 4_000), 4_000);
        assert_eq!(local_context_start_ms(12_000, 4_000), 8_000);
    }

    #[test]
    fn local_cadence_start_ms_tiles_the_first_on_grid_context_against_the_seeds_end() {
        // Review finding 1 on commit `530516dc`: without this, the first on-grid
        // context's window is `local_context_start_ms(4_000, 4_000) == 0`, a
        // strict superset of the seed's own `[0, 2_000)` -- re-embedding, and
        // re-teaching, the session's opening span. Tiling makes it
        // `[2_000, 4_000)` instead: the two windows abut with no overlap,
        // matching the brief's own illustrative framing
        // ([0,2), [2,4), [4,8) ...) exactly.
        assert_eq!(local_cadence_start_ms(4_000, 4_000, 2_000), 2_000);
        // Every later on-grid tick is untouched: no seed value is anywhere
        // near it, so the ordinary formula wins regardless of seed_end_ms.
        assert_eq!(local_cadence_start_ms(8_000, 4_000, 2_000), 4_000);
        assert_eq!(local_cadence_start_ms(12_000, 4_000, 2_000), 8_000);
        // No seed was ever claimed this session (the `i64::MIN` sentinel):
        // unchanged from the original stateless formula.
        assert_eq!(local_cadence_start_ms(4_000, 4_000, i64::MIN), 0);
        // The degenerate 2 s-cadence case: the seed collapses into the
        // grid's own first tick, so there is no distinct seed to tile
        // against even if the sentinel carried the cadence value itself.
        assert_eq!(local_cadence_start_ms(2_000, 2_000, 2_000), 0);
    }

    // --- LUM-0192 cause 3: time-to-first-evidence is bounded below by the
    // context cadence. These pin the earlier-first-context design: the very
    // first local context lands well before a full cadence tick, every later
    // context still lands exactly one cadence after the one before it (the
    // steady-state cadence is unchanged), and the whole sequence still tiles
    // the timeline with no gap and no overlap (the LUM-0163 guarantee).

    #[test]
    fn local_context_clock_schedules_an_early_first_context() {
        let mut clock = LocalContextClock::new(4_000);
        // Before this change the first context landed at a full cadence tick
        // (4_000ms): nothing acoustic existed for the first four seconds of
        // any recording. This is the red-proof — it fails against that
        // behaviour and passes only once the clock's first tick moves early.
        assert_eq!(
            clock.due_through(EARLY_FIRST_CONTEXT_MS),
            vec![EARLY_FIRST_CONTEXT_MS],
            "the first local context must exist at {EARLY_FIRST_CONTEXT_MS}ms, \
             not wait for a full cadence tick"
        );
    }

    #[test]
    fn local_context_clock_keeps_every_later_gap_at_exactly_the_cadence() {
        let mut clock = LocalContextClock::new(4_000);
        let due = clock.due_through(100_000);
        assert_eq!(
            due.first().copied(),
            Some(EARLY_FIRST_CONTEXT_MS),
            "the very first context must land early"
        );
        // The seed-to-first-on-grid gap is the one named exception (2 s at
        // the shipping default, pinned by
        // `local_context_clock_resumes_the_grid_phase_after_the_seed_at_the_default_cadence`);
        // every gap from the first on-grid tick onward — the steady-state
        // cadence — must stay at exactly the configured cadence.
        for pair in due[1..].windows(2) {
            assert_eq!(
                pair[1] - pair[0],
                4_000,
                "every gap between on-grid contexts must stay at exactly the \
                 configured cadence — the steady-state cadence must not change: {due:?}"
            );
        }
    }

    #[test]
    fn local_context_clock_contexts_tile_the_timeline_without_gap_or_overlap() {
        // LUM-0163: no two scheduled contexts may cover overlapping audio,
        // and none may leave a hole either. This test is about the pure
        // clock/timing layer: `LocalContextClock`'s due sequence, and
        // `local_context_start_ms` alone (a context's start from its own end
        // and the cadence, never from the previous context's end). Taken
        // together they say the seed's window (`[0, 2_000)`) and the first
        // on-grid context's window (`[0, 4_000)`) BOTH start at session
        // start -- a nested prefix, not a tiled continuation. The worker's
        // real dispatch does not hit this: it calls `local_cadence_start_ms`
        // instead, which starts the first on-grid context at the seed's own
        // end so the two tile (review finding 1 on commit `530516dc`; see
        // `local_cadence_start_ms_tiles_the_first_on_grid_context_against_the_seeds_end`).
        // Every context from the first on-grid tick onward tiles exactly as
        // it always did regardless of which start function is used: walking
        // `local_context_start_ms` across that half of the sequence proves
        // each one starts exactly where the one before it ended.
        let mut clock = LocalContextClock::new(4_000);
        let due = clock.due_through(30_000);
        assert_eq!(due[0], EARLY_FIRST_CONTEXT_MS);
        assert_eq!(due[1], 4_000);
        assert_eq!(
            local_context_start_ms(due[0], 4_000),
            0,
            "the seed's own window starts at session start"
        );
        assert_eq!(
            local_context_start_ms(due[1], 4_000),
            0,
            "local_context_start_ms alone would ALSO start the first on-grid \
             window at session start -- the nested shape local_cadence_start_ms \
             avoids in the real dispatch"
        );
        let mut previous_end_ms = due[1];
        for &end_ms in &due[2..] {
            let start_ms = local_context_start_ms(end_ms, 4_000);
            assert_eq!(
                start_ms, previous_end_ms,
                "context ending at {end_ms}ms must start exactly where the \
                 previous on-grid context ended, with no gap and no overlap"
            );
            previous_end_ms = end_ms;
        }
    }

    #[test]
    fn local_context_clock_resumes_the_grid_phase_after_the_seed_at_the_default_cadence() {
        // The direct red-proof for the phase-shift fix: at the shipping 4 s
        // cadence the schedule must read 2, 4, 8, 12 s — the seed, then the
        // UN-SHIFTED grid — not 2, 6, 10, 14 s (re-seeding the recurrence
        // from the 2 s tick, which is what this clock did before this fix and
        // is what caused the measured promotion regression the type's doc
        // describes).
        let mut clock = LocalContextClock::new(4_000);
        assert_eq!(clock.due_through(12_000), vec![2_000, 4_000, 8_000, 12_000]);
    }

    #[test]
    fn local_context_clock_resumes_the_grid_phase_after_the_seed_at_the_maximum_cadence() {
        // Same property at the operator's maximum configured cadence (8 s):
        // 2, 8, 16 s, not 2, 10, 18 s.
        let mut clock = LocalContextClock::new(8_000);
        assert_eq!(clock.due_through(16_000), vec![2_000, 8_000, 16_000]);
    }

    #[test]
    fn local_context_clock_first_context_never_exceeds_the_configured_cadence() {
        // At the operator's minimum configured cadence (2 s), there is
        // nothing earlier to give: the early-first-context design must
        // degenerate to exactly today's un-shifted behaviour rather than
        // invent a context shorter than the product already accepts.
        let mut clock = LocalContextClock::new(2_000);
        assert_eq!(clock.due_through(2_000), vec![2_000]);
        assert_eq!(clock.due_through(6_000), vec![4_000, 6_000]);
    }

    #[test]
    fn local_context_clock_adds_at_most_one_extra_context_per_session() {
        // Risk register: the early first context must cost at most one extra
        // context total, never a change to the cadence itself. Compare the
        // new schedule's length against the un-shifted grid's length
        // (`session_ms / advance_ms`, integer floor) across a wide range of
        // session lengths — the difference must always be 0 or 1, never more.
        const ADVANCE_MS: i64 = 4_000;
        let mut session_ms = 0i64;
        while session_ms <= 10 * 60 * 1_000 {
            let old_count = session_ms / ADVANCE_MS;
            let new_count = LocalContextClock::new(ADVANCE_MS)
                .due_through(session_ms)
                .len() as i64;
            let extra = new_count - old_count;
            assert!(
                (0..=1).contains(&extra),
                "session_ms={session_ms}: old grid scheduled {old_count}, \
                 early-first grid scheduled {new_count} — expected at most one extra context, \
                 never fewer"
            );
            session_ms += 137;
        }
    }

    #[test]
    fn seed_and_first_on_grid_context_do_not_double_teach_a_voice_heard_only_in_the_seed() {
        // Review finding 1 on commit `530516dc`: before the tiling fix, the seed's
        // window `[0, 2_000)` is a strict subset of the un-tiled first
        // on-grid window `[0, 4_000)`, so a voice heard only inside
        // `[0, 2_000)` would be embedded AND TAUGHT by both contexts --
        // reaching `gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY` (2) from
        // one uninterrupted stretch of speech, exactly the "opening 2 s
        // mints a phantom cluster" risk this clock's own doc names. Drives
        // the REAL clock and claim path (`LocalContextClock`,
        // `LiveTranscriptBuffer::enqueue_local_context_at` /
        // `claim_local_context_end`), so `local_context_seed_end_ms` is set
        // (or not) exactly as a live session would set it. `CapturedJobs`
        // (`test_job_channel`) is a capture-only stub with no worker thread
        // behind it and never runs the real dispatch code, so it cannot
        // report the real `TurnJob.start_ms` for a `LocalCadence` job; this
        // test re-derives each job's start the same way the real dispatch
        // does -- `local_cadence_start_ms(job.end_ms, cadence, seed_end_ms)`,
        // the exact function and the exact buffer-observed `seed_end_ms` the
        // worker itself would use -- rather than trusting the stub's field.
        // Stands in for a real embedder the same way this module's other
        // cluster-facing tests already do (a fixed vector through
        // `assign_turn_acoustically`), since a real embedder given
        // near-identical audio would return a near-identical vector anyway --
        // what is under test here is how many TIMES the schedule offers that
        // vector to the cluster, not what the vector is.
        let buffer = LiveTranscriptBuffer::new("m-seed-tiling".into());
        buffer.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 30));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let (sender, scheduled) = test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        buffer.activate_audio_clock_contexts();

        tap.push(&vec![0; 5_000]);
        let mut clock = LocalContextClock::new(4_000);
        pump_local_context_clock_once(&buffer, &mut clock, tap.stream_end_ms());
        let jobs = scheduled.drain();
        assert!(
            jobs.len() >= 2,
            "the fixture must schedule at least the seed and the first on-grid tick"
        );

        const VOICE_SPEECH_END_MS: i64 = EARLY_FIRST_CONTEXT_MS; // the voice speaks only in [0, 2_000)
        let voice = [1.0_f32, 0.0, 0.0, 0.0];
        let mut cluster_id: Option<String> = None;
        for job in &jobs {
            let start_ms = local_cadence_start_ms(
                job.end_ms,
                buffer.local_context_advance_ms(),
                buffer.local_context_seed_end_ms(),
            );
            if start_ms >= VOICE_SPEECH_END_MS {
                continue; // this context's window never touches the voice's speech
            }
            let id = buffer
                .assign_turn_acoustically(&voice)
                .expect("a real voice signal must assign to a cluster");
            if let Some(existing) = &cluster_id {
                assert_eq!(
                    &id, existing,
                    "the same voice must fold into the same cluster, not a new one"
                );
            }
            cluster_id = Some(id);
        }
        let cluster_id = cluster_id.expect("the seed's own window must produce a cluster");
        assert_eq!(
            buffer.embedding_count_for_cluster(&cluster_id),
            1,
            "a voice heard only inside the seed's own [0, 2_000) window must be \
             taught once, not twice, by the seed and the first on-grid context \
             together"
        );
    }

    #[test]
    fn early_first_context_is_accepted_by_the_live_claim_and_does_not_disturb_the_next_tick() {
        // Composes the clock with the real claim/dedup path this scheduler
        // must not fight (`LiveTranscriptBuffer::enqueue_local_context_at` /
        // `claim_local_context_end`, LUM-0163's anti-duplication guarantee,
        // owned by another file and not modified here). If the early first
        // context were rejected as "too soon", or the seed-to-first-on-grid
        // catch-up it requires (2 s → 4 s, a gap narrower than the 4 s
        // cadence) were refused as "too soon" and left a permanent hole, or
        // any later tick phase-shifted off the un-shifted grid, this would
        // fail.
        let buffer = LiveTranscriptBuffer::new("m-early-first-context".into());
        buffer.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 30));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let (sender, scheduled) = test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        buffer.activate_audio_clock_contexts();

        tap.push(&vec![0; 8_000]);
        let mut clock = LocalContextClock::new(4_000);
        pump_local_context_clock_once(&buffer, &mut clock, tap.stream_end_ms());

        let ends: Vec<i64> = scheduled
            .drain()
            .into_iter()
            .map(|job| job.end_ms)
            .collect();
        assert_eq!(
            ends,
            vec![2_000, 4_000, 8_000],
            "the early first context must be claimed, the seed-to-first-on-grid \
             catch-up must be accepted rather than rejected as a duplicate or \
             leaving a permanent hole, and every following tick must stay on the \
             un-shifted grid"
        );
    }

    #[test]
    fn final_drain_barrier_waits_for_preceding_jobs() {
        let (tx, rx) = mpsc::sync_channel(4);
        let (priority_tx, _priority_rx) = mpsc::sync_channel(1);
        let (boundary_tx, _boundary_rx) = mpsc::sync_channel(4);
        let sender = EmbeddingJobSender {
            tx,
            priority_tx,
            boundary_tx,
        };
        let processed = Arc::new(Mutex::new(Vec::new()));
        let processed_in_worker = Arc::clone(&processed);
        let worker = std::thread::spawn(move || {
            while let Ok(message) = rx.recv() {
                match message {
                    EmbeddingWorkerMessage::Job(job) => {
                        processed_in_worker.lock().unwrap().push(job.segment_id);
                    }
                    EmbeddingWorkerMessage::LocalCadence { .. }
                    | EmbeddingWorkerMessage::FinalizePendingSightings => {}
                    EmbeddingWorkerMessage::Drain(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });

        sender.enqueue(TurnJob {
            label: String::new(),
            segment_id: "first".into(),
            start_ms: 0,
            end_ms: 1_000,
        });
        sender.enqueue(TurnJob {
            label: String::new(),
            segment_id: "second".into(),
            start_ms: 1_000,
            end_ms: 2_000,
        });

        assert!(sender.drain(Duration::from_secs(1)));
        assert_eq!(processed.lock().unwrap().as_slice(), ["first", "second"]);
        drop(sender);
        worker.join().unwrap();
    }

    #[test]
    fn final_tail_priority_preempts_backlogged_regular_contexts() {
        let (tx, rx) = mpsc::sync_channel(4);
        let (priority_tx, priority_rx) = mpsc::sync_channel(1);
        let (_boundary_tx, boundary_rx) = mpsc::sync_channel(4);
        tx.send(EmbeddingWorkerMessage::Job(TurnJob {
            label: String::new(),
            segment_id: "historical".into(),
            start_ms: 0,
            end_ms: 8_000,
        }))
        .unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        priority_tx
            .send(PriorityEmbeddingWorkerMessage::Tail(
                AcousticJob::VendorTurn(TurnJob {
                    label: String::new(),
                    segment_id: "tail".into(),
                    start_ms: 152_000,
                    end_ms: 160_000,
                }),
                done_tx,
            ))
            .unwrap();

        let worker = std::thread::spawn(move || {
            let mut processed = Vec::new();
            match receive_next_work(&rx, &priority_rx, &boundary_rx).expect("priority tail") {
                WorkerInput::Priority(PriorityEmbeddingWorkerMessage::Tail(job, done)) => {
                    let AcousticJob::VendorTurn(job) = job else {
                        panic!("expected vendor tail")
                    };
                    processed.push(job.segment_id);
                    let _ = done.send(());
                }
                WorkerInput::Normal(_)
                | WorkerInput::Boundary(_)
                | WorkerInput::BoundaryPlan(_) => {
                    panic!("tail must preempt regular backlog")
                }
            }
            match rx.recv().expect("regular context") {
                EmbeddingWorkerMessage::Job(job) => processed.push(job.segment_id),
                EmbeddingWorkerMessage::LocalCadence { .. }
                | EmbeddingWorkerMessage::Drain(_)
                | EmbeddingWorkerMessage::FinalizePendingSightings => {
                    panic!("unexpected message")
                }
            }
            processed
        });

        assert!(done_rx.recv_timeout(Duration::from_secs(1)).is_ok());
        assert_eq!(worker.join().unwrap(), ["tail", "historical"]);
    }

    #[test]
    fn stream_lag_starts_unmeasured_then_tracks_max() {
        let st = AcousticEngineStatus::default();
        let snap = st.snapshot(0);
        assert_eq!(snap.last_stream_lag_ms, -1, "no final measured yet");
        assert_eq!(snap.max_stream_lag_ms, -1);

        // Healthy direct-path final: tap 1200ms, vendor final ended at 1000ms.
        st.record_stream_lag(1200, 1000);
        let snap = st.snapshot(0);
        assert_eq!(snap.last_stream_lag_ms, 200);
        assert_eq!(snap.max_stream_lag_ms, 200);

        // A relay spike: tap has streamed to 9500ms, vendor final only at 1000ms
        // — 8.5s behind (the owner's 8-9s Soniox lag). Max latches the spike.
        st.record_stream_lag(9500, 1000);
        let snap = st.snapshot(0);
        assert_eq!(snap.last_stream_lag_ms, 8500);
        assert_eq!(snap.max_stream_lag_ms, 8500);

        // Recovery lowers `last` but `max` stays latched (spike is remembered).
        st.record_stream_lag(1300, 1100);
        let snap = st.snapshot(0);
        assert_eq!(snap.last_stream_lag_ms, 200);
        assert_eq!(snap.max_stream_lag_ms, 8500);

        // A final momentarily ahead of the tap (skew) clamps to 0, never negative.
        st.record_stream_lag(1000, 1400);
        assert_eq!(st.snapshot(0).last_stream_lag_ms, 0);
    }

    #[test]
    fn arrival_lag_starts_unmeasured_then_tracks_tap_minus_vendor_end() {
        let st = AcousticEngineStatus::default();
        let snap = st.snapshot(0);
        assert_eq!(snap.last_arrival_lag_ms, -1, "no final committed yet");
        assert_eq!(snap.max_arrival_lag_ms, -1);

        // Commit-time stream position is 10_500ms; vendor finalized through
        // 10_000ms, so the final arrived 500ms behind live.
        assert_eq!(st.record_arrival_lag(10_500, 10_000), 500);
        let snap = st.snapshot(0);
        assert_eq!(snap.last_arrival_lag_ms, 500);
        assert_eq!(snap.max_arrival_lag_ms, 500);
    }

    #[test]
    fn arrival_lag_tracks_a_growing_vendor_finalization_deficit() {
        // Reconstruct a synthetic lag trace: the audio clock advances faster
        // than vendor-final timestamps, so the deficit climbs then plateaus.
        let st = AcousticEngineStatus::default();
        assert_eq!(st.record_arrival_lag(1_000, 800), 200);
        assert_eq!(st.record_arrival_lag(20_000, 16_000), 4_000);
        // tap 60_000ms, final end 18_000ms → 42_000ms plateau.
        assert_eq!(st.record_arrival_lag(60_000, 18_000), 42_000);
        let snap = st.snapshot(0);
        assert_eq!(snap.last_arrival_lag_ms, 42_000);
        assert_eq!(snap.max_arrival_lag_ms, 42_000);
        // Recovery: vendor catches up. `last` drops, `max` latches the peak.
        assert_eq!(st.record_arrival_lag(61_000, 60_700), 300);
        let snap = st.snapshot(0);
        assert_eq!(snap.last_arrival_lag_ms, 300);
        assert_eq!(snap.max_arrival_lag_ms, 42_000);
    }

    #[test]
    fn arrival_lag_clamps_final_ahead_of_tap_to_zero() {
        let st = AcousticEngineStatus::default();
        assert_eq!(st.record_arrival_lag(5_000, 3_000), 2_000);
        assert_eq!(st.record_arrival_lag(8_000, 8_500), 0);
        let snap = st.snapshot(0);
        assert_eq!(snap.last_arrival_lag_ms, 0);
        assert_eq!(snap.max_arrival_lag_ms, 2_000);
    }

    #[test]
    fn dominant_turn_picks_longest_sub_turn() {
        // Host speaks 5 s, an interjection covers 1 s: the label must be
        // represented by the 5 s range only.
        assert_eq!(
            dominant_turn(&[turn(0, 80_000), turn(80_000, 96_000)]),
            Some(turn(0, 80_000))
        );
        assert_eq!(
            dominant_turn(&[turn(0, 16_000), turn(16_000, 96_000)]),
            Some(turn(16_000, 96_000))
        );
    }

    #[test]
    fn dominant_turn_ranks_by_owned_speech_not_the_padded_window() {
        // A 0.5 s interjection padded to the 1.2 s embedding floor must not
        // outrank — or tie with — a turn that really spoke for 1.2 s.
        let padded = SpeakerTurn {
            start: 40_000,
            end: 48_000,
            embed_start: 34_400,
            embed_end: 53_600,
            embed_crossed_speaker: false,
        };
        assert_eq!(
            dominant_turn(&[padded, turn(60_000, 79_200)]),
            Some(turn(60_000, 79_200))
        );
    }

    #[test]
    fn dominant_turn_tie_breaks_to_earlier_and_handles_empty() {
        assert_eq!(
            dominant_turn(&[turn(0, 100), turn(200, 300)]),
            Some(turn(0, 100)),
            "equal lengths keep the earlier turn"
        );
        assert_eq!(dominant_turn(&[]), None);
    }

    #[test]
    fn boundary_job_uses_its_explicit_start_not_local_cadence_start() {
        let job = AcousticJob::LocalBoundary(LocalBoundaryJob {
            boundary_epoch: 3,
            generation: 4,
            observation_sequence: 5,
            start_ms: 7_600,
            cut_ms: 9_600,
            end_ms: 11_600,
        });
        assert_eq!(job.acoustic_span(4_000, 12_000), (7_600, 11_600));
        assert_ne!(
            job.acoustic_span(4_000, 12_000).0,
            7_600_i64.saturating_sub(4_000)
        );
    }

    #[test]
    fn boundary_saturation_preserves_every_due_cadence_job_and_tail_priority() {
        let (sender, scheduled) = test_job_channel();
        for end_ms in [4_000, 8_000, 12_000] {
            sender.enqueue_local_cadence(end_ms);
        }
        for index in 0..5 {
            let accepted = sender.enqueue_boundary(LocalBoundaryJob {
                boundary_epoch: 1,
                generation: 1,
                observation_sequence: index + 1,
                start_ms: index as i64 * 4_000,
                cut_ms: index as i64 * 4_000 + 2_000,
                end_ms: index as i64 * 4_000 + 4_000,
            });
            assert_eq!(accepted, index < 4);
        }
        assert_eq!(
            scheduled
                .drain()
                .into_iter()
                .map(|job| job.end_ms)
                .collect::<Vec<_>>(),
            vec![4_000, 8_000, 12_000]
        );
        assert_eq!(scheduled.drain_boundaries().len(), 4);
    }

    #[test]
    fn boundary_worker_consumption_revalidates_ttl_after_normal_backlog() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-boundary-consume-ttl".into()));
        buffer.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 30));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let (sender, scheduled) = test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        let epoch = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&epoch);
        tap.push(&vec![0; 6_000]);
        assert!(buffer.observe_soniox_boundary(&epoch, 1, 4_000, BoundaryStability::Final,));
        let job = scheduled
            .drain_boundaries()
            .pop()
            .expect("admitted centered job");
        let (tx, rx) = mpsc::sync_channel(2);
        let (_priority_tx, priority_rx) = mpsc::sync_channel(1);
        let (boundary_tx, boundary_rx) = mpsc::sync_channel(4);
        tx.send(EmbeddingWorkerMessage::LocalCadence { end_ms: 6_000 })
            .unwrap();
        boundary_tx.send(job.clone()).unwrap();

        assert!(matches!(
            receive_next_work(&rx, &priority_rx, &boundary_rx),
            Some(WorkerInput::Normal(EmbeddingWorkerMessage::LocalCadence {
                end_ms: 6_000
            }))
        ));

        // The queued value stays in the fixed boundary lane while normal work
        // wins selection. Advancing only the drain-fed tap beyond cut + 12 s
        // must make the later consumption a no-op before PCM/native work.
        tap.push(&vec![0; 10_001]);
        let WorkerInput::Boundary(delayed) =
            receive_next_work(&rx, &priority_rx, &boundary_rx).expect("queued boundary")
        else {
            panic!("expected delayed boundary")
        };
        assert!(!buffer.is_soniox_boundary_job_current(&delayed, tap.stream_end_ms()));
    }

    #[test]
    fn boundary_old_epoch_job_cannot_apply_after_reconnect() {
        let buffer = LiveTranscriptBuffer::new("m-old-boundary-epoch".into());
        let old = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&old);
        let generation = buffer.active_soniox_boundary_generation(&old).unwrap();
        let newer = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&newer);

        let applied =
            buffer.apply_if_active_soniox_boundary_epoch(old.sequence, generation, |buf| {
                buf.record_local_speaker_segment(0, 1_000, "must-not-land".into())
            });
        assert!(applied.is_none());
        assert!(buffer.local_speaker_at(0, 1_000).is_none());
    }

    #[test]
    fn boundary_retire_between_inference_and_apply_is_zero_mutation() {
        let buffer = LiveTranscriptBuffer::new("m-retire-before-apply".into());
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&epoch);
        let generation = buffer.active_soniox_boundary_generation(&epoch).unwrap();
        let baseline_cluster = buffer
            .assign_turn_acoustically(&vec![0.03125_f32; 256])
            .expect("baseline local cluster");
        buffer.record_local_speaker_segment(2_000, 3_000, baseline_cluster.clone());
        let row = buffer
            .push_final_segment(0, 1_000, "synthetic words".into(), None, None, None)
            .0;
        let before_rows = serde_json::to_value(buffer.snapshot_segments()).unwrap();
        let before_speakers = serde_json::to_value(buffer.snapshot_speakers()).unwrap();
        let before_centroid = buffer.embedding_for_speaker(&baseline_cluster);
        let before_timeline_owner = buffer.local_speaker_at(2_000, 3_000);

        // PCM inference has completed into a value, but the socket retires
        // before the single guarded mutation batch is allowed to start.
        let inferred_embedding = vec![0.0625_f32; 256];
        buffer.retire_soniox_boundary_epoch(&epoch);
        let applied =
            buffer.apply_if_active_soniox_boundary_epoch(epoch.sequence, generation, |buf| {
                let cluster = buf.assign_turn_acoustically(&inferred_embedding).unwrap();
                buf.record_local_speaker_segment(0, 1_000, cluster.clone());
                buf.assign_segment_speaker(&row.id, &cluster, "local_boundary");
                let _ = buf.try_acoustic_recognition_for_cluster(&cluster);
                let _ = buf.consolidate_local_first_speaker_clusters();
            });
        assert!(applied.is_none());
        assert_eq!(
            serde_json::to_value(buffer.snapshot_segments()).unwrap(),
            before_rows
        );
        assert_eq!(
            serde_json::to_value(buffer.snapshot_speakers()).unwrap(),
            before_speakers
        );
        assert_eq!(
            buffer.embedding_for_speaker(&baseline_cluster),
            before_centroid
        );
        assert_eq!(buffer.local_speaker_at(2_000, 3_000), before_timeline_owner);
        assert!(buffer.local_speaker_at(0, 1_000).is_none());
    }

    #[test]
    fn boundary_job_runs_one_segmenter_and_at_most_two_embeddings() {
        let ranges = vec![
            segmented_turn(0, 10_000, 0),
            segmented_turn(10_000, 20_000, 1),
            segmented_turn(20_000, 30_000, 2),
            segmented_turn(30_000, 40_000, 3),
        ];
        let selected = select_boundary_ranges(&ranges, 20_000);
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].turn, turn(10_000, 20_000));
        assert_eq!(selected[1].turn, turn(20_000, 30_000));

        let crossing = vec![segmented_turn(5_000, 35_000, 0)];
        assert_eq!(select_boundary_ranges(&crossing, 20_000).len(), 1);
    }

    #[test]
    fn boundary_trigger_has_no_provider_identity_authority() {
        let debug = format!(
            "{:?}",
            AcousticJob::LocalBoundary(LocalBoundaryJob {
                boundary_epoch: 1,
                generation: 1,
                observation_sequence: 2,
                start_ms: 1_000,
                cut_ms: 3_000,
                end_ms: 5_000,
            })
        );
        for forbidden in [
            "speaker",
            "label",
            "profile",
            "participant",
            "confidence",
            "text",
        ] {
            assert!(!debug.to_ascii_lowercase().contains(forbidden), "{debug}");
        }
    }

    #[test]
    fn boundary_local_apply_never_reconciles_provider_fragments() {
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "m-boundary-provider-isolation".into(),
        ));
        buffer.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 30));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let (sender, scheduled) = test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        let epoch = buffer.begin_vendor_epoch("soniox");
        assert!(buffer.activate_soniox_boundary_epoch(&epoch));
        tap.push(&vec![0; 8_000]);
        assert!(buffer.observe_soniox_boundary(&epoch, 1, 4_000, BoundaryStability::Final));
        let job = scheduled
            .drain_boundaries()
            .pop()
            .expect("admitted centered boundary job");

        let basis = |index: usize| {
            let mut embedding = vec![0.0; 256];
            embedding[index] = 1.0;
            embedding
        };
        let durable_embedding = basis(0);
        let durable = buffer
            .assign_turn_acoustically(&durable_embedding)
            .expect("durable local cluster");
        assert_eq!(
            buffer.assign_turn_acoustically(&durable_embedding),
            Some(durable.clone())
        );
        for index in 0..3 {
            let start_ms = 8_000 + index * 2_200;
            let (anchor, _) = buffer.push_final_segment(
                start_ms,
                start_ms + 2_100,
                format!("provider anchor {index}"),
                None,
                None,
                Some("provider-1"),
            );
            assert!(buffer.assign_segment_speaker(&anchor.id, &durable, "local_first_window"));
        }
        let provider_owner = buffer
            .assign_turn_acoustically(&basis(1))
            .expect("provisional provider-fragment cluster");
        let fragment_start = job.start_ms + 100;
        let fragment_end = job.start_ms + 500;
        let (fragment, _) = buffer.push_final_segment(
            fragment_start,
            fragment_end,
            "provider-correlated fragment".into(),
            None,
            None,
            Some("provider-1"),
        );
        assert!(buffer.assign_segment_speaker(&fragment.id, &provider_owner, "local_first_window"));
        assert_ne!(provider_owner, durable);

        let inference_start = job.cut_ms - 500;
        let inference_end = job.cut_ms + 500;
        assert!(super::apply_local_boundary_result(
            &buffer,
            &job,
            vec![LocalBoundaryEmbedding {
                turn: SpeakerTurn {
                    start: ((inference_start - job.start_ms) * 16) as usize,
                    end: ((inference_end - job.start_ms) * 16) as usize,
                    embed_start: ((inference_start - job.start_ms) * 16) as usize,
                    embed_end: ((inference_end - job.start_ms) * 16) as usize,
                    embed_crossed_speaker: false,
                },
                embedding: crate::speaker_engine::FixedBoundaryEmbedding::from_slice(&basis(2))
                    .expect("fixed boundary embedding"),
            }],
            None,
        ));
        let unchanged = buffer
            .snapshot_segments()
            .into_iter()
            .find(|row| row.id == fragment.id)
            .expect("provider fragment remains present");
        assert_eq!(
            unchanged.speaker_id.as_deref(),
            Some(provider_owner.as_str())
        );
        assert_eq!(
            buffer.reconcile_provider_fragments_in_range(job.start_ms, job.end_ms),
            1,
            "provider reconciliation remains a separate path after local atomic apply"
        );
        let reconciled = buffer
            .snapshot_segments()
            .into_iter()
            .find(|row| row.id == fragment.id)
            .expect("reconciled provider fragment remains present");
        assert_eq!(reconciled.speaker_id.as_deref(), Some(durable.as_str()));
    }

    #[test]
    fn boundary_clock_only_advance_schedules_once_after_all_cadence_due() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-clock-boundary".into()));
        buffer.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 30));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let (sender, scheduled) = test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        buffer.activate_audio_clock_contexts();
        let epoch = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&epoch);
        tap.push(&vec![0; 5_000]);
        assert!(buffer.observe_soniox_boundary(&epoch, 1, 4_000, BoundaryStability::Final,));
        assert!(scheduled.drain_boundaries().is_empty());

        tap.push(&vec![0; 3_000]);
        let mut clock = LocalContextClock::new(4_000);
        pump_local_context_clock_once(&buffer, &mut clock, tap.stream_end_ms());
        assert_eq!(
            scheduled
                .drain()
                .into_iter()
                .map(|job| job.end_ms)
                .collect::<Vec<_>>(),
            // The clock's early first context (LUM-0192 cause 3) lands at
            // 2 s; the schedule then resumes the un-shifted 4 s grid exactly
            // where it always ran (4 s, 8 s), not re-based from the seed
            // (which would read 6 s, 10 s).
            vec![2_000, 4_000, 8_000]
        );
        assert_eq!(scheduled.drain_boundaries().len(), 1);
        pump_local_context_clock_once(&buffer, &mut clock, tap.stream_end_ms());
        assert!(scheduled.drain_boundaries().is_empty());
    }

    #[test]
    fn boundary_manual_finalize_drops_unready_right_flank_without_delaying_tail() {
        let (sender, scheduled) = test_job_channel();
        let buffer = LiveTranscriptBuffer::new("m-manual-finalize-boundary".into());
        buffer.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 30));
        buffer.attach_turn_tap(Arc::clone(&tap));
        buffer.attach_embedding_pipeline(sender);
        let epoch = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&epoch);
        tap.push(&vec![0; 5_000]);
        assert!(buffer.observe_soniox_boundary(&epoch, 1, 4_000, BoundaryStability::Final,));
        buffer.retire_soniox_boundaries_for_stop();
        assert_eq!(buffer.boundary_debug_snapshot().current_records, 0);
        assert!(scheduled.drain_boundaries().is_empty());
    }

    #[test]
    fn boundary_stop_during_native_call_runs_no_further_inference_or_apply() {
        let buffer = LiveTranscriptBuffer::new("m-stop-native-boundary".into());
        let epoch = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&epoch);
        let generation = buffer.active_soniox_boundary_generation(&epoch).unwrap();
        assert!(buffer.begin_soniox_boundary_native_call(epoch.sequence, generation));
        buffer.retire_soniox_boundaries_for_stop();
        buffer.end_soniox_boundary_native_call(epoch.sequence, generation);
        assert!(!buffer.begin_soniox_boundary_native_call(epoch.sequence, generation));
        assert!(buffer
            .apply_if_active_soniox_boundary_epoch(epoch.sequence, generation, |_| ())
            .is_none());
    }

    #[test]
    fn boundary_stop_request_bypasses_paused_planner_and_makes_tail_next() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-stop-plan-boundary".into()));
        let request = super::boundary_planning_request_fixture(&buffer);
        let boundary_epoch = request.job.boundary_epoch;
        let generation = request.job.generation;
        let (entered, release, _barrier_owner) = super::install_boundary_planning_test_barrier(
            buffer.meeting_id(),
            super::BoundaryPlanningPause::AfterEngineProjection,
        );
        let (planner, result_rx) = super::spawn_boundary_planner(Arc::downgrade(&buffer));
        assert!(planner.try_submit(request.clone()));
        entered
            .recv_timeout(Duration::from_secs(1))
            .expect("production planner paused outside the commit locks");

        let started = Instant::now();
        buffer.request_soniox_boundary_stop();
        assert!(started.elapsed() < Duration::from_millis(250));

        let (tx, rx) = mpsc::sync_channel(2);
        let (priority_tx, priority_rx) = mpsc::sync_channel(1);
        let (boundary_tx, boundary_rx) = mpsc::sync_channel(4);
        tx.send(EmbeddingWorkerMessage::LocalCadence { end_ms: 4_000 })
            .unwrap();
        boundary_tx.send(request.job).unwrap();
        let (done_tx, _done_rx) = mpsc::channel();
        priority_tx
            .send(PriorityEmbeddingWorkerMessage::Tail(
                AcousticJob::LocalCadence { end_ms: 8_000 },
                done_tx,
            ))
            .unwrap();

        assert!(!buffer.begin_soniox_boundary_native_call(boundary_epoch, generation));
        assert!(buffer
            .apply_if_active_soniox_boundary_epoch(boundary_epoch, generation, |_| ())
            .is_none());
        assert!(matches!(
            receive_next_work(&rx, &priority_rx, &boundary_rx),
            Some(WorkerInput::Priority(PriorityEmbeddingWorkerMessage::Tail(
                AcousticJob::LocalCadence { end_ms: 8_000 },
                _
            )))
        ));
        let _ = release.send(());
        let deadline = Instant::now() + Duration::from_millis(250);
        while planner.is_occupied() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(!planner.is_occupied());
        assert!(matches!(
            result_rx.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        buffer.finish_soniox_boundary_stop();
        drop(planner);
        assert!(matches!(
            result_rx.recv_timeout(Duration::from_millis(250)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn boundary_actual_drain_stop_after_apply_check_has_zero_delta_and_tail_ack() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-stop-after-apply-check".into()));
        buffer.set_local_first(true);
        let tap = Arc::new(TurnAudioTap::new(1_000, 30));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let epoch = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&epoch);
        let generation = buffer.active_soniox_boundary_generation(&epoch).unwrap();
        let row = buffer
            .push_final_segment(
                2_500,
                5_500,
                "must remain unassigned".into(),
                None,
                None,
                None,
            )
            .0;

        let (tx, rx) = mpsc::sync_channel(4);
        let (priority_tx, priority_rx) = mpsc::sync_channel(1);
        let (boundary_tx, boundary_rx) = mpsc::sync_channel(4);
        buffer.attach_embedding_pipeline(EmbeddingJobSender {
            tx,
            priority_tx,
            boundary_tx,
        });
        tap.push(&vec![0; 8_000]);
        assert!(buffer.observe_soniox_boundary(&epoch, 1, 4_000, BoundaryStability::Final,));

        let before_rows = serde_json::to_value(buffer.snapshot_segments()).unwrap();
        let before_speakers = serde_json::to_value(buffer.snapshot_speakers()).unwrap();
        let before_timeline = buffer.local_speaker_at(2_000, 6_000);
        assert!(buffer.drain_pending_negative_examples().is_empty());
        let status = buffer.acoustic_status_arc();
        let before_embedded = status.turns_embedded.load(Ordering::Relaxed);

        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        install_boundary_apply_test_barrier(entered_tx, release_rx);
        let (tail_selected_tx, tail_selected_rx) = mpsc::channel();
        let (late_native_tx, late_native_rx) = mpsc::channel();
        let worker_buffer = Arc::clone(&buffer);
        let worker_status = Arc::clone(&status);
        let worker = std::thread::spawn(move || loop {
            match receive_next_work(&rx, &priority_rx, &boundary_rx).expect("worker input") {
                WorkerInput::Boundary(job) => {
                    let inferred = vec![LocalBoundaryEmbedding {
                        turn: SpeakerTurn {
                            start: 0,
                            end: 64_000,
                            embed_start: 0,
                            embed_end: 64_000,
                            embed_crossed_speaker: false,
                        },
                        embedding: crate::speaker_engine::FixedBoundaryEmbedding::from_slice(
                            &vec![0.0625; 256],
                        )
                        .expect("fixed boundary embedding"),
                    }];
                    let _ = apply_and_publish_local_boundary_result(
                        &worker_buffer,
                        &job,
                        inferred,
                        Some(&worker_status),
                    );
                    let admitted = worker_buffer
                        .begin_soniox_boundary_native_call(job.boundary_epoch, job.generation);
                    if admitted {
                        worker_buffer
                            .end_soniox_boundary_native_call(job.boundary_epoch, job.generation);
                    }
                    late_native_tx.send(admitted).unwrap();
                }
                WorkerInput::Priority(PriorityEmbeddingWorkerMessage::Tail(job, done)) => {
                    tail_selected_tx.send(job).unwrap();
                    let _ = done.send(());
                }
                WorkerInput::Normal(EmbeddingWorkerMessage::Drain(done)) => {
                    let _ = done.send(());
                    break;
                }
                WorkerInput::Normal(EmbeddingWorkerMessage::FinalizePendingSightings) => {}
                WorkerInput::Normal(
                    EmbeddingWorkerMessage::Job(_) | EmbeddingWorkerMessage::LocalCadence { .. },
                ) => panic!("no ordinary work was queued before stop"),
                WorkerInput::BoundaryPlan(_) => panic!("no boundary plan was queued"),
            }
        });
        entered_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("actual apply reached post-check barrier");

        let draining_buffer = Arc::clone(&buffer);
        let (drained_tx, drained_rx) = mpsc::channel();
        let drain_thread = std::thread::spawn(move || {
            let complete = draining_buffer.drain_embedding_pipeline(Duration::from_secs(1));
            drained_tx.send(complete).unwrap();
        });
        let stop_deadline = Instant::now() + Duration::from_secs(1);
        while !buffer.soniox_boundary_stop_requested_for_test() {
            assert!(
                Instant::now() < stop_deadline,
                "stop request did not linearize"
            );
            std::thread::yield_now();
        }

        let released_at = Instant::now();
        release_tx.send(()).unwrap();
        assert!(drained_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("actual drain result"));
        assert!(
            released_at.elapsed() < Duration::from_millis(250),
            "without a native call in flight, post-check cancellation must release the tail promptly"
        );
        let tail = tail_selected_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("actual priority tail acknowledgement");
        assert!(matches!(tail, AcousticJob::LocalCadence { end_ms: 8_000 }));
        assert!(
            !late_native_rx
                .recv_timeout(Duration::from_secs(1))
                .expect("worker's post-stop native admission result"),
            "the actual worker must not enter a later boundary native call"
        );
        drain_thread.join().unwrap();
        worker.join().unwrap();

        assert_eq!(
            serde_json::to_value(buffer.snapshot_segments()).unwrap(),
            before_rows
        );
        assert_eq!(
            serde_json::to_value(buffer.snapshot_speakers()).unwrap(),
            before_speakers
        );
        assert_eq!(buffer.local_speaker_at(2_000, 6_000), before_timeline);
        assert!(buffer.drain_pending_negative_examples().is_empty());
        assert_eq!(
            status.turns_embedded.load(Ordering::Relaxed),
            before_embedded
        );
        assert_eq!(buffer.boundary_event_attempts_for_test(), 0);
        assert!(buffer.snapshot_segments()[0].speaker_id.is_none());
        assert_eq!(buffer.snapshot_segments()[0].id, row.id);
        assert!(!buffer.begin_soniox_boundary_native_call(epoch.sequence, generation));
    }

    fn segmented_turn(
        start: usize,
        end: usize,
        local_speaker: u8,
    ) -> crate::speaker_engine::segmentation::SegmentedTurn {
        crate::speaker_engine::segmentation::SegmentedTurn {
            turn: turn(start, end),
            origin: crate::speaker_engine::segmentation::TurnOrigin {
                window: 0,
                local_speaker,
            },
        }
    }

    fn turn(start: usize, end: usize) -> SpeakerTurn {
        SpeakerTurn {
            start,
            end,
            embed_start: start,
            embed_end: end,
            embed_crossed_speaker: false,
        }
    }
}
