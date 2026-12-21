//! Two-source audio mixer that runs at [`MIXED_RATE`] mono and produces a
//! single time-aligned i16 PCM stream for the WAV writer and the transcription
//! ring.
//!
//! Why this exists: mic + system-audio callbacks each fire on independent
//! clocks at the device native rate (typically 48 kHz). If both wrote into
//! the same WAV writer / ring buffer directly, the output would receive ~2×
//! the nominal sample rate of interleaved chunks — playback would sound wrong
//! length and audibly choppy. The mixer
//! drains both sources at a fixed cadence, sums them sample-by-sample, and
//! is the sole producer for downstream consumers.
//!
//! Side benefits:
//!   - Per-source automatic gain control (loud peaks attenuated, quiet
//!     voices boosted) so the mic and the system audio reach the
//!     transcription engine at comparable, sane levels.
//!   - Stop-time race fix: the WAV writer lives in `Arc<Mutex<Option<...>>>`
//!     and is finalized by the orchestrator after `Mixer::stop()` returns.
//!     No more `Arc::try_unwrap` against in-flight callbacks.

use std::collections::VecDeque;
use std::fs::File;
use std::io::BufWriter;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use hound::WavWriter;

use crate::audio::provenance::ChannelProvenance;
use crate::audio::AudioRingBuffer;

/// Mixer / WAV-storage sample rate.
///
/// **48 kHz mono i16**. The mic and the WASAPI/CoreAudio loopback callbacks
/// almost always deliver 48 kHz native on modern hardware (44.1 kHz on a
/// minority of mics). Storing at 48 kHz lets the `StreamResampler` no-op in
/// the common case — no per-callback resampling, no aliasing artifacts in
/// the saved WAV, and the full audible band (up to ~24 kHz Nyquist) is
/// preserved.
///
/// Previously this was `16_000` to match Speechmatics' wire format. That
/// saved disk footprint at the cost of:
///   1. Audible aliasing in the WAV — linear-interpolation downsampling in
///      `StreamResampler` had no anti-alias filter, so frequencies above
///      8 kHz folded back as a constant low-amplitude hiss. Users heard it
///      as "system-generated noise" during playback.
///   2. Dull / "telephone" voice quality — the 8 kHz brick-wall cut removed
///      the upper formants and sibilance that make voices sound natural.
///
/// The Speechmatics path resamples on the way out
/// (`encode_frame_bytes` → `resample_to_16k`), so the wire format the STT
/// engine sees is unchanged.
pub const MIXED_RATE: u32 = 48_000;
/// Mixer / WAV-write cadence.
///
/// 20 ms (960 samples @ 48 kHz, 320 @ 16 kHz post-downsample) lands in the
/// industry-recommended sweet spot for streaming STT (Deepgram, Speechmatics,
/// AssemblyAI all suggest 20-100 ms audio frames). Going below this added
/// WebSocket framing + tokio scheduling overhead with no measurable
/// server-side latency reduction — Speechmatics re-buffers internally
/// before running inference, so a 10 ms wire frame just becomes a smaller
/// piece of the same server-side buffer.
///
/// The actual capture-to-wire latency win on this codebase comes from the
/// `disable_nagle` flag on the WebSocket connect, not from shrinking the tick.
const TICK_MS: u64 = 20;
const TICK_SAMPLES: usize = (MIXED_RATE as u64 * TICK_MS / 1000) as usize; // 960 @ 48 kHz
/// How much provenance history to retain, in seconds.
///
/// Matched to the turn tap's own window rather than the whole meeting:
/// provenance for a moment whose audio has aged out of the tap cannot be used
/// for anything, and keeping it would be a leak that grows with meeting length.
const PROVENANCE_WINDOW_SECS: u32 = 120;
/// Search far enough back to catch speaker-output → microphone loopback without
/// treating unrelated long-latency audio as a duplicate path.
const MAX_DEECHO_DELAY_MS: u32 = 80;
const MAX_DEECHO_DELAY_SAMPLES: usize =
    (MIXED_RATE as usize * MAX_DEECHO_DELAY_MS as usize) / 1_000;

/// Per-source queue cap (~4 seconds). Hard cap prevents unbounded growth when
/// one capture path runs ahead of the mixer (bursty loopback on Win/macOS).
const MAX_BUFFER_SAMPLES: usize = (MIXED_RATE * 4) as usize;

/// Drop oldest backlog when over capacity so the mixer drains recent audio first.
///
/// Returns how many samples were discarded. This used to return `()` and the
/// loss was invisible: capture audio vanished before it ever reached the WAV
/// writer or the uplink ring, with no counter and no log. That is a second
/// silent-loss path alongside the uplink ring (LUM-0090), and a silent loss is
/// the one failure mode this pipeline must never have.
fn enforce_queue_cap(buf: &mut VecDeque<f32>) -> usize {
    let mut dropped = 0usize;
    while buf.len() > MAX_BUFFER_SAMPLES {
        buf.pop_front();
        dropped += 1;
    }
    dropped
}

/// Mixer tick duration in ms, exposed so the Speechmatics send loop can assert
/// its own frame cadence matches and the two clocks stay aligned tick-for-tick.
#[cfg(test)]
pub(crate) fn tick_ms_for_tests() -> u64 {
    TICK_MS
}

pub type SharedWriter = Arc<Mutex<Option<WavWriter<BufWriter<File>>>>>;

pub struct Mixer {
    state: Arc<MixerState>,
    join: Mutex<Option<JoinHandle<()>>>,
}

struct MixerState {
    mic_buf: Mutex<VecDeque<f32>>,
    sys_buf: Mutex<VecDeque<f32>>,

    has_system: AtomicBool,
    paused: AtomicBool,
    mic_muted: AtomicBool,
    stop_flag: AtomicBool,

    writer: SharedWriter,
    output_ring: Arc<AudioRingBuffer>,
    /// Which channel carried each tick (LUM-0277). Written here because this is
    /// the only place both levels exist before they are summed away; read by
    /// the speaker engine, which otherwise cannot tell the person at this
    /// machine from somebody on the far end.
    provenance: Arc<ChannelProvenance>,
    rms_out: Arc<Mutex<f32>>,

    // Smoothed AGC gain per source (in linear units, multiplied with f32 PCM).
    mic_gain: Mutex<f32>,
    sys_gain: Mutex<f32>,
    /// Smoothed duplicate-mic suppression — avoids step gain jumps per 20 ms tick.
    deecho_gain: Mutex<f32>,
    /// Recent mic samples let duplicate detection compare a system-loopback
    /// chunk to the real acoustic delay, which often spans several 20 ms ticks.
    mic_history: Mutex<VecDeque<f32>>,
    mic_rms_out: Mutex<f32>,
    sys_rms_out: Mutex<f32>,
    /// Capture samples discarded by the per-source queue cap. Counted so the
    /// loss is reportable instead of silent (LUM-0090).
    capture_dropped_samples: AtomicU64,
}

impl Mixer {
    pub fn new(
        writer: SharedWriter,
        output_ring: Arc<AudioRingBuffer>,
        rms_out: Arc<Mutex<f32>>,
        has_system: bool,
    ) -> Self {
        let state = Arc::new(MixerState {
            mic_buf: Mutex::new(VecDeque::with_capacity(MAX_BUFFER_SAMPLES)),
            sys_buf: Mutex::new(VecDeque::with_capacity(MAX_BUFFER_SAMPLES)),
            has_system: AtomicBool::new(has_system),
            paused: AtomicBool::new(false),
            mic_muted: AtomicBool::new(false),
            stop_flag: AtomicBool::new(false),
            writer,
            output_ring,
            provenance: Arc::new(ChannelProvenance::new(
                MIXED_RATE,
                PROVENANCE_WINDOW_SECS,
                TICK_SAMPLES,
            )),
            rms_out,
            mic_gain: Mutex::new(1.0),
            sys_gain: Mutex::new(1.0),
            deecho_gain: Mutex::new(1.0),
            mic_history: Mutex::new(VecDeque::with_capacity(MAX_DEECHO_DELAY_SAMPLES)),
            mic_rms_out: Mutex::new(0.0),
            sys_rms_out: Mutex::new(0.0),
            capture_dropped_samples: AtomicU64::new(0),
        });
        let join_state = Arc::clone(&state);
        let join = std::thread::Builder::new()
            .name("lumen-mixer".into())
            .spawn(move || mixer_loop(join_state))
            .expect("spawn mixer thread");
        Self {
            state,
            join: Mutex::new(Some(join)),
        }
    }

    /// Push f32 mic samples already resampled to `MIXED_RATE` mono.
    /// No-op while paused or after stop. Pushes zeros when mic is muted so
    /// the WAV timestamp stays aligned without recording the speaker's voice.
    pub fn push_mic(&self, samples: &[f32]) {
        if samples.is_empty()
            || self.state.paused.load(Ordering::Relaxed)
            || self.state.stop_flag.load(Ordering::Relaxed)
        {
            return;
        }
        let mut buf = self.state.mic_buf.lock().unwrap();
        if self.state.mic_muted.load(Ordering::Relaxed) {
            buf.extend(std::iter::repeat_n(0.0_f32, samples.len()));
        } else {
            buf.extend(samples);
        }
        let dropped = enforce_queue_cap(&mut buf);
        if dropped > 0 {
            self.state
                .capture_dropped_samples
                .fetch_add(dropped as u64, Ordering::Relaxed);
        }
    }

    pub fn set_mic_muted(&self, muted: bool) {
        self.state.mic_muted.store(muted, Ordering::SeqCst);
    }

    /// Enable / disable fold-in of system-audio samples (loopback). When false,
    /// clears any queued system samples so toggling mid-recording cannot replay old audio.
    pub fn set_has_system(&self, has_system: bool) {
        self.state.has_system.store(has_system, Ordering::SeqCst);
        if !has_system {
            self.state.sys_buf.lock().unwrap().clear();
            self.state.mic_history.lock().unwrap().clear();
        }
    }

    /// Push f32 system-audio samples already resampled to `MIXED_RATE` mono.
    /// No-op while paused or after stop.
    pub fn push_system(&self, samples: &[f32]) {
        if samples.is_empty()
            || self.state.paused.load(Ordering::Relaxed)
            || self.state.stop_flag.load(Ordering::Relaxed)
        {
            return;
        }
        let mut buf = self.state.sys_buf.lock().unwrap();
        buf.extend(samples);
        let dropped = enforce_queue_cap(&mut buf);
        if dropped > 0 {
            self.state
                .capture_dropped_samples
                .fetch_add(dropped as u64, Ordering::Relaxed);
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.state.paused.store(paused, Ordering::SeqCst);
        if paused {
            // Drop whatever was queued so we don't replay it on resume.
            self.state.mic_buf.lock().unwrap().clear();
            self.state.sys_buf.lock().unwrap().clear();
            self.state.mic_history.lock().unwrap().clear();
        }
    }

    /// Signal the mixer to stop. Drains any remaining queued samples first,
    /// then returns once the worker thread has exited.
    pub fn stop(&self) {
        self.state.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.join.lock().unwrap().take() {
            let _ = h.join();
        }
    }

    /// Stop the worker and finalize the WAV writer on this thread (no races with capture).
    pub fn stop_and_finalize(&self) -> Result<(), hound::Error> {
        self.stop();
        let mut guard = self.state.writer.lock().unwrap();
        if let Some(writer) = guard.take() {
            writer.finalize()?;
        }
        Ok(())
    }

    /// The channel-provenance track for this recording (LUM-0277).
    pub fn provenance(&self) -> Arc<ChannelProvenance> {
        Arc::clone(&self.state.provenance)
    }

    pub fn mic_rms(&self) -> f32 {
        *self.state.mic_rms_out.lock().unwrap()
    }

    pub fn system_rms(&self) -> f32 {
        *self.state.sys_rms_out.lock().unwrap()
    }
}

impl Drop for Mixer {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------------------
// Worker
// ---------------------------------------------------------------------------

fn mixer_loop(state: Arc<MixerState>) {
    let tick = Duration::from_millis(TICK_MS);
    let mut next = Instant::now() + tick;
    // Latency instrumentation (LUM-0090): the mixer drains one 20 ms chunk of
    // source audio per 20 ms of wall-clock, so a backlog in the source buffers
    // (a startup ONNX-load stall, or sustained CPU contention from on-device
    // inference) drains only at 1x and becomes a PERSISTENT latency offset that
    // shifts every downstream caption late — identically for every vendor. This
    // rate-limited gauge makes that visible in the logs: a source backlog that
    // stays high, or spins that repeatedly hit the catch-up cap, is the mixer
    // falling behind real time.
    let mut last_lag_log = Instant::now();

    // Hot-path scratch buffers — allocated once per recording, drained and
    // refilled every 20 ms tick. Prior code allocated four fresh `Vec`s per
    // tick (mic chunk, sys chunk, mixed f32, i16 PCM) which on a 60-minute
    // session totals ~720 000 short-lived allocations on the mixer thread.
    // Reusing the buffers keeps the recording allocator-quiet, which matters
    // on Windows / Linux where the system allocator is more contended than
    // macOS's libmalloc.
    let mut mic_chunk: Vec<f32> = Vec::with_capacity(TICK_SAMPLES);
    let mut sys_chunk: Vec<f32> = Vec::with_capacity(TICK_SAMPLES);
    let mut mixed: Vec<f32> = vec![0.0; TICK_SAMPLES];
    let mut i16_mixed: Vec<i16> = vec![0; TICK_SAMPLES];

    // When the worker stalls (CPU contention, long AGC), emit every missed 20 ms
    // tick — capped per spin so one long pause cannot block for seconds.
    const MAX_TICKS_PER_SPIN: u32 = 25; // 500 ms

    while !state.stop_flag.load(Ordering::SeqCst) {
        let now = Instant::now();
        if now < next {
            std::thread::sleep(next - now);
            continue;
        }

        let mut ticks_this_spin = 0u32;
        while now >= next && ticks_this_spin < MAX_TICKS_PER_SPIN {
            if state.stop_flag.load(Ordering::SeqCst) {
                break;
            }

            if state.paused.load(Ordering::SeqCst) {
                // Timeline must keep moving through pause so playback duration
                // matches wall time and transcript offsets stay aligned.
                write_silence_tick(&state, &mut i16_mixed);
            } else if !drain_one_chunk(
                &state,
                &mut mic_chunk,
                &mut sys_chunk,
                &mut mixed,
                &mut i16_mixed,
            ) {
                // Capture briefly underran (resampler warm-up, device callback gap).
                write_silence_tick(&state, &mut i16_mixed);
            }

            next += tick;
            ticks_this_spin += 1;
        }

        // Report mixer lag at most once a second. `backlog` is how much captured
        // audio is waiting to be mixed (→ downstream caption latency); `saturated`
        // means this spin exhausted the catch-up budget, i.e. the mixer could not
        // keep up with real time this pass.
        if last_lag_log.elapsed() >= Duration::from_secs(1) {
            let backlog_samples = {
                let mic = state.mic_buf.lock().unwrap().len();
                let sys = state.sys_buf.lock().unwrap().len();
                mic.max(sys)
            };
            let backlog_secs = backlog_samples as f64 / MIXED_RATE as f64;
            let saturated = ticks_this_spin >= MAX_TICKS_PER_SPIN;
            // Capture loss at the per-source cap is a *pre-mixer* hole: it never
            // reaches the WAV either, so unlike uplink shedding it is not
            // recoverable by re-transcription. It must never pass unreported.
            let dropped = state.capture_dropped_samples.swap(0, Ordering::Relaxed);
            if dropped > 0 {
                log::warn!(
                    "[mixer] capture loss: dropped {:.2}s at the per-source queue cap \
                     (mixer could not keep up with capture; this audio never reaches the \
                     recording and is NOT recoverable by re-transcription)",
                    dropped as f64 / MIXED_RATE as f64,
                );
            }
            if backlog_secs >= 0.4 || saturated {
                log::warn!(
                    "[mixer] latency: source backlog {backlog_secs:.2}s draining at 1x \
                     (persistent = downstream caption lag); catch-up {}",
                    if saturated {
                        "SATURATED (mixer behind real time)"
                    } else {
                        "ok"
                    }
                );
            }
            last_lag_log = Instant::now();
        }
    }

    // Drop any tail still queued — do not append it without matching timeline
    // ticks (that skews sample count vs header rate and sounds slow / crackly).
    state.mic_buf.lock().unwrap().clear();
    state.sys_buf.lock().unwrap().clear();
}

/// Returns true if any samples were written this call.
///
/// `mic_chunk` / `sys_chunk` / `mixed` / `i16_mixed` are scratch buffers
/// owned by the mixer worker thread and reused tick-over-tick — see
/// `mixer_loop`. Treat their contents as undefined on entry; this function
/// `clear()`s them or overwrites them fully before any read.
fn drain_one_chunk(
    state: &MixerState,
    mic_chunk: &mut Vec<f32>,
    sys_chunk: &mut Vec<f32>,
    mixed: &mut Vec<f32>,
    i16_mixed: &mut Vec<i16>,
) -> bool {
    drain_up_to(&state.mic_buf, TICK_SAMPLES, mic_chunk);
    sys_chunk.clear();
    if state.has_system.load(Ordering::Relaxed) {
        drain_up_to(&state.sys_buf, TICK_SAMPLES, sys_chunk);
    }
    if mic_chunk.is_empty() && sys_chunk.is_empty() {
        return false;
    }

    // Loopback (WASAPI / SCK) often arrives in bursts smaller than one mixer tick;
    // running AGC on partial chunks causes gain to pump (rhythmic thumps).
    let mic_gain = if mic_chunk.len() >= TICK_SAMPLES {
        update_agc(&state.mic_gain, mic_chunk)
    } else {
        *state.mic_gain.lock().unwrap()
    };
    let sys_gain = if sys_chunk.len() >= TICK_SAMPLES {
        update_agc(&state.sys_gain, sys_chunk)
    } else {
        *state.sys_gain.lock().unwrap()
    };
    let deecho_target = {
        let history = state.mic_history.lock().unwrap();
        duplicate_mic_suppression(mic_chunk, sys_chunk, &history)
    };
    let deecho_mic_factor = smooth_deecho_gain(&state.deecho_gain, deecho_target);
    append_mic_history(&state.mic_history, mic_chunk);

    // Sum sample-by-sample. Missing samples on either side are zero-padded.
    // Iterator zips elide per-element bounds checks compared to the previous
    // `mic_chunk.get(i).copied().unwrap_or(0.0)` pattern (which compiled to
    // an `Option` dance even when the slice was definitely populated).
    mixed.clear();
    mixed.resize(TICK_SAMPLES, 0.0);
    let mic_g = mic_gain * deecho_mic_factor;
    for (dst, &src) in mixed.iter_mut().zip(mic_chunk.iter()) {
        *dst = src * mic_g;
    }
    for (dst, &src) in mixed.iter_mut().zip(sys_chunk.iter()) {
        *dst += src * sys_gain;
    }
    for slot in mixed.iter_mut() {
        *slot = soft_clip(*slot);
    }

    let mic_sum_sq: f32 = mic_chunk.iter().map(|x| x * x).sum();
    let mic_rms = if mic_chunk.is_empty() {
        0.0
    } else {
        (mic_sum_sq / mic_chunk.len() as f32).sqrt()
    };
    let sys_sum_sq: f32 = sys_chunk.iter().map(|x| x * x).sum();
    let sys_rms = if sys_chunk.is_empty() {
        0.0
    } else {
        (sys_sum_sq / sys_chunk.len() as f32).sqrt()
    };
    *state.mic_rms_out.lock().unwrap() = mic_rms;
    *state.sys_rms_out.lock().unwrap() = sys_rms;
    // The one place both levels are known before the sum erases the
    // difference. Pushed per tick so the provenance clock advances in lockstep
    // with the samples handed to `output_ring` — the same clock the turn tap
    // and every vendor timestamp are on.
    state.provenance.push_tick(TICK_SAMPLES, mic_rms, sys_rms);

    let sum_sq: f32 = mixed.iter().map(|x| x * x).sum();
    let rms = (sum_sq / mixed.len() as f32).sqrt();
    *state.rms_out.lock().unwrap() = rms;

    i16_mixed.clear();
    i16_mixed.extend(
        mixed
            .iter()
            .map(|&s| (s * 32767.0).clamp(-32768.0, 32767.0) as i16),
    );

    if let Some(w) = state.writer.lock().unwrap().as_mut() {
        for &s in i16_mixed.iter() {
            if w.write_sample(s).is_err() {
                log::warn!("[mixer] wav write_sample failed (disk full?)");
                break;
            }
        }
    }

    state.output_ring.push(i16_mixed);
    true
}

/// Emit one zero-filled mixer tick so the WAV sample count tracks real time.
fn write_silence_tick(state: &MixerState, i16_mixed: &mut Vec<i16>) {
    i16_mixed.clear();
    i16_mixed.resize(TICK_SAMPLES, 0);
    // A silent tick still advances the clock. Skipping it here would slide
    // every later provenance answer against the audio by however much silence
    // the meeting contained, which on a real call is most of it.
    state.provenance.push_tick(TICK_SAMPLES, 0.0, 0.0);
    if let Some(w) = state.writer.lock().unwrap().as_mut() {
        for &s in i16_mixed.iter() {
            if w.write_sample(s).is_err() {
                log::warn!("[mixer] wav write_sample failed (disk full?)");
                break;
            }
        }
    }
    state.output_ring.push(i16_mixed);
}

/// When mic and system chunks carry strongly similar content (common when
/// speaker output bleeds back into the microphone), suppress part of the mic
/// contribution for this tick to avoid doubled "echo/reverb" sounding playback.
///
/// We keep this intentionally lightweight: normalized correlation over a few
/// small lags. If correlation is weak, no suppression is applied.
fn duplicate_mic_suppression(mic: &[f32], sys: &[f32], mic_history: &VecDeque<f32>) -> f32 {
    if mic.len() < 32 || sys.len() < 32 {
        return 1.0;
    }
    let mut best = delayed_duplicate_correlation(mic, sys, mic_history, 0);
    // Keep the original fine-grained near-zero probes, then inspect every 1 ms
    // through the realistic speaker-output loopback envelope. A 20 ms mixer
    // chunk alone cannot see a 40 ms echo; `mic_history` supplies that context.
    for delay in [2usize, 4, 6, 8].into_iter().chain(
        (MIXED_RATE as usize / 1_000..=MAX_DEECHO_DELAY_SAMPLES)
            .step_by(MIXED_RATE as usize / 1_000),
    ) {
        best = best.max(delayed_duplicate_correlation(mic, sys, mic_history, delay));
    }
    if best >= 0.82 {
        0.35
    } else if best >= 0.72 {
        0.55
    } else {
        1.0
    }
}

fn append_mic_history(history: &Mutex<VecDeque<f32>>, mic: &[f32]) {
    if mic.is_empty() {
        return;
    }
    let mut history = history.lock().unwrap();
    history.extend(mic.iter().copied());
    while history.len() > MAX_DEECHO_DELAY_SAMPLES {
        history.pop_front();
    }
}

fn delayed_duplicate_correlation(
    mic: &[f32],
    sys: &[f32],
    mic_history: &VecDeque<f32>,
    delay: usize,
) -> f32 {
    let current_start = mic_history.len();
    let mut dot = 0.0f32;
    let mut mic_energy = 0.0f32;
    let mut sys_energy = 0.0f32;
    let mut samples = 0usize;

    for (i, &system_sample) in sys.iter().enumerate() {
        let Some(source_index) = current_start
            .checked_add(i)
            .and_then(|n| n.checked_sub(delay))
        else {
            continue;
        };
        let mic_sample = if source_index < current_start {
            mic_history[source_index]
        } else {
            let current_index = source_index - current_start;
            let Some(&sample) = mic.get(current_index) else {
                continue;
            };
            sample
        };
        dot += mic_sample * system_sample;
        mic_energy += mic_sample * mic_sample;
        sys_energy += system_sample * system_sample;
        samples += 1;
    }

    if samples < 32 || mic_energy <= 1e-8 || sys_energy <= 1e-8 {
        0.0
    } else {
        (dot / (mic_energy.sqrt() * sys_energy.sqrt())).abs()
    }
}

fn smooth_deecho_gain(state: &Mutex<f32>, target: f32) -> f32 {
    const ALPHA: f32 = 0.15;
    let mut g = state.lock().unwrap();
    *g += (target - *g) * ALPHA;
    *g
}

/// Drain at most `n` samples from `buf` into `out`, reusing `out`'s capacity.
/// `out` is `clear()`ed first so callers can pass a scratch buffer that was
/// last used the previous tick. Holds the source mutex only for the drain
/// itself; the destination grows in place without touching the lock again.
fn drain_up_to(buf: &Mutex<VecDeque<f32>>, n: usize, out: &mut Vec<f32>) {
    out.clear();
    let mut b = buf.lock().unwrap();
    let take = b.len().min(n);
    if take == 0 {
        return;
    }
    out.reserve(take);
    for s in b.drain(..take) {
        out.push(s);
    }
}

/// Per-source AGC: tracks the recent peak and adjusts a smoothed gain so the
/// chunk peak is pulled toward `TARGET_PEAK`. Fast attack (clamp loud sounds
/// quickly) and slow release (boost quiet voices smoothly) avoids the
/// "breathing" artefact common in naive AGC implementations.
fn update_agc(gain_state: &Mutex<f32>, samples: &[f32]) -> f32 {
    const TARGET_PEAK: f32 = 0.30;
    const MIN_GAIN: f32 = 0.5;
    const MAX_GAIN: f32 = 8.0;
    const ATTACK: f32 = 0.30; // gain comes down fast
    const RELEASE: f32 = 0.02; // gain rises slowly
    const NOISE_FLOOR: f32 = 0.005; // don't amplify silence

    let mut g = gain_state.lock().unwrap();
    if samples.is_empty() {
        return *g;
    }
    let peak = samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    if peak < NOISE_FLOOR {
        // Drift gain toward 1.0 during silence so the next utterance starts
        // cleanly rather than with a stuck-high gain that would explode.
        *g += (1.0 - *g) * RELEASE;
        return *g;
    }
    let target = (TARGET_PEAK / peak).clamp(MIN_GAIN, MAX_GAIN);
    let alpha = if target < *g { ATTACK } else { RELEASE };
    *g += (target - *g) * alpha;
    *g
}

/// Symmetric soft-clipper that compresses the [-1, 1] tail without hard
/// distortion when both sources peak at the same instant.
fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.7;
    if x.abs() <= KNEE {
        x
    } else {
        let over = x.abs() - KNEE;
        let compressed = KNEE + (1.0 - KNEE) * (1.0 - (-over * 3.0).exp());
        x.signum() * compressed
    }
}

// ---------------------------------------------------------------------------
// Resampling helper (shared by mic + system input paths)
// ---------------------------------------------------------------------------

/// Stateful resampler that preserves phase across cpal/WASAPI callbacks.
/// Per-chunk resampling without carry causes periodic clicks at buffer boundaries.
pub struct StreamResampler {
    native_rate: u32,
    phase: f64,
    pending: Vec<f32>,
}

impl StreamResampler {
    pub fn new(native_rate: u32) -> Self {
        Self {
            native_rate,
            phase: 0.0,
            pending: Vec::new(),
        }
    }

    /// Append `chunk` and return newly produced [`MIXED_RATE`] mono samples.
    pub fn push_and_resample(&mut self, chunk: &[f32]) -> Vec<f32> {
        if chunk.is_empty() {
            return Vec::new();
        }
        if self.native_rate == MIXED_RATE {
            return chunk.to_vec();
        }
        self.pending.extend_from_slice(chunk);
        self.resample_pending()
    }

    /// Drain any samples still held in `pending` (call when a capture stream stops).
    #[allow(dead_code)]
    pub fn flush(&mut self) -> Vec<f32> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        if self.pending.len() == 1 {
            let tail = self.pending[0];
            self.pending.clear();
            self.phase = 0.0;
            return vec![tail];
        }
        let mut out = self.resample_pending();
        if !self.pending.is_empty() {
            let tail = *self.pending.last().unwrap();
            out.push(tail);
            self.pending.clear();
            self.phase = 0.0;
        }
        out
    }

    fn resample_pending(&mut self) -> Vec<f32> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        // Linear interpolation needs two points; hold the previous tail instead
        // of stalling capture when a callback lands with a single fresh sample.
        if self.pending.len() == 1 {
            self.pending.push(self.pending[0]);
        }

        let step = self.native_rate as f64 / MIXED_RATE as f64;
        let mut out = Vec::new();
        let upper = (self.pending.len() - 1) as f64;
        while self.phase < upper {
            let i = self.phase as usize;
            let frac = (self.phase - i as f64) as f32;
            let sample = self.pending[i] + frac * (self.pending[i + 1] - self.pending[i]);
            out.push(sample);
            self.phase += step;
        }

        // `phase` can land slightly past `upper` after the last `+= step`; never drain
        // more samples than we still need for the next callback (avoids panic + poisoned lock).
        let keep_from = (self.phase.floor() as usize).min(self.pending.len().saturating_sub(1));
        if keep_from > 0 {
            self.pending.drain(..keep_from);
            self.phase -= keep_from as f64;
        }
        out
    }
}

/// Linear-interpolation resample from any rate to `MIXED_RATE` (48 kHz).
/// Stateless reference for tests; live paths use [`StreamResampler`].
#[cfg(test)]
pub fn resample_to_mixed(samples: &[f32], native_rate: u32) -> Vec<f32> {
    let mut r = StreamResampler::new(native_rate);
    r.push_and_resample(samples)
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn enforce_queue_cap_drops_oldest_samples() {
        let mut buf: VecDeque<f32> = (0..(MAX_BUFFER_SAMPLES + 50)).map(|i| i as f32).collect();
        enforce_queue_cap(&mut buf);
        assert_eq!(buf.len(), MAX_BUFFER_SAMPLES);
        assert_eq!(buf.front().copied(), Some(50.0));
        assert_eq!(buf.back().copied(), Some((MAX_BUFFER_SAMPLES + 49) as f32));
    }

    #[test]
    fn dropping_mixer_halts_worker_thread_cleanly() {
        let ring = Arc::new(AudioRingBuffer::new());
        let rms = Arc::new(Mutex::new(0.0_f32));
        let writer: SharedWriter = Arc::new(Mutex::new(None));
        let mixer = Mixer::new(writer, Arc::clone(&ring), rms, false);
        let state_probe = Arc::clone(&mixer.state);
        assert!(!state_probe.stop_flag.load(Ordering::SeqCst));
        drop(mixer);
        assert!(state_probe.stop_flag.load(Ordering::SeqCst));
    }
}

#[cfg(test)]
mod resampler_tests {
    use super::*;

    #[test]
    fn stream_resampler_does_not_over_drain_pending() {
        let mut r = StreamResampler::new(48_000);
        for _ in 0..200 {
            let chunk: Vec<f32> = (0..480).map(|i| (i as f32 * 0.001).sin()).collect();
            let _ = r.push_and_resample(&chunk);
        }
    }

    #[test]
    fn stream_resampler_emits_after_single_sample_callback() {
        let mut r = StreamResampler::new(44_100);
        let first = r.push_and_resample(&[0.25]);
        assert!(
            !first.is_empty(),
            "first callback with one sample must not stall until a second callback"
        );
        let second = r.push_and_resample(&[0.5, 0.75]);
        assert!(!second.is_empty());
    }

    #[test]
    fn stream_resampler_flush_drains_pending_tail() {
        let mut r = StreamResampler::new(44_100);
        let _ = r.push_and_resample(&[0.25]);
        let tail = r.flush();
        assert!(
            !tail.is_empty(),
            "flush must emit held samples when stream stops"
        );
    }

    #[test]
    fn stream_resampler_48k_noop_preserves_length() {
        let mut r = StreamResampler::new(MIXED_RATE);
        let chunk: Vec<f32> = (0..960).map(|i| i as f32 * 0.001).collect();
        let out = r.push_and_resample(&chunk);
        assert_eq!(out.len(), chunk.len());
    }

    #[test]
    fn tick_samples_match_mixed_rate_cadence() {
        assert_eq!(MIXED_RATE, 48_000);
        assert_eq!(TICK_SAMPLES, 960);
        assert_eq!(TICK_MS, 20);
        let ticks_per_second = 1000 / TICK_MS;
        assert_eq!(
            ticks_per_second as usize * TICK_SAMPLES,
            MIXED_RATE as usize
        );
    }

    #[test]
    fn stream_resampler_is_continuous_across_chunks() {
        let rate = 48_000u32;
        let mut r = StreamResampler::new(rate);
        let chunk_a: Vec<f32> = (0..480).map(|i| (i as f32 * 0.01).sin()).collect();
        let chunk_b: Vec<f32> = (480..960).map(|i| (i as f32 * 0.01).sin()).collect();
        let a = r.push_and_resample(&chunk_a);
        let b = r.push_and_resample(&chunk_b);
        let whole = resample_to_mixed(
            &chunk_a
                .iter()
                .chain(chunk_b.iter())
                .copied()
                .collect::<Vec<_>>(),
            rate,
        );
        assert!(!a.is_empty() && !b.is_empty());
        let joined: Vec<f32> = a.into_iter().chain(b).collect();
        let n = joined.len().min(whole.len());
        let max_delta = joined[..n]
            .iter()
            .zip(&whole[..n])
            .map(|(x, y)| (x - y).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_delta < 0.02,
            "chunked resample diverged from whole-file resample (max_delta={max_delta})"
        );
    }
}

#[cfg(test)]
mod timeline_tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use hound::{SampleFormat, WavSpec, WavWriter};

    use super::*;
    use crate::audio::AudioRingBuffer;

    fn temp_wav_path(label: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "lumen_mixer_{label}_{}_{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        path
    }

    #[test]
    fn mixer_emits_silence_when_capture_underruns() {
        let wav_path = temp_wav_path("silence");
        let spec = WavSpec {
            channels: 1,
            sample_rate: MIXED_RATE,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let writer: SharedWriter = Arc::new(Mutex::new(Some(
            WavWriter::create(&wav_path, spec).expect("create wav"),
        )));
        let ring = Arc::new(AudioRingBuffer::new());
        let rms = Arc::new(Mutex::new(0.0_f32));
        let mixer = Mixer::new(Arc::clone(&writer), ring, rms, false);

        std::thread::sleep(Duration::from_millis(120));
        mixer.stop_and_finalize().expect("finalize");

        let reader = hound::WavReader::open(&wav_path).expect("open wav");
        let sample_count = reader.len() as usize;
        // ~120 ms → ~6 ticks × 960 samples; allow scheduler jitter.
        assert!(
            (TICK_SAMPLES * 4..=TICK_SAMPLES * 8).contains(&sample_count),
            "expected ~5–6 silence ticks (~4800–5760 samples), got {sample_count}"
        );
        let _ = std::fs::remove_file(&wav_path);
    }

    #[test]
    fn mixer_keeps_sample_count_aligned_with_realtime_feed() {
        let wav_path = temp_wav_path("realtime");
        let spec = WavSpec {
            channels: 1,
            sample_rate: MIXED_RATE,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let writer: SharedWriter = Arc::new(Mutex::new(Some(
            WavWriter::create(&wav_path, spec).expect("create wav"),
        )));
        let ring = Arc::new(AudioRingBuffer::new());
        let rms = Arc::new(Mutex::new(0.0_f32));
        let started = Instant::now();
        let mixer = Arc::new(Mixer::new(
            Arc::clone(&writer),
            Arc::clone(&ring),
            rms,
            false,
        ));

        let feeder = Arc::clone(&mixer);
        let feed_ticks = 8u32;
        let feeder_join = std::thread::spawn(move || {
            for _ in 0..feed_ticks {
                feeder.push_mic(&vec![0.2_f32; TICK_SAMPLES]);
                std::thread::sleep(Duration::from_millis(TICK_MS));
            }
        });

        feeder_join.join().expect("feeder join");
        std::thread::sleep(Duration::from_millis(40));
        mixer.stop_and_finalize().expect("finalize");
        let elapsed = started.elapsed();

        let reader = hound::WavReader::open(&wav_path).expect("open wav");
        let sample_count = reader.len() as usize;
        let elapsed_ticks = (elapsed.as_millis() / u128::from(TICK_MS)) as usize;
        let expected = elapsed_ticks * TICK_SAMPLES;
        let tolerance = TICK_SAMPLES * 2;
        assert!(
            sample_count >= expected.saturating_sub(tolerance)
                && sample_count <= expected + tolerance,
            "expected ~{expected} samples for {:.1} ms wall time ({feed_ticks} feed ticks), got {sample_count}",
            elapsed.as_secs_f64() * 1_000.0
        );
        let _ = std::fs::remove_file(&wav_path);
    }

    #[test]
    fn delayed_loopback_duplicate_is_suppressed() {
        // A laptop-speaker / microphone echo is commonly tens of milliseconds
        // late, not the sub-millisecond drift exercised by the original guard.
        // Use deterministic broadband content so nearby accidental matches do
        // not hide a missing delayed-correlation search.
        let mut seed = 0x6d2b_79f5u32;
        let mic: Vec<f32> = (0..TICK_SAMPLES * 5)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
            })
            .collect();
        let delay = (MIXED_RATE as usize * 40) / 1_000; // 40 ms
        let mut system = vec![0.0; mic.len()];
        system[delay..].copy_from_slice(&mic[..mic.len() - delay]);

        assert!(
            duplicate_mic_suppression(&mic, &system, &VecDeque::new()) < 0.8,
            "a 40 ms delayed duplicate must be attenuated before mixing"
        );
    }

    #[test]
    fn delayed_loopback_across_mixer_ticks_is_suppressed() {
        let mut seed = 0x1234_abceu32;
        let all: Vec<f32> = (0..TICK_SAMPLES * 3)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
            })
            .collect();
        let history: VecDeque<f32> = all[..TICK_SAMPLES * 2].iter().copied().collect();
        let mic = &all[TICK_SAMPLES * 2..];
        // The current system chunk is a copy of mic audio from 40 ms ago.
        let system = &all[..TICK_SAMPLES];

        assert!(
            duplicate_mic_suppression(mic, system, &history) < 0.8,
            "delayed loopback crossing 20 ms mixer boundaries must be attenuated"
        );
    }

    #[test]
    fn uncorrelated_system_audio_is_not_suppressed() {
        let mic: Vec<f32> = (0..TICK_SAMPLES)
            .map(|i| ((i * 97 % 997) as f32 / 997.0) * 2.0 - 1.0)
            .collect();
        let system: Vec<f32> = (0..TICK_SAMPLES)
            .map(|i| ((i * 389 % 991) as f32 / 991.0) * 2.0 - 1.0)
            .collect();
        assert_eq!(
            duplicate_mic_suppression(&mic, &system, &VecDeque::new()),
            1.0,
            "independent local and remote speech must not be attenuated"
        );
    }
}
