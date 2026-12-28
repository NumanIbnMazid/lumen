use std::cell::RefCell;
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, Stream,
};
use serde::Serialize;

use crate::audio::mixer::{Mixer, StreamResampler};

#[cfg(any(target_os = "macos", test))]
pub const MACOS_MICROPHONE_PERMISSION_DENIED_MSG: &str =
    "macOS microphone permission denied: allow Lumen in System Settings > Privacy & Security > Microphone, then try again.";

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MicrophonePermissionStatus {
    Authorized,
    Denied,
    Restricted,
    NotDetermined,
}

#[cfg(any(target_os = "macos", test))]
fn parse_av_authorization_status(raw: isize) -> MicrophonePermissionStatus {
    match raw {
        0 => MicrophonePermissionStatus::NotDetermined,
        1 => MicrophonePermissionStatus::Restricted,
        2 => MicrophonePermissionStatus::Denied,
        3 => MicrophonePermissionStatus::Authorized,
        // Unknown OS status fails closed rather than silently recording zeros.
        _ => MicrophonePermissionStatus::Denied,
    }
}

#[cfg(any(target_os = "macos", test))]
fn evaluate_microphone_permission<F>(
    status: MicrophonePermissionStatus,
    request_access: F,
) -> Result<(), String>
where
    F: FnOnce() -> bool,
{
    match status {
        MicrophonePermissionStatus::Authorized => Ok(()),
        MicrophonePermissionStatus::NotDetermined => {
            if request_access() {
                Ok(())
            } else {
                Err(MACOS_MICROPHONE_PERMISSION_DENIED_MSG.to_string())
            }
        }
        MicrophonePermissionStatus::Denied | MicrophonePermissionStatus::Restricted => {
            Err(MACOS_MICROPHONE_PERMISSION_DENIED_MSG.to_string())
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_permission {
    #[cfg(not(test))]
    use std::sync::{mpsc, Mutex};
    #[cfg(not(test))]
    use std::time::Duration;

    #[cfg(not(test))]
    use block2::RcBlock;
    #[cfg(not(test))]
    use objc2::runtime::Bool;
    use objc2::{msg_send, runtime::AnyClass};
    use objc2_foundation::NSString;

    use super::{parse_av_authorization_status, MicrophonePermissionStatus};

    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVMediaTypeAudio: *const NSString;
    }

    pub fn status() -> MicrophonePermissionStatus {
        let Some(cls) = AnyClass::get(c"AVCaptureDevice") else {
            log::warn!("[lumen] AVCaptureDevice class unavailable; failing closed on microphone permission");
            return MicrophonePermissionStatus::Denied;
        };
        // SAFETY: `AVMediaTypeAudio` is an immutable framework constant exported by
        // `AVFoundation`, and `+[AVCaptureDevice authorizationStatusForMediaType:]`
        // is thread-safe and side-effect free.
        let raw: isize = unsafe {
            let media_type = AVMediaTypeAudio;
            if media_type.is_null() {
                return MicrophonePermissionStatus::Denied;
            }
            msg_send![cls, authorizationStatusForMediaType: &*media_type]
        };
        parse_av_authorization_status(raw)
    }

    #[cfg(not(test))]
    pub fn prompt_if_undetermined() -> bool {
        let Some(cls) = AnyClass::get(c"AVCaptureDevice") else {
            return false;
        };
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let sender_slot = Mutex::new(Some(tx));
        // `RcBlock` lives on the heap so Objective-C's `Block_copy` retains a
        // valid reference even if `recv_timeout` returns before the callback runs.
        let handler = RcBlock::new(move |granted: Bool| {
            if let Ok(mut guard) = sender_slot.lock() {
                if let Some(sender) = guard.take() {
                    let _ = sender.send(granted.as_bool());
                }
            }
        });
        // SAFETY: `requestAccessForMediaType:completionHandler:` copies the block and
        // invokes it on an AVFoundation dispatch queue once the user responds.
        unsafe {
            let media_type = AVMediaTypeAudio;
            if media_type.is_null() {
                return false;
            }
            let _: () = msg_send![
                cls,
                requestAccessForMediaType: &*media_type,
                completionHandler: &*handler
            ];
        }
        rx.recv_timeout(Duration::from_secs(60)).unwrap_or(false)
    }
}

#[cfg(all(target_os = "macos", not(test)))]
pub(crate) fn ensure_microphone_permission() -> Result<(), String> {
    let status = macos_permission::status();
    log::info!("[lumen] macOS microphone authorization status: {status:?}");
    evaluate_microphone_permission(status, macos_permission::prompt_if_undetermined)
}

#[cfg(any(not(target_os = "macos"), test))]
pub(crate) fn ensure_microphone_permission() -> Result<(), String> {
    Ok(())
}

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
    ensure_microphone_permission()?;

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

// ── File-as-mic source (LUM-0088 Enabler 1, dev-only) ─────────────────────────

/// Read a WAV file to mono f32 at its native rate. Pure (no threads / no mixer)
/// so the decode path is unit-testable headlessly against the committed
/// `.qa-fixtures` clips. Handles int (16/24/32-bit) and float samples; downmixes
/// multi-channel to mono. Returns `(native_rate, mono_samples)`.
pub(crate) fn read_wav_mono_f32(path: &str) -> Result<(u32, Vec<f32>), String> {
    let reader = hound::WavReader::open(path).map_err(|e| format!("open {path}: {e}"))?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .into_samples::<f32>()
            .collect::<Result<_, _>>()
            .map_err(|e| format!("read float samples: {e}"))?,
        hound::SampleFormat::Int => {
            // Normalize by the format's full-scale so 16/24/32-bit all land in
            // roughly [-1, 1] — the same convention `build_stream_i16` uses.
            let scale = (1i64 << (spec.bits_per_sample.saturating_sub(1))) as f32;
            reader
                .into_samples::<i32>()
                .map(|r| r.map(|s| s as f32 / scale))
                .collect::<Result<_, _>>()
                .map_err(|e| format!("read int samples: {e}"))?
        }
    };
    if interleaved.is_empty() {
        return Err(format!("{path} has no samples"));
    }
    Ok((
        spec.sample_rate.max(1),
        mix_to_mono_f32(&interleaved, channels),
    ))
}

/// Native frames per ~10 ms tick — the pacing granularity of the file source.
fn file_tick_frames(native_rate: u32) -> usize {
    (native_rate as usize / 100).max(1)
}

/// Dev-only alternative to [`start_stream`] that streams a WAV into the `Mixer`
/// at **real-time pace** (LUM-0088), so the vendor streamer + live diarization
/// see live-like timing instead of a burst. Activated only via the
/// `LUMEN_TEST_AUDIO_FILE` gate in `audio/mod.rs`, and compiled ONLY in debug
/// builds (`cfg(debug_assertions)`) so it can never ship. After the clip ends
/// the thread parks on the stop signal so `stop_and_join` behaves like the mic.
#[cfg(debug_assertions)]
pub fn start_file_stream(path: &str, mixer: Arc<Mixer>) -> Result<StreamHandle, String> {
    let (native_rate, mono) = read_wav_mono_f32(path)?;
    let tick = file_tick_frames(native_rate);
    let tick_dur = std::time::Duration::from_millis(10);
    let (stop_tx, stop_rx) = mpsc::sync_channel::<()>(1);
    log::warn!(
        "[lumen] DEV file-as-mic: streaming {path} ({native_rate} Hz, {} samples) at real-time pace",
        mono.len()
    );

    let join = std::thread::Builder::new()
        .name("lumen-file-mic".into())
        .spawn(move || {
            let mut resampler = StreamResampler::new(native_rate);
            let mut next = std::time::Instant::now();
            for chunk in mono.chunks(tick) {
                // Stop promptly if the session is torn down mid-clip.
                if stop_rx.try_recv().is_ok() {
                    return;
                }
                let resampled = resampler.push_and_resample(chunk);
                if !resampled.is_empty() {
                    mixer.push_mic(&resampled);
                }
                // Absolute-time pacing so per-chunk work doesn't accumulate drift.
                next += tick_dur;
                if let Some(sleep) = next.checked_duration_since(std::time::Instant::now()) {
                    std::thread::sleep(sleep);
                }
            }
            let flushed = resampler.flush();
            if !flushed.is_empty() {
                mixer.push_mic(&flushed);
            }
            // Clip exhausted — park until the session stops (mirrors the mic
            // thread blocking on the cpal stream) so the handle joins cleanly.
            let _ = stop_rx.recv();
        })
        .map_err(|e| format!("spawn file-mic thread: {e}"))?;

    Ok(StreamHandle {
        stop_tx,
        join: Some(join),
    })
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

#[cfg(test)]
mod file_source_tests {
    use super::{file_tick_frames, mix_to_mono_f32, read_wav_mono_f32};

    #[test]
    fn stereo_downmixes_to_mono_by_averaging() {
        // L/R interleaved: (0.2,0.4) → 0.3, (−0.5,0.5) → 0.0.
        let out = mix_to_mono_f32(&[0.2, 0.4, -0.5, 0.5], 2);
        assert_eq!(out.len(), 2);
        assert!((out[0] - 0.3).abs() < 1e-6);
        assert!(out[1].abs() < 1e-6);
        // Mono passes through unchanged.
        assert_eq!(mix_to_mono_f32(&[0.1, -0.2], 1), vec![0.1, -0.2]);
    }

    #[test]
    fn tick_frames_is_10ms_of_native_audio() {
        assert_eq!(file_tick_frames(48_000), 480);
        assert_eq!(file_tick_frames(16_000), 160);
        assert_eq!(file_tick_frames(0), 1); // never zero (would spin)
    }

    #[test]
    fn reads_a_committed_qa_clip_to_mono() {
        // Real headless decode of a committed fixture (no mic, no vendor). Guarded
        // so a stripped checkout skips rather than fails.
        let clip = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../.qa-fixtures/audio/1781120571.clip.wav"
        );
        if !std::path::Path::new(clip).exists() {
            eprintln!("skipping: fixture {clip} not present");
            return;
        }
        let (rate, mono) = read_wav_mono_f32(clip).expect("decode qa clip");
        assert!(rate >= 8_000, "sane sample rate, got {rate}");
        assert!(!mono.is_empty(), "clip decoded to samples");
        // Samples are normalized to roughly [-1, 1].
        let peak = mono.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        assert!(peak <= 1.5, "normalized amplitude, peak {peak}");
    }
}

#[cfg(test)]
mod permission_tests {
    use super::{
        evaluate_microphone_permission, parse_av_authorization_status, MicrophonePermissionStatus,
        MACOS_MICROPHONE_PERMISSION_DENIED_MSG,
    };

    #[test]
    fn maps_av_authorization_codes_and_fails_closed_on_unknown() {
        assert_eq!(
            parse_av_authorization_status(0),
            MicrophonePermissionStatus::NotDetermined
        );
        assert_eq!(
            parse_av_authorization_status(1),
            MicrophonePermissionStatus::Restricted
        );
        assert_eq!(
            parse_av_authorization_status(2),
            MicrophonePermissionStatus::Denied
        );
        assert_eq!(
            parse_av_authorization_status(3),
            MicrophonePermissionStatus::Authorized
        );
        assert_eq!(
            parse_av_authorization_status(99),
            MicrophonePermissionStatus::Denied
        );
        assert_eq!(
            parse_av_authorization_status(-1),
            MicrophonePermissionStatus::Denied
        );
    }

    #[test]
    fn authorized_status_allows_stream_without_prompting() {
        let mut prompted = false;
        let res = evaluate_microphone_permission(MicrophonePermissionStatus::Authorized, || {
            prompted = true;
            false
        });
        assert!(res.is_ok());
        assert!(!prompted);
    }

    #[test]
    fn undetermined_status_prompts_once_and_propagates_decision() {
        let granted =
            evaluate_microphone_permission(MicrophonePermissionStatus::NotDetermined, || true);
        assert!(granted.is_ok());

        let denied =
            evaluate_microphone_permission(MicrophonePermissionStatus::NotDetermined, || false);
        assert_eq!(denied.unwrap_err(), MACOS_MICROPHONE_PERMISSION_DENIED_MSG);
    }

    #[test]
    fn denied_and_restricted_statuses_fail_closed_without_prompting() {
        for status in [
            MicrophonePermissionStatus::Denied,
            MicrophonePermissionStatus::Restricted,
        ] {
            let mut prompted = false;
            let err = evaluate_microphone_permission(status, || {
                prompted = true;
                true
            })
            .expect_err("denied or restricted mic status must fail closed");
            assert!(!prompted);
            assert_eq!(err, MACOS_MICROPHONE_PERMISSION_DENIED_MSG);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_av_foundation_microphone_status_queries_cleanly() {
        let status = super::macos_permission::status();
        assert!(matches!(
            status,
            MicrophonePermissionStatus::Authorized
                | MicrophonePermissionStatus::Denied
                | MicrophonePermissionStatus::Restricted
                | MicrophonePermissionStatus::NotDetermined
        ));
    }
}
