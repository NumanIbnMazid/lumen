pub mod loopback;
pub mod mic;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::Instant,
};

use hound::{SampleFormat, WavSpec, WavWriter};
use thiserror::Error;

use crate::crypto;

pub use mic::MicCapture;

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

/// Shared state while a recording is active.
struct ActiveRecording {
    meeting_id: String,
    wav_path: PathBuf,
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    started_at: Instant,
    paused: bool,
    mic_rms: Arc<Mutex<f32>>,
}

pub struct RecordingHandle {
    inner: Mutex<Option<ActiveRecording>>,
}

impl RecordingHandle {
    pub fn new() -> Self {
        Self { inner: Mutex::new(None) }
    }

    pub fn start(
        &self,
        meeting_id: String,
        recordings_dir: PathBuf,
    ) -> Result<(), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        if guard.is_some() {
            return Err(AudioError::AlreadyRecording);
        }

        let meeting_dir = recordings_dir.join(&meeting_id);
        std::fs::create_dir_all(&meeting_dir)?;

        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let wav_path = meeting_dir.join(format!("{ts}.wav"));

        let mic_rms = Arc::new(Mutex::new(0.0_f32));

        // Build WAV writer with device sample rate; mic module fills in real rate.
        // Use 48000 as default — mic::start_stream may differ, but hound will use
        // whatever sample_rate we give it. We query cpal for the actual rate.
        let sample_rate = mic::device_sample_rate().unwrap_or(48000);

        let spec = WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let writer = WavWriter::create(&wav_path, spec)?;
        let writer = Arc::new(Mutex::new(writer));

        let active = ActiveRecording {
            meeting_id,
            wav_path: wav_path.clone(),
            writer: Arc::clone(&writer),
            started_at: Instant::now(),
            paused: false,
            mic_rms: Arc::clone(&mic_rms),
        };

        // Spawn mic capture on a dedicated thread.
        mic::start_stream(Arc::clone(&writer), Arc::clone(&mic_rms));

        *guard = Some(active);
        Ok(())
    }

    pub fn stop(&self) -> Result<(String, String), AudioError> {
        let mut guard = self.inner.lock().unwrap();
        let active = guard.take().ok_or(AudioError::NotRecording)?;

        mic::stop_stream();

        // Finalise WAV (flushes headers).
        let writer = Arc::try_unwrap(active.writer)
            .map_err(|_| AudioError::Cpal("writer still borrowed".to_string()))?
            .into_inner()
            .unwrap();
        writer.finalize()?;

        // Encrypt in-place.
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
