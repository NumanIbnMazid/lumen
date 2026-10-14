//! Shared scaffolding for the alternate live-STT streamers (Soniox, ElevenLabs).
//! The mature Speechmatics streamer predates this and keeps its own copies; new
//! backends build on these so the audio-path constants, event shapes, and
//! backpressure math stay identical across vendors.

use std::{
    collections::VecDeque,
    io::{self, Write},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc, Arc, Condvar, Mutex, OnceLock, Weak,
    },
    time::{Duration, Instant},
};

#[cfg(test)]
use std::sync::atomic::AtomicBool;

use serde::Serialize;
use tauri::Emitter;

use crate::{audio::AudioRingBuffer, live_transcript_buffer::LiveTranscriptBuffer};

/// PCM frame size fed to every uplink. Matches the mixer tick and Speechmatics.
pub const FRAME_MS: u64 = 20;
/// Slow safety wake so backlog management + stop still run during long silences.
pub const SAFETY_WAKE_MS: u64 = 200;

/// Hard floor for the live uplink ring, in seconds of retained audio
/// (decision 0001 — "bound the live uplink ring over strict losslessness").
///
/// Chosen from a deterministic slow-consumer model:
///
/// 1. **Recovery.** At a conservative 1.16× recovery rate, a backlog of `C`
///    seconds needs
///    `C / (rate − 1)` seconds of speech to clear: C = 4 s ⇒ **25–46 s**,
///    recoverable inside a meeting. Larger queues take minutes to clear.
/// 2. **Liveness.** Soniox holds ≈4.1 s of provisional context before a stable
///    final. Capping the uplink at 4 s keeps this link at most equal to the
///    vendor's own irreducible term, so the uplink stops being the dominant
///    contributor.
///
/// It also leaves margin for ordinary connection jitter.
pub const LIVE_UPLINK_RING_CAP_SECONDS: f64 = 4.0;

/// Hard ceiling, above which retained audio is shed **regardless** of whether
/// the uplink is currently recovering.
///
/// Derived from the stop path, not from taste: `flush_and_finalize` gets a 10 s
/// flush budget before the `<fin>` barrier. A ring deeper than ~10 s of audio
/// cannot be delivered before Stop completes, so retaining it is not
/// losslessness — it is audio that will be discarded later anyway, after having
/// delayed every caption in the meantime. Shedding here is the same loss, made
/// visible and made early.
pub const LIVE_UPLINK_RING_CEILING_SECONDS: f64 = 10.0;

/// Effective bound for a session. The user setting may choose within the safe
/// transport window but cannot disable the hard ceiling.
pub fn uplink_ring_cap_seconds(max_ring_seconds: f64) -> f64 {
    if !max_ring_seconds.is_finite() {
        return LIVE_UPLINK_RING_CAP_SECONDS;
    }
    max_ring_seconds.clamp(
        LIVE_UPLINK_RING_CAP_SECONDS,
        LIVE_UPLINK_RING_CEILING_SECONDS,
    )
}

pub fn uplink_ring_ceiling_seconds(_max_ring_seconds: f64) -> f64 {
    LIVE_UPLINK_RING_CEILING_SECONDS
}

/// Persist any loss enforced by the producer-side absolute ring bound.
///
/// Sender-side checks are insufficient because a socket future may stop being
/// polled while capture continues. The ring owns the true bound; adapters call
/// this at every control-loop opportunity so the loss is typed and durable.
pub fn report_hard_limit_drops(
    ring: &AudioRingBuffer,
    live_buffer: Option<&std::sync::Arc<LiveTranscriptBuffer>>,
    native_rate: u32,
    signal: &str,
) -> usize {
    let dropped = ring.take_hard_limit_dropped_samples();
    if dropped > 0 {
        if let Some(buffer) = live_buffer {
            buffer.record_dropped_audio(
                dropped.saturating_mul(1_000) as i64 / native_rate.max(1) as i64,
                signal,
            );
        }
    }
    dropped
}

/// Close a live route's accounting on every terminal path, including a Stop
/// during connect/setup where no send loop ever had a chance to report.
pub fn report_terminal_audio_loss(
    ring: &AudioRingBuffer,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    native_rate: u32,
    hard_limit_signal: &str,
    retained_signal: &str,
) -> usize {
    let hard_dropped = report_hard_limit_drops(ring, live_buffer, native_rate, hard_limit_signal);
    let retained = ring.drain_all().len();
    if retained > 0 {
        if let Some(buffer) = live_buffer {
            buffer.record_dropped_audio(samples_to_ms(retained, native_rate), retained_signal);
        }
    }
    hard_dropped.saturating_add(retained)
}

pub fn new_pending_audio() -> Arc<AtomicUsize> {
    Arc::new(AtomicUsize::new(0))
}

pub fn note_pending_audio(pending: &AtomicUsize, samples: usize) {
    pending.fetch_add(samples, Ordering::Relaxed);
}

pub fn acknowledge_pending_audio(pending: &AtomicUsize, samples: usize) {
    let previous = pending.fetch_sub(samples, Ordering::Relaxed);
    debug_assert!(previous >= samples, "pending audio counter underflow");
}

/// Persist PCM removed from the ring but cancelled before a successful socket
/// flush. The counter is owned outside the send future, so receive-first
/// cancellation cannot erase the evidence with the future's stack frame.
pub fn record_cancelled_pending_audio(
    pending: &AtomicUsize,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    native_rate: u32,
    signal: &str,
) -> usize {
    let dropped = pending.swap(0, Ordering::Relaxed);
    if dropped > 0 {
        if let Some(buffer) = live_buffer {
            buffer.record_dropped_audio(samples_to_ms(dropped, native_rate), signal);
        }
    }
    dropped
}

/// How much of the cap to retain after shedding. Keeping a slice rather than
/// draining to zero avoids a hard discontinuity in the vendor's acoustic
/// context at the splice point.
pub const UPLINK_SHED_KEEP_FRACTION: f64 = 0.5;

/// Whether the uplink must shed now.
///
/// Deliberately **not** a flat soft cap. A transient backlog can recover when
/// the uplink runs faster than realtime; shedding that excursion would trade a
/// fixable delay for an unfixable hole.
///
/// So: above the soft cap, shed only when the backlog **cannot** clear inside
/// `UPLINK_RECOVERY_BUDGET` at the currently measured rate. Above the hard
/// ceiling, shed regardless, because past that depth the stop path cannot
/// deliver the audio anyway.
///
/// `recent_drain_rate` is `None` until the meter has a reading, in which case
/// only the ceiling applies — an unmeasured uplink is never assumed starved.
pub fn should_shed_uplink(
    queued_samples: usize,
    cap_samples: usize,
    ceiling_samples: usize,
    native_rate: u32,
    recent_drain_rate: Option<f64>,
) -> bool {
    if ceiling_samples > 0 && queued_samples > ceiling_samples {
        return true;
    }
    if cap_samples == 0 || queued_samples <= cap_samples {
        return false;
    }
    let Some(rate) = recent_drain_rate else {
        return false;
    };
    // At or below realtime the surplus is zero or negative: the backlog is
    // permanent, so retaining it only delays every later caption.
    if rate <= 1.0 {
        return true;
    }
    let backlog_secs = samples_to_ms(queued_samples, native_rate) as f64 / 1_000.0;
    backlog_secs / (rate - 1.0) > UPLINK_RECOVERY_BUDGET.as_secs_f64()
}

/// How long the user may be asked to tolerate elevated caption lag while a
/// transient backlog works itself off.
///
/// Sixty seconds is the outer recovery window used by the deterministic
/// slow-consumer model.
pub const UPLINK_RECOVERY_BUDGET: Duration = Duration::from_secs(60);

const LOSSLESS_BACKLOG_WARN_INTERVAL: Duration = Duration::from_secs(5);

/// One-shot-then-every-5-s gate for a condition that persists across a tight
/// send loop. Without it a 20 ms loop emits thousands of identical warnings and
/// buries the progress telemetry that explains the delay.
#[derive(Default)]
pub struct BacklogWarningGate {
    last_warn: Option<tokio::time::Instant>,
}

impl BacklogWarningGate {
    pub fn should_warn(&mut self, now: tokio::time::Instant) -> bool {
        let due = match self.last_warn {
            None => true,
            Some(last_warn) => {
                now.saturating_duration_since(last_warn) >= LOSSLESS_BACKLOG_WARN_INTERVAL
            }
        };
        if due {
            self.last_warn = Some(now);
        }
        due
    }

    pub fn mark_recovered(&mut self) {
        self.last_warn = None;
    }
}

/// Link-2 instrument for the LUM-0090 latency chain: how fast the uplink
/// actually hands audio to the wire, and how much of that wall time was spent
/// blocked inside `Sink::send`.
///
/// This is the measurement the ticket had been missing. `arrival lag` is taken
/// from the tap, and the tap is fed *at drain*, so it is structurally blind to
/// everything upstream of the wire. Without a drain-rate meter, a consumer that
/// runs at 0.2× realtime and a vendor that finalizes 40 s late look identical.
pub struct UplinkDrainMeter {
    started: tokio::time::Instant,
    /// **Wire clock.** Audio the socket has *accepted* — advanced only once the
    /// flush that carried it returned Ok. See `record_flush`.
    audio_ms_sent: u64,
    /// Raw PCM bytes the socket has accepted, same accounting point as above.
    bytes_written: u64,
    /// Fed into the sink but not yet confirmed by a flush. Held separately so a
    /// blocked write can never inflate the wire clock.
    audio_ms_pending: u64,
    bytes_pending: u64,
    blocked: Duration,
    last_report: tokio::time::Instant,
    last_report_audio_ms: u64,
    last_report_at: tokio::time::Instant,
    window_started: tokio::time::Instant,
    window_audio_ms: u64,
    recent_rate: Option<f64>,
    /// End of the previous send-loop iteration, for the starvation gauge below.
    last_iteration_at: tokio::time::Instant,
}

/// Rolling window over which `recent_rate` is recomputed. Short enough to react
/// to a stall within a couple of seconds, long enough not to read scheduler
/// jitter as starvation.
const DRAIN_RATE_WINDOW: Duration = Duration::from_secs(2);

/// One drain-rate reading, expressed relative to realtime.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UplinkDrainReading {
    /// Audio seconds delivered per wall second since the previous reading.
    pub interval_rate: f64,
    /// Audio seconds delivered per wall second since the stream opened.
    pub session_rate: f64,
    /// Fraction of session wall time spent awaiting the socket.
    pub blocked_fraction: f64,
    pub blocked_ms: i64,
}

impl UplinkDrainMeter {
    pub fn new() -> Self {
        let now = tokio::time::Instant::now();
        Self {
            started: now,
            audio_ms_sent: 0,
            bytes_written: 0,
            audio_ms_pending: 0,
            bytes_pending: 0,
            blocked: Duration::ZERO,
            last_report: now,
            last_report_audio_ms: 0,
            last_report_at: now,
            window_started: now,
            window_audio_ms: 0,
            recent_rate: None,
            last_iteration_at: now,
        }
    }

    /// One frame handed to the sink. Nothing is on the wire yet: `feed` only
    /// queues, so this audio is *pending* until a flush confirms it.
    pub fn record_feed(&mut self, bytes: usize, audio_ms: u64, blocked: Duration) {
        self.bytes_pending = self.bytes_pending.saturating_add(bytes as u64);
        self.audio_ms_pending = self.audio_ms_pending.saturating_add(audio_ms);
        self.blocked = self.blocked.saturating_add(blocked);
    }
    /// **The byte counter at the socket write** (LUM-0090 B3). Called only after
    /// `Sink::flush` returned `Ok`, i.e. once the bytes really are in the kernel
    /// socket buffer, so `audio_ms_sent`/`bytes_written` are a *wire* clock.
    ///
    /// This is the instrument the ticket has been missing since 2026-07-28. The
    /// tap clock (`stream_end_ms`, persisted as `sent_audio_ms`) advances when a
    /// chunk leaves the ring — before it is written — so on its own it cannot
    /// tell "the loop never read from the ring" from "the loop read from the
    /// ring and the socket refused it". The difference between the two clocks
    /// is exactly the audio taken from the ring and not delivered.
    ///
    /// A flush that never returns therefore leaves this clock *stationary*
    /// rather than optimistically advanced, which is the property that makes
    /// the persisted evidence diagnostic after the fact.
    pub fn record_flush(&mut self, blocked: Duration) {
        self.blocked = self.blocked.saturating_add(blocked);
        let audio_ms = std::mem::take(&mut self.audio_ms_pending);
        self.bytes_written = self
            .bytes_written
            .saturating_add(std::mem::take(&mut self.bytes_pending));
        self.audio_ms_sent = self.audio_ms_sent.saturating_add(audio_ms);
        self.window_audio_ms = self.window_audio_ms.saturating_add(audio_ms);
        let elapsed = self.window_started.elapsed();
        if elapsed >= DRAIN_RATE_WINDOW {
            self.recent_rate = Some(self.window_audio_ms as f64 / 1_000.0 / elapsed.as_secs_f64());
            self.window_started = tokio::time::Instant::now();
            self.window_audio_ms = 0;
        }
    }

    /// Audio seconds delivered per wall second over the last ~2 s, or `None`
    /// before the first full window. Never guessed.
    pub fn recent_rate(&self) -> Option<f64> {
        self.recent_rate
    }

    /// Close out a send-loop iteration and report the wall gap since the
    /// previous one, together with how much of that gap was spent inside the
    /// socket.
    ///
    /// This is the instrument that separates the two stall signatures the
    /// LUM-0090 evidence cannot currently distinguish. Both loops of a vendor
    /// session share one **current-thread** tokio runtime, so:
    ///
    /// * gap large, mostly `blocked` ⇒ the vendor/socket is not accepting audio;
    /// * gap large, barely `blocked` ⇒ something else on the same runtime held
    ///   it — head-of-line blocking, not backpressure. The receive loop commits
    ///   finals synchronously on this runtime, so a slow commit starves the
    ///   uplink and produces exactly the observed "wall clock advances, audio
    ///   clock does not" bursts.
    pub fn close_iteration(&mut self, blocked_this_iteration: Duration) -> IterationGap {
        let now = tokio::time::Instant::now();
        let total = now.saturating_duration_since(self.last_iteration_at);
        self.last_iteration_at = now;
        IterationGap {
            total,
            blocked: blocked_this_iteration.min(total),
        }
    }
}

/// Wall time spanned by one send-loop iteration, split by cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IterationGap {
    pub total: Duration,
    pub blocked: Duration,
}

impl IterationGap {
    /// Wall time unaccounted for by the socket — i.e. time the send loop was
    /// runnable but not running.
    pub fn starved(&self) -> Duration {
        self.total.saturating_sub(self.blocked)
    }
}

impl UplinkDrainMeter {
    pub fn blocked_ms(&self) -> i64 {
        self.blocked.as_millis().min(i64::MAX as u128) as i64
    }

    /// Wire clock: audio milliseconds the socket has accepted this stream.
    pub fn audio_ms_sent(&self) -> u64 {
        self.audio_ms_sent
    }

    /// Raw PCM bytes the socket has accepted this stream.
    pub fn bytes_written(&self) -> u64 {
        self.bytes_written
    }

    /// Audio fed to the sink but not yet confirmed by a flush. Non-zero while a
    /// write is pended; a large value beside a stationary wire clock is the
    /// signature of a peer that has stopped reading.
    pub fn audio_ms_pending(&self) -> u64 {
        self.audio_ms_pending
    }

    /// Returns a reading at most once per `interval`. Rate-limited because the
    /// caller is a hot loop.
    pub fn poll_report(&mut self, interval: Duration) -> Option<UplinkDrainReading> {
        let now = tokio::time::Instant::now();
        if now.saturating_duration_since(self.last_report) < interval {
            return None;
        }
        let interval_wall = now
            .saturating_duration_since(self.last_report_at)
            .as_secs_f64();
        let session_wall = now.saturating_duration_since(self.started).as_secs_f64();
        let interval_audio = self.audio_ms_sent.saturating_sub(self.last_report_audio_ms) as f64;
        let reading = UplinkDrainReading {
            interval_rate: if interval_wall > 0.0 {
                interval_audio / 1_000.0 / interval_wall
            } else {
                0.0
            },
            session_rate: if session_wall > 0.0 {
                self.audio_ms_sent as f64 / 1_000.0 / session_wall
            } else {
                0.0
            },
            blocked_fraction: if session_wall > 0.0 {
                (self.blocked.as_secs_f64() / session_wall).min(1.0)
            } else {
                0.0
            },
            blocked_ms: self.blocked_ms(),
        };
        self.last_report = now;
        self.last_report_at = now;
        self.last_report_audio_ms = self.audio_ms_sent;
        Some(reading)
    }
}

impl Default for UplinkDrainMeter {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert a sample count on `native_rate` into milliseconds of audio.
pub fn samples_to_ms(samples: usize, native_rate: u32) -> i64 {
    if native_rate == 0 {
        return 0;
    }
    (samples as i64).saturating_mul(1_000) / native_rate as i64
}

/// Tauri `transcript-segment` payload — identical JSON to the Speechmatics
/// streamer's so the frontend listener is reused verbatim across vendors.
#[derive(Clone, Serialize)]
pub struct SegmentEvent {
    pub id: String,
    pub meeting_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub language: String,
    pub speaker_id: Option<String>,
    pub turn_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presentation: Option<crate::db::transcript_document::TranscriptPresentationJson>,
    pub owner_id: Option<String>,
    pub owner_provenance: Option<String>,
    pub assignment_reason: Option<String>,
    pub provider_turn_token: Option<String>,
    pub local_candidate_id: Option<String>,
    pub local_candidate_result: Option<String>,
    pub server_emitted_at_ms: i64,
}

/// Tauri `transcript-partial` payload (same shape, minus the row id).
#[derive(Clone, Serialize)]
pub struct PartialEvent {
    pub meeting_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub language: String,
    pub speaker_id: Option<String>,
    pub turn_key: Option<String>,
    pub owner_id: Option<String>,
    pub owner_provenance: Option<String>,
    pub assignment_reason: Option<String>,
    pub provider_turn_token: Option<String>,
    pub local_candidate_id: Option<String>,
    pub local_candidate_result: Option<String>,
    pub server_emitted_at_ms: i64,
}

pub fn wall_clock_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Map internal mutable-owner reasons onto Unit A's bounded evidence contract.
/// Provider-specific/raw reason strings never leave the product event.
pub fn bounded_owner_provenance(speaker_id: Option<&str>, internal_reason: Option<&str>) -> String {
    let Some(_speaker_id) = speaker_id else {
        return "unresolved".to_string();
    };
    let reason = internal_reason.unwrap_or_default().to_ascii_lowercase();
    if reason.contains("manual") {
        "manual"
    } else if reason.contains("profile") || reason.contains("recogn") {
        "profile_match"
    } else if reason.contains("local") || reason.contains("acoustic") {
        "local"
    } else {
        "provider"
    }
    .to_string()
}

/// Accept a provider-native confidence value only when it is a finite
/// probability. Missing or malformed evidence stays missing: callers must
/// never turn "unavailable" into a low score.
pub fn provider_confidence(value: Option<f64>) -> Option<f64> {
    value.filter(|confidence| confidence.is_finite() && (0.0..=1.0).contains(confidence))
}

/// Mean of provider-native word confidences within one provider segment.
///
/// This is useful evidence only inside that provider/model/language cohort. It
/// is deliberately not called "accuracy" and must not be compared across
/// vendors without labelled calibration.
pub fn mean_provider_confidence(sum: f64, count: usize) -> Option<f64> {
    (count > 0).then(|| sum / count as f64)
}

/// Convert a provider-owned error discriminator into a bounded telemetry code.
/// Human-readable messages may contain request data or credentials and must
/// never be persisted in transcript metadata.
pub fn stable_stream_signal(provider: &str, raw_kind: Option<&str>) -> String {
    let candidate = raw_kind.unwrap_or("error").trim().to_ascii_lowercase();
    let kind = if !candidate.is_empty()
        && candidate.len() <= 64
        && candidate
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
    {
        candidate
    } else {
        "error".to_string()
    };
    format!("{provider}:{kind}")
}

/// Maximum queued lossless/partial jobs and aggregate serialized payload.
/// One worker may additionally be executing a job already counted here.
pub const LIVE_EVENT_JOB_CAP: usize = 256;
pub const LIVE_EVENT_BYTE_CAP: usize = 1024 * 1024;
pub const LIVE_EVENT_PAYLOAD_CAP: usize = 64 * 1024;
pub const LIVE_EVENT_SATURATION_WAIT: Duration = Duration::from_millis(250);
/// Provider-owned WebSocket JSON is rejected before parsing/copying above this
/// boundary. Transport configuration should apply the same cap where possible.
pub const MAX_INBOUND_EVENT_BYTES: usize = 256 * 1024;

type EmitJobFn = Box<dyn FnOnce() + Send + 'static>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum EmitLane {
    Partial(Option<String>),
    Lossless,
}

struct EmitJob {
    lane: EmitLane,
    bytes: usize,
    run: EmitJobFn,
}

#[derive(Default)]
struct SessionQueue {
    jobs: VecDeque<EmitJob>,
    outstanding_jobs: usize,
    outstanding_bytes: usize,
    failed_closed: bool,
    terminal_sealed: bool,
    shutdown: bool,
}

struct SessionEmitterShared {
    queue: Mutex<SessionQueue>,
    work_ready: Condvar,
    capacity_ready: Condvar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BoundaryAdvisory {
    SpeakerUpdated,
    SpeakerHeal,
}

impl BoundaryAdvisory {
    fn index(self) -> usize {
        match self {
            Self::SpeakerUpdated => 0,
            Self::SpeakerHeal => 1,
        }
    }
}

struct BoundaryAdvisoryRequest {
    kind: BoundaryAdvisory,
    generation: u64,
    buffer: Weak<LiveTranscriptBuffer>,
}

struct BoundaryAdvisoryState {
    slots: [Option<BoundaryAdvisoryRequest>; 2],
    shutdown: bool,
}

struct BoundaryAdvisoryShared {
    state: Mutex<BoundaryAdvisoryState>,
    owner: OnceLock<Weak<LiveTranscriptBuffer>>,
    ready: Condvar,
    generation: AtomicU64,
    pending_heal_generation: AtomicU64,
    /// Highest heal generation ever armed, and never cleared.
    ///
    /// `pending_heal_generation` is transient by design: the worker claims it
    /// and zeroes it. A test that polls it is not waiting for a state to
    /// arrive, it is racing to catch one before it is cleared — which is why
    /// polling faster passed and polling slower failed 5/5 (LUM-0222). This
    /// latch records that the arming happened at all, so a test can ask the
    /// question after the fact instead of mid-flight. Written once beside the
    /// arming store and read nowhere in production.
    ever_pending_heal_generation: AtomicU64,
    #[cfg(test)]
    pause: AtomicBool,
    #[cfg(test)]
    emit_failures_remaining: AtomicUsize,
    #[cfg(test)]
    emit_success: AtomicBool,
    #[cfg(test)]
    attempts: AtomicUsize,
    #[cfg(test)]
    pause_after_heal_claim: AtomicBool,
    #[cfg(test)]
    heal_claimed: AtomicBool,
    #[cfg(test)]
    pause_before_delayed_rearm_publish: AtomicBool,
    #[cfg(test)]
    delayed_rearm_publish_ready: AtomicBool,
    #[cfg(test)]
    wait_entries: AtomicUsize,
    #[cfg(test)]
    mismatched_pending_claims: AtomicUsize,
}

pub(crate) struct BoundaryAdvisorySidecar {
    shared: Arc<BoundaryAdvisoryShared>,
    worker_started: bool,
}

impl BoundaryAdvisorySidecar {
    fn new(generation: u64) -> Self {
        let shared = Arc::new(BoundaryAdvisoryShared {
            state: Mutex::new(BoundaryAdvisoryState {
                slots: std::array::from_fn(|_| None),
                shutdown: false,
            }),
            owner: OnceLock::new(),
            ready: Condvar::new(),
            generation: AtomicU64::new(generation),
            pending_heal_generation: AtomicU64::new(0),
            ever_pending_heal_generation: AtomicU64::new(0),
            #[cfg(test)]
            pause: AtomicBool::new(false),
            #[cfg(test)]
            emit_failures_remaining: AtomicUsize::new(0),
            #[cfg(test)]
            emit_success: AtomicBool::new(false),
            #[cfg(test)]
            attempts: AtomicUsize::new(0),
            #[cfg(test)]
            pause_after_heal_claim: AtomicBool::new(false),
            #[cfg(test)]
            heal_claimed: AtomicBool::new(false),
            #[cfg(test)]
            pause_before_delayed_rearm_publish: AtomicBool::new(false),
            #[cfg(test)]
            delayed_rearm_publish_ready: AtomicBool::new(false),
            #[cfg(test)]
            wait_entries: AtomicUsize::new(0),
            #[cfg(test)]
            mismatched_pending_claims: AtomicUsize::new(0),
        });
        let worker = Arc::clone(&shared);
        let worker_started = std::thread::Builder::new()
            .name("lumen-boundary-advisory".to_string())
            .spawn(move || loop {
                let request = {
                    let mut state = worker
                        .state
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    while state.slots.iter().all(Option::is_none)
                        && worker.pending_heal_generation.load(Ordering::Acquire) == 0
                        && !state.shutdown
                    {
                        #[cfg(test)]
                        worker.wait_entries.fetch_add(1, Ordering::Relaxed);
                        let (next_state, _) = worker
                            .ready
                            .wait_timeout(state, Duration::from_millis(250))
                            .unwrap_or_else(|error| error.into_inner());
                        state = next_state;
                    }
                    if state.shutdown {
                        return;
                    }
                    #[cfg(test)]
                    if worker.pause.load(Ordering::Acquire) {
                        drop(state);
                        while worker.pause.load(Ordering::Acquire) {
                            std::thread::yield_now();
                        }
                        continue;
                    }
                    if let Some(index) = state.slots.iter().position(Option::is_some) {
                        state.slots[index].take()
                    } else {
                        drop(state);
                        let generation = worker.pending_heal_generation.load(Ordering::Acquire);
                        if generation == 0 {
                            None
                        } else if worker.generation.load(Ordering::Acquire) != generation {
                            #[cfg(test)]
                            worker
                                .mismatched_pending_claims
                                .fetch_add(1, Ordering::Relaxed);
                            let _ = worker.pending_heal_generation.compare_exchange(
                                generation,
                                0,
                                Ordering::AcqRel,
                                Ordering::Acquire,
                            );
                            None
                        } else if worker
                            .pending_heal_generation
                            .compare_exchange(generation, 0, Ordering::AcqRel, Ordering::Acquire)
                            .is_err()
                        {
                            None
                        } else {
                            worker
                                .owner
                                .get()
                                .cloned()
                                .map(|buffer| BoundaryAdvisoryRequest {
                                    kind: BoundaryAdvisory::SpeakerHeal,
                                    generation,
                                    buffer,
                                })
                        }
                    }
                };
                let Some(request) = request else { continue };
                #[cfg(test)]
                if request.kind == BoundaryAdvisory::SpeakerHeal {
                    worker.heal_claimed.store(true, Ordering::Release);
                    while worker.pause_after_heal_claim.load(Ordering::Acquire) {
                        std::thread::yield_now();
                    }
                    worker.heal_claimed.store(false, Ordering::Release);
                }
                if worker.generation.load(Ordering::Acquire) != request.generation {
                    continue;
                }
                let mut emitted = false;
                for delay in [0_u64, 10, 50, 250] {
                    if worker.generation.load(Ordering::Acquire) != request.generation {
                        break;
                    }
                    if delay != 0 {
                        let guard = worker
                            .state
                            .lock()
                            .unwrap_or_else(|error| error.into_inner());
                        let (guard, _) = worker
                            .ready
                            .wait_timeout(guard, Duration::from_millis(delay))
                            .unwrap_or_else(|error| error.into_inner());
                        drop(guard);
                        if worker.generation.load(Ordering::Acquire) != request.generation {
                            break;
                        }
                    }
                    #[cfg(test)]
                    worker.attempts.fetch_add(1, Ordering::Relaxed);
                    #[cfg(test)]
                    let forced_failure = worker
                        .emit_failures_remaining
                        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |remaining| {
                            remaining.checked_sub(1)
                        })
                        .is_ok();
                    #[cfg(not(test))]
                    let forced_failure = false;
                    let Some(buffer) = request.buffer.upgrade() else {
                        break;
                    };
                    #[cfg(test)]
                    let authoritative_current = worker.emit_success.load(Ordering::Acquire)
                        || buffer.is_boundary_advisory_current(request.generation);
                    #[cfg(not(test))]
                    let authoritative_current =
                        buffer.is_boundary_advisory_current(request.generation);
                    if !authoritative_current {
                        drop(buffer);
                        break;
                    }
                    #[cfg(test)]
                    let emitted_now = worker.emit_success.load(Ordering::Acquire)
                        || crate::speaker_engine::embedding_worker::emit_boundary_advisory_now(
                            request.kind,
                            &buffer,
                        );
                    #[cfg(not(test))]
                    let emitted_now =
                        crate::speaker_engine::embedding_worker::emit_boundary_advisory_now(
                            request.kind,
                            &buffer,
                        );
                    drop(buffer);
                    if !forced_failure && emitted_now {
                        emitted = true;
                        break;
                    }
                }
                if !emitted
                    && request.kind == BoundaryAdvisory::SpeakerHeal
                    && worker.generation.load(Ordering::Acquire) == request.generation
                    && request.buffer.strong_count() > 0
                {
                    let guard = worker
                        .state
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    let (guard, _) = worker
                        .ready
                        .wait_timeout(guard, Duration::from_millis(250))
                        .unwrap_or_else(|error| error.into_inner());
                    drop(guard);
                    if worker.generation.load(Ordering::Acquire) == request.generation
                        && request.buffer.strong_count() > 0
                    {
                        #[cfg(test)]
                        {
                            worker
                                .delayed_rearm_publish_ready
                                .store(true, Ordering::Release);
                            while worker
                                .pause_before_delayed_rearm_publish
                                .load(Ordering::Acquire)
                            {
                                std::thread::yield_now();
                            }
                            worker
                                .delayed_rearm_publish_ready
                                .store(false, Ordering::Release);
                        }
                        if worker
                            .pending_heal_generation
                            .compare_exchange(
                                0,
                                request.generation,
                                Ordering::AcqRel,
                                Ordering::Acquire,
                            )
                            .is_ok()
                        {
                            if worker.generation.load(Ordering::Acquire) != request.generation {
                                let _ = worker.pending_heal_generation.compare_exchange(
                                    request.generation,
                                    0,
                                    Ordering::AcqRel,
                                    Ordering::Acquire,
                                );
                            }
                            worker.ready.notify_one();
                        }
                    }
                }
            })
            .is_ok();
        Self {
            shared,
            worker_started,
        }
    }

    pub(crate) fn try_submit(
        &self,
        kind: BoundaryAdvisory,
        generation: u64,
        buffer: Weak<LiveTranscriptBuffer>,
    ) -> bool {
        if !self.worker_started {
            return false;
        }
        let current = self.shared.generation.load(Ordering::Acquire);
        if generation != current {
            return false;
        }
        if kind == BoundaryAdvisory::SpeakerHeal {
            let _ = self.shared.owner.set(buffer);
            self.shared
                .pending_heal_generation
                .fetch_max(generation, Ordering::AcqRel);
            self.shared
                .ever_pending_heal_generation
                .fetch_max(generation, Ordering::AcqRel);
            if self.shared.generation.load(Ordering::Acquire) != generation {
                let _ = self.shared.pending_heal_generation.compare_exchange(
                    generation,
                    0,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                return false;
            }
            self.shared.ready.notify_one();
            return true;
        }
        let Ok(mut state) = self.shared.state.try_lock() else {
            return false;
        };
        let index = kind.index();
        if let Some(existing) = state.slots[index].as_mut() {
            existing.generation = generation;
            existing.buffer = buffer;
        } else {
            state.slots[index] = Some(BoundaryAdvisoryRequest {
                kind,
                generation,
                buffer,
            });
        }
        self.shared.ready.notify_one();
        true
    }

    pub(crate) fn advance_generation(&self, generation: u64) {
        self.shared
            .pending_heal_generation
            .store(0, Ordering::Release);
        self.shared.generation.store(generation, Ordering::Release);
        let Ok(mut state) = self.shared.state.try_lock() else {
            self.shared.ready.notify_all();
            return;
        };
        state.slots = std::array::from_fn(|_| None);
        self.shared.ready.notify_all();
    }

    #[cfg(test)]
    fn new_for_test(generation: u64) -> Self {
        Self::new(generation)
    }

    #[cfg(test)]
    fn worker_started_for_test(&self) -> bool {
        self.worker_started
    }

    #[cfg(test)]
    fn pause_for_test(&self) {
        self.shared.pause.store(true, Ordering::Release);
        let guard = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        drop(guard);
    }

    #[cfg(test)]
    fn release_for_test(&self) {
        self.shared.pause.store(false, Ordering::Release);
    }

    #[cfg(test)]
    fn pending_for_test(&self) -> (bool, bool) {
        let state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        (
            state.slots[0].is_some(),
            self.shared.pending_heal_generation.load(Ordering::Acquire) != 0,
        )
    }

    #[cfg(test)]
    fn fail_next_emits_for_test(&self, count: usize) {
        self.shared
            .emit_failures_remaining
            .store(count, Ordering::Release);
    }

    #[cfg(test)]
    fn force_emit_success_for_test(&self) {
        self.shared.emit_success.store(true, Ordering::Release);
    }

    #[cfg(test)]
    fn attempts_for_test(&self) -> usize {
        self.shared.attempts.load(Ordering::Acquire)
    }

    #[cfg(test)]
    fn collide_submit_for_test(
        &self,
        kind: BoundaryAdvisory,
        generation: u64,
        buffer: Weak<LiveTranscriptBuffer>,
    ) -> bool {
        let guard = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let accepted = self.try_submit(kind, generation, buffer);
        drop(guard);
        accepted
    }

    #[cfg(test)]
    fn wait_for_attempts_for_test(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.shared.attempts.load(Ordering::Acquire) < count && Instant::now() < deadline {
            std::thread::yield_now();
        }
    }

    /// Was a heal ever armed? Unlike `heal_dirty_for_test` this cannot be
    /// missed by polling too slowly, because nothing clears it.
    #[cfg(test)]
    fn heal_was_armed_for_test(&self) -> bool {
        self.shared
            .ever_pending_heal_generation
            .load(Ordering::Acquire)
            != 0
    }

    #[cfg(test)]
    fn heal_dirty_for_test(&self) -> bool {
        self.shared.pending_heal_generation.load(Ordering::Acquire) != 0
    }

    #[cfg(test)]
    fn pause_after_heal_claim_for_test(&self) {
        self.shared
            .pause_after_heal_claim
            .store(true, Ordering::Release);
    }

    #[cfg(test)]
    fn wait_for_heal_claim_for_test(&self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.shared.heal_claimed.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(self.shared.heal_claimed.load(Ordering::Acquire));
    }

    #[cfg(test)]
    fn release_after_heal_claim_for_test(&self) {
        self.shared
            .pause_after_heal_claim
            .store(false, Ordering::Release);
    }

    #[cfg(test)]
    fn pause_before_delayed_rearm_publish_for_test(&self) {
        self.shared
            .pause_before_delayed_rearm_publish
            .store(true, Ordering::Release);
    }

    #[cfg(test)]
    fn wait_for_delayed_rearm_publish_for_test(&self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self
            .shared
            .delayed_rearm_publish_ready
            .load(Ordering::Acquire)
            && Instant::now() < deadline
        {
            std::thread::yield_now();
        }
        assert!(
            self.shared
                .delayed_rearm_publish_ready
                .load(Ordering::Acquire),
            "worker did not reach delayed rearm publication"
        );
    }

    #[cfg(test)]
    fn release_delayed_rearm_publish_for_test(&self) {
        self.shared
            .pause_before_delayed_rearm_publish
            .store(false, Ordering::Release);
    }

    #[cfg(test)]
    fn wait_entries_for_test(&self) -> usize {
        self.shared.wait_entries.load(Ordering::Acquire)
    }

    #[cfg(test)]
    fn mismatched_pending_claims_for_test(&self) -> usize {
        self.shared
            .mismatched_pending_claims
            .load(Ordering::Acquire)
    }

    #[cfg(test)]
    fn pending_heal_generation_for_test(&self) -> u64 {
        self.shared.pending_heal_generation.load(Ordering::Acquire)
    }
}

impl Drop for BoundaryAdvisorySidecar {
    fn drop(&mut self) {
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        state.shutdown = true;
        self.shared.ready.notify_all();
    }
}

impl SessionEmitter {
    pub(crate) fn advance_boundary_advisory_generation(&self, generation: u64) {
        self.boundary_advisory.advance_generation(generation);
    }
}

pub(crate) fn submit_boundary_advisory(
    kind: BoundaryAdvisory,
    generation: u64,
    buffer: Weak<LiveTranscriptBuffer>,
) -> bool {
    let Some(owner) = buffer.upgrade() else {
        return false;
    };
    owner
        .ordered_emitter()
        .boundary_advisory
        .try_submit(kind, generation, Arc::downgrade(&owner))
}

/// One bounded FIFO owned by exactly one live transcript buffer/session.
///
/// Partials may coalesce inside the suffix after the most recent lossless job.
/// Finals, speaker/heal events, and barriers never coalesce or drop. When that
/// lane cannot acquire bounded capacity in time, this emitter fails closed and
/// its owning buffer records incomplete evidence.
pub(crate) struct SessionEmitter {
    shared: Arc<SessionEmitterShared>,
    worker_started: bool,
    boundary_advisory: BoundaryAdvisorySidecar,
}

impl SessionEmitter {
    pub(crate) fn new(session_label: &str) -> Self {
        let shared = Arc::new(SessionEmitterShared {
            queue: Mutex::new(SessionQueue::default()),
            work_ready: Condvar::new(),
            capacity_ready: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        let bounded_label: String = session_label
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
            .take(24)
            .collect();
        let name = if bounded_label.is_empty() {
            "lumen-live-emit".to_string()
        } else {
            format!("lumen-live-{bounded_label}")
        };
        let worker_started = std::thread::Builder::new()
            .name(name)
            .spawn(move || loop {
                let job = {
                    let mut state = worker
                        .queue
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    while state.jobs.is_empty() && !state.shutdown {
                        state = worker
                            .work_ready
                            .wait(state)
                            .unwrap_or_else(|error| error.into_inner());
                    }
                    if state.jobs.is_empty() && state.shutdown {
                        return;
                    }
                    state.jobs.pop_front()
                };
                let Some(job) = job else { continue };
                let bytes = job.bytes;
                // A panic inside Tauri delivery must close this session rather
                // than killing the sole worker and tempting an unordered thread
                // fallback. No fallback exists.
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job.run)).is_err() {
                    let mut state = worker
                        .queue
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    state.failed_closed = true;
                    state.outstanding_jobs = state.outstanding_jobs.saturating_sub(1);
                    state.outstanding_bytes = state.outstanding_bytes.saturating_sub(bytes);
                    worker.capacity_ready.notify_all();
                    continue;
                }
                let mut state = worker
                    .queue
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                state.outstanding_jobs = state.outstanding_jobs.saturating_sub(1);
                state.outstanding_bytes = state.outstanding_bytes.saturating_sub(bytes);
                worker.capacity_ready.notify_all();
            })
            .is_ok();
        if !worker_started {
            let mut state = shared
                .queue
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            state.failed_closed = true;
        }
        Self {
            shared,
            worker_started,
            boundary_advisory: BoundaryAdvisorySidecar::new(0),
        }
    }

    fn has_capacity(state: &SessionQueue, bytes: usize) -> bool {
        state.outstanding_jobs < LIVE_EVENT_JOB_CAP
            && state.outstanding_bytes.saturating_add(bytes) <= LIVE_EVENT_BYTE_CAP
    }

    fn submit_partial(&self, slot: Option<String>, job: EmitJobFn, bytes: usize) -> bool {
        if !self.worker_started || bytes > LIVE_EVENT_PAYLOAD_CAP {
            return false;
        }
        let mut state = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if state.failed_closed || state.terminal_sealed || state.shutdown {
            return false;
        }
        // Search only the partial suffix. A final/speaker/heal boundary is a
        // hard ordering fence and a newer hypothesis must never cross it.
        let mut replace_index = None;
        for (index, pending) in state.jobs.iter().enumerate().rev() {
            match &pending.lane {
                EmitLane::Partial(pending_slot) if pending_slot == &slot => {
                    replace_index = Some(index);
                    break;
                }
                EmitLane::Partial(_) => {}
                EmitLane::Lossless => break,
            }
        }
        if let Some(index) = replace_index {
            let prior_bytes = state.jobs[index].bytes;
            let next_total = state
                .outstanding_bytes
                .saturating_sub(prior_bytes)
                .saturating_add(bytes);
            if next_total > LIVE_EVENT_BYTE_CAP {
                return false;
            }
            state.outstanding_bytes = next_total;
            state.jobs[index] = EmitJob {
                lane: EmitLane::Partial(slot),
                bytes,
                run: job,
            };
            return true;
        }
        if !Self::has_capacity(&state, bytes) {
            // Partials are intentionally lossy under pressure. They cannot make
            // the lossless lane exceed either hard bound.
            return false;
        }
        state.jobs.push_back(EmitJob {
            lane: EmitLane::Partial(slot),
            bytes,
            run: job,
        });
        state.outstanding_jobs += 1;
        state.outstanding_bytes += bytes;
        self.shared.work_ready.notify_one();
        true
    }

    fn submit_lossless(&self, job: EmitJobFn, bytes: usize, timeout: Duration) -> bool {
        if !self.worker_started || bytes > LIVE_EVENT_PAYLOAD_CAP {
            self.fail_closed();
            return false;
        }
        let deadline = Instant::now() + timeout;
        let mut state = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        while !state.failed_closed
            && !state.terminal_sealed
            && !state.shutdown
            && !Self::has_capacity(&state, bytes)
        {
            let now = Instant::now();
            if now >= deadline {
                state.failed_closed = true;
                self.shared.capacity_ready.notify_all();
                return false;
            }
            let remaining = deadline.saturating_duration_since(now);
            let (next, timed) = self
                .shared
                .capacity_ready
                .wait_timeout(state, remaining)
                .unwrap_or_else(|error| error.into_inner());
            state = next;
            if timed.timed_out() && !Self::has_capacity(&state, bytes) {
                state.failed_closed = true;
                self.shared.capacity_ready.notify_all();
                return false;
            }
        }
        if state.failed_closed || state.terminal_sealed || state.shutdown {
            return false;
        }
        state.jobs.push_back(EmitJob {
            lane: EmitLane::Lossless,
            bytes,
            run: job,
        });
        state.outstanding_jobs += 1;
        state.outstanding_bytes += bytes;
        self.shared.work_ready.notify_one();
        true
    }

    /// Enqueue the unique terminal marker and atomically close admission.
    /// Waiting until after a normal drain leaves a race where another producer
    /// can append a final behind the barrier that the reader already treated
    /// as terminal.
    fn submit_terminal_lossless(&self, job: EmitJobFn, bytes: usize, timeout: Duration) -> bool {
        if !self.worker_started || bytes > LIVE_EVENT_PAYLOAD_CAP {
            self.fail_closed();
            return false;
        }
        let deadline = Instant::now() + timeout;
        let mut state = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        while !state.failed_closed
            && !state.terminal_sealed
            && !state.shutdown
            && !Self::has_capacity(&state, bytes)
        {
            let now = Instant::now();
            if now >= deadline {
                state.failed_closed = true;
                self.shared.capacity_ready.notify_all();
                return false;
            }
            let remaining = deadline.saturating_duration_since(now);
            let (next, timed) = self
                .shared
                .capacity_ready
                .wait_timeout(state, remaining)
                .unwrap_or_else(|error| error.into_inner());
            state = next;
            if timed.timed_out() && !Self::has_capacity(&state, bytes) {
                state.failed_closed = true;
                self.shared.capacity_ready.notify_all();
                return false;
            }
        }
        if state.failed_closed || state.terminal_sealed || state.shutdown {
            return false;
        }
        state.jobs.push_back(EmitJob {
            lane: EmitLane::Lossless,
            bytes,
            run: job,
        });
        state.outstanding_jobs += 1;
        state.outstanding_bytes += bytes;
        state.terminal_sealed = true;
        self.shared.work_ready.notify_one();
        true
    }

    fn wait_until_empty(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut state = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        while state.outstanding_jobs > 0 && !state.failed_closed {
            let now = Instant::now();
            if now >= deadline {
                state.failed_closed = true;
                self.shared.capacity_ready.notify_all();
                return false;
            }
            let remaining = deadline.saturating_duration_since(now);
            let (next, timed) = self
                .shared
                .capacity_ready
                .wait_timeout(state, remaining)
                .unwrap_or_else(|error| error.into_inner());
            state = next;
            if timed.timed_out() && state.outstanding_jobs > 0 {
                state.failed_closed = true;
                self.shared.capacity_ready.notify_all();
                return false;
            }
        }
        state.terminal_sealed && !state.failed_closed && state.outstanding_jobs == 0
    }

    fn terminal_sealed(&self) -> bool {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .terminal_sealed
    }

    fn fail_closed(&self) {
        let mut state = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        state.failed_closed = true;
        self.shared.capacity_ready.notify_all();
    }

    #[cfg(test)]
    fn bounds(&self) -> (usize, usize, bool) {
        let state = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        (
            state.outstanding_jobs,
            state.outstanding_bytes,
            state.failed_closed,
        )
    }

    fn drain(&self, timeout: Duration) -> bool {
        let (acknowledged, acknowledgement) = mpsc::sync_channel(1);
        if !self.submit_lossless(
            Box::new(move || {
                let _ = acknowledged.send(());
            }),
            1,
            timeout.min(LIVE_EVENT_SATURATION_WAIT),
        ) {
            return false;
        }
        acknowledgement.recv_timeout(timeout).is_ok()
    }
}

impl Drop for SessionEmitter {
    fn drop(&mut self) {
        let mut state = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        state.shutdown = true;
        self.shared.work_ready.notify_all();
        self.shared.capacity_ready.notify_all();
    }
}

struct CappedJsonWriter {
    bytes: Vec<u8>,
    cap: usize,
}

impl Write for CappedJsonWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.bytes.len().saturating_add(buf.len()) > self.cap {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "event payload exceeds cap",
            ));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn bounded_event_value<S: Serialize>(
    event: &str,
    payload: &S,
) -> Option<(serde_json::Value, usize)> {
    let mut writer = CappedJsonWriter {
        bytes: Vec::with_capacity(1024),
        cap: LIVE_EVENT_PAYLOAD_CAP,
    };
    serde_json::to_writer(&mut writer, payload).ok()?;
    let bytes = writer.bytes.len().saturating_add(event.len());
    let value = serde_json::from_slice(&writer.bytes).ok()?;
    Some((value, bytes))
}

pub fn parse_bounded_provider_json(text: &str) -> Result<serde_json::Value, &'static str> {
    if text.len() > MAX_INBOUND_EVENT_BYTES {
        return Err("provider_event_oversize");
    }
    serde_json::from_str(text).map_err(|_| "provider_event_invalid_json")
}

/// Legacy/non-session telemetry is delivered synchronously and never enters a
/// process-global queue. Ordered transcript events must use the session APIs.
pub fn emit_nonblocking<R: tauri::Runtime, S: Serialize + Clone>(
    app: &tauri::AppHandle<R>,
    event: &'static str,
    payload: S,
) {
    let _ = app.emit(event, payload);
}

pub fn emit_session_partial<R: tauri::Runtime, S: Serialize + Send + 'static>(
    app: &tauri::AppHandle<R>,
    live_buffer: &LiveTranscriptBuffer,
    event: &'static str,
    turn_key: Option<&str>,
    payload: S,
) -> bool {
    let Some((value, bytes)) = bounded_event_value(event, &payload) else {
        live_buffer.mark_stream_incomplete("ordered_partial_payload_rejected");
        return false;
    };
    let app = app.clone();
    let accepted = live_buffer.ordered_emitter().submit_partial(
        turn_key.map(str::to_string),
        Box::new(move || {
            let _ = app.emit(event, value);
        }),
        bytes,
    );
    if !accepted {
        live_buffer.mark_stream_incomplete(if live_buffer.ordered_emitter().terminal_sealed() {
            "ordered_event_after_barrier"
        } else {
            "ordered_partial_saturated"
        });
    }
    accepted
}

pub fn emit_ordered_partial<R: tauri::Runtime, S: Serialize + Send + 'static + Clone>(
    app: &tauri::AppHandle<R>,
    live_buffer: Option<&LiveTranscriptBuffer>,
    event: &'static str,
    turn_key: Option<&str>,
    payload: S,
) -> bool {
    if let Some(buffer) = live_buffer {
        emit_session_partial(app, buffer, event, turn_key, payload)
    } else {
        let _ = app.emit(event, payload);
        true
    }
}

pub fn emit_session_lossless<R: tauri::Runtime, S: Serialize + Send + 'static>(
    app: &tauri::AppHandle<R>,
    live_buffer: &LiveTranscriptBuffer,
    event: &'static str,
    payload: S,
) -> bool {
    let Some((value, bytes)) = bounded_event_value(event, &payload) else {
        live_buffer.mark_stream_incomplete("ordered_event_payload_rejected");
        live_buffer.ordered_emitter().fail_closed();
        return false;
    };
    let app = app.clone();
    let accepted = live_buffer.ordered_emitter().submit_lossless(
        Box::new(move || {
            let _ = app.emit(event, value);
        }),
        bytes,
        LIVE_EVENT_SATURATION_WAIT,
    );
    if !accepted {
        live_buffer.mark_stream_incomplete(if live_buffer.ordered_emitter().terminal_sealed() {
            "ordered_event_after_barrier"
        } else {
            "ordered_event_saturated"
        });
    }
    accepted
}

pub fn emit_ordered_lossless<R: tauri::Runtime, S: Serialize + Send + 'static + Clone>(
    app: &tauri::AppHandle<R>,
    live_buffer: Option<&LiveTranscriptBuffer>,
    event: &'static str,
    payload: S,
) -> bool {
    if let Some(buffer) = live_buffer {
        emit_session_lossless(app, buffer, event, payload)
    } else {
        let _ = app.emit(event, payload);
        true
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn drain_ordered_events(live_buffer: &LiveTranscriptBuffer, timeout: Duration) -> bool {
    live_buffer.ordered_emitter().drain(timeout)
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn emit_ordered_barrier<R: tauri::Runtime, S: Serialize + Send + 'static>(
    app: &tauri::AppHandle<R>,
    live_buffer: &LiveTranscriptBuffer,
    event: &'static str,
    payload: S,
    timeout: Duration,
) -> bool {
    let Some((value, bytes)) = bounded_event_value(event, &payload) else {
        live_buffer.mark_stream_incomplete("ordered_barrier_payload_rejected");
        live_buffer.ordered_emitter().fail_closed();
        return false;
    };
    let app = app.clone();
    if !live_buffer.ordered_emitter().submit_terminal_lossless(
        Box::new(move || {
            let _ = app.emit(event, value);
        }),
        bytes,
        timeout.min(LIVE_EVENT_SATURATION_WAIT),
    ) {
        live_buffer.mark_stream_incomplete("ordered_barrier_failed");
        return false;
    }
    let drained = live_buffer.ordered_emitter().wait_until_empty(timeout);
    if !drained {
        live_buffer.mark_stream_incomplete("ordered_barrier_failed");
    }
    drained
}

pub fn seconds_to_frames(seconds: f64) -> usize {
    ((seconds * 1000.0) / FRAME_MS as f64).ceil().max(1.0) as usize
}

pub fn duration_ms_to_frames(ms: f64) -> usize {
    (ms / FRAME_MS as f64).ceil().max(1.0) as usize
}

/// Bounded exponential backoff, capped at 8 s (matches Speechmatics).
pub fn reconnect_backoff_ms(attempt: u32) -> u64 {
    let base = 500u64;
    base.saturating_mul(1 << (attempt.saturating_sub(1)).min(4))
        .min(8_000)
}

/// True when `text` begins with a Unicode combining/dependent mark — a
/// character that can only follow a base letter and cannot start anything.
///
/// A row that begins with one is proof that text was cut between a consonant
/// and its vowel sign. The owner's report was a Bengali row reading
/// `ানেন। তবে আপনি...`, which starts with U+09BE BENGALI VOWEL SIGN AA and
/// whose `জ` was stranded on the row above (LUM-0253).
///
/// Hand-written ranges rather than a Unicode crate, deliberately. This answers
/// one narrow question — "can this character start a word?" — over the scripts
/// Lumen transcribes, and it is a guard on a cut point rather than a
/// segmentation algorithm. Being conservative is safe in exactly one direction:
/// a mark this list misses means a cut that could have been refused was
/// allowed, which is today's behaviour. A false positive would move a cut that
/// was fine, so the list contains only characters that genuinely cannot begin
/// text.
pub fn starts_with_combining_mark(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    matches!(first as u32,
        // Generic combining diacriticals, and the enclosing/supplement blocks.
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20F0 | 0xFE20..=0xFE2F
        // Hebrew points, Arabic marks and Quranic annotation.
        | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2 | 0x05C4..=0x05C5 | 0x05C7
        | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4
        | 0x06E7..=0x06E8 | 0x06EA..=0x06ED
        // Devanagari, Bengali, Gurmukhi, Gujarati, Oriya.
        | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0951..=0x0957 | 0x0962..=0x0963
        | 0x0981..=0x0983 | 0x09BC | 0x09BE..=0x09CD | 0x09D7 | 0x09E2..=0x09E3
        | 0x0A01..=0x0A03 | 0x0A3C | 0x0A3E..=0x0A4D | 0x0A81..=0x0A83 | 0x0ABC
        | 0x0ABE..=0x0ACD | 0x0B01..=0x0B03 | 0x0B3C | 0x0B3E..=0x0B4D | 0x0B56..=0x0B57
        // Tamil, Telugu, Kannada, Malayalam, Sinhala.
        | 0x0B82 | 0x0BBE..=0x0BCD | 0x0BD7 | 0x0C00..=0x0C04 | 0x0C3E..=0x0C56
        | 0x0C81..=0x0C83 | 0x0CBC | 0x0CBE..=0x0CD6 | 0x0D00..=0x0D03 | 0x0D3B..=0x0D4D
        | 0x0D57 | 0x0D81..=0x0D83 | 0x0DCA | 0x0DCF..=0x0DDF
        // Thai, Lao, Tibetan, Myanmar vowel signs and tone marks.
        | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x0EB1 | 0x0EB4..=0x0EBC
        | 0x0EC8..=0x0ECD | 0x0F71..=0x0F84 | 0x0F86..=0x0F87 | 0x102B..=0x103E
        // Hangul jamo that can only follow, and CJK/Japanese voicing marks.
        | 0x1160..=0x11FF | 0x3099..=0x309A
        // Variation selectors and zero-width joiners, which never start text.
        | 0x200D | 0xFE00..=0xFE0F
    )
}

/// A vendor refusing because its concurrency limit is reached is not a network
/// blip, and must not be retried like one.
///
/// The retry ceiling here — 40 consecutive attempts at up to 8 s — was sized for
/// "a Wi-Fi handover, a VPN reconnect or a laptop waking up". A capacity cap is
/// none of those: it will very likely still be full in five minutes, and every
/// attempt in between is another request against the limit that is already the
/// problem (LUM-0257).
///
/// Speechmatics' own guidance for its over-quota close is a client retry
/// interval of at least 5-10 seconds, which is far longer than this loop's
/// 500 ms opening step.
pub const CAPACITY_MIN_BACKOFF_MS: u64 = 10_000;

/// What kind of "no" the vendor said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveErrorClass {
    /// The vendor refused the key or the account: a wrong, expired or missing
    /// key, a key without the permission, terms not accepted, or a balance
    /// spent. Retrying cannot fix it.
    Auth,
    /// The vendor asked to wait: a full account, a rate limit, a busy vendor, or
    /// an error its reference asks a client to retry seconds later. Retrying
    /// might fix it, but only slowly, and hammering makes it worse.
    Capacity,
    /// The vendor closed a session that had run for as long as its key allows.
    /// Nothing is refused: the next connection, with a new key, does not have
    /// to wait as a full account does (LUM-0335).
    SessionEnded,
    /// Anything else: a dropped socket, a timeout, a transient server fault.
    Transient,
}

/// The text a live client makes of a vendor's error frame:
/// `<vendor> error <kind>: <the vendor's own text>`, where `<kind>` is the
/// vendor's own name for the error (Soniox `error_type`, or its `error_code`
/// when the frame has no type; ElevenLabs `message_type`; Speechmatics `type`).
/// [`classify_live_error`] reads the kind back from this shape (LUM-0338).
pub fn vendor_error_text(vendor: &str, kind: &str, text: &str) -> String {
    format!("{vendor} error {kind}: {text}")
}

/// The vendor and its own name for the error, from text made by
/// [`vendor_error_text`]. `None` for anything else.
fn vendor_error_kind(lower: &str) -> Option<(&str, &str)> {
    let (vendor, rest) = lower.split_once(" error ")?;
    if !matches!(vendor, "soniox" | "elevenlabs" | "speechmatics") {
        return None;
    }
    let (kind, _) = rest.split_once(':')?;
    let named = !kind.is_empty()
        && kind
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    named.then_some((vendor, kind))
}

/// What each vendor's own name for an error means here, from the vendors'
/// references as read on 2026-10-14 (LUM-0338): Soniox's errors reference and
/// WebSocket reference, ElevenLabs' realtime speech to text reference,
/// Speechmatics' realtime API reference. A name not listed is decided by the
/// words of the text.
fn class_of_vendor_kind(vendor: &str, kind: &str) -> Option<LiveErrorClass> {
    use LiveErrorClass::{Auth, Capacity, SessionEnded, Transient};
    let class = match (vendor, kind) {
        // A key or an account refused: 401, 403 and the three 402 types.
        (
            "soniox",
            "unauthenticated"
            | "permission_denied"
            | "organization_balance_exhausted"
            | "organization_monthly_budget_exhausted"
            | "project_monthly_budget_exhausted",
        ) => Auth,
        // 429. Soniox: "You may retry after a delay".
        ("soniox", "limit_exceeded" | "max_concurrent_connections_reached") => Capacity,
        ("soniox", "temp_api_key_session_expired") => SessionEnded,
        // A 503 is retried at the ordinary pace: Soniox routes the retry "to a
        // healthy backend", and a ten second wait would drop audio the ring
        // cannot hold.
        (
            "soniox",
            "invalid_request"
            | "model_not_available"
            | "request_timeout"
            | "max_duration_reached"
            | "internal_error"
            | "service_unavailable",
        ) => Transient,
        // soniox.rs names a frame by its status when the frame has no type.
        ("soniox", "401" | "402" | "403") => Auth,
        ("soniox", "429") => Capacity,
        // ElevenLabs' JavaScript SDK reference names each realtime error (read
        // 2026-10-13): `quota_exceeded` is "Usage quota exceeded.", a spent
        // account as with Speechmatics' `timelimit_exceeded`; `queue_overflow`
        // ("Processing queue full.") and `resource_exhausted` ("Server
        // resources at capacity.") are a busy vendor.
        ("elevenlabs", "auth_error" | "unaccepted_terms" | "quota_exceeded") => Auth,
        ("elevenlabs", "rate_limited" | "queue_overflow" | "resource_exhausted") => Capacity,
        ("elevenlabs", "session_time_limit_exceeded") => SessionEnded,
        // `error` is ElevenLabs' catch-all and `unknown_error` Speechmatics':
        // they name nothing, so their words decide, but never a refused key.
        (
            "elevenlabs",
            "invalid_request"
            | "commit_throttled"
            | "input_error"
            | "chunk_size_exceeded"
            | "insufficient_audio_activity"
            | "transcriber_error",
        ) => Transient,
        // `timelimit_exceeded` is "Usage quota for the contract has been
        // reached": the contract's usage is spent, as with Soniox's 402 types.
        ("speechmatics", "not_authorised" | "not_allowed" | "timelimit_exceeded") => Auth,
        // `quota_exceeded` is Speechmatics' "Maximum number of concurrent
        // connections allowed for the contract has been reached" (LUM-0257),
        // and `job_error` is one of the errors its reference asks a client to
        // retry "at least 5-10 seconds" later.
        ("speechmatics", "quota_exceeded" | "job_error") => Capacity,
        (
            "speechmatics",
            "invalid_message"
            | "invalid_model"
            | "invalid_language"
            | "invalid_config"
            | "invalid_audio_type"
            | "invalid_output_format"
            | "protocol_error"
            | "idle_timeout"
            | "session_timeout",
        ) => Transient,
        _ => return None,
    };
    Some(class)
}

/// Classify a vendor error string.
///
/// Checked in this order deliberately. An ended session is read first, by the
/// vendors' own names for it and nothing looser, because Soniox sends it as a
/// 403 and its sentence says "limit exceeded": read later it is a bad key or a
/// full account. Then the vendor's own name for the error, when the text came
/// from a vendor's error frame ([`vendor_error_text`]): it decides whatever the
/// vendor's text says, but for two Soniox sentences read apart from their type
/// (a key sent in a shape Soniox cannot take, and an expired temporary key).
/// Only text without such a name is read by its words, auth before capacity: a
/// message can carry both, and being wrong about auth is worse: it would retry
/// a bad key forty times.
pub fn classify_live_error(err: &str) -> LiveErrorClass {
    let lower = err.to_ascii_lowercase();

    // A managed Soniox key allows one session of 60 minutes. Soniox then closes
    // the stream with status 403, type `temp_api_key_session_expired` (or
    // `permission_denied`) and the sentence "Temporary API key session duration
    // limit exceeded. Create a new temporary API key to start a new session."
    // Read as a full account, that cost ten seconds or more of waiting at every
    // hour mark, and the audio the ring could not hold was dropped unsent
    // (LUM-0335). ElevenLabs names the same event `session_time_limit_exceeded`.
    let session_ended = lower.contains("temp_api_key_session_expired")
        || lower.contains("session duration limit exceeded")
        || lower.contains("session_time_limit_exceeded");
    if session_ended {
        return LiveErrorClass::SessionEnded;
    }

    let vendor_kind = vendor_error_kind(&lower);
    // Soniox refuses a key sent with the connection in a shape it cannot take as
    // `invalid_request` (400), a type that otherwise means a passing fault. These
    // are its sentences for that (WebSocket reference, read 2026-10-14). The same
    // key fails the same way every time, so they are a bad key.
    const SONIOX_KEY_SHAPE_REFUSALS: [&str; 4] = [
        "send the api key either in the authorization header or in the websocket protocols list, not both",
        "authorization header must be \"bearer <api_key>\"",
        "soniox-api-key must be sent in the websocket protocols list together with exactly one other entry",
        "the api_key in the start request does not match the api key sent with the connection",
    ];
    // soniox.rs names a frame by its status when it has no type, so each
    // sentence is read under its status as under its type.
    if matches!(vendor_kind, Some(("soniox", "invalid_request" | "400")))
        && SONIOX_KEY_SHAPE_REFUSALS
            .iter()
            .any(|refusal| lower.contains(refusal))
    {
        return LiveErrorClass::Auth;
    }
    // Only a managed session holds a temporary key, and its loop makes a new
    // one before every reconnect, which is what Soniox asks: "Create a new
    // temporary API key and retry." So that one refusal is retried.
    if matches!(vendor_kind, Some(("soniox", "unauthenticated" | "401")))
        && lower.contains("invalid or expired temporary api key")
    {
        return LiveErrorClass::Transient;
    }
    if let Some(class) = vendor_kind.and_then(|(vendor, kind)| class_of_vendor_kind(vendor, kind)) {
        return class;
    }
    // A vendor's catch-all type (ElevenLabs `error`, Speechmatics
    // `unknown_error`) names nothing, so its words decide, but only between a
    // full account and a passing fault: a word alone never ends captions.
    let catch_all = matches!(
        vendor_kind,
        Some(("elevenlabs", "error")) | Some(("speechmatics", "unknown_error"))
    );

    // A status number counts only where the app puts one: tungstenite's text
    // for an opening request the vendor refused ("HTTP error: 401
    // Unauthorized"). Anywhere else a number can sit inside an identifier:
    // Soniox ends some messages with a request ID, and about one in a hundred
    // of those holds "401" or "403".
    let status = |code: &str| lower.contains(&format!("http error: {code}"));

    // `not_authorised` is Speechmatics' own spelling, and the classifiers that
    // predate this only tested the American `not authorized` with a space —
    // so a genuinely bad Speechmatics key was retried forty times.
    let auth = status("401")
        || status("403")
        || lower.contains("unauthorized")
        || lower.contains("unauthorised")
        || lower.contains("not authorized")
        || lower.contains("not authorised")
        || lower.contains("not_authorized")
        || lower.contains("not_authorised")
        || lower.contains("forbidden")
        || lower.contains("invalid api key")
        || lower.contains("invalid speechmatics api key")
        || lower.contains("invalid elevenlabs api key");
    if auth && !catch_all {
        return LiveErrorClass::Auth;
    }

    let capacity = status("429")
        || lower.contains("limit_exceeded")
        || (lower.contains("limit exceeded") && !lower.contains("space limit exceeded"))
        || lower.contains("quota_exceeded")
        || lower.contains("quota exceeded")
        || lower.contains("too many requests")
        || lower.contains("concurrent");
    if capacity {
        return LiveErrorClass::Capacity;
    }

    LiveErrorClass::Transient
}

/// The delay before the next attempt, given what kind of "no" this was.
pub fn backoff_for_class(class: LiveErrorClass, budget_backoff_ms: u64) -> u64 {
    match class {
        LiveErrorClass::Capacity => budget_backoff_ms.max(CAPACITY_MIN_BACKOFF_MS),
        LiveErrorClass::SessionEnded | LiveErrorClass::Transient | LiveErrorClass::Auth => {
            budget_backoff_ms
        }
    }
}

/// How long a stream must survive, having carried vendor traffic, before it
/// counts as a working connection rather than one leg of a connect/drop loop.
/// Without a floor here a vendor that accepts the socket, says one word and
/// hangs up would refill the budget forever and never surface as an outage.
pub const RECONNECT_PRODUCTIVE_MIN_MS: u64 = 5_000;

/// Consecutive failed reconnects that end a session. At the 8 s backoff ceiling
/// this is roughly five minutes of continuous outage, which covers a Wi-Fi
/// handover, a VPN reconnect or a laptop waking up. The previous ceiling of 6
/// spanned about 23 s in total, and — because nothing reset the counter — was
/// spent across the whole meeting rather than across one outage (LUM-0248).
pub const RECONNECT_MAX_CONSECUTIVE: u32 = 40;

/// A stream attempt is only evidence that the network is back if it actually
/// worked. `carried_data` is whether the vendor sent anything at all.
pub fn stream_was_productive(carried_data: bool, elapsed_ms: u64) -> bool {
    carried_data && elapsed_ms >= RECONNECT_PRODUCTIVE_MIN_MS
}

/// Tracks *consecutive* failed reconnects for one live session.
///
/// The distinction this type exists to hold is that a budget is spent by an
/// outage, not by a meeting. A two-hour call that survives five brief blips has
/// had five successful recoveries, not five strikes.
#[derive(Debug, Clone)]
pub struct ReconnectBudget {
    max_consecutive: u32,
    consecutive: u32,
}

impl ReconnectBudget {
    pub fn new(max_consecutive: u32) -> Self {
        Self {
            max_consecutive,
            consecutive: 0,
        }
    }

    /// Record how one stream attempt ended. A productive stream returns the
    /// whole budget; anything else spends one of it.
    pub fn attempt_finished(&mut self, productive: bool) {
        if productive {
            self.consecutive = 0;
        } else {
            self.consecutive = self.consecutive.saturating_add(1);
        }
    }

    pub fn exhausted(&self) -> bool {
        self.consecutive >= self.max_consecutive
    }

    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive
    }

    pub fn next_backoff_ms(&self) -> u64 {
        reconnect_backoff_ms(self.consecutive)
    }
}

/// Resample native-rate i16 PCM to 16 kHz mono little-endian i16 bytes — the raw
/// `s16le`/`pcm_16000` payload every vendor here consumes. 16 kHz passes through.
pub fn pcm16le_bytes(samples: &[i16], native_rate: u32) -> Vec<u8> {
    if native_rate == 16_000 {
        return samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    }
    crate::audio::resample_to_16k(samples, native_rate)
        .iter()
        .flat_map(|&s| {
            let i = (s * 32767.0).clamp(-32768.0, 32767.0) as i16;
            i.to_le_bytes()
        })
        .collect()
}

/// Longest interior a `<|…|>` run may have before we stop treating it as a
/// decoder marker. Real control tokens are short (`en`, `nospeech`, `0.00`);
/// anything longer is far more likely to be something a person actually said.
const MAX_CONTROL_TOKEN_INTERIOR_CHARS: usize = 32;

/// True when the whole string is a model control token such as `<|en|>` or
/// `<|nospeech|>` (LUM-0131).
///
/// These are decoder artifacts, never speech. The match is deliberately narrow —
/// a non-empty, whitespace-free, bounded interior inside a single `<|…|>`
/// wrapper — so ordinary speech that merely contains `<`, `|`, or `>` is never
/// mistaken for one.
pub fn is_provider_control_token(text: &str) -> bool {
    let trimmed = text.trim();
    let Some(interior) = trimmed
        .strip_prefix("<|")
        .and_then(|rest| rest.strip_suffix("|>"))
    else {
        return false;
    };
    !interior.is_empty()
        && interior.chars().count() <= MAX_CONTROL_TOKEN_INTERIOR_CHARS
        && !interior.chars().any(char::is_whitespace)
        && !interior.contains("<|")
        && !interior.contains("|>")
}

/// Remove model control tokens from provider-rendered transcript text.
///
/// Returns the input unchanged when it contains no control token, so ordinary
/// spacing and punctuation are preserved byte for byte. When a token is removed
/// the surrounding whitespace is collapsed so the reader never sees the gap the
/// token left behind.
pub fn sanitize_provider_transcript_text(text: &str) -> String {
    if !text.contains("<|") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut removed = false;
    while let Some(open) = rest.find("<|") {
        let after_open = &rest[open + 2..];
        match after_open.find("|>") {
            Some(close) if is_provider_control_token(&rest[open..open + 2 + close + 2]) => {
                out.push_str(&rest[..open]);
                rest = &after_open[close + 2..];
                removed = true;
            }
            // Not a control token (unterminated, empty, spaced, or overlong):
            // keep the literal `<|` and carry on past it.
            _ => {
                out.push_str(&rest[..open + 2]);
                rest = after_open;
            }
        }
    }
    out.push_str(rest);
    if !removed {
        return text.to_string();
    }
    let mut collapsed = String::with_capacity(out.len());
    let mut in_space = false;
    for character in out.chars() {
        if character.is_whitespace() {
            in_space = true;
            continue;
        }
        if in_space && !collapsed.is_empty() {
            collapsed.push(' ');
        }
        in_space = false;
        collapsed.push(character);
    }
    collapsed
}

/// A generic auth-error classifier: 4xx/auth messages must not be retried.
pub fn is_auth_error(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("401")
        || e.contains("403")
        || e.contains("unauthorized")
        || e.contains("invalid api key")
        || e.contains("api key")
        || e.contains("auth")
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn presentation_lineage_is_carried_by_the_final_event_wire() {
        let presentation = crate::db::transcript_document::TranscriptPresentationJson::for_source(
            "turn-0123456789abcdef0123456789abcdef",
            "01234567-89ab-4cde-8f01-23456789abcd",
            1,
            "Héllo",
        )
        .unwrap();
        let mut event = SegmentEvent {
            id: presentation.source_id.clone(),
            meeting_id: "synthetic-wire".into(),
            start_ms: 0,
            end_ms: 500,
            text: "Héllo".into(),
            language: "en".into(),
            speaker_id: None,
            turn_key: Some(presentation.turn_key.clone()),
            presentation: Some(presentation.clone()),
            owner_id: None,
            owner_provenance: None,
            assignment_reason: None,
            provider_turn_token: None,
            local_candidate_id: None,
            local_candidate_result: None,
            server_emitted_at_ms: 1,
        };
        let wire = serde_json::to_value(&event).unwrap();
        assert_eq!(
            wire["presentation"],
            serde_json::to_value(presentation).unwrap()
        );
        assert_eq!(wire["text"], "Héllo");
        event.presentation = None;
        assert!(serde_json::to_value(event)
            .unwrap()
            .get("presentation")
            .is_none());
    }

    /// LUM-0253. The owner's report was a Bengali transcript row beginning
    /// `ানেন। তবে আপনি...` — U+09BE, a vowel sign whose consonant was stranded
    /// on the row above. A row that starts with a mark is proof of a cut
    /// between a letter and its mark.
    #[test]
    fn a_bengali_vowel_sign_cannot_start_text() {
        // The exact reported string.
        assert!(starts_with_combining_mark("ানেন। তবে আপনি আমাকে বলতে চান,"));
        // The whole consonant it was torn from is fine.
        assert!(!starts_with_combining_mark("জানেন। তবে আপনি"));
    }

    #[test]
    fn marks_from_the_scripts_lumen_transcribes_are_all_caught() {
        for (script, sample) in [
            ("Bengali vowel sign AA", "\u{09BE}"),
            ("Bengali virama", "\u{09CD}"),
            ("Devanagari vowel sign I", "\u{093F}"),
            ("Devanagari nukta", "\u{093C}"),
            ("Arabic fatha", "\u{064E}"),
            ("Hebrew point", "\u{05B4}"),
            ("Tamil vowel sign", "\u{0BBE}"),
            ("Telugu vowel sign", "\u{0C3E}"),
            ("Thai vowel sign", "\u{0E34}"),
            ("Japanese dakuten", "\u{3099}"),
            ("combining acute", "\u{0301}"),
            ("zero-width joiner", "\u{200D}"),
        ] {
            assert!(
                starts_with_combining_mark(sample),
                "{script} must not be allowed to start a row"
            );
        }
    }

    /// A false positive would move a cut that was fine, so ordinary text — in
    /// every script — has to stay cuttable.
    #[test]
    fn ordinary_text_can_always_start_a_row() {
        for sample in [
            "We shipped it.",
            "জানেন",       // Bengali consonant
            "আমি",        // Bengali independent vowel
            "हम",         // Devanagari consonant
            "我们发布了", // Chinese
            "こんにちは", // Japanese kana
            "مرحبا",      // Arabic letter
            "שלום",       // Hebrew letter
            "Ελλάδα",     // Greek
            "0123",
            " leading space",
            "",
        ] {
            assert!(
                !starts_with_combining_mark(sample),
                "{sample:?} is ordinary text and must stay cuttable"
            );
        }
    }

    /// LUM-0338. The refusals of a key or an account that Soniox documents for
    /// its live API, word for word as its WebSocket reference gives them (read
    /// 2026-10-14), in the text soniox.rs makes of the frame: none is retried.
    /// Two refusals it lists with them are not here on purpose: the expired
    /// temporary key, which the managed loop's new key fixes
    /// (`an_expired_temporary_soniox_key_is_not_a_bad_key`), and the session cap
    /// sent as `permission_denied`, an ended session (LUM-0335).
    #[test]
    fn every_documented_soniox_refusal_is_a_bad_key() {
        for (kind, text) in [
            (
                "unauthenticated",
                "Incorrect API key provided. You can get an API key at https://console.soniox.com",
            ),
            (
                "unauthenticated",
                "Missing API key. Provide API key as a header (i.e. Authorization: Bearer <SONIOX_API_KEY>). You can get an API key at https://console.soniox.com",
            ),
            (
                "unauthenticated",
                "Missing API key. Send it with the connection: the Authorization header \"Bearer <api_key>\", or soniox-api-key and the key in the WebSocket protocols list.",
            ),
            (
                "unauthenticated",
                "The temporary API key cannot be used for this action. Each temporary API key is scoped to a specific `usage_type`; create a new key with the correct usage type.",
            ),
            (
                "permission_denied",
                "The API key does not have permission for this product. Edit the key's permissions at https://console.soniox.com",
            ),
            (
                "organization_balance_exhausted",
                "Organization balance exhausted. Please either add funds manually or enable autopay.",
            ),
            (
                "organization_monthly_budget_exhausted",
                "Organization monthly budget exhausted. Please increase it.",
            ),
            (
                "project_monthly_budget_exhausted",
                "Project monthly budget exhausted. Please increase it.",
            ),
        ] {
            let message = vendor_error_text("soniox", kind, text);
            assert_eq!(
                classify_live_error(&message),
                LiveErrorClass::Auth,
                "{message}"
            );
        }
    }

    /// LUM-0338. Soniox's documented refusals of a key sent with the connection
    /// in a shape it cannot take come as `invalid_request`, word for word as its
    /// WebSocket reference gives them. They are a bad key; any other
    /// `invalid_request` is a passing fault.
    #[test]
    fn soniox_refusals_of_a_malformed_key_are_a_bad_key() {
        for text in [
            "Send the API key either in the Authorization header or in the WebSocket protocols list, not both.",
            "Authorization header must be \"Bearer <api_key>\".",
            "soniox-api-key must be sent in the WebSocket protocols list together with exactly one other entry, the API key.",
            "The api_key in the start request does not match the API key sent with the connection. Send the same key or omit it.",
        ] {
            let message = vendor_error_text("soniox", "invalid_request", text);
            assert_eq!(
                classify_live_error(&message),
                LiveErrorClass::Auth,
                "{message}"
            );
        }
        let other = vendor_error_text("soniox", "invalid_request", "Start request is malformed.");
        assert_eq!(classify_live_error(&other), LiveErrorClass::Transient);
    }

    /// LUM-0338. Soniox's documented limits (429), word for word: each waits the
    /// capacity time, as LUM-0257 decided for a full account.
    #[test]
    fn every_documented_soniox_limit_waits_the_capacity_time() {
        for (kind, text) in [
            ("limit_exceeded", "Concurrent requests limit for real-time transcription has been exceeded for your organization."),
            ("limit_exceeded", "Concurrent requests limit for real-time transcription has been exceeded for your project."),
            ("limit_exceeded", "Requests per minute limit for real-time transcription has been exceeded for your organization."),
            ("limit_exceeded", "Requests per minute limit for real-time transcription has been exceeded for your project."),
            ("max_concurrent_connections_reached", "Concurrent WebSocket connections limit for real-time transcription has been exceeded for your organization. Close connections you are not using, or start streams on the ones you hold: the limit is a multiple of your concurrent streams limit."),
            ("max_concurrent_connections_reached", "Concurrent WebSocket connections limit for real-time transcription has been exceeded for your project. Close connections you are not using, or start streams on the ones you hold: the limit is a multiple of your concurrent streams limit."),
        ] {
            let message = vendor_error_text("soniox", kind, text);
            assert_eq!(
                classify_live_error(&message),
                LiveErrorClass::Capacity,
                "{message}"
            );
        }
    }

    /// LUM-0338. Soniox's documented passing faults, word for word, are retried
    /// at the ordinary pace, also when their words end in a request ID that
    /// holds a status number.
    #[test]
    fn soniox_faults_are_decided_by_their_type_not_their_words() {
        for (kind, text) in [
            ("request_timeout", "Input too slow"),
            ("request_timeout", "Timed out while waiting for the first audio chunk"),
            ("invalid_request", "Received too much audio data in total."),
            ("max_duration_reached", "This WebSocket connection has reached the maximum allowed duration and was closed. Please open a new WebSocket connection to continue transcribing."),
            ("internal_error", "The server had an error processing your request. Sorry about that! You can retry your request, or contact us through our support email support@soniox.com if you keep seeing this error."),
            // Its reference's sentence, with a request ID, and with one that holds
            // "401", "403" and "429".
            ("service_unavailable", "Cannot continue request (code 11). Please restart the request. Refer to: https://soniox.com/url/cannot-continue-request (request ID 30375078-4700-4369-8204-300000000000)"),
            ("service_unavailable", "Cannot continue request (code 11). Please restart the request. Refer to: https://soniox.com/url/cannot-continue-request (request ID 34010403-4290-4000-8000-000000000429)"),
        ] {
            let message = vendor_error_text("soniox", kind, text);
            assert_eq!(
                classify_live_error(&message),
                LiveErrorClass::Transient,
                "{message}"
            );
        }
    }

    /// LUM-0338. ElevenLabs names each error by its `message_type` (realtime
    /// speech to text reference, read 2026-10-14) and the type decides. Its
    /// reference gives a text only for `rate_limited`, used here word for word;
    /// every other type is given a text that reads as a different class, which
    /// must not matter.
    #[test]
    fn elevenlabs_errors_are_decided_by_their_message_type() {
        for (kind, text, class) in [
            (
                "rate_limited",
                "You have reached your rate limit. Please try again later.",
                LiveErrorClass::Capacity,
            ),
            ("auth_error", "too many requests", LiveErrorClass::Auth),
            ("unaccepted_terms", "connection reset", LiveErrorClass::Auth),
            (
                "resource_exhausted",
                "unauthorized",
                LiveErrorClass::Capacity,
            ),
            ("quota_exceeded", "too many requests", LiveErrorClass::Auth),
            (
                "transcriber_error",
                "invalid api key",
                LiveErrorClass::Transient,
            ),
            (
                "input_error",
                "too many requests",
                LiveErrorClass::Transient,
            ),
            (
                "insufficient_audio_activity",
                "unauthorized",
                LiveErrorClass::Transient,
            ),
        ] {
            let message = vendor_error_text("elevenlabs", kind, text);
            assert_eq!(classify_live_error(&message), class, "{message}");
        }
    }

    /// LUM-0338. Speechmatics names each error by its `type` (realtime API
    /// reference, read 2026-10-14). The texts are the reference's own words for
    /// each type.
    #[test]
    fn speechmatics_errors_are_decided_by_their_type() {
        for (kind, text, class) in [
            ("not_authorised", "User was not recognised, or the API key provided is not valid.", LiveErrorClass::Auth),
            ("not_allowed", "User is not allowed to use this message (is not allowed to perform the action the message would invoke).", LiveErrorClass::Auth),
            ("quota_exceeded", "Maximum number of concurrent connections allowed for the contract has been reached", LiveErrorClass::Capacity),
            ("timelimit_exceeded", "Usage quota for the contract has been reached", LiveErrorClass::Auth),
            ("job_error", "Unable to do any work on this job, the server might have timed out etc.", LiveErrorClass::Capacity),
            ("idle_timeout", "Idle duration limit was reached (no audio data sent within the last hour), a closing handshake with code 1008 follows this in-band error.", LiveErrorClass::Transient),
        ] {
            let message = vendor_error_text("speechmatics", kind, text);
            assert_eq!(classify_live_error(&message), class, "{message}");
        }
    }

    /// Speechmatics' `timelimit_exceeded`, word for word from its realtime API
    /// reference (saved 2026-10-14): the contract's usage is spent, as with
    /// Soniox's 402 budget types, and its Client Retry list leaves 4006 out.
    #[test]
    fn a_spent_speechmatics_usage_quota_is_a_refused_account() {
        let message = vendor_error_text(
            "Speechmatics",
            "timelimit_exceeded",
            "Usage quota for the contract has been reached",
        );
        assert_eq!(
            classify_live_error(&message),
            LiveErrorClass::Auth,
            "{message}"
        );
    }

    #[test]
    fn elevenlabs_invalid_request_is_decided_by_its_type() {
        let message = vendor_error_text("elevenlabs", "invalid_request", "too many requests");
        assert_eq!(
            classify_live_error(&message),
            LiveErrorClass::Transient,
            "{message}"
        );
    }

    #[test]
    fn an_expired_temporary_soniox_key_is_not_a_bad_key() {
        let message = vendor_error_text(
            "soniox",
            "unauthenticated",
            "Invalid or expired temporary API key. Create a new temporary API key and retry. See https://soniox.com/docs/guides/temporary-api-keys for details.",
        );
        assert_ne!(
            classify_live_error(&message),
            LiveErrorClass::Auth,
            "{message}"
        );
    }

    #[test]
    fn speechmatics_job_error_waits_as_its_reference_asks() {
        let message = vendor_error_text(
            "Speechmatics",
            "job_error",
            "Unable to do any work on this job, the server might have timed out etc.",
        );
        assert!(
            backoff_for_class(classify_live_error(&message), 500) >= 5_000,
            "{message}"
        );
    }

    #[test]
    fn a_catch_all_type_is_decided_by_its_words() {
        for (vendor, kind) in [("Speechmatics", "unknown_error"), ("elevenlabs", "error")] {
            let message = vendor_error_text(
                vendor,
                kind,
                "Maximum number of concurrent connections allowed for the contract has been reached",
            );
            assert_eq!(
                classify_live_error(&message),
                LiveErrorClass::Capacity,
                "{message}"
            );
        }
    }

    #[test]
    fn an_oversized_vendor_frame_is_not_a_full_account() {
        let message = "soniox recv: Space limit exceeded: Message too long: 300000 > 262144";
        assert_eq!(
            classify_live_error(message),
            LiveErrorClass::Transient,
            "{message}"
        );
    }

    #[test]
    fn each_number_decides_only_in_its_place() {
        for (message, class) in [
            (
                "soniox recv: IO error: request 7f403a01 reset",
                LiveErrorClass::Transient,
            ),
            (
                "elevenlabs recv: IO error: request 4005e1 reset",
                LiveErrorClass::Transient,
            ),
            ("soniox error 402: unknown", LiveErrorClass::Auth),
            ("soniox error 403: unknown", LiveErrorClass::Auth),
        ] {
            assert_eq!(classify_live_error(message), class, "{message}");
        }
    }

    /// ElevenLabs' JavaScript SDK reference, in its table of realtime error
    /// events, gives `quota_exceeded` as "Usage quota exceeded." (saved
    /// 2026-10-13). A spent usage quota is a refused account, as Speechmatics'
    /// `timelimit_exceeded` and Soniox's 402 types are.
    #[test]
    fn a_spent_elevenlabs_usage_quota_is_a_refused_account() {
        let message = vendor_error_text("elevenlabs", "quota_exceeded", "Usage quota exceeded.");
        assert_eq!(
            classify_live_error(&message),
            LiveErrorClass::Auth,
            "{message}"
        );
    }

    /// ElevenLabs' catch-all `error` names nothing, so its words decide, but a
    /// word alone must not end captions for the meeting: the reconnect loop in
    /// elevenlabs.rs says it cannot (LUM-0338). The text is made up.
    #[test]
    fn a_word_in_an_elevenlabs_catch_all_does_not_end_captions() {
        let message = vendor_error_text(
            "elevenlabs",
            "error",
            "Upstream service answered 403 Forbidden; retry later",
        );
        assert_ne!(
            classify_live_error(&message),
            LiveErrorClass::Auth,
            "{message}"
        );
    }

    /// ElevenLabs' JavaScript SDK reference (saved 2026-10-13) gives
    /// `queue_overflow` as "Processing queue full." and `resource_exhausted` as
    /// "Server resources at capacity.": both say the vendor is busy.
    #[test]
    fn a_full_elevenlabs_queue_waits_like_its_full_servers() {
        let queue = vendor_error_text("elevenlabs", "queue_overflow", "Processing queue full.");
        let servers = vendor_error_text(
            "elevenlabs",
            "resource_exhausted",
            "Server resources at capacity.",
        );
        assert_eq!(
            classify_live_error(&queue),
            classify_live_error(&servers),
            "{queue}"
        );
    }

    /// soniox.rs names a frame by its status when it has no type. The two
    /// Soniox sentences read apart from their type (the expired temporary key,
    /// retried; a key sent in a shape Soniox cannot take, refused) must read
    /// the same under the status as under the type.
    #[test]
    fn a_soniox_frame_without_a_type_reads_like_one_with_it() {
        for (kind, status, text) in [
            (
                "unauthenticated",
                "401",
                "Invalid or expired temporary API key. Create a new temporary API key and retry. See https://soniox.com/docs/guides/temporary-api-keys for details.",
            ),
            (
                "invalid_request",
                "400",
                "Authorization header must be \"Bearer <api_key>\".",
            ),
        ] {
            let typed = vendor_error_text("soniox", kind, text);
            let numbered = vendor_error_text("soniox", status, text);
            assert_eq!(
                classify_live_error(&numbered),
                classify_live_error(&typed),
                "{numbered}"
            );
        }
    }

    /// Speechmatics' catch-all `unknown_error` is read by its words only between
    /// a full account and a passing fault, as ElevenLabs' `error` is (LUM-0338,
    /// second review). The text is made up.
    #[test]
    fn a_word_in_a_speechmatics_catch_all_does_not_end_captions() {
        let message = vendor_error_text(
            "Speechmatics",
            "unknown_error",
            "Upstream answered 403 Forbidden: not authorised",
        );
        assert_ne!(
            classify_live_error(&message),
            LiveErrorClass::Auth,
            "{message}"
        );
    }

    /// LUM-0338. A number counts as a status only where the app puts one:
    /// tungstenite's text for a refused opening request, and Soniox's status
    /// when its frame has no type.
    #[test]
    fn a_status_number_counts_only_where_the_app_puts_it() {
        for (message, class) in [
            (
                "soniox connect: HTTP error: 401 Unauthorized",
                LiveErrorClass::Auth,
            ),
            (
                "Speechmatics connect: HTTP error: 403 Forbidden",
                LiveErrorClass::Auth,
            ),
            (
                "elevenlabs connect: HTTP error: 429 Too Many Requests",
                LiveErrorClass::Capacity,
            ),
            ("soniox error 401: unknown", LiveErrorClass::Auth),
            ("soniox error 429: unknown", LiveErrorClass::Capacity),
            (
                "soniox recv: IO error: request 7f401a03 reset",
                LiveErrorClass::Transient,
            ),
            (
                "soniox recv: request 0429ab reset by peer",
                LiveErrorClass::Transient,
            ),
        ] {
            assert_eq!(classify_live_error(message), class, "{message}");
        }
    }

    /// LUM-0257. Text that carries no vendor's name for the error is still read
    /// by its words.
    #[test]
    fn a_vendor_at_capacity_is_not_a_network_blip() {
        for message in [
            "429 Too Many Requests",
            "concurrent session limit reached",
            "soniox error something_new: Concurrent requests limit for real-time transcription has been exceeded for your organization.",
        ] {
            assert_eq!(
                classify_live_error(message),
                LiveErrorClass::Capacity,
                "{message}"
            );
        }
    }

    /// The bug this found on the way past: Speechmatics spells it the British
    /// way, and the classifier only knew the American spelling — so a genuinely
    /// bad key was retried forty times instead of failing at once.
    #[test]
    fn a_bad_key_is_recognised_in_either_spelling() {
        for message in [
            "Speechmatics: not_authorised",
            "Speechmatics: not authorised",
            "Speechmatics: not authorized",
            "401 Unauthorized",
            "403 Forbidden",
            "invalid api key",
            "unauthorised",
            "invalid ElevenLabs api key",
        ] {
            assert_eq!(
                classify_live_error(message),
                LiveErrorClass::Auth,
                "{message}"
            );
        }
    }

    #[test]
    fn an_ordinary_drop_is_still_transient() {
        for message in [
            "soniox recv: connection reset by peer",
            "connect timed out after 10s",
            "websocket closed unexpectedly",
            "500 Internal Server Error",
        ] {
            assert_eq!(
                classify_live_error(message),
                LiveErrorClass::Transient,
                "{message}"
            );
        }
    }

    /// What Soniox sends when a managed key's hour is up, as soniox.rs builds it
    /// from the frame's `error_type` and `error_message`.
    const SONIOX_SESSION_ENDED: &str = "soniox error temp_api_key_session_expired: Temporary API key session duration limit exceeded. Create a new temporary API key to start a new session.";

    /// LUM-0335: the vendor ending a session at its allowed length is neither a
    /// full account nor a bad key, whatever else its message holds.
    #[test]
    fn a_session_the_vendor_ended_at_its_allowed_length_is_its_own_class() {
        for message in [
            SONIOX_SESSION_ENDED,
            // Each half of what Soniox says is enough: its type, its sentence.
            "soniox error temp_api_key_session_expired: unknown",
            // Soniox documents `permission_denied` as the other type of this event.
            "soniox error permission_denied: Temporary API key session duration limit exceeded. Create a new temporary API key to start a new session.",
            // The frame's status is 403. soniox.rs puts the number in the text only
            // when the type is missing; it must not then read as a bad key, which
            // is never retried and would end captions for the meeting.
            "soniox error 403: Temporary API key session duration limit exceeded. Create a new temporary API key to start a new session.",
            // ElevenLabs' name for the same event, as elevenlabs.rs builds it from
            // a frame without a text.
            "elevenlabs error session_time_limit_exceeded: session_time_limit_exceeded",
        ] {
            assert_eq!(
                classify_live_error(message),
                LiveErrorClass::SessionEnded,
                "{message}"
            );
        }
    }

    #[test]
    fn the_reconnect_after_an_ended_session_does_not_wait_the_capacity_time() {
        assert_eq!(
            backoff_for_class(classify_live_error(SONIOX_SESSION_ENDED), 500),
            500
        );
    }

    /// Only the vendors' own names for an ended session count. A key that is
    /// refused, expired or missing is not one, even when its message talks of a
    /// session or of creating a new temporary key.
    #[test]
    fn a_refused_or_expired_key_is_not_an_ended_session() {
        for message in [
            "401 Unauthorized: session expired",
            "soniox error 403: The API key does not have permission for this product.",
            "soniox error unauthenticated: Invalid or expired temporary API key. Create a new temporary API key and retry.",
        ] {
            assert_ne!(
                classify_live_error(message),
                LiveErrorClass::SessionEnded,
                "{message}"
            );
        }
        assert_eq!(
            classify_live_error("401 Unauthorized: session expired"),
            LiveErrorClass::Auth
        );
    }

    /// Auth is checked before capacity on purpose: being wrong about auth means
    /// retrying a credential that can never work.
    #[test]
    fn auth_wins_when_a_message_could_read_as_either() {
        assert_eq!(
            classify_live_error("403 Forbidden: concurrent session limit"),
            LiveErrorClass::Auth
        );
    }

    /// Retrying a full account every 500 ms is not waiting, it is queue-jumping
    /// against the very limit that is the problem.
    #[test]
    fn capacity_waits_far_longer_than_a_dropped_socket_would() {
        assert_eq!(
            backoff_for_class(LiveErrorClass::Capacity, 500),
            CAPACITY_MIN_BACKOFF_MS
        );
        assert_eq!(backoff_for_class(LiveErrorClass::Transient, 500), 500);
        // Once the ordinary backoff has grown past the floor it is left alone.
        assert_eq!(backoff_for_class(LiveErrorClass::Capacity, 30_000), 30_000);
    }

    #[test]
    fn backoff_is_bounded_exponential() {
        assert_eq!(reconnect_backoff_ms(1), 500);
        assert_eq!(reconnect_backoff_ms(5), 8_000);
        assert_eq!(reconnect_backoff_ms(9), 8_000);
    }

    /// The reported defect (LUM-0248): a meeting that keeps recovering used to
    /// spend the same budget until it ran out, so a late blip ended the session
    /// even though every earlier reconnect had worked.
    #[test]
    fn a_meeting_that_keeps_recovering_never_runs_out_of_budget() {
        let mut budget = ReconnectBudget::new(RECONNECT_MAX_CONSECUTIVE);
        for _ in 0..500 {
            budget.attempt_finished(false);
            assert!(!budget.exhausted(), "one failure must not end a session");
            budget.attempt_finished(true);
            assert_eq!(
                budget.consecutive_failures(),
                0,
                "recovery returns the budget"
            );
        }
        assert!(!budget.exhausted());
    }

    #[test]
    fn only_consecutive_failures_end_a_session() {
        let mut budget = ReconnectBudget::new(3);
        budget.attempt_finished(false);
        budget.attempt_finished(false);
        assert!(!budget.exhausted());
        // A single recovery in the middle clears what came before it.
        budget.attempt_finished(true);
        budget.attempt_finished(false);
        budget.attempt_finished(false);
        assert!(!budget.exhausted());
        budget.attempt_finished(false);
        assert!(
            budget.exhausted(),
            "three in a row with no recovery ends it"
        );
    }

    /// A dead endpoint must still terminate — the budget is not infinite.
    #[test]
    fn an_endpoint_that_never_works_still_ends_the_session() {
        let mut budget = ReconnectBudget::new(RECONNECT_MAX_CONSECUTIVE);
        for _ in 0..RECONNECT_MAX_CONSECUTIVE {
            budget.attempt_finished(false);
        }
        assert!(budget.exhausted());
    }

    /// A socket that opens, emits, and dies immediately is a connect/drop loop,
    /// not a recovery. Counting it as one would refill the budget forever.
    #[test]
    fn a_stream_that_dies_immediately_is_not_a_recovery() {
        assert!(!stream_was_productive(true, 10));
        assert!(!stream_was_productive(
            true,
            RECONNECT_PRODUCTIVE_MIN_MS - 1
        ));
        assert!(stream_was_productive(true, RECONNECT_PRODUCTIVE_MIN_MS));
        // Time alone is not enough either: silence for a minute is not a working
        // transcription stream.
        assert!(!stream_was_productive(false, 60_000));
    }

    /// The window has to outlast a real outage. The previous ceiling of 6
    /// attempts spanned about 23 s, which a Wi-Fi handover beats.
    #[test]
    fn the_retry_window_outlasts_an_ordinary_network_drop() {
        let mut budget = ReconnectBudget::new(RECONNECT_MAX_CONSECUTIVE);
        let mut total_ms = 0u64;
        while !budget.exhausted() {
            total_ms += budget.next_backoff_ms();
            budget.attempt_finished(false);
        }
        assert!(
            total_ms >= 240_000,
            "retry window is only {total_ms} ms; an ordinary outage outlasts it"
        );
    }

    #[test]
    fn pcm_passes_through_16k() {
        let s = [0i16, 32767, -32768];
        let b = pcm16le_bytes(&s, 16_000);
        assert_eq!(b.len(), 6);
        assert_eq!(&b[2..4], &32767i16.to_le_bytes());
    }

    #[test]
    fn provider_confidence_keeps_unavailable_distinct_from_low() {
        assert_eq!(provider_confidence(Some(0.0)), Some(0.0));
        assert_eq!(provider_confidence(Some(0.91)), Some(0.91));
        assert_eq!(provider_confidence(None), None);
        assert_eq!(provider_confidence(Some(f64::NAN)), None);
        assert_eq!(provider_confidence(Some(-0.01)), None);
        assert_eq!(provider_confidence(Some(1.01)), None);
        assert_eq!(mean_provider_confidence(0.0, 0), None);
        assert_eq!(mean_provider_confidence(1.4, 2), Some(0.7));
    }

    #[test]
    fn stream_signal_keeps_only_a_bounded_typed_discriminator() {
        assert_eq!(
            stable_stream_signal("soniox", Some("request_timeout")),
            "soniox:request_timeout"
        );
        assert_eq!(
            stable_stream_signal("elevenlabs", Some("  ")),
            "elevenlabs:error"
        );
        assert_eq!(
            stable_stream_signal("vendor", Some("secret=a/b")),
            "vendor:error"
        );
    }

    #[test]
    fn auth_errors_classified() {
        assert!(is_auth_error("HTTP 401 Unauthorized"));
        assert!(!is_auth_error("connection reset"));
    }

    #[test]
    fn ring_cap_floors_at_the_measured_recovery_bound_and_honours_a_larger_request() {
        // Default user setting (2.0 s) must still yield the 4 s transport floor:
        // the cap exists to keep the stop-time barrier solvent, not to express a
        // preference. See LIVE_UPLINK_RING_CAP_SECONDS for the arithmetic.
        assert_eq!(uplink_ring_cap_seconds(2.0), 4.0);
        assert_eq!(uplink_ring_cap_seconds(0.5), 4.0);
        // An explicit completeness-over-liveness choice is honoured upward.
        assert_eq!(uplink_ring_cap_seconds(10.0), 10.0);
        assert_eq!(uplink_ring_cap_seconds(f64::NAN), 4.0);
    }

    #[test]
    fn ring_cap_clears_within_a_meeting_at_the_modelled_drain_rate() {
        // The bound is only defensible if a full ring can actually drain. At the
        // modelled 1.16x sustained recovery, 4 s clears in 25 s of speech while
        // a large queue does not recover within a normal interaction window.
        let recovery = |backlog: f64| backlog / (1.16 - 1.0);
        assert!(recovery(LIVE_UPLINK_RING_CAP_SECONDS) < 30.0);
        assert!(recovery(35.0) > 200.0);
    }

    #[test]
    fn drain_meter_separates_throughput_from_time_blocked_on_the_socket() {
        let mut meter = UplinkDrainMeter::new();
        // 100 ms of audio delivered, 400 ms of it spent awaiting the sink: a
        // consumer running well under realtime, which is exactly the signature
        // the arrival-lag gauge cannot see.
        meter.record_feed(3_200, 100, Duration::from_millis(400));
        // Fed but NOT flushed: the wire clock must not have moved. This is the
        // whole point of the counter — a pended write must read as "not
        // delivered", never as "delivered".
        assert_eq!(meter.audio_ms_sent(), 0);
        assert_eq!(meter.bytes_written(), 0);
        assert_eq!(meter.audio_ms_pending(), 100);
        meter.record_flush(Duration::ZERO);
        assert_eq!(meter.audio_ms_sent(), 100);
        assert_eq!(meter.bytes_written(), 3_200);
        assert_eq!(meter.audio_ms_pending(), 0);
        assert_eq!(meter.blocked_ms(), 400);
        // Rate-limited: an immediate poll on a fresh meter yields nothing.
        assert!(meter.poll_report(Duration::from_secs(5)).is_none());
        let reading = meter
            .poll_report(Duration::ZERO)
            .expect("zero interval always reports");
        assert!(reading.blocked_fraction > 0.0);
        assert_eq!(reading.blocked_ms, 400);
    }

    #[test]
    fn backlog_warning_gate_emits_once_then_throttles() {
        let mut gate = BacklogWarningGate::default();
        let t0 = tokio::time::Instant::now();
        assert!(gate.should_warn(t0), "first occurrence warns immediately");
        assert!(!gate.should_warn(t0 + Duration::from_secs(1)));
        assert!(gate.should_warn(t0 + LOSSLESS_BACKLOG_WARN_INTERVAL));
        gate.mark_recovered();
        assert!(
            gate.should_warn(t0 + LOSSLESS_BACKLOG_WARN_INTERVAL),
            "a recovered-then-recurring condition warns again immediately"
        );
    }

    #[test]
    fn a_burst_of_events_reaches_the_webview_in_the_order_it_was_submitted() {
        use std::sync::Mutex;

        // One vendor commit routinely emits several finals back to back, and the
        // live transcript appends them in arrival order without ever re-sorting,
        // so a swap here is Speaker B's row drawn above Speaker A's. The
        // 2026-08-07 gap hunt measured the old thread-per-event shape inverting
        // a three-event burst in ~14% of trials on an idle machine; making the
        // first job the slowest turns that 14% into a certainty, so the
        // assertion below is not a coin toss.
        let emitter = SessionEmitter::new("burst");
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let (ran, finished) = mpsc::channel();
        let submission_started = std::time::Instant::now();
        for (index, work_ms) in [90u64, 60, 30].into_iter().enumerate() {
            let delivered = Arc::clone(&delivered);
            let ran = ran.clone();
            assert!(emitter.submit_lossless(
                Box::new(move || {
                    std::thread::sleep(Duration::from_millis(work_ms));
                    delivered.lock().unwrap().push(index);
                    let _ = ran.send(());
                }),
                16,
                Duration::from_secs(1),
            ));
        }
        // The deadlock guard the per-event spawn was written for: handing over
        // three emissions must not cost the caller even the first job's work.
        assert!(
            submission_started.elapsed() < Duration::from_millis(50),
            "submitting must not wait on the emitter"
        );
        for _ in 0..3 {
            finished
                .recv_timeout(Duration::from_secs(5))
                .expect("every submitted emission runs");
        }
        assert_eq!(*delivered.lock().unwrap(), vec![0, 1, 2]);
    }

    #[test]
    fn final_partial_and_terminal_barrier_share_one_fifo() {
        use std::sync::Mutex;

        let emitter = SessionEmitter::new("fifo");
        let delivered = Arc::new(Mutex::new(Vec::new()));
        for (event, partial) in [("final", false), ("partial", true), ("barrier", false)] {
            let delivered = Arc::clone(&delivered);
            let job = Box::new(move || {
                if event == "final" {
                    std::thread::sleep(Duration::from_millis(25));
                }
                delivered.lock().unwrap().push(event);
            });
            assert!(if partial {
                emitter.submit_partial(Some("turn-a".to_string()), job, 16)
            } else {
                emitter.submit_lossless(job, 16, Duration::from_secs(1))
            });
        }

        assert!(
            emitter.drain(Duration::from_secs(2)),
            "FIFO acknowledgement should arrive after the terminal marker"
        );
        assert_eq!(
            *delivered.lock().unwrap(),
            vec!["final", "partial", "barrier"]
        );
    }

    #[test]
    fn ordered_barrier_is_visible_after_the_preceding_event() {
        use std::sync::Mutex;
        use tauri::Listener;

        let app = tauri::test::mock_app();
        let buffer = LiveTranscriptBuffer::new("ordered-emitter-test".to_string());
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&delivered);
        app.handle().listen("ordered-emitter-test", move |event| {
            sink.lock().unwrap().push(event.payload().to_string());
        });

        assert!(emit_ordered_lossless(
            app.handle(),
            Some(&buffer),
            "ordered-emitter-test",
            "final",
        ));
        assert!(emit_ordered_barrier(
            app.handle(),
            &buffer,
            "ordered-emitter-test",
            "barrier",
            Duration::from_secs(2),
        ));

        assert_eq!(
            *delivered.lock().unwrap(),
            vec!["\"final\"".to_string(), "\"barrier\"".to_string()]
        );
    }

    #[test]
    fn cross_vendor_acceptance_ordered_barrier_seals_the_session_against_late_events() {
        use std::sync::Mutex;
        use tauri::Listener;

        let app = tauri::test::mock_app();
        let buffer = LiveTranscriptBuffer::new("cross-vendor-terminal".to_string());
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&delivered);
        app.handle().listen("cross-vendor-terminal", move |event| {
            sink.lock().unwrap().push(event.payload().to_string());
        });

        assert!(emit_ordered_lossless(
            app.handle(),
            Some(&buffer),
            "cross-vendor-terminal",
            "final",
        ));
        assert!(emit_ordered_barrier(
            app.handle(),
            &buffer,
            "cross-vendor-terminal",
            "barrier",
            Duration::from_secs(2),
        ));
        assert!(
            !emit_ordered_lossless(
                app.handle(),
                Some(&buffer),
                "cross-vendor-terminal",
                "late-final",
            ),
            "an event was accepted after the unique terminal barrier"
        );
        assert!(
            !emit_ordered_partial(
                app.handle(),
                Some(&buffer),
                "cross-vendor-terminal",
                Some("turn-0123456789abcdef0123456789abcdef"),
                "late-partial",
            ),
            "a partial was accepted after the unique terminal barrier"
        );
        assert!(
            !emit_ordered_barrier(
                app.handle(),
                &buffer,
                "cross-vendor-terminal",
                "second-barrier",
                Duration::from_millis(25),
            ),
            "the session accepted a second terminal barrier"
        );
        std::thread::sleep(Duration::from_millis(25));
        assert_eq!(
            *delivered.lock().unwrap(),
            vec!["\"final\"".to_string(), "\"barrier\"".to_string()]
        );
    }

    #[test]
    fn adjacent_partials_coalesce_latest_without_crossing_a_final() {
        let emitter = SessionEmitter::new("partial-coalesce");
        let (release, blocked) = mpsc::sync_channel(0);
        assert!(emitter.submit_lossless(
            Box::new(move || {
                let _ = blocked.recv();
            }),
            1,
            Duration::from_secs(1),
        ));
        let delivered = Arc::new(Mutex::new(Vec::new()));
        for text in ["old", "new"] {
            let delivered = Arc::clone(&delivered);
            assert!(emitter.submit_partial(
                Some("turn-a".to_string()),
                Box::new(move || delivered.lock().unwrap().push(text)),
                text.len(),
            ));
        }
        let boundary = Arc::clone(&delivered);
        assert!(emitter.submit_lossless(
            Box::new(move || boundary.lock().unwrap().push("final")),
            5,
            Duration::from_secs(1),
        ));
        let after = Arc::clone(&delivered);
        assert!(emitter.submit_partial(
            Some("turn-a".to_string()),
            Box::new(move || after.lock().unwrap().push("after-final")),
            11,
        ));
        release.send(()).unwrap();
        assert!(emitter.drain(Duration::from_secs(2)));
        assert_eq!(
            *delivered.lock().unwrap(),
            vec!["new", "final", "after-final"]
        );
    }

    #[test]
    fn lossless_saturation_fails_closed_without_exceeding_count_or_bytes() {
        let emitter = SessionEmitter::new("saturation");
        let (release, blocked) = mpsc::sync_channel(0);
        assert!(emitter.submit_lossless(
            Box::new(move || {
                let _ = blocked.recv();
            }),
            1,
            Duration::from_secs(1),
        ));
        for _ in 1..LIVE_EVENT_JOB_CAP {
            assert!(emitter.submit_lossless(Box::new(|| {}), 1, Duration::from_secs(1)));
        }
        assert!(!emitter.submit_lossless(Box::new(|| {}), 1, Duration::from_millis(5)));
        let (jobs, bytes, failed) = emitter.bounds();
        assert_eq!(jobs, LIVE_EVENT_JOB_CAP);
        assert!(bytes <= LIVE_EVENT_BYTE_CAP);
        assert!(failed);
        release.send(()).unwrap();
    }

    #[test]
    fn one_payload_cannot_exceed_the_byte_cap() {
        let emitter = SessionEmitter::new("byte-cap");
        assert!(!emitter.submit_lossless(
            Box::new(|| {}),
            LIVE_EVENT_PAYLOAD_CAP + 1,
            Duration::from_millis(5),
        ));
        let (jobs, bytes, failed) = emitter.bounds();
        assert_eq!((jobs, bytes, failed), (0, 0, true));
    }

    #[test]
    fn saturated_session_barrier_fails_and_marks_evidence_incomplete() {
        let app = tauri::test::mock_app();
        let buffer = LiveTranscriptBuffer::new("barrier-saturation".to_string());
        let (release, blocked) = mpsc::sync_channel(0);
        assert!(buffer.ordered_emitter().submit_lossless(
            Box::new(move || {
                let _ = blocked.recv();
            }),
            1,
            Duration::from_secs(1),
        ));
        for _ in 1..LIVE_EVENT_JOB_CAP {
            assert!(buffer.ordered_emitter().submit_lossless(
                Box::new(|| {}),
                1,
                Duration::from_secs(1),
            ));
        }
        assert!(!buffer.ordered_emitter().submit_lossless(
            Box::new(|| {}),
            1,
            Duration::from_millis(5),
        ));
        assert!(!emit_ordered_barrier(
            app.handle(),
            &buffer,
            "barrier-saturation-test",
            "terminal",
            Duration::from_millis(20),
        ));
        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            "incomplete"
        );
        release.send(()).unwrap();
    }

    #[test]
    fn boundary_advisory_sidecar_is_two_slot_nonblocking_and_never_marks_incomplete() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("advisory-two-slot".into()));
        let completion_before = buffer.stream_evidence_snapshot().completion_state;
        let sidecar = BoundaryAdvisorySidecar::new_for_test(7);
        sidecar.pause_for_test();
        assert!(
            sidecar.worker_started_for_test(),
            "advisory worker thread did not spawn, so this test's premise never held"
        );

        // Filling the queue is this test's setup, not its subject, and a submit
        // is allowed to decline: it takes the state lock with `try_lock` and
        // answers false rather than wait, which is the very property the
        // measurement below checks. A paused worker still re-takes that lock on
        // each pass of its loop, so a setup submit loses the race every so often
        // — 7 runs in 10 on a loaded machine. Retry the setup until it lands.
        // Nothing here is weakened: the rejection under test is a *stale
        // generation*, which no amount of retrying would ever accept.
        let fill = |kind, generation| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if sidecar.try_submit(kind, generation, Arc::downgrade(&buffer)) {
                    return;
                }
                std::thread::yield_now();
            }
            panic!("queue never accepted a {kind:?} submit within 5 s");
        };
        fill(BoundaryAdvisory::SpeakerUpdated, 7);
        fill(BoundaryAdvisory::SpeakerUpdated, 7);
        fill(BoundaryAdvisory::SpeakerHeal, 7);
        // A rejected submit must cost nothing — it must not wait for a slot and
        // must not sleep-and-retry. Measured, the call is 41-166 ns; the 5 ms
        // bound below is thirty thousand times that, so it can only ever be
        // tripped by this thread being descheduled mid-measurement, which is
        // routine under nextest's parallel runner and says nothing about the
        // code. Preemption is a one-sided error — it can inflate a reading but
        // never shrink one — so take the smallest of several readings. An
        // implementation that genuinely blocked or slept would be slow in every
        // sample and still fails; jitter in one sample no longer reds the suite.
        let mut fastest_rejection = Duration::MAX;
        for _ in 0..5 {
            let started = Instant::now();
            assert!(!sidecar.try_submit(
                BoundaryAdvisory::SpeakerUpdated,
                6,
                Arc::downgrade(&buffer),
            ));
            fastest_rejection = fastest_rejection.min(started.elapsed());
        }
        assert!(
            fastest_rejection < Duration::from_millis(5),
            "a rejected submit waited: fastest of 5 attempts was {fastest_rejection:?}"
        );
        assert_eq!(sidecar.pending_for_test(), (true, true));
        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            completion_before
        );
        sidecar.release_for_test();
    }

    #[test]
    fn boundary_heal_retries_three_times_and_generation_rollover_drops_stale_retry() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("advisory-retry".into()));
        let completion_before = buffer.stream_evidence_snapshot().completion_state;
        let sidecar = BoundaryAdvisorySidecar::new_for_test(9);
        sidecar.fail_next_emits_for_test(4);
        assert!(sidecar.try_submit(BoundaryAdvisory::SpeakerHeal, 9, Arc::downgrade(&buffer),));
        sidecar.wait_for_attempts_for_test(4);
        // Ask whether the heal was ever armed, not whether it happens to be
        // armed at the instant we look. `pending_heal_generation` is claimed and
        // zeroed by the worker, so polling it is a race: spinning won it,
        // sleeping 1 ms lost it 5 times out of 5, and neither is a test
        // (LUM-0222). The latch cannot be missed.
        let dirty_deadline = Instant::now() + Duration::from_secs(1);
        while !sidecar.heal_was_armed_for_test() && Instant::now() < dirty_deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(sidecar.heal_was_armed_for_test());
        sidecar.advance_generation(10);
        assert!(!sidecar.heal_dirty_for_test());
        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            completion_before
        );
    }

    #[test]
    fn boundary_heal_try_lock_collision_eventually_self_heals_without_later_submit() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("advisory-eventual-heal".into()));
        let completion_before = buffer.stream_evidence_snapshot().completion_state;

        let collision = BoundaryAdvisorySidecar::new_for_test(11);
        collision.force_emit_success_for_test();
        assert!(collision.collide_submit_for_test(
            BoundaryAdvisory::SpeakerHeal,
            11,
            Arc::downgrade(&buffer),
        ));
        collision.wait_for_attempts_for_test(1);
        let healed_deadline = Instant::now() + Duration::from_secs(2);
        while collision.heal_dirty_for_test() && Instant::now() < healed_deadline {
            std::thread::yield_now();
        }
        assert_eq!(
            collision.attempts_for_test(),
            1,
            "dirty collision must self-wake"
        );
        assert!(!collision.heal_dirty_for_test());

        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            completion_before
        );
    }

    #[test]
    fn boundary_heal_primary_contention_never_blocks_acoustic_tail() {
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "advisory-double-contention".into(),
        ));
        let weak = Arc::downgrade(&buffer);
        let sidecar = Arc::new(BoundaryAdvisorySidecar::new_for_test(21));
        sidecar.force_emit_success_for_test();

        let shared = Arc::clone(&sidecar.shared);
        let (locks_held_tx, locks_held_rx) = mpsc::channel();
        let (release_locks_tx, release_locks_rx) = mpsc::channel();
        let holder = std::thread::spawn(move || {
            let _primary = shared
                .state
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            locks_held_tx.send(()).unwrap();
            release_locks_rx.recv().unwrap();
        });
        locks_held_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("the ordinary advisory state is contended");

        let submitting = Arc::clone(&sidecar);
        let submit_buffer = Arc::downgrade(&buffer);
        let (submit_tx, submit_rx) = mpsc::channel();
        let (tail_tx, tail_rx) = mpsc::channel();
        let acoustic = std::thread::spawn(move || {
            let started = Instant::now();
            let accepted = submitting.try_submit(BoundaryAdvisory::SpeakerHeal, 21, submit_buffer);
            let elapsed = started.elapsed();
            let _ = submit_tx.send((accepted, elapsed));
            let _ = tail_tx.send(elapsed);
        });

        let immediate_submit = submit_rx.recv_timeout(Duration::from_millis(5)).ok();
        let immediate_tail = tail_rx.recv_timeout(Duration::from_millis(250)).ok();
        release_locks_tx.send(()).unwrap();
        holder.join().unwrap();
        acoustic.join().unwrap();
        let completed = immediate_submit.or_else(|| submit_rx.try_recv().ok());

        sidecar.wait_for_attempts_for_test(1);
        let healed_deadline = Instant::now() + Duration::from_secs(2);
        while sidecar.heal_dirty_for_test() && Instant::now() < healed_deadline {
            std::thread::yield_now();
        }
        assert!(
            completed
                .is_some_and(|(accepted, elapsed)| accepted && elapsed < Duration::from_millis(5)),
            "primary contention blocked the lock-free heal submit: {completed:?}"
        );
        assert!(
            immediate_tail.is_some_and(|elapsed| elapsed < Duration::from_millis(250)),
            "double contention delayed the acoustic tail: {immediate_tail:?}"
        );
        assert_eq!(sidecar.attempts_for_test(), 1);
        assert!(!sidecar.heal_dirty_for_test());

        drop(buffer);
        let owner_deadline = Instant::now() + Duration::from_millis(20);
        while weak.strong_count() != 0 && Instant::now() < owner_deadline {
            std::thread::yield_now();
        }
        assert_eq!(weak.strong_count(), 0);
    }

    #[test]
    fn boundary_heal_cas_preserves_concurrent_current_intent_and_rejects_stale_rearm() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("advisory-cas-races".into()));
        let sidecar = BoundaryAdvisorySidecar::new_for_test(31);
        sidecar.force_emit_success_for_test();
        sidecar.pause_after_heal_claim_for_test();
        assert!(sidecar.try_submit(BoundaryAdvisory::SpeakerHeal, 31, Arc::downgrade(&buffer),));
        sidecar.wait_for_heal_claim_for_test();
        assert!(sidecar.try_submit(BoundaryAdvisory::SpeakerHeal, 31, Arc::downgrade(&buffer),));
        sidecar.release_after_heal_claim_for_test();
        sidecar.wait_for_attempts_for_test(2);
        assert_eq!(sidecar.attempts_for_test(), 2);
        assert!(!sidecar.heal_dirty_for_test());

        let stale = BoundaryAdvisorySidecar::new_for_test(41);
        stale.force_emit_success_for_test();
        stale.pause_after_heal_claim_for_test();
        assert!(stale.try_submit(BoundaryAdvisory::SpeakerHeal, 41, Arc::downgrade(&buffer),));
        stale.wait_for_heal_claim_for_test();
        stale.advance_generation(42);
        assert!(!stale.try_submit(BoundaryAdvisory::SpeakerHeal, 41, Arc::downgrade(&buffer),));
        assert!(stale.try_submit(BoundaryAdvisory::SpeakerHeal, 42, Arc::downgrade(&buffer),));
        stale.release_after_heal_claim_for_test();
        stale.wait_for_attempts_for_test(1);
        assert_eq!(stale.attempts_for_test(), 1);
        assert!(!stale.heal_dirty_for_test());
    }

    #[test]
    fn boundary_delayed_rearm_cannot_publish_after_generation_advance_or_spin() {
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "advisory-delayed-rearm-race".into(),
        ));
        let sidecar = BoundaryAdvisorySidecar::new_for_test(41);
        sidecar.force_emit_success_for_test();
        sidecar.fail_next_emits_for_test(4);
        sidecar.pause_before_delayed_rearm_publish_for_test();
        assert!(sidecar.try_submit(BoundaryAdvisory::SpeakerHeal, 41, Arc::downgrade(&buffer),));
        sidecar.wait_for_delayed_rearm_publish_for_test();
        let waits_before_release = sidecar.wait_entries_for_test();
        sidecar.advance_generation(42);
        sidecar.release_delayed_rearm_publish_for_test();

        let idle_deadline = Instant::now() + Duration::from_millis(250);
        while (sidecar.pending_heal_generation_for_test() != 0
            || sidecar.wait_entries_for_test() == waits_before_release)
            && Instant::now() < idle_deadline
        {
            std::thread::yield_now();
        }
        assert_eq!(
            sidecar.pending_heal_generation_for_test(),
            0,
            "old delayed rearm survived reconnect; mismatched claims={}",
            sidecar.mismatched_pending_claims_for_test(),
        );
        assert!(
            sidecar.wait_entries_for_test() > waits_before_release,
            "worker did not return to its idle wait; mismatched claims={}",
            sidecar.mismatched_pending_claims_for_test(),
        );
        assert_eq!(
            sidecar.mismatched_pending_claims_for_test(),
            0,
            "the retired generation must be withdrawn before it becomes claimable",
        );
        assert_eq!(
            sidecar.attempts_for_test(),
            4,
            "old generation emitted late"
        );

        assert!(sidecar.try_submit(BoundaryAdvisory::SpeakerHeal, 42, Arc::downgrade(&buffer),));
        sidecar.wait_for_attempts_for_test(5);
        assert_eq!(sidecar.attempts_for_test(), 5);
        assert_eq!(sidecar.pending_heal_generation_for_test(), 0);
    }

    #[test]
    fn boundary_heal_retry_exhaustion_eventually_self_heals_without_later_submit() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("advisory-exhausted-heal".into()));
        let completion_before = buffer.stream_evidence_snapshot().completion_state;
        let exhausted = BoundaryAdvisorySidecar::new_for_test(12);
        exhausted.fail_next_emits_for_test(3);
        exhausted.force_emit_success_for_test();
        let submit_deadline = Instant::now() + Duration::from_millis(20);
        while !exhausted.try_submit(BoundaryAdvisory::SpeakerHeal, 12, Arc::downgrade(&buffer))
            && Instant::now() < submit_deadline
        {
            std::thread::yield_now();
        }
        exhausted.wait_for_attempts_for_test(4);
        let healed_deadline = Instant::now() + Duration::from_secs(2);
        while exhausted.heal_dirty_for_test() && Instant::now() < healed_deadline {
            std::thread::yield_now();
        }
        assert_eq!(
            exhausted.attempts_for_test(),
            4,
            "a dirty heal must receive a later bounded wake after one retry batch is exhausted"
        );
        assert!(!exhausted.heal_dirty_for_test());
        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            completion_before
        );
    }

    #[test]
    fn boundary_advisory_drops_session_arc_before_backoff_sleep() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("advisory-weak-backoff".into()));
        let weak = Arc::downgrade(&buffer);
        let sidecar = BoundaryAdvisorySidecar::new_for_test(13);
        sidecar.pause_for_test();
        sidecar.fail_next_emits_for_test(3);
        let submit_deadline = Instant::now() + Duration::from_millis(20);
        while !sidecar.try_submit(BoundaryAdvisory::SpeakerHeal, 13, Arc::downgrade(&buffer))
            && Instant::now() < submit_deadline
        {
            std::thread::yield_now();
        }
        assert_eq!(sidecar.pending_for_test(), (false, true));
        sidecar.release_for_test();
        sidecar.wait_for_attempts_for_test(1);
        drop(buffer);
        let release_deadline = Instant::now() + Duration::from_millis(20);
        while weak.strong_count() != 0 && Instant::now() < release_deadline {
            std::thread::yield_now();
        }
        let released_before_backoff = weak.strong_count() == 0;
        sidecar.wait_for_attempts_for_test(3);
        let cleanup_deadline = Instant::now() + Duration::from_millis(400);
        while weak.strong_count() != 0 && Instant::now() < cleanup_deadline {
            std::thread::yield_now();
        }
        assert!(
            released_before_backoff,
            "advisory worker retained the session Arc across its retry backoff"
        );
    }

    #[test]
    fn production_stop_and_reconnect_invalidate_queued_advisories_without_late_emit() {
        for reconnect in [false, true] {
            let buffer = Arc::new(LiveTranscriptBuffer::new(format!(
                "advisory-lifecycle-{}",
                if reconnect { "reconnect" } else { "stop" }
            )));
            let completion_before = buffer.stream_evidence_snapshot().completion_state;
            let first = buffer.begin_vendor_epoch("soniox");
            assert!(buffer.activate_soniox_boundary_epoch(&first));
            let sidecar = &buffer.ordered_emitter().boundary_advisory;
            sidecar.pause_for_test();
            sidecar.force_emit_success_for_test();
            assert!(sidecar.try_submit(BoundaryAdvisory::SpeakerHeal, 1, Arc::downgrade(&buffer),));

            if reconnect {
                let next = buffer.begin_vendor_epoch("soniox");
                assert!(buffer.activate_soniox_boundary_epoch(&next));
            } else {
                buffer.request_soniox_boundary_stop();
            }
            sidecar.release_for_test();
            sidecar.wait_for_attempts_for_test(1);
            let attempts = sidecar.attempts_for_test();
            if !reconnect {
                buffer.finish_soniox_boundary_stop();
            }
            assert_eq!(
                attempts, 0,
                "retired advisory emitted after lifecycle invalidation"
            );
            assert!(!sidecar.heal_dirty_for_test());
            assert_eq!(
                buffer.stream_evidence_snapshot().completion_state,
                completion_before
            );
        }
    }

    #[test]
    fn provider_json_is_rejected_before_parse_above_the_transport_cap() {
        assert_eq!(
            parse_bounded_provider_json(&"x".repeat(MAX_INBOUND_EVENT_BYTES + 1)),
            Err("provider_event_oversize")
        );
        assert_eq!(
            parse_bounded_provider_json("{not-json}"),
            Err("provider_event_invalid_json")
        );
        assert_eq!(
            parse_bounded_provider_json("{\"ok\":true}").expect("small valid provider event")["ok"],
            true
        );
    }

    #[test]
    fn a_stalled_noisy_session_cannot_block_or_satisfy_another_session() {
        let noisy = SessionEmitter::new("noisy");
        let quiet = SessionEmitter::new("quiet");
        let (release, blocked) = mpsc::sync_channel(0);
        assert!(noisy.submit_lossless(
            Box::new(move || {
                let _ = blocked.recv();
            }),
            1,
            Duration::from_secs(1),
        ));
        for index in 0..64 {
            assert!(noisy.submit_partial(
                Some("turn-noisy".to_string()),
                Box::new(move || {
                    let _ = index;
                }),
                8,
            ));
        }
        let ran = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&ran);
        assert!(quiet.submit_lossless(
            Box::new(move || {
                observed.fetch_add(1, Ordering::SeqCst);
            }),
            1,
            Duration::from_secs(1),
        ));
        assert!(quiet.drain(Duration::from_secs(1)));
        assert_eq!(ran.load(Ordering::SeqCst), 1);
        assert_eq!(
            noisy.bounds().0,
            2,
            "one running job plus one coalesced partial"
        );
        release.send(()).unwrap();
    }

    #[test]
    fn samples_convert_to_audio_ms_on_the_capture_clock() {
        assert_eq!(samples_to_ms(48_000, 48_000), 1_000);
        assert_eq!(samples_to_ms(960, 48_000), 20);
        assert_eq!(samples_to_ms(1_600, 16_000), 100);
        assert_eq!(samples_to_ms(100, 0), 0);
    }

    #[test]
    fn model_control_tokens_are_recognized_without_catching_ordinary_speech() {
        assert!(is_provider_control_token("<|en|>"));
        assert!(is_provider_control_token("  <|nospeech|> "));
        assert!(is_provider_control_token("<|0.00|>"));
        // Not a control token: empty interior, embedded whitespace, unbounded
        // length, or ordinary speech that merely uses the characters.
        assert!(!is_provider_control_token("<||>"));
        assert!(!is_provider_control_token("<|two words|>"));
        assert!(!is_provider_control_token(&format!(
            "<|{}|>",
            "a".repeat(64)
        )));
        assert!(!is_provider_control_token("<"));
        assert!(!is_provider_control_token("a < b"));
        assert!(!is_provider_control_token("pipe | operator"));
        assert!(!is_provider_control_token(""));
    }

    #[test]
    fn control_tokens_are_stripped_while_ordinary_speech_is_untouched() {
        assert_eq!(
            sanitize_provider_transcript_text("<|en|> Alice ships"),
            "Alice ships"
        );
        assert_eq!(
            sanitize_provider_transcript_text("Alice <|nospeech|> ships"),
            "Alice ships"
        );
        assert_eq!(sanitize_provider_transcript_text("<|en|>"), "");
        // Untouched: no control token present, so spacing is preserved verbatim.
        assert_eq!(
            sanitize_provider_transcript_text("Use a < b and the pipe | operator"),
            "Use a < b and the pipe | operator"
        );
        assert_eq!(
            sanitize_provider_transcript_text("double  space stays"),
            "double  space stays"
        );
        // An unterminated or non-token `<|` run is speech, not a marker.
        assert_eq!(
            sanitize_provider_transcript_text("he wrote <| then stopped"),
            "he wrote <| then stopped"
        );
        assert_eq!(
            sanitize_provider_transcript_text("<|two words|> stay"),
            "<|two words|> stay"
        );
    }
}
