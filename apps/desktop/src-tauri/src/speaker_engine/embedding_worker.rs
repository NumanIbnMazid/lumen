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

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use tauri::AppHandle;

use crate::live_transcript_buffer::LiveTranscriptBuffer;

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

/// Register the app handle for worker-side `speaker-updated` events.
pub fn register_speaker_event_emitter(app: AppHandle) {
    let _ = SPEAKER_EVENT_APP.set(app);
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

/// One committed final segment to embed.
#[derive(Debug, Clone)]
pub struct TurnJob {
    /// Vendor diarization label, or empty when the vendor gave none (the turn
    /// is then clustered acoustically and bound back by `segment_id`).
    pub label: String,
    /// The committed segment this turn belongs to (for label-less late binding).
    pub segment_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

/// A stop-time drain barrier is queued after all accepted jobs. The worker
/// acknowledges it only after it has applied the preceding acoustic evidence,
/// so persistence cannot race speaker assignment.
enum EmbeddingWorkerMessage {
    Job(TurnJob),
    Drain(mpsc::Sender<()>),
}

/// Stop-time tail work travels on a separate one-slot queue so it cannot sit
/// behind every historical rolling context. The regular queue remains FIFO for
/// the rest of the session; this only guarantees that the last spoken turn is
/// attributed before a bounded finalization timeout persists the transcript.
enum PriorityEmbeddingWorkerMessage {
    Tail(TurnJob, mpsc::Sender<()>),
}

enum WorkerInput {
    Normal(EmbeddingWorkerMessage),
    Priority(PriorityEmbeddingWorkerMessage),
}

/// Prefer a stop-time tail job at the next inference boundary, but do not spin
/// while the regular queue is empty. A short timeout makes the priority lane
/// responsive without adding a hot-path wake-up to normal captioning.
fn receive_next_work(
    rx: &Receiver<EmbeddingWorkerMessage>,
    priority_rx: &Receiver<PriorityEmbeddingWorkerMessage>,
) -> Option<WorkerInput> {
    loop {
        match priority_rx.try_recv() {
            Ok(message) => return Some(WorkerInput::Priority(message)),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
        }
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(message) => return Some(WorkerInput::Normal(message)),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return priority_rx.try_recv().ok().map(WorkerInput::Priority);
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

/// The audio-clock scheduler only enqueues at the session's configured cadence
/// (normally 4 s). Polling is deliberately lightweight: the expensive work is
/// still bounded by the worker's job queue and happens off the capture thread.
const LOCAL_CONTEXT_SCHEDULER_POLL: Duration = Duration::from_millis(50);

/// Produces evenly spaced local acoustic context endpoints from the audio
/// stream clock. Vendor finals are deliberately not part of this clock: they
/// can arrive late and span a speaker handoff.
#[derive(Debug, Clone)]
struct LocalContextClock {
    advance_ms: i64,
    next_end_ms: i64,
}

impl LocalContextClock {
    fn new(advance_ms: i64) -> Self {
        let advance_ms = advance_ms.max(1);
        Self {
            advance_ms,
            next_end_ms: advance_ms,
        }
    }

    fn due_through(&mut self, stream_end_ms: i64) -> Vec<i64> {
        let mut due = Vec::new();
        while self.next_end_ms <= stream_end_ms {
            due.push(self.next_end_ms);
            self.next_end_ms = self.next_end_ms.saturating_add(self.advance_ms);
        }
        due
    }
}

/// Handle stored on the live buffer; `try_send` so the transcript hot path
/// can never block on embedding backpressure.
#[derive(Clone)]
pub struct EmbeddingJobSender {
    tx: SyncSender<EmbeddingWorkerMessage>,
    priority_tx: SyncSender<PriorityEmbeddingWorkerMessage>,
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

    /// Process the last captured local context ahead of stale regular work.
    /// This is used only during stop/finalize, after captioning has stopped.
    /// The acknowledgement means the tail itself is applied; callers can then
    /// separately wait for the normal FIFO drain with their remaining budget.
    pub fn prioritize_tail(&self, job: TurnJob, timeout: Duration) -> bool {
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
}

#[cfg(test)]
impl CapturedJobs {
    /// Every `TurnJob` accepted so far, oldest first. Drain barriers are
    /// ignored — they are bookkeeping, not scheduled acoustic work.
    pub(crate) fn drain(&self) -> Vec<TurnJob> {
        let mut jobs = Vec::new();
        while let Ok(message) = self.rx.try_recv() {
            if let EmbeddingWorkerMessage::Job(job) = message {
                jobs.push(job);
            }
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
/// schedules 15 contexts, and 42 pre-fix — both under 64, and even a doubling of
/// the fixed count is only 30. Shrinking this channel to `JOB_QUEUE_CAP` and
/// re-running that test leaves it **green**, so the extra depth buys nothing
/// today. Saturation starts at 64 contexts = **256 s** of audio at the 4 s
/// cadence, so the depth is here for fixtures longer than that, which is the
/// realistic direction for this test to grow.
#[cfg(test)]
pub(crate) fn test_job_channel() -> (EmbeddingJobSender, CapturedJobs) {
    let (tx, rx) = std::sync::mpsc::sync_channel::<EmbeddingWorkerMessage>(JOB_QUEUE_CAP * 64);
    let (priority_tx, _priority_rx) =
        std::sync::mpsc::sync_channel::<PriorityEmbeddingWorkerMessage>(1);
    (
        EmbeddingJobSender { tx, priority_tx },
        CapturedJobs { rx, _priority_rx },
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
    let handle = EmbeddingJobSender { tx, priority_tx };
    std::thread::Builder::new()
        .name("lumen-speaker-embedder".into())
        .spawn(move || worker_loop(buffer, tap, rx, priority_rx))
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
                for context_end_ms in clock.due_through(stream_end_ms) {
                    let Some(live_buffer) = buffer.upgrade() else {
                        return;
                    };
                    let _ = live_buffer.enqueue_local_context_at(context_end_ms);
                }
                std::thread::sleep(LOCAL_CONTEXT_SCHEDULER_POLL);
            }
        })
    {
        log::warn!("[speaker-embedder] local context scheduler did not start: {e}");
    }
}

fn worker_loop(
    buffer: Weak<LiveTranscriptBuffer>,
    tap: Arc<TurnAudioTap>,
    rx: Receiver<EmbeddingWorkerMessage>,
    priority_rx: Receiver<PriorityEmbeddingWorkerMessage>,
) {
    // Liveness telemetry (LUM-0073c): grab the shared status once at start so
    // the UI can tell "acoustic engine active" from "never loaded" even when
    // model acquisition fails below and the worker exits early.
    let status = buffer.upgrade().map(|b| b.acoustic_status_arc());
    if let Some(s) = &status {
        s.worker_started.store(true, Ordering::Relaxed);
    }

    // Model acquisition happens here, off every hot path. When it fails the
    // worker exits and the session simply runs without acoustic evidence.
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

    // Speaker-aware segmentation (LUM-0068): split each vendor turn into
    // single-speaker sub-turns so every embedding is one voice (no speaker-change
    // blending — the #1 DER lever). Degrade-not-fail: if the model is
    // unavailable the worker embeds whole vendor turns exactly as before.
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

    let mut consecutive_errors = 0u32;
    while let Some(input) = receive_next_work(&rx, &priority_rx) {
        let (first, mut pending_drain_acks) = match input {
            WorkerInput::Normal(EmbeddingWorkerMessage::Job(job)) => (job, Vec::new()),
            WorkerInput::Normal(EmbeddingWorkerMessage::Drain(done)) => {
                let _ = done.send(());
                continue;
            }
            WorkerInput::Priority(PriorityEmbeddingWorkerMessage::Tail(job, done)) => {
                (job, vec![done])
            }
        };
        let Some(buf) = buffer.upgrade() else {
            // A caller may be synchronously waiting for a final tail context
            // while the session is being torn down.  Do not strand that wait
            // until its timeout when the worker can no longer make progress.
            acknowledge_pending_drains(&mut pending_drain_acks);
            break; // session torn down
        };
        // In vendor-authority mode, retaining only the freshest queued turn is
        // safe: each vendor-labelled final is self-contained and stale acoustic
        // evidence cannot change caption text. In local-first mode that policy
        // was destructive: each job represents the next point on a bounded
        // acoustic timeline, so skipping jobs creates an uncovered time range.
        // That exact gap produced the reproducible 8/20-speaker high-card
        // failure: whole speakers had no local segment and remained forever
        // "Identifying". Process every deliberately coalesced local context in
        // chronological order; the 4 s scheduler cadence bounds this work.
        let mut job = first;
        if !buf.local_first() {
            let mut skipped = 0u32;
            while let Ok(message) = rx.try_recv() {
                match message {
                    EmbeddingWorkerMessage::Job(newer) => {
                        job = newer;
                        skipped += 1;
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
        // Provider timestamps may lead the captured PCM clock by a few
        // milliseconds (VoxConverse fuzfh: 12 ms). Clamp to audio that is
        // actually present instead of rejecting the whole window at the tail.
        let acoustic_end_ms = job.end_ms.min(tap.stream_end_ms());
        let acoustic_start_ms = if buf.local_first() {
            local_context_start_ms(acoustic_end_ms, buf.local_context_advance_ms())
        } else {
            job.start_ms.min(acoustic_end_ms)
        };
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
        let mut pending_spans: Vec<(i64, i64, String)> = Vec::new();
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
                            // really this speaker's: a padded window is partly the
                            // neighbours' voices, and folding it would trade one
                            // mislabelled row for a permanently dragged centroid
                            // (LUM-0192). That is why recognition and learning are
                            // two calls here. They used to be one on the recognised
                            // side — `attribute_turn_to_known_voice` folded its own
                            // match — so an unmatched padded fragment was protected
                            // while a *matched* one, the same borrowed audio, was
                            // folded into whoever it resembled.
                            let bind = |cluster: String| {
                                // `false` means the embedding was unusable or the
                                // cluster was merged away on another thread since
                                // the group decided. Either way there is nothing to
                                // attribute, and recording a span anyway would
                                // point the timeline at a dead or unearned identity.
                                buf.attach_embedding_to_cluster(
                                    &cluster,
                                    &embedding,
                                    !turn.is_padded(),
                                )
                                .then_some(cluster)
                            };
                            match buf.attribute_turn_to_known_voice(&embedding) {
                                Some(recognised) => bind(recognised),
                                None => bind(id),
                            }
                        } else {
                            // A padded window is partly the neighbours' voices, so it
                            // may recognise someone but must not declare a new person
                            // (LUM-0192).
                            let decided = if turn.is_padded() {
                                buf.attribute_turn_to_known_voice(&embedding)
                            } else {
                                buf.assign_turn_acoustically(&embedding)
                            };
                            if let Some(id) = decided.clone() {
                                group_cluster.push((segmented.origin, id));
                            }
                            decided
                        }
                    } else {
                        buf.observe_turn_embedding_for_label(&job.label, &embedding)
                            .map(|o| {
                                if o.forked {
                                    label_forked = true;
                                }
                                o.cluster_id
                            })
                    };
                    if let Some(cluster_id) = sub_cluster {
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
                        acknowledge_pending_drains(&mut pending_drain_acks);
                        return;
                    }
                }
            }
        }

        flush_spans(&buf, &mut pending_spans);

        if !had_embedding {
            acknowledge_pending_drains(&mut pending_drain_acks);
            continue;
        }
        if let Some(s) = &status {
            s.turns_embedded.fetch_add(1, Ordering::Relaxed);
        }

        // Local-first attribution (LUM-0073a2): one rolling acoustic window may
        // resolve several earlier short finals. Re-point every overlapping row
        // and retry recognition for every local owner; provisional vendor-only
        // clusters then lose evidence and disappear from UI/final persistence.
        if buf.local_first() {
            let (local_clusters, reassigned) = buf
                .attribute_segments_to_local_speakers_in_range(acoustic_start_ms, acoustic_end_ms);
            let provider_reassigned =
                buf.reconcile_provider_fragments_in_range(acoustic_start_ms, acoustic_end_ms);
            if !local_clusters.is_empty() || provider_reassigned > 0 {
                emit_speaker_updated(&buf);
            }
            if reassigned > 0 || provider_reassigned > 0 {
                emit_speaker_heal(&buf);
            }
            for local_cluster in local_clusters {
                if let Some(rec) = buf.try_acoustic_recognition_for_cluster(&local_cluster) {
                    log::info!(
                        "[speaker-embedder] acoustically recognized '{}' (cos {:.3}, local-first)",
                        rec.name,
                        rec.cosine
                    );
                    emit_speaker_updated(&buf);
                    if rec.merged.is_some() {
                        emit_speaker_heal(&buf);
                    }
                }
            }
            if buf.consolidate_local_first_speaker_clusters() {
                emit_speaker_updated(&buf);
                emit_speaker_heal(&buf);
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
        acknowledge_pending_drains(&mut pending_drain_acks);
    }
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
fn flush_spans(buf: &Arc<LiveTranscriptBuffer>, spans: &mut Vec<(i64, i64, String)>) {
    spans.sort_by_key(|(start_ms, end_ms, _)| (*start_ms, *end_ms));
    for (start_ms, end_ms, cluster_id) in spans.drain(..) {
        buf.record_local_speaker_segment(start_ms, end_ms, cluster_id);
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

#[cfg(test)]
mod worker_tests {
    use std::{
        sync::{mpsc, Arc, Mutex},
        time::Duration,
    };

    use super::{
        dominant_turn, local_context_start_ms, receive_next_work, AcousticEngineStatus,
        EmbeddingJobSender, EmbeddingWorkerMessage, LocalContextClock,
        PriorityEmbeddingWorkerMessage, TurnJob, WorkerInput,
    };
    use crate::speaker_engine::segmentation::SpeakerTurn;

    #[test]
    fn audio_clock_schedules_contexts_before_a_late_cross_speaker_final() {
        let mut clock = LocalContextClock::new(4_000);
        // Speechmatics can first finalize a broad 13.2 s span after a rapid
        // 8 s handoff. The outgoing speaker needs independent windows at 4,
        // 8, and 12 s; scheduling only that final is the 16/20 regression.
        assert_eq!(clock.due_through(3_999), Vec::<i64>::new());
        assert_eq!(clock.due_through(13_200), vec![4_000, 8_000, 12_000]);
        assert_eq!(clock.due_through(15_999), Vec::<i64>::new());
        assert_eq!(clock.due_through(16_000), vec![16_000]);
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
    fn final_drain_barrier_waits_for_preceding_jobs() {
        let (tx, rx) = mpsc::sync_channel(4);
        let (priority_tx, _priority_rx) = mpsc::sync_channel(1);
        let sender = EmbeddingJobSender { tx, priority_tx };
        let processed = Arc::new(Mutex::new(Vec::new()));
        let processed_in_worker = Arc::clone(&processed);
        let worker = std::thread::spawn(move || {
            while let Ok(message) = rx.recv() {
                match message {
                    EmbeddingWorkerMessage::Job(job) => {
                        processed_in_worker.lock().unwrap().push(job.segment_id);
                    }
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
                TurnJob {
                    label: String::new(),
                    segment_id: "tail".into(),
                    start_ms: 152_000,
                    end_ms: 160_000,
                },
                done_tx,
            ))
            .unwrap();

        let worker = std::thread::spawn(move || {
            let mut processed = Vec::new();
            match receive_next_work(&rx, &priority_rx).expect("priority tail") {
                WorkerInput::Priority(PriorityEmbeddingWorkerMessage::Tail(job, done)) => {
                    processed.push(job.segment_id);
                    let _ = done.send(());
                }
                WorkerInput::Normal(_) => panic!("tail must preempt regular backlog"),
            }
            match rx.recv().expect("regular context") {
                EmbeddingWorkerMessage::Job(job) => processed.push(job.segment_id),
                EmbeddingWorkerMessage::Drain(_) => panic!("unexpected drain"),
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

    fn turn(start: usize, end: usize) -> SpeakerTurn {
        SpeakerTurn {
            start,
            end,
            embed_start: start,
            embed_end: end,
        }
    }
}
