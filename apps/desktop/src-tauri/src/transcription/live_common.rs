//! Shared scaffolding for the alternate live-STT streamers (Soniox, ElevenLabs).
//! The mature Speechmatics streamer predates this and keeps its own copies; new
//! backends build on these so the audio-path constants, event shapes, and
//! backpressure math stay identical across vendors.

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, OnceLock,
    },
    time::Duration,
};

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
    pub server_emitted_at_ms: i64,
}

pub fn wall_clock_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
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

/// One queued emission. Type-erased so a single queue carries every payload
/// shape the vendors emit.
type EmitJob = Box<dyn FnOnce() + Send + 'static>;

/// The one thread every live event is posted from.
///
/// This was a `std::thread::spawn` per emission, which gave the WebView no
/// order at all: `AppHandle::emit` off the main thread always falls through to
/// `proxy.send_event`, so arrival order was decided by whichever detached
/// thread reached the proxy first. The 2026-08-07 gap hunt measured that shape
/// inverting a two-event burst in ~2% of trials and a three-event burst in ~14%
/// on an idle machine — and back-to-back bursts are the ordinary case, because
/// ElevenLabs' `commit_segment` emits one final per speaker-split turn in a
/// tight loop and Soniox's receive loop flushes mid-token-loop on a speaker
/// switch. The live transcript appends finals in arrival order and does not
/// re-sort while recording, so an inversion is two speakers' rows swapped in
/// front of the reader, until the meeting is persisted and refetched
/// `ORDER BY start_ms` and the text visibly rewrites itself.
///
/// A single thread keeps the property the per-event spawn existed for — the
/// caller never touches the WebView, so a stop-time worker join cannot deadlock
/// it — and adds a total order on top.
struct OrderedEmitter {
    jobs: mpsc::Sender<EmitJob>,
}

impl OrderedEmitter {
    fn new() -> Self {
        let (jobs, queue) = mpsc::channel::<EmitJob>();
        if let Err(e) = std::thread::Builder::new()
            .name("lumen-live-emitter".into())
            .spawn(move || {
                for job in queue {
                    job();
                }
            })
        {
            // The receiver was dropped with the failed spawn, so every `submit`
            // from here on takes the fallback arm below.
            log::warn!("[live-emit] emitter thread failed to spawn: {e}");
        }
        Self { jobs }
    }

    /// Queue one emission. Never blocks: the queue is unbounded, so this
    /// returns as soon as the job is handed over.
    fn submit(&self, job: EmitJob) {
        if let Err(mpsc::SendError(job)) = self.jobs.send(job) {
            // No emitter thread — it failed to spawn, or it panicked inside an
            // emit. An unordered event still beats a dropped one.
            std::thread::spawn(job);
        }
    }
}

/// Process-wide rather than per-session, because the order that matters is the
/// one the WebView sees across event types: a `speaker-updated` overtaking the
/// `transcript-segment` it renames is the same defect as two swapped rows.
static LIVE_EMITTER: OnceLock<OrderedEmitter> = OnceLock::new();

/// Emit off the async runtime so a stop-time worker join can never deadlock the
/// WebView (the same guard the Speechmatics streamer uses for finals), and in
/// submission order — see `OrderedEmitter`.
pub fn emit_nonblocking<R: tauri::Runtime, S: Serialize + Send + 'static + Clone>(
    app: &tauri::AppHandle<R>,
    event: &'static str,
    payload: S,
) {
    let app = app.clone();
    LIVE_EMITTER
        .get_or_init(OrderedEmitter::new)
        .submit(Box::new(move || {
            let _ = app.emit(event, payload);
        }));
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
    fn backoff_is_bounded_exponential() {
        assert_eq!(reconnect_backoff_ms(1), 500);
        assert_eq!(reconnect_backoff_ms(5), 8_000);
        assert_eq!(reconnect_backoff_ms(9), 8_000);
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
        let emitter = OrderedEmitter::new();
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let (ran, finished) = mpsc::channel();
        let submission_started = std::time::Instant::now();
        for (index, work_ms) in [90u64, 60, 30].into_iter().enumerate() {
            let delivered = Arc::clone(&delivered);
            let ran = ran.clone();
            emitter.submit(Box::new(move || {
                std::thread::sleep(Duration::from_millis(work_ms));
                delivered.lock().unwrap().push(index);
                let _ = ran.send(());
            }));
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

// ---------------------------------------------------------------------------
// Shared speaker-attribution helpers (moved from elevenlabs.rs for reuse
// by local and moonshine vendors). Two vendors now need word-level speaker
// splits, so this logic lives in exactly one place.
// ---------------------------------------------------------------------------

/// One decoded word with its time bounds and whether it is lexical speech
/// (vs punctuation / control). Mirrors elevenlabs.rs:TimedWord so the split
/// helper stays vendor-neutral.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TimedWord {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub lexical: bool,
    pub logprob: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CommittedSegment {
    pub text: String,
    pub language: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub words: Vec<TimedWord>,
}

impl CommittedSegment {
    pub(crate) fn confidence(&self) -> Option<f64> {
        let values = self.words.iter().filter_map(|word| word.logprob);
        let (sum, count) = values.fold((0.0, 0usize), |(sum, count), value| {
            (sum + value, count + 1)
        });
        (count > 0).then(|| sum / count as f64)
    }

    pub(crate) fn lexical_evidence(&self) -> Vec<crate::db::TranscriptLexicalEvidenceJson> {
        self.words
            .iter()
            .filter(|word| word.lexical)
            .map(|word| crate::db::TranscriptLexicalEvidenceJson {
                text: word.text.clone(),
                start_ms: word.start_ms,
                end_ms: word.end_ms,
                score: word.logprob,
            })
            .collect()
    }
}

pub(crate) struct AttributedCommittedSegment {
    pub segment: CommittedSegment,
    pub speaker_id: Option<String>,
}

/// Derive (start_ms, end_ms, speaker_id) for a *partial* hypothesis that has
/// no vendor timestamps yet. Uses the previous commit's end as the start and
/// the tap's sent-audio clock for the end, scoped to the local context window.
/// Returns (0,0,None) when untimed.
pub(crate) fn partial_bounds_and_speaker(
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    last_committed_end_ms: i64,
) -> (i64, i64, Option<String>) {
    const UNTIMED: (i64, i64, Option<String>) = (0, 0, None);
    let Some(buf) = live_buffer else {
        return UNTIMED;
    };
    let start_ms = last_committed_end_ms.max(0);
    let Some(end_ms) = buf
        .stream_evidence_snapshot()
        .sent_audio_ms
        .filter(|sent_ms| *sent_ms > start_ms)
    else {
        return UNTIMED;
    };
    let scoped_start_ms = start_ms.max(end_ms - buf.local_context_advance_ms());
    (
        start_ms,
        end_ms,
        buf.local_speaker_at(scoped_start_ms, end_ms),
    )
}

/// ElevenLabs Realtime has no diarization and can commit a long block
/// containing several people. Split its timestamped words at the local
/// acoustic timeline's speaker changes before creating durable rows;
/// otherwise one max-overlap lookup could assign the entire block to one person.
/// This is shared by local and moonshine, which are also no-diarization
/// vendors with word timestamps.
pub(crate) fn split_committed_segment_by_speaker(
    segment: CommittedSegment,
    mut speaker_at: impl FnMut(i64, i64) -> Option<String>,
) -> Vec<AttributedCommittedSegment> {
    if segment.words.is_empty() {
        return vec![AttributedCommittedSegment {
            segment,
            speaker_id: None,
        }];
    }

    let authoritative_text = segment.text.clone();
    let language = segment.language.clone();
    let mut turns = Vec::new();
    let mut current_words = Vec::<TimedWord>::new();
    let mut current_speaker: Option<String> = None;

    let flush = |words: &mut Vec<TimedWord>,
                 speaker_id: &mut Option<String>,
                 turns: &mut Vec<AttributedCommittedSegment>| {
        if words.is_empty() {
            return;
        }
        let text = words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<String>();
        let start_ms = words.first().map(|word| word.start_ms).unwrap_or(0);
        let end_ms = words.last().map(|word| word.end_ms).unwrap_or(start_ms);
        turns.push(AttributedCommittedSegment {
            segment: CommittedSegment {
                text: text.trim().to_string(),
                language: language.clone(),
                start_ms,
                end_ms,
                words: std::mem::take(words),
            },
            speaker_id: speaker_id.take(),
        });
    };

    for word in segment.words {
        let observed = speaker_at(word.start_ms, word.end_ms);
        let is_boundary_neutral = word.end_ms <= word.start_ms
            || !word
                .text
                .chars()
                .any(|character| character.is_alphanumeric());
        let speaker = if is_boundary_neutral {
            observed.or_else(|| current_speaker.clone())
        } else {
            observed
        };
        if !current_words.is_empty() && speaker != current_speaker {
            flush(&mut current_words, &mut current_speaker, &mut turns);
        }
        current_speaker = speaker;
        current_words.push(word);
    }
    flush(&mut current_words, &mut current_speaker, &mut turns);

    if turns.len() == 1 {
        turns[0].segment.text = authoritative_text;
    }
    turns
}
