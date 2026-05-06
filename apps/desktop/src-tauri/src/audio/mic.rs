use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::thread::JoinHandle;

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, Stream,
};
use hound::WavWriter;
use serde::Serialize;

use crate::audio::buffer::AudioRingBuffer;

// ── Pause state (shared across all active streams) ───────────────────────────

static PAUSED: AtomicBool = AtomicBool::new(false);

pub fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
}

// ── Device enumeration ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

pub fn list_input_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host.default_input_device().and_then(|d| d.name().ok());
    match host.input_devices() {
        Err(_) => vec![],
        Ok(devs) => devs
            .filter_map(|d| {
                let name = d.name().ok()?;
                let is_default = Some(&name) == default_name.as_ref();
                Some(AudioDeviceInfo { name, is_default })
            })
            .collect(),
    }
}

// ── Stream handle ─────────────────────────────────────────────────────────────

pub struct StreamHandle {
    stop_tx: mpsc::SyncSender<()>,
    join: Option<JoinHandle<()>>,
}

impl StreamHandle {
    /// Signal the stream thread to stop and block until it exits.
    pub fn stop_and_join(mut self) {
        let _ = self.stop_tx.try_send(());
        if let Some(j) = self.join.take() {
            j.join().ok();
        }
    }
}

// ── Stream start ──────────────────────────────────────────────────────────────

/// Spawn a dedicated thread owning the cpal Stream for the given device.
///
/// All audio is resampled to 16 kHz and pushed as i16 samples to both the
/// ring buffer (for live transcription) and the WAV writer (for storage).
/// `device_name = None` uses the system default input device.
pub fn start_stream(
    device_name: Option<String>,
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    rms_out: Arc<Mutex<f32>>,
    ring: Arc<AudioRingBuffer>,
) -> StreamHandle {
    let (stop_tx, stop_rx) = mpsc::sync_channel::<()>(1);

    let join = std::thread::spawn(move || {
        let host = cpal::default_host();

        let device = if let Some(ref name) = device_name {
            let found = host.input_devices().ok().and_then(|mut devs| {
                devs.find(|d| d.name().ok().as_deref() == Some(name.as_str()))
            });
            if found.is_none() {
                eprintln!("[lumen] audio device '{name}' not found, falling back to default");
            }
            found.or_else(|| host.default_input_device())
        } else {
            host.default_input_device()
        };

        let device = match device {
            Some(d) => d,
            None => {
                eprintln!("[lumen] no input device available");
                return;
            }
        };

        let config = match device.default_input_config() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[lumen] default_input_config: {e}");
                return;
            }
        };

        let native_rate = config.sample_rate().0;
        let channels = config.channels() as usize;

        let stream_result = match config.sample_format() {
            SampleFormat::F32 => build_stream_f32(
                &device,
                &config.into(),
                channels,
                native_rate,
                Arc::clone(&writer),
                Arc::clone(&rms_out),
                Arc::clone(&ring),
            ),
            SampleFormat::I16 => build_stream_i16(
                &device,
                &config.into(),
                channels,
                native_rate,
                Arc::clone(&writer),
                Arc::clone(&rms_out),
                Arc::clone(&ring),
            ),
            _ => {
                eprintln!("[lumen] unsupported sample format");
                return;
            }
        };

        if let Ok(stream) = stream_result {
            let _ = stream.play();
            // Block until stop_and_join() signals or the sender is dropped.
            let _ = stop_rx.recv();
            // `stream` drops here — audio capture stops.
        }
    });

    StreamHandle {
        stop_tx,
        join: Some(join),
    }
}

// ── Internal helpers ──────────────────────────────────────────────────────────

fn build_stream_f32(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    native_rate: u32,
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    rms_out: Arc<Mutex<f32>>,
    ring: Arc<AudioRingBuffer>,
) -> Result<Stream, cpal::BuildStreamError> {
    device.build_input_stream(
        config,
        move |data: &[f32], _| {
            if PAUSED.load(Ordering::SeqCst) {
                return;
            }
            let mono = mix_to_mono_f32(data, channels);
            process_audio(&mono, native_rate, &writer, &rms_out, &ring);
        },
        |e| eprintln!("[lumen] stream error: {e}"),
        None,
    )
}

fn build_stream_i16(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    native_rate: u32,
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    rms_out: Arc<Mutex<f32>>,
    ring: Arc<AudioRingBuffer>,
) -> Result<Stream, cpal::BuildStreamError> {
    device.build_input_stream(
        config,
        move |data: &[i16], _| {
            if PAUSED.load(Ordering::SeqCst) {
                return;
            }
            let f32_data: Vec<f32> = data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
            let mono = mix_to_mono_f32(&f32_data, channels);
            process_audio(&mono, native_rate, &writer, &rms_out, &ring);
        },
        |e| eprintln!("[lumen] stream error: {e}"),
        None,
    )
}

fn mix_to_mono_f32(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels == 1 {
        return interleaved.to_vec();
    }
    let ch = channels as f32;
    interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / ch)
        .collect()
}

/// Resample to 16 kHz, convert to i16, write to WAV writer and ring buffer.
fn process_audio(
    mono: &[f32],
    native_rate: u32,
    writer: &Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>,
    rms_out: &Mutex<f32>,
    ring: &AudioRingBuffer,
) {
    if mono.is_empty() {
        return;
    }

    // Update audio level meter.
    let sum_sq: f32 = mono.iter().map(|s| s * s).sum();
    *rms_out.lock().unwrap() = (sum_sq / mono.len() as f32).sqrt();

    let resampled = resample_to_16k(mono, native_rate);
    let i16_samples: Vec<i16> = resampled
        .iter()
        .map(|&s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect();

    {
        let mut w = writer.lock().unwrap();
        for &sample in &i16_samples {
            let _ = w.write_sample(sample);
        }
    }

    ring.push(&i16_samples);
}

/// Linear interpolation resample from `native_rate` Hz to 16 000 Hz.
fn resample_to_16k(samples: &[f32], native_rate: u32) -> Vec<f32> {
    const TARGET: u32 = 16_000;
    if native_rate == TARGET || samples.len() < 2 {
        return samples.to_vec();
    }
    let n = samples.len();
    let out_len = (n as f64 * TARGET as f64 / native_rate as f64).ceil() as usize;
    let mut out = Vec::with_capacity(out_len);
    let step = native_rate as f64 / TARGET as f64;
    let mut pos = 0.0_f64;
    while pos < (n - 1) as f64 {
        let i = pos as usize;
        let frac = (pos - i as f64) as f32;
        out.push(samples[i] + frac * (samples[i + 1] - samples[i]));
        pos += step;
    }
    out
}
