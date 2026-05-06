pub mod buffer;
pub mod loopback;
pub mod mic;
pub mod system;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};

use hound::{SampleFormat, WavSpec, WavWriter};
use thiserror::Error;

use crate::crypto;

pub use buffer::AudioRingBuffer;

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

struct ActiveRecording {
    meeting_id: String,
    wav_path: PathBuf,
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    streams: Vec<mic::StreamHandle>,
    system_audio: Option<system::SystemAudioHandle>,
    started_at: Instant,
    paused: bool,
    mic_rms: Arc<Mutex<f32>>,
}

pub struct RecordingHandle {
    inner: Mutex<Option<ActiveRecording>>,
    ring: Arc<AudioRingBuffer>,
}

impl RecordingHandle {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
            ring: Arc::new(AudioRingBuffer::new()),
        }
    }

    /// Arc to the shared ring buffer, passed to the transcription handle.
    pub fn ring_buffer_arc(&self) -> Arc<AudioRingBuffer> {
        Arc::clone(&self.ring)
    }

    /// Both streams always resample to 16 kHz before pushing, so this is constant.
    pub fn sample_rate(&self) -> u32 {
        16_000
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
    ) -> Result<(), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        if guard.is_some() {
            return Err(AudioError::AlreadyRecording);
        }

        self.ring.clear();

        let meeting_dir = recordings_dir.join(&meeting_id);
        std::fs::create_dir_all(&meeting_dir)?;

        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let wav_path = meeting_dir.join(format!("{ts}.wav"));

        let mic_rms = Arc::new(Mutex::new(0.0_f32));

        // Both streams resample to 16 kHz, so WAV spec is constant.
        let spec = WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let writer = Arc::new(Mutex::new(WavWriter::create(&wav_path, spec)?));

        let streams = vec![mic::start_stream(
            mic_device,
            Arc::clone(&writer),
            Arc::clone(&mic_rms),
            Arc::clone(&self.ring),
        )];

        // Optional platform-native system audio capture (meeting participants'
        // voices, etc.). Mixes into the same ring buffer and WAV as the mic.
        let system_audio = if capture_system_audio {
            let sa = system::try_start(
                Arc::clone(&self.ring),
                Arc::clone(&writer),
                Arc::clone(&mic_rms),
            );
            if sa.is_none() {
                eprintln!("[lumen] system audio capture unavailable on this platform/config");
            }
            sa
        } else {
            None
        };

        *guard = Some(ActiveRecording {
            meeting_id,
            wav_path,
            writer,
            streams,
            system_audio,
            started_at: Instant::now(),
            paused: false,
            mic_rms,
        });
        Ok(())
    }

    pub fn stop(&self) -> Result<(String, String), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        let active = guard.take().ok_or(AudioError::NotRecording)?;

        // Stop system audio first (it doesn't hold the WAV Arc exclusively).
        drop(active.system_audio);

        // Signal all mic streams to stop, then wait for them to finish.
        for stream in active.streams {
            stream.stop_and_join();
        }
        mic::set_paused(false);

        let writer = Arc::try_unwrap(active.writer)
            .map_err(|_| AudioError::Cpal("writer Arc still held after streams stopped".into()))?
            .into_inner()
            .unwrap();
        writer.finalize()?;

        let enc_path = crypto::encrypt_file(&active.wav_path)?;
        std::fs::remove_file(&active.wav_path)?;

        Ok((active.meeting_id, enc_path.to_string_lossy().to_string()))
    }

    pub fn pause(&self) -> Result<(), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        let active = guard.as_mut().ok_or(AudioError::NotRecording)?;
        active.paused = true;
        mic::set_paused(true);
        Ok(())
    }

    pub fn resume(&self) -> Result<(), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        let active = guard.as_mut().ok_or(AudioError::NotRecording)?;
        active.paused = false;
        mic::set_paused(false);
        Ok(())
    }

    pub fn audio_level(&self) -> f32 {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .map(|a| *a.mic_rms.lock().unwrap())
            .unwrap_or(0.0)
    }

    pub fn duration_ms(&self) -> u64 {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .map(|a| a.started_at.elapsed().as_millis() as u64)
            .unwrap_or(0)
    }
}
