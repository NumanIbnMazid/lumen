use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex, OnceLock,
};
use std::thread::JoinHandle;

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, Stream,
};
use hound::WavWriter;

use crate::audio::buffer::AudioRingBuffer;

static PAUSED: AtomicBool = AtomicBool::new(false);

// Signal channel: dropping the sender wakes the audio thread so it can exit.
static STOP_TX: OnceLock<Mutex<Option<mpsc::SyncSender<()>>>> = OnceLock::new();

fn stop_cell() -> &'static Mutex<Option<mpsc::SyncSender<()>>> {
    STOP_TX.get_or_init(|| Mutex::new(None))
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

/// Spawn a dedicated thread that owns the cpal Stream.
///
/// cpal's macOS CoreAudio Stream is !Send + !Sync (it wraps Box<dyn FnMut()>),
/// so it must stay on the thread that created it. The returned JoinHandle lets
/// the caller wait for the thread to exit before finalising the WAV writer.
pub fn start_stream(
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    rms_out: Arc<Mutex<f32>>,
    ring: Arc<AudioRingBuffer>,
) -> JoinHandle<()> {
    let (tx, rx) = mpsc::sync_channel::<()>(1);
    *stop_cell().lock().unwrap() = Some(tx);

    std::thread::spawn(move || {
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
        let stream_result = match config.sample_format() {
            SampleFormat::F32 => {
                build_stream_f32(&device, &config.into(), channels, Arc::clone(&writer), Arc::clone(&rms_out), Arc::clone(&ring))
            }
            SampleFormat::I16 => {
                build_stream_i16(&device, &config.into(), channels, Arc::clone(&writer), Arc::clone(&rms_out), Arc::clone(&ring))
            }
            _ => {
                eprintln!("[lumen] unsupported sample format");
                return;
            }
        };

        if let Ok(stream) = stream_result {
            let _ = stream.play();
            // Block until stop_stream() drops the sender (rx.recv() returns Err).
            let _ = rx.recv();
            // `stream` drops here — capture stops. Arc clone of `writer` also dropped.
        }
    })
}

/// Signal the audio thread to stop; the caller should join the handle.
pub fn stop_stream() {
    let _ = stop_cell().lock().unwrap().take();
    PAUSED.store(false, Ordering::SeqCst);
}

fn build_stream_f32(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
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
            let mono_f32 = mix_to_mono_f32(data, channels);
            update_rms_f32(&mono_f32, &rms_out);
            let i16_samples = write_i16_samples(&mono_f32, &writer);
            ring.push(&i16_samples);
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
    ring: Arc<AudioRingBuffer>,
) -> Result<Stream, cpal::BuildStreamError> {
    device.build_input_stream(
        config,
        move |data: &[i16], _| {
            if PAUSED.load(Ordering::SeqCst) {
                return;
            }
            let f32_data: Vec<f32> = data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
            let mono_f32 = mix_to_mono_f32(&f32_data, channels);
            update_rms_f32(&mono_f32, &rms_out);
            let i16_samples = write_i16_samples(&mono_f32, &writer);
            ring.push(&i16_samples);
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

fn update_rms_f32(mono: &[f32], rms_out: &Mutex<f32>) {
    if mono.is_empty() {
        return;
    }
    let sum_sq: f32 = mono.iter().map(|s| s * s).sum();
    let rms = (sum_sq / mono.len() as f32).sqrt();
    *rms_out.lock().unwrap() = rms;
}

/// Convert f32 mono samples to i16, write to WAV, and return the i16 vec
/// so the caller can also push it to the ring buffer.
fn write_i16_samples(
    mono: &[f32],
    writer: &Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>,
) -> Vec<i16> {
    let i16_samples: Vec<i16> = mono
        .iter()
        .map(|&s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect();
    let mut w = writer.lock().unwrap();
    for &sample in &i16_samples {
        let _ = w.write_sample(sample);
    }
    i16_samples
}
