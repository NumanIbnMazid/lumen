use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, Stream,
};
use hound::WavWriter;

static PAUSED: AtomicBool = AtomicBool::new(false);

// Active stream kept alive for its lifetime.
static STREAM: OnceLock<Mutex<Option<Stream>>> = OnceLock::new();

fn stream_cell() -> &'static Mutex<Option<Stream>> {
    STREAM.get_or_init(|| Mutex::new(None))
}

/// Return the default input device's native sample rate, or None on failure.
pub fn device_sample_rate() -> Option<u32> {
    let host = cpal::default_host();
    let device = host.default_input_device()?;
    let config = device.default_input_config().ok()?;
    Some(config.sample_rate().0)
}

pub fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
}

/// Spawn mic capture stream. Samples are written as i16 mono WAV.
pub fn start_stream(
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    rms_out: Arc<Mutex<f32>>,
) {
    let host = cpal::default_host();
    let device = match host.default_input_device() {
        Some(d) => d,
        None => {
            eprintln!("[lumen] no default input device");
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

    let channels = config.channels() as usize;

    let stream = match config.sample_format() {
        SampleFormat::F32 => build_stream_f32(&device, &config.into(), channels, writer, rms_out),
        SampleFormat::I16 => build_stream_i16(&device, &config.into(), channels, writer, rms_out),
        _ => {
            eprintln!("[lumen] unsupported sample format");
            return;
        }
    };

    if let Ok(s) = stream {
        let _ = s.play();
        *stream_cell().lock().unwrap() = Some(s);
    }
}

pub fn stop_stream() {
    // Dropping the Stream stops capture.
    *stream_cell().lock().unwrap() = None;
    PAUSED.store(false, Ordering::SeqCst);
}

fn build_stream_f32(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    rms_out: Arc<Mutex<f32>>,
) -> Result<Stream, cpal::BuildStreamError> {
    device.build_input_stream(
        config,
        move |data: &[f32], _| {
            if PAUSED.load(Ordering::SeqCst) {
                return;
            }
            let mono = mix_to_mono_f32(data, channels);
            update_rms_f32(&mono, &rms_out);
            write_i16_samples(&mono, &writer);
        },
        |e| eprintln!("[lumen] stream error: {e}"),
        None,
    )
}

fn build_stream_i16(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    rms_out: Arc<Mutex<f32>>,
) -> Result<Stream, cpal::BuildStreamError> {
    device.build_input_stream(
        config,
        move |data: &[i16], _| {
            if PAUSED.load(Ordering::SeqCst) {
                return;
            }
            // Convert i16 → f32 for uniform processing.
            let f32_data: Vec<f32> = data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
            let mono = mix_to_mono_f32(&f32_data, channels);
            update_rms_f32(&mono, &rms_out);
            write_i16_samples(&mono, &writer);
        },
        |e| eprintln!("[lumen] stream error: {e}"),
        None,
    )
}

/// Average all channels into a single mono channel.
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

fn update_rms_f32(mono: &[f32], rms_out: &Mutex<f32>) {
    if mono.is_empty() {
        return;
    }
    let sum_sq: f32 = mono.iter().map(|s| s * s).sum();
    let rms = (sum_sq / mono.len() as f32).sqrt();
    *rms_out.lock().unwrap() = rms;
}

fn write_i16_samples(mono: &[f32], writer: &Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>) {
    let mut w = writer.lock().unwrap();
    for &s in mono {
        let clamped = s.clamp(-1.0, 1.0);
        let sample = (clamped * i16::MAX as f32) as i16;
        let _ = w.write_sample(sample);
    }
}
