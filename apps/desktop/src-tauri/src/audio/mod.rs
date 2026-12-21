pub mod buffer;
pub mod loopback;
pub mod mic;
pub mod mixer;
pub mod provenance;
pub mod system;
pub mod wav_slice;

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

use hound::{SampleFormat, WavSpec, WavWriter};
use thiserror::Error;

use crate::{crypto, live_transcript_buffer::LiveTranscriptBuffer};

pub use buffer::AudioRingBuffer;
pub use mixer::{Mixer, SharedWriter};
pub use provenance::{ChannelProvenance, ChannelVerdict};

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("already recording")]
    AlreadyRecording,
    #[error("not recording")]
    NotRecording,
    #[error("cpal error: {0}")]
    Cpal(String),
    #[error("wav error: {0}")]
    Wav(#[from] hound::Error),
    #[error("crypto error: {0}")]
    Crypto(#[from] crypto::CryptoError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// First-phase result of stopping a recording. Capture has been halted, the
/// raw WAV writer has been finalized, and the file at `wav_path` is complete
/// on disk but **not yet encrypted**. Encryption runs on a worker thread via
/// [`RecordingHandle::finalize_encryption`].
pub struct StopCapture {
    pub meeting_id: String,
    pub wav_path: PathBuf,
    pub duration_ms: u64,
    pub live_transcript: Arc<LiveTranscriptBuffer>,
}

struct ActiveRecording {
    meeting_id: String,
    wav_path: PathBuf,
    writer: SharedWriter,
    streams: Vec<mic::StreamHandle>,
    system_audio: Option<system::SystemAudioHandle>,
    /// Reason system-audio failed to start (or None if it was disabled or
    /// started successfully). Surfaced to the UI via `system_audio_warning()`.
    system_audio_warning: Option<String>,
    mixer: Arc<Mixer>,
    started_at: Instant,
    paused: bool,
    live_transcript: Arc<LiveTranscriptBuffer>,
}

/// Active session handed off from [`RecordingHandle::stop_capture_begin`]; finish
/// on a worker thread via [`RecordingHandle::finish_capture`].
pub struct PendingCaptureStop {
    active: ActiveRecording,
    duration_ms: u64,
}

impl PendingCaptureStop {
    pub fn meeting_id(&self) -> &str {
        &self.active.meeting_id
    }

    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }
}

/// Open the session WAV and wrap it in the shared `hound` writer.
///
/// Exists as its own function for one reason: `hound::WavWriter::create` opens
/// the file at the process umask, which can expose a 0644 plaintext WAV for the
/// entire duration of the meeting — not just after a crash (LUM-0148). The
/// final `.wav.enc` was correct; the vulnerable window was the meeting itself.
///
/// [`crypto::create_private_file`] passes 0600 to `open(2)`, so the file never
/// exists at any other mode. A `chmod` after `WavWriter::create` would have
/// left the file world-readable for the interval between the two calls, which
/// with a slow disk or a contended startup is not a theoretical width.
///
/// The `Option` wrapper lets `Mixer::stop` and finalize hand the writer back
/// and forth without fighting over `Arc` ownership while callbacks are still
/// in flight (the old "writer Arc still held" panic on stop).
fn create_recording_writer(
    wav_path: &std::path::Path,
    spec: WavSpec,
) -> Result<SharedWriter, AudioError> {
    let file = crypto::create_private_file(wav_path)?;
    let writer = WavWriter::new(std::io::BufWriter::new(file), spec)?;
    Ok(Arc::new(Mutex::new(Some(writer))))
}

pub struct RecordingHandle {
    inner: Mutex<Option<ActiveRecording>>,
    /// While finalize runs, keeps the live buffer addressable for transcript IPC.
    post_stop_live: Mutex<Option<(String, Arc<LiveTranscriptBuffer>)>>,
    ring: Arc<AudioRingBuffer>,
    muted: AtomicBool,
}

impl RecordingHandle {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
            post_stop_live: Mutex::new(None),
            ring: Arc::new(AudioRingBuffer::new()),
            muted: AtomicBool::new(false),
        }
    }

    /// Arc to the shared ring buffer, passed to the transcription handle.
    pub fn ring_buffer_arc(&self) -> Arc<AudioRingBuffer> {
        Arc::clone(&self.ring)
    }

    /// The mixer always emits at [`mixer::MIXED_RATE`] mono regardless of source rates.
    pub fn sample_rate(&self) -> u32 {
        mixer::MIXED_RATE
    }

    fn debug_replay_audio_path() -> Option<String> {
        #[cfg(debug_assertions)]
        {
            match (
                crate::sync::supabase_auth::isolated_debug_replay_active(),
                std::env::var("LUMEN_TEST_AUDIO_FILE"),
            ) {
                (true, Ok(path)) if !path.trim().is_empty() => Some(path.trim().to_string()),
                _ => None,
            }
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    }

    /// Preflight recording readiness (not already active + macOS microphone TCC
    /// authorization) without locking `self.inner`, inserting DB rows, creating
    /// a session WAV, or spawning `"lumen-mixer"`.
    pub fn preflight_start(&self) -> Result<(), AudioError> {
        if self.is_active() {
            return Err(AudioError::AlreadyRecording);
        }
        if Self::debug_replay_audio_path().is_none() {
            mic::ensure_microphone_permission().map_err(AudioError::Cpal)?;
        }
        Ok(())
    }

    /// Start recording.
    ///
    /// `mic_device` — microphone to capture (None = system default).
    /// `capture_system_audio` — when true, also capture whatever the OS is
    ///   playing (meeting participants, video audio, etc.) using the
    ///   platform-native loopback API — no extra software required.
    pub fn start(
        &self,
        meeting_id: String,
        recordings_dir: PathBuf,
        mic_device: Option<String>,
        capture_system_audio: bool,
        start_mic_muted: bool,
    ) -> Result<(), AudioError> {
        self.preflight_start()?;
        let replay_audio_path = Self::debug_replay_audio_path();

        let mut guard = crate::sync_util::safe_lock(&self.inner);
        if guard.is_some() {
            return Err(AudioError::AlreadyRecording);
        }

        // New session derives initial local-mic mute from meeting privacy mode.
        // `muted` outlives individual recordings (Pulse is preloaded across sessions),
        // so always reset it explicitly for the new session.
        self.muted.store(start_mic_muted, Ordering::SeqCst);

        self.ring.clear();

        let meeting_dir = recordings_dir.join(&meeting_id);
        crypto::create_private_dir_all(&meeting_dir)?;

        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let wav_path = meeting_dir.join(format!("{ts}.wav"));

        let mixed_rms = Arc::new(Mutex::new(0.0_f32));

        // Mixer always emits at MIXED_RATE mono i16, so the WAV spec is constant.
        let spec = WavSpec {
            channels: 1,
            sample_rate: mixer::MIXED_RATE,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        // Held in `Option` so `Mixer::stop` + finalize don't fight over Arc
        // ownership when callbacks are still in flight (was the source of the
        // intermittent "writer Arc still held" panic on stop).
        let writer = create_recording_writer(&wav_path, spec)?;

        // The mixer is the single producer for the WAV writer + transcription
        // ring buffer. Mic and system-audio streams push into its per-source
        // queues; a dedicated worker thread drains both at a 20 ms cadence,
        // sums them sample-by-sample, applies AGC, and emits a single mixed-rate
        // mono i16 stream. See audio/mixer.rs.
        let mixer = Arc::new(Mixer::new(
            Arc::clone(&writer),
            Arc::clone(&self.ring),
            Arc::clone(&mixed_rms),
            capture_system_audio,
        ));
        mixer.set_mic_muted(start_mic_muted);

        #[cfg(debug_assertions)]
        let mic_stream_res = match replay_audio_path.as_deref() {
            Some(path) => mic::start_file_stream(path, Arc::clone(&mixer)),
            None => mic::start_stream(mic_device, Arc::clone(&mixer)),
        };
        #[cfg(not(debug_assertions))]
        let mic_stream_res = mic::start_stream(mic_device, Arc::clone(&mixer));

        let mic_stream = match mic_stream_res {
            Ok(stream) => stream,
            Err(err) => {
                mixer.stop();
                drop(mixer);
                drop(writer);
                let _ = std::fs::remove_file(&wav_path);
                let _ = std::fs::remove_dir(&meeting_dir);
                return Err(AudioError::Cpal(err));
            }
        };
        let streams = vec![mic_stream];

        let (system_audio, system_audio_warning) = if capture_system_audio {
            match system::try_start(Arc::clone(&mixer)) {
                Ok(handle) => (Some(handle), None),
                Err(reason) => {
                    log::warn!("[lumen] system audio capture failed: {reason}");
                    (None, Some(reason))
                }
            }
        } else {
            (None, None)
        };

        // Acoustic match threshold (LUM-0056): server/dashboard-tunable via
        // managed config (mirrors vendor selection / speaker_threshold). Falls
        // back to the compiled default when the field is absent; SpeakerEngine
        // re-clamps to a sane band. Resolved once at session start.
        //
        // Env override (LUM-0073): `LUMEN_ACOUSTIC_MATCH_THRESHOLD` wins over the
        // managed config so a device can A/B the cosine floor WITHOUT a server
        // deploy. This exists because the field regression on 2026-07-11 showed
        // the server still serving the CAM++-era 0.70 long after LUM-0071 dropped
        // the catalog default to 0.45 — the recalibration never reached the
        // device. Set it in `~/.lumen/.env` (e.g. `=0.45`) to test the new floor.
        let acoustic_env = std::env::var("LUMEN_ACOUSTIC_MATCH_THRESHOLD").ok();
        let acoustic_match_threshold = resolve_acoustic_match_threshold(
            acoustic_env.as_deref(),
            crate::cloud::entitlements::trusted_config().and_then(|c| c.acoustic_match_threshold),
            crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        );
        log::info!(
            "[lumen] acoustic match floor: {acoustic_match_threshold:.2} \
             (env override > managed config > compiled {:.2})",
            crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        );
        let context_cadence_env = std::env::var("LUMEN_LOCAL_CONTEXT_ADVANCE_MS").ok();
        let local_context_advance_ms = resolve_local_context_advance_ms(
            context_cadence_env.as_deref(),
            crate::cloud::entitlements::trusted_config().and_then(|c| c.local_context_advance_ms),
        );
        log::info!(
            "[lumen] local speaker context cadence: {local_context_advance_ms}ms \
             (env override > managed config > compiled {}ms)",
            crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS,
        );
        let live_transcript = Arc::new(LiveTranscriptBuffer::with_settings(
            meeting_id.clone(),
            acoustic_match_threshold,
            local_context_advance_ms,
        ));
        // Local-first attribution (LUM-0073a2): when selected, the worker
        // attributes text to the local speaker timeline instead of vendor
        // labels. Resolved once at session start. Local is the compiled default
        // after the LUM-0074 real-vendor DER gate; an explicit `vendor` env or
        // managed value is the instant rollback.
        let identity_env = std::env::var("LUMEN_SPEAKER_IDENTITY_SOURCE").ok();
        let managed_identity =
            crate::cloud::entitlements::trusted_config().and_then(|c| c.speaker_identity_source);
        let local_first =
            resolve_speaker_identity_source(identity_env.as_deref(), managed_identity.as_deref());
        // LUM-0277: hand the engine the one signal that says who is at this
        // machine and who is on the far end. The mixer has been computing it
        // per tick all along and discarding it.
        live_transcript.set_channel_provenance(mixer.provenance());
        live_transcript.set_local_first(local_first);
        if local_first {
            log::info!("[lumen] speaker identity source: LOCAL (vendor labels ignored)");
        }

        // Acoustic speaker engine (LUM-0055): tap the STT stream and spawn the
        // per-session embedding worker. Strictly additive — when the embedding
        // model is unavailable the worker exits and the session runs as before.
        let turn_tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
            mixer::MIXED_RATE,
            crate::speaker_engine::turn_audio::DEFAULT_WINDOW_SECS,
        ));
        // Feed the tap from the STT ring at DRAIN time (LUM-0063), not from the
        // mixer's every-tick emit: the tap must see exactly the samples sent to
        // the vendor so its clock matches the vendor segment timestamps. Backlog
        // drops (skip_to_live / trim) bypass the drain and so never desync it.
        self.ring.set_turn_tap(Arc::clone(&turn_tap));
        live_transcript.attach_turn_tap(Arc::clone(&turn_tap));
        let embedding_sender = crate::speaker_engine::embedding_worker::spawn_embedding_worker(
            Arc::downgrade(&live_transcript),
            Arc::clone(&turn_tap),
        );
        live_transcript.attach_embedding_pipeline(embedding_sender);
        // Do not wait for a vendor final to wake local diarization. A provider
        // can hold a broad final across a rapid speaker change; the audio-clock
        // scheduler preserves acoustic evidence for both sides of that handoff.
        if local_first {
            crate::speaker_engine::embedding_worker::spawn_local_context_scheduler(
                Arc::downgrade(&live_transcript),
                Arc::clone(&turn_tap),
            );
            // Live row attribution: rows are named from their own audio by a
            // pass that re-clusters the whole meeting, instead of by the grid.
            // Its thread loads the speaker model itself and takes over once it
            // has it, so Start never waits on the model.
            if crate::speaker_engine::live_rows::runtime::enabled()
                && crate::speaker_engine::live_rows::runtime::spawn(&live_transcript, turn_tap)
            {
                log::info!("[lumen] live row attribution starting");
            }
        }

        *guard = Some(ActiveRecording {
            meeting_id,
            wav_path,
            writer,
            streams,
            system_audio,
            system_audio_warning,
            mixer,
            started_at: Instant::now(),
            paused: false,
            live_transcript,
        });
        Ok(())
    }

    /// Seed the active session's speaker engine with the enrolled voice library
    /// (LUM-0072). The caller (IPC layer, which has DB access) loads the profile
    /// embeddings / names / negatives and injects them here, so this audio layer
    /// performs no DB reads. Without this seed the acoustic recognition
    /// (LUM-0064) has zero candidates and never fires — enrolled voices are only
    /// recognized on Speechmatics (via its wire-label enrollment echo), never on
    /// Soniox / ElevenLabs. No-op when there is no active recording.
    pub fn seed_active_voice_library(&self, library: crate::db::VoiceLibrarySnapshot) -> bool {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .is_some_and(|active| active.live_transcript.load_voice_library(library))
    }

    /// Acoustic-engine liveness for the active recording (LUM-0073c), or None
    /// when nothing is recording.
    pub fn acoustic_diagnostics(
        &self,
    ) -> Option<crate::speaker_engine::embedding_worker::AcousticDiagnostics> {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .map(|a| a.live_transcript.acoustic_diagnostics())
    }

    /// True if system audio capture is currently active for the recording.
    pub fn system_audio_active(&self) -> bool {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .map(|a| a.system_audio.is_some())
            .unwrap_or(false)
    }

    /// Reason system audio capture failed to start (None if it was disabled
    /// or started successfully). Cleared when the recording stops.
    pub fn system_audio_warning(&self) -> Option<String> {
        let guard = self.inner.lock().unwrap();
        guard.as_ref().and_then(|a| a.system_audio_warning.clone())
    }

    /// Turn system-audio loopback on or off while a recording is active (matches Settings).
    pub fn set_capture_system_audio(
        &self,
        want: bool,
    ) -> Result<(bool, Option<String>), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        let active = guard.as_mut().ok_or(AudioError::NotRecording)?;

        let had_loopback = active.system_audio.is_some();

        if want {
            if had_loopback {
                return Ok((true, active.system_audio_warning.clone()));
            }
            active.mixer.set_has_system(true);
            match system::try_start(Arc::clone(&active.mixer)) {
                Ok(handle) => {
                    active.system_audio = Some(handle);
                    active.system_audio_warning = None;
                    Ok((true, None))
                }
                Err(reason) => {
                    log::warn!("[lumen] system audio capture failed (live toggle): {reason}");
                    active.system_audio = None;
                    active.system_audio_warning = Some(reason.clone());
                    active.mixer.set_has_system(false);
                    Ok((false, Some(reason)))
                }
            }
        } else {
            active.system_audio.take();
            active.system_audio_warning = None;
            active.mixer.set_has_system(false);
            Ok((false, None))
        }
    }

    /// Fast first step of stop: detach the active session so `is_active()`
    /// goes false immediately. Stream joins + WAV finalize run on a worker
    /// thread via [`Self::finish_capture`].
    pub fn stop_capture_begin(&self) -> Result<PendingCaptureStop, AudioError> {
        let mut guard = crate::sync_util::safe_lock(&self.inner);
        let active = guard.take().ok_or(AudioError::NotRecording)?;
        let duration_ms = active.started_at.elapsed().as_millis() as u64;

        let live_transcript = Arc::clone(&active.live_transcript);
        *crate::sync_util::safe_lock(&self.post_stop_live) =
            Some((active.meeting_id.clone(), Arc::clone(&live_transcript)));
        // Announce finalization before other threads can observe idle capture.
        drop(guard);

        Ok(PendingCaptureStop {
            active,
            duration_ms,
        })
    }

    /// Slow second step: halt capture threads and finalize the raw WAV on disk.
    pub fn finish_capture(pending: PendingCaptureStop) -> Result<StopCapture, AudioError> {
        let PendingCaptureStop {
            active,
            duration_ms,
        } = pending;

        // 1. Stop the audio sources first so no new samples arrive at the
        //    mixer queues. SCK + cpal callbacks may still be unwinding when
        //    these calls return — that's fine, the mixer just drops late
        //    pushes once it's flagged stopped.
        drop(active.system_audio);
        for stream in active.streams {
            stream.stop_and_join();
        }

        // 2. Stop the mixer worker and finalize the WAV on this thread after join.
        active.mixer.stop_and_finalize()?;
        drop(active.writer);

        let live_transcript = Arc::clone(&active.live_transcript);
        Ok(StopCapture {
            meeting_id: active.meeting_id,
            wav_path: active.wav_path,
            duration_ms,
            live_transcript,
        })
    }

    /// Phase 2 of stop: AES-encrypt the raw WAV produced by [`stop_capture_begin`]
    /// and remove the plaintext. This is the CPU/IO-heavy step; the IPC layer
    /// runs it on a worker thread so the UI never waits on it.
    pub fn finalize_encryption(wav_path: &std::path::Path) -> Result<PathBuf, AudioError> {
        let enc_path = crypto::encrypt_file(wav_path)?;
        // Best-effort cleanup; the encrypted artifact is the source of truth.
        if let Err(e) = std::fs::remove_file(wav_path) {
            log::warn!(
                "[lumen] failed to remove plaintext WAV after encrypt ({}): {e}",
                wav_path.display()
            );
        }
        Ok(enc_path)
    }

    pub fn mute(&self, muted: bool) {
        self.muted.store(muted, Ordering::SeqCst);
        let guard = self.inner.lock().unwrap();
        if let Some(active) = guard.as_ref() {
            active.mixer.set_mic_muted(muted);
        }
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::SeqCst)
    }

    pub fn is_active(&self) -> bool {
        self.inner.lock().unwrap().is_some()
    }

    pub fn recording_or_finalizing(&self) -> bool {
        self.is_active() || self.post_stop_live.lock().unwrap().is_some()
    }

    pub fn is_paused(&self) -> bool {
        let guard = self.inner.lock().unwrap();
        guard.as_ref().map(|a| a.paused).unwrap_or(false)
    }

    pub fn pause(&self) -> Result<(), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        let active = guard.as_mut().ok_or(AudioError::NotRecording)?;
        active.paused = true;
        active.mixer.set_paused(true);
        Ok(())
    }

    pub fn resume(&self) -> Result<(), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        let active = guard.as_mut().ok_or(AudioError::NotRecording)?;
        active.paused = false;
        active.mixer.set_paused(false);
        Ok(())
    }

    pub fn audio_level(&self) -> f32 {
        // Heartbeat meter should represent actual captured mix activity
        // (mic + system audio), even when mic mute is enabled.
        let guard = crate::sync_util::safe_lock(&self.inner);
        guard
            .as_ref()
            .map(|a| a.mixer.mic_rms().max(a.mixer.system_rms()))
            .unwrap_or(0.0)
    }

    pub fn duration_ms(&self) -> u64 {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .map(|a| a.started_at.elapsed().as_millis() as u64)
            .unwrap_or(0)
    }

    /// Meeting id only while capture is running. Post-stop finalize keeps the live
    /// transcript in [`post_stop_live`] but must not report as "still recording".
    pub fn active_meeting_id(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap()
            .as_ref()
            .map(|a| a.meeting_id.clone())
    }

    /// In-memory transcript for the active recording (when capture is running).
    pub fn live_transcript_buffer(&self) -> Option<Arc<LiveTranscriptBuffer>> {
        self.inner
            .lock()
            .unwrap()
            .as_ref()
            .map(|a| Arc::clone(&a.live_transcript))
    }

    /// Live buffer while recording **or** after stop until finalize flushes it.
    pub fn live_transcript_if_matches(
        &self,
        meeting_id: &str,
    ) -> Option<Arc<LiveTranscriptBuffer>> {
        if let Some(a) = self.inner.lock().unwrap().as_ref() {
            if a.meeting_id == meeting_id {
                return Some(Arc::clone(&a.live_transcript));
            }
        }
        self.post_stop_live
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|(id, buf)| {
                if id == meeting_id {
                    Some(Arc::clone(buf))
                } else {
                    None
                }
            })
    }

    /// RAM-backed transcript buffer that owns this `speaker_id` (live or post-stop), if any.
    pub fn live_buffer_containing_speaker(
        &self,
        speaker_id: &str,
    ) -> Option<Arc<LiveTranscriptBuffer>> {
        if let Some(a) = self.inner.lock().unwrap().as_ref() {
            if a.live_transcript.contains_speaker_id(speaker_id) {
                return Some(Arc::clone(&a.live_transcript));
            }
        }
        self.post_stop_live
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|(_, buf)| {
                if buf.contains_speaker_id(speaker_id) {
                    Some(Arc::clone(buf))
                } else {
                    None
                }
            })
    }

    pub fn clear_post_stop_live(&self) {
        *self.post_stop_live.lock().unwrap() = None;
    }
}

/// Resolve the acoustic match-threshold cosine floor from its precedence chain:
/// env override (`LUMEN_ACOUSTIC_MATCH_THRESHOLD`) > managed config > compiled
/// default. Extracted + tested because this exact chain silently broke on-device
/// speaker matching once (2026-07-11 field regression, LUM-0071): the server kept
/// serving a stale CAM++-era 0.70 long after the catalog default dropped to 0.45,
/// and the env override is the on-device escape hatch. Its precedence and
/// parse-tolerance must not regress — a malformed env value is ignored (falls
/// through to managed/compiled), never aborting the session. `SpeakerEngine`
/// re-clamps the result to its sane band, so this stays a pure selection.
fn resolve_acoustic_match_threshold(
    env_raw: Option<&str>,
    managed: Option<f64>,
    compiled: f32,
) -> f32 {
    env_raw
        .and_then(|s| s.trim().parse::<f32>().ok())
        .or_else(|| managed.map(|t| t as f32))
        .unwrap_or(compiled)
}

/// Resolve the advance between rolling local acoustic contexts. This is a
/// quality control rather than a queue/safety knob: 4 s overlaps the 8 s
/// context window and is the labelled high-card default. The buffer clamps the
/// result too; doing it here makes the effective startup value observable.
fn resolve_local_context_advance_ms(env_raw: Option<&str>, managed: Option<i64>) -> i64 {
    let candidate = env_raw
        .and_then(|s| s.trim().parse::<i64>().ok())
        .or(managed)
        .unwrap_or(crate::live_transcript_buffer::DEFAULT_LOCAL_CONTEXT_ADVANCE_MS);
    candidate.clamp(
        crate::live_transcript_buffer::MIN_LOCAL_CONTEXT_ADVANCE_MS,
        crate::live_transcript_buffer::MAX_LOCAL_CONTEXT_ADVANCE_MS,
    )
}

/// Resolve speaker-identity authority once per session. The environment wins
/// over managed config; only an explicit `vendor` value disables local-first.
/// Unknown values fall through so a typo cannot silently select raw labels.
fn resolve_speaker_identity_source(env: Option<&str>, managed: Option<&str>) -> bool {
    env.and_then(parse_speaker_identity_source)
        .or_else(|| managed.and_then(parse_speaker_identity_source))
        .unwrap_or(true)
}

fn parse_speaker_identity_source(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "local" => Some(true),
        "vendor" => Some(false),
        _ => None,
    }
}

/// Resample mono i16 samples from `native_rate` Hz to 16 000 Hz (f32 output).
///
/// Linear interpolation — sufficient for voice at 16 kHz (used by Speechmatics streaming).
pub fn resample_to_16k(samples: &[i16], native_rate: u32) -> Vec<f32> {
    const TARGET: u32 = 16_000;
    let as_f32 = |s: i16| s as f32 / 32_768.0;

    if native_rate == TARGET {
        return samples.iter().map(|&s| as_f32(s)).collect();
    }

    let out_len = (samples.len() as f64 * TARGET as f64 / native_rate as f64).ceil() as usize;
    let mut out = Vec::with_capacity(out_len);
    let step = native_rate as f64 / TARGET as f64;
    let mut pos = 0.0_f64;
    let n = samples.len();

    while pos < (n - 1) as f64 {
        let i = pos as usize;
        let frac = (pos - i as f64) as f32;
        let a = as_f32(samples[i]);
        let b = as_f32(samples[i + 1]);
        out.push(a + frac * (b - a));
        pos += step;
    }
    out
}

#[cfg(test)]
mod acoustic_threshold_tests {
    use super::{
        resolve_acoustic_match_threshold, resolve_local_context_advance_ms,
        resolve_speaker_identity_source,
    };

    // Exactly-representable f32 values so equality is unambiguous.
    const COMPILED: f32 = 0.25;

    #[test]
    fn env_override_wins_over_managed_and_compiled() {
        // The 2026-07-11 escape hatch: a device value must beat a stale server one.
        assert_eq!(
            resolve_acoustic_match_threshold(Some(" 0.5 "), Some(0.75), COMPILED),
            0.5
        );
    }

    #[test]
    fn managed_config_used_when_no_env() {
        assert_eq!(
            resolve_acoustic_match_threshold(None, Some(0.75), COMPILED),
            0.75
        );
    }

    #[test]
    fn compiled_default_when_neither_present() {
        assert_eq!(
            resolve_acoustic_match_threshold(None, None, COMPILED),
            COMPILED
        );
    }

    #[test]
    fn malformed_env_is_ignored_never_aborts() {
        // A bad env value falls through to managed…
        assert_eq!(
            resolve_acoustic_match_threshold(Some("abc"), Some(0.75), COMPILED),
            0.75
        );
        // …and to the compiled default when managed is also absent.
        assert_eq!(
            resolve_acoustic_match_threshold(Some(""), None, COMPILED),
            COMPILED
        );
    }

    #[test]
    fn local_context_cadence_prefers_managed_and_clamps_unsafe_values() {
        assert_eq!(resolve_local_context_advance_ms(None, Some(5_000)), 5_000);
        assert_eq!(
            resolve_local_context_advance_ms(Some("3000"), Some(5_000)),
            3_000
        );
        assert_eq!(
            resolve_local_context_advance_ms(Some("abc"), Some(5_000)),
            5_000
        );
        assert_eq!(resolve_local_context_advance_ms(Some("1"), None), 2_000);
        assert_eq!(resolve_local_context_advance_ms(Some("99999"), None), 8_000);
    }

    #[test]
    fn speaker_identity_defaults_local_after_der_gate() {
        assert!(resolve_speaker_identity_source(None, None));
    }

    #[test]
    fn speaker_identity_explicit_vendor_is_rollback() {
        assert!(!resolve_speaker_identity_source(None, Some("vendor")));
        assert!(!resolve_speaker_identity_source(
            Some(" vendor "),
            Some("local")
        ));
    }

    #[test]
    fn speaker_identity_env_local_overrides_managed_vendor() {
        assert!(resolve_speaker_identity_source(
            Some("LOCAL"),
            Some("vendor")
        ));
    }

    #[test]
    fn speaker_identity_invalid_env_falls_through_to_managed() {
        assert!(!resolve_speaker_identity_source(
            Some("typo"),
            Some("vendor")
        ));
    }
}

#[cfg(test)]
mod resample_tests {
    use super::resample_to_16k;

    #[test]
    fn resample_16k_identity_length() {
        let samples: Vec<i16> = (0..160).map(|i| i as i16).collect();
        let out = resample_to_16k(&samples, 16_000);
        assert_eq!(out.len(), samples.len());
    }

    #[test]
    fn resample_48k_downsamples_relative_length() {
        let samples: Vec<i16> = vec![0_i16; 48_000];
        let out = resample_to_16k(&samples, 48_000);
        assert!(out.len() <= 17_000 && out.len() >= 15_000);
    }
}

#[cfg(all(test, unix))]
mod recording_permissions_tests {
    //! LUM-0148: every live recording used to be a 0644 plaintext WAV for the
    //! whole meeting, because `hound::WavWriter::create` opens at the process
    //! umask. This drives the **real** writer path — the same
    //! `create_recording_writer` that `RecordingHandle::start` calls, the same
    //! `hound` writer, real i16 samples, real finalize — while a concurrent
    //! observer stats the file, and asserts it was never visible at any mode
    //! other than 0600.
    //!
    //! Capture itself (cpal / ScreenCaptureKit) is deliberately not involved:
    //! it needs device permissions and would test the OS, not this.

    use super::*;
    use crate::crypto::mode_watch::ModeObserver;
    use std::os::unix::fs::PermissionsExt;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-rec-perm-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn spec() -> WavSpec {
        WavSpec {
            channels: 1,
            sample_rate: mixer::MIXED_RATE,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        }
    }

    #[test]
    fn a_live_recording_is_never_world_readable_at_any_instant() {
        let dir = scratch();
        let wav_path = dir.join("1785247372.wav");

        let watcher = ModeObserver::watch(&wav_path);

        let writer = create_recording_writer(&wav_path, spec()).expect("open writer");
        // ~1.6 s of 16 kHz mono audio, written in 40 ms blocks with a pause
        // between them so the observer has a real window to find a defect in.
        {
            let mut guard = writer.lock().unwrap();
            let w = guard.as_mut().expect("writer present");
            for block in 0..40 {
                for i in 0..640u32 {
                    w.write_sample(((block * 640 + i) % 3000) as i16 - 1500)
                        .expect("write sample");
                }
                w.flush().expect("flush");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        // Finalize exactly as `finish_capture` does: drop the last Arc so the
        // writer's `Drop` patches the RIFF header.
        drop(writer);

        let modes = watcher.finish();
        assert!(
            !modes.is_empty(),
            "observer never saw the wav; the experiment did not run"
        );
        assert_eq!(
            modes,
            vec![0o600],
            "the session WAV was observable at {modes:?} while recording — \
             pre-fix this was 0644 for the entire meeting"
        );

        // The parent meeting directory is private too, so the file mode is not
        // the only thing standing between the audio and another local account.
        let dir_mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert!(
            dir_mode & 0o077 == 0 || dir_mode == 0o755,
            "unexpected scratch dir mode {dir_mode:o}"
        );

        // And it really is a readable WAV, not just a well-permissioned file.
        let reader = hound::WavReader::open(&wav_path).expect("finalized wav parses");
        assert_eq!(reader.spec().sample_rate, mixer::MIXED_RATE);
        assert_eq!(reader.len(), 40 * 640, "all samples landed");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn meeting_directories_are_created_private() {
        let root = scratch();
        let meeting_dir = root.join("nested").join("meeting-id");
        crypto::create_private_dir_all(&meeting_dir).expect("mkdir");
        let mode = std::fs::metadata(&meeting_dir)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "a new meeting directory is not traversable");
        // Idempotent — start() calls this on every session, including re-entry.
        crypto::create_private_dir_all(&meeting_dir).expect("mkdir again");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod stop_phase_tests {
    //! These tests cover the two-phase stop contract introduced for the long-
    //! session responsiveness fix: phase 1 returns immediately with the raw
    //! WAV path; phase 2 (`finalize_encryption`) runs on a worker thread and
    //! produces the encrypted artifact, cleaning up the plaintext.
    //!
    //! We avoid touching audio capture (cpal / SCK) here so the tests run in
    //! CI without device permissions — we exercise `finalize_encryption`
    //! directly with a synthetic WAV-like blob.

    use super::RecordingHandle;
    use std::path::PathBuf;

    fn tmp_wav(bytes: &[u8]) -> PathBuf {
        let mut path = std::env::temp_dir();
        let nonce = format!(
            "lumen-test-{}-{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        path.push(nonce);
        std::fs::write(&path, bytes).expect("write test wav");
        path
    }

    #[test]
    fn finalize_encryption_produces_encrypted_file_and_removes_plaintext() {
        let wav = tmp_wav(b"RIFF\x10\x00\x00\x00WAVEfake-payload");
        let wav_clone = wav.clone();
        let enc = RecordingHandle::finalize_encryption(&wav).expect("encrypt");

        // Encrypted artifact lives next to the WAV with the `.wav.enc` extension.
        assert!(
            enc.exists(),
            "encrypted file should exist at {}",
            enc.display()
        );
        assert_eq!(
            enc.extension().and_then(|s| s.to_str()),
            Some("enc"),
            "encrypted extension preserved"
        );

        // Plaintext is removed after a successful encrypt.
        assert!(!wav_clone.exists(), "plaintext WAV should be deleted");

        let _ = std::fs::remove_file(&enc);
    }
}
