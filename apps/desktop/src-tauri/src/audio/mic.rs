use std::cell::RefCell;
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, Stream,
};
use serde::Serialize;

use crate::audio::mixer::{Mixer, StreamResampler};

// Resampler lives on the cpal/WASAPI callback thread (not the spawn thread). `thread_local`
// avoids `Send` issues with `Rc` and mutex poisoning if drain ever panicked.
thread_local! {
    static MIC_RESAMPLER: RefCell<Option<(u32, StreamResampler)>> = const { RefCell::new(None) };
}

fn resample_mic_chunk(native_rate: u32, mono: &[f32]) -> Vec<f32> {
    MIC_RESAMPLER.with(|cell| {
        let mut slot = cell.borrow_mut();
        let needs_init = slot
            .as_ref()
            .map(|(rate, _)| *rate != native_rate)
            .unwrap_or(true);
        if needs_init {
            *slot = Some((native_rate, StreamResampler::new(native_rate)));
        }
        slot.as_mut()
            .expect("resampler slot")
            .1
            .push_and_resample(mono)
    })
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
        let _ = self.stop_tx.send(());
        if let Some(j) = self.join.take() {
            j.join().ok();
        }
    }
}

// ── Stream start ──────────────────────────────────────────────────────────────

/// Spawn a dedicated thread owning the cpal Stream for the given device.
///
/// Captured audio is resampled to [`crate::audio::mixer::MIXED_RATE`] mono f32
/// and pushed to the shared `Mixer`. The mixer is the single producer for the
/// WAV writer and the transcription ring buffer — see `audio/mixer.rs`.
///
/// `device_name = None` uses the system default input device.
pub fn start_stream(
    device_name: Option<String>,
    mixer: Arc<Mixer>,
) -> Result<StreamHandle, String> {
    let host = cpal::default_host();
    let device = if let Some(ref name) = device_name {
        host.input_devices()
            .ok()
            .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(name.as_str())))
            .or_else(|| host.default_input_device())
    } else {
        host.default_input_device()
    };
    let device = device.ok_or_else(|| "no input device available".to_string())?;
    device
        .default_input_config()
        .map_err(|e| format!("default_input_config: {e}"))?;

    let (stop_tx, stop_rx) = mpsc::sync_channel::<()>(1);

    let join = std::thread::Builder::new()
        .name("lumen-mic".into())
        .spawn(move || {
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
                    Arc::clone(&mixer),
                ),
                SampleFormat::I16 => build_stream_i16(
                    &device,
                    &config.into(),
                    channels,
                    native_rate,
                    Arc::clone(&mixer),
                ),
                _ => {
                    eprintln!("[lumen] unsupported sample format");
                    return;
                }
            };

            if let Ok(stream) = stream_result {
                if let Err(e) = stream.play() {
                    eprintln!("[lumen] mic stream.play: {e}");
                    return;
                }
                // Block until stop_and_join() signals or the sender is dropped.
                let _ = stop_rx.recv();
                // `stream` drops here — audio capture stops.
            }
        })
        .map_err(|e| format!("spawn mic thread: {e}"))?;

    Ok(StreamHandle {
        stop_tx,
        join: Some(join),
    })
}

// ── Internal helpers ──────────────────────────────────────────────────────────

fn build_stream_f32(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    native_rate: u32,
    mixer: Arc<Mixer>,
) -> Result<Stream, cpal::BuildStreamError> {
    device.build_input_stream(
        config,
        move |data: &[f32], _| {
            let mono = mix_to_mono_f32(data, channels);
            let resampled = resample_mic_chunk(native_rate, &mono);
            mixer.push_mic(&resampled);
        },
        |e| eprintln!("[lumen] mic stream error: {e}"),
        None,
    )
}

fn build_stream_i16(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    native_rate: u32,
    mixer: Arc<Mixer>,
) -> Result<Stream, cpal::BuildStreamError> {
    device.build_input_stream(
        config,
        move |data: &[i16], _| {
            let f32_data: Vec<f32> = data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
            let mono = mix_to_mono_f32(&f32_data, channels);
            let resampled = resample_mic_chunk(native_rate, &mono);
            mixer.push_mic(&resampled);
        },
        |e| eprintln!("[lumen] mic stream error: {e}"),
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
