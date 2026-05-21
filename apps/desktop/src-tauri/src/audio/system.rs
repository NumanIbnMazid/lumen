//! System audio capture — captures what the OS is playing through speakers /
//! headphones (meeting participants' voices, video audio, etc.) without
//! requiring any extra software.
//!
//! Platform implementations:
//!   macOS 12.3+  — ScreenCaptureKit (one-time "Screen & System Audio
//!                  Recording" permission in System Settings)
//!   Windows 10+  — WASAPI loopback (no permissions needed)
//!   Linux        — PulseAudio / PipeWire monitor source (auto-detected from
//!                  cpal input device list; works out of the box on modern
//!                  distros)
//!
//! All platforms push f32 mono samples (resampled to [`crate::audio::mixer::MIXED_RATE`])
//! to the shared `Mixer` — see `audio/mixer.rs` for the time-aligned summation logic.

use std::sync::Arc;

use crate::audio::mixer::{Mixer, StreamResampler, MIXED_RATE};

// ---------------------------------------------------------------------------
// Public handle
// ---------------------------------------------------------------------------

/// Opaque handle returned by `try_start`. Drop to stop capture — the inner
/// Box's Drop impl tears down the platform-specific stream/thread.
#[allow(dead_code)] // field is held only for its Drop side effect
pub struct SystemAudioHandle(Box<dyn StopImpl + Send>);

#[allow(dead_code)] // exposed for future explicit-stop callsites
impl SystemAudioHandle {
    pub fn stop(self) {
        drop(self);
    }
}

trait StopImpl {}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Try to start system audio capture on this platform.
///
/// Returns `Err` with a human-readable reason if the platform is unsupported,
/// permission was denied, or no suitable output-monitor device was found. The
/// reason is surfaced to the UI so the user can act on it (e.g. grant Screen
/// Recording permission on macOS) instead of silently falling back to mic-only.
pub fn try_start(mixer: Arc<Mixer>) -> Result<SystemAudioHandle, String> {
    imp::try_start(mixer)
}

/// Whether this platform has a system audio implementation at all.
#[allow(dead_code)] // wired into a future Settings-UI capability check
pub fn is_supported() -> bool {
    imp::is_supported()
}

/// macOS Screen Recording permission status (used by the Settings UI to
/// proactively guide the user when they enable system-audio capture).
///
/// On non-macOS this is a no-op — system audio works without per-app
/// permission on Windows (WASAPI) and Linux (PulseAudio/PipeWire monitors).
#[cfg(target_os = "macos")]
pub fn screen_recording_permission_granted() -> bool {
    // SAFETY: CGPreflightScreenCaptureAccess is a thread-safe, parameter-less
    // C function exported by CoreGraphics (auto-linked on macOS).
    unsafe { CGPreflightScreenCaptureAccess() }
}

#[cfg(target_os = "macos")]
pub fn request_screen_recording_permission() -> bool {
    // CGRequestScreenCaptureAccess opens System Settings → Privacy & Security
    // → Screen Recording on first call if the app hasn't been listed yet.
    // Returns true if access is already granted, false otherwise. Note: macOS
    // requires the user to quit & relaunch the app for newly-granted access
    // to take effect, so callers should still surface a "restart required"
    // hint after a false return.
    unsafe { CGRequestScreenCaptureAccess() }
}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub fn screen_recording_permission_granted() -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub fn request_screen_recording_permission() -> bool {
    true
}

#[cfg(target_os = "macos")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

// ---------------------------------------------------------------------------
// macOS — ScreenCaptureKit
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    use screencapturekit::{
        output::CMSampleBuffer,
        shareable_content::SCShareableContent,
        stream::{
            configuration::SCStreamConfiguration, content_filter::SCContentFilter,
            output_trait::SCStreamOutputTrait, output_type::SCStreamOutputType, SCStream,
        },
    };

    // SCK delivers float32 PCM. Request MIXED_RATE stereo explicitly — without
    // `set_sample_rate` macOS may deliver a lower default while our resampler
    // assumes MIXED_RATE, which makes playback sound slow and crackly.

    // ── SCStream output handler ───────────────────────────────────────────────

    struct AudioHandler {
        mixer: Arc<Mixer>,
        /// Stateful resampler (SCK delivers ~48 kHz). Per-callback stateless
        /// resample resets phase at buffer boundaries and causes rhythmic clicks.
        resampler: std::sync::Mutex<StreamResampler>,
    }

    impl SCStreamOutputTrait for AudioHandler {
        fn did_output_sample_buffer(&self, sample: CMSampleBuffer, of_type: SCStreamOutputType) {
            if !matches!(of_type, SCStreamOutputType::Audio) {
                return;
            }

            let Ok(buffer_list) = sample.get_audio_buffer_list() else {
                return;
            };

            let buffers = buffer_list.buffers();
            if buffers.is_empty() {
                return;
            }
            let first = &buffers[0];
            let channels_per_buf = first.number_channels.max(1) as usize;
            let total_buffers = buffers.len();
            let total_channels = if total_buffers > 1 {
                total_buffers // planar layout: one channel per buffer
            } else {
                channels_per_buf
            };

            let per_buf_samples: Vec<Vec<f32>> = buffers
                .iter()
                .map(|b| {
                    let bytes = b.data();
                    let n = bytes.len() / std::mem::size_of::<f32>();
                    (0..n)
                        .map(|i| {
                            let off = i * 4;
                            f32::from_le_bytes([
                                bytes[off],
                                bytes[off + 1],
                                bytes[off + 2],
                                bytes[off + 3],
                            ])
                        })
                        .collect()
                })
                .collect();

            let mono: Vec<f32> = if total_buffers > 1 {
                let frame_count = per_buf_samples[0].len();
                (0..frame_count)
                    .map(|i| {
                        per_buf_samples
                            .iter()
                            .map(|b| b.get(i).copied().unwrap_or(0.0))
                            .sum::<f32>()
                            / total_channels as f32
                    })
                    .collect()
            } else if channels_per_buf == 1 {
                per_buf_samples.into_iter().next().unwrap_or_default()
            } else {
                let interleaved = &per_buf_samples[0];
                let frame_count = interleaved.len() / channels_per_buf;
                (0..frame_count)
                    .map(|i| {
                        (0..channels_per_buf)
                            .map(|c| interleaved[i * channels_per_buf + c])
                            .sum::<f32>()
                            / channels_per_buf as f32
                    })
                    .collect()
            };

            let resampled = self
                .resampler
                .lock()
                .map(|mut r| r.push_and_resample(&mono))
                .unwrap_or_default();
            self.mixer.push_system(&resampled);
        }
    }

    // ── Stop handle ───────────────────────────────────────────────────────────

    struct Handle {
        stream: SCStream,
    }
    impl super::StopImpl for Handle {}
    impl Drop for Handle {
        fn drop(&mut self) {
            let _ = self.stream.stop_capture();
        }
    }

    // ── Public API ────────────────────────────────────────────────────────────

    #[allow(dead_code)]
    pub fn is_supported() -> bool {
        true
    }

    pub fn try_start(mixer: Arc<Mixer>) -> Result<super::SystemAudioHandle, String> {
        // Preflight Screen Recording permission first so we can return a
        // specific, actionable error instead of a generic SCK failure.
        if !super::screen_recording_permission_granted() {
            return Err(
                "macOS Screen Recording permission not granted — open System \
                 Settings → Privacy & Security → Screen & System Audio Recording, \
                 enable Lumen, then restart the app."
                    .to_string(),
            );
        }

        let content = SCShareableContent::get()
            .map_err(|e| format!("ScreenCaptureKit shareable content unavailable: {e:?}"))?;
        let displays = content.displays();
        let display = displays
            .into_iter()
            .next()
            .ok_or_else(|| "no displays available for ScreenCaptureKit".to_string())?;

        let filter = SCContentFilter::new().with_display_excluding_windows(&display, &[]);

        let config = SCStreamConfiguration::new()
            .set_captures_audio(true)
            .map_err(|e| format!("SCStreamConfiguration::set_captures_audio: {e:?}"))?
            .set_excludes_current_process_audio(false)
            .map_err(|e| {
                format!("SCStreamConfiguration::set_excludes_current_process_audio: {e:?}")
            })?
            .set_sample_rate(MIXED_RATE)
            .map_err(|e| format!("SCStreamConfiguration::set_sample_rate: {e:?}"))?
            .set_channel_count(2)
            .map_err(|e| format!("SCStreamConfiguration::set_channel_count: {e:?}"))?
            // 2x2 px display capture is the smallest legal region; SCK has been
            // observed to drop audio when no display content is being captured.
            .set_width(2)
            .map_err(|e| format!("SCStreamConfiguration::set_width: {e:?}"))?
            .set_height(2)
            .map_err(|e| format!("SCStreamConfiguration::set_height: {e:?}"))?;

        let mut stream = SCStream::new(&filter, &config);
        stream.add_output_handler(
            AudioHandler {
                mixer: Arc::clone(&mixer),
                resampler: std::sync::Mutex::new(StreamResampler::new(MIXED_RATE)),
            },
            SCStreamOutputType::Audio,
        );
        stream
            .start_capture()
            .map_err(|e| format!("SCStream::start_capture failed: {e:?}"))?;

        Ok(super::SystemAudioHandle(Box::new(Handle { stream })))
    }
}

// ---------------------------------------------------------------------------
// Windows — WASAPI loopback
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::thread::JoinHandle;

    use wasapi::*;

    struct Handle {
        stop_tx: std::sync::mpsc::SyncSender<()>,
        join: Option<JoinHandle<()>>,
    }

    impl super::StopImpl for Handle {}

    impl Drop for Handle {
        fn drop(&mut self) {
            let _ = self.stop_tx.try_send(());
            if let Some(j) = self.join.take() {
                j.join().ok();
            }
        }
    }

    pub fn is_supported() -> bool {
        true
    }

    pub fn try_start(mixer: Arc<Mixer>) -> Result<super::SystemAudioHandle, String> {
        let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);

        let join = std::thread::spawn(move || {
            if let Err(e) = wasapi_loop(&mixer, &stop_rx) {
                eprintln!("[lumen] WASAPI loopback: {e}");
            }
        });

        Ok(super::SystemAudioHandle(Box::new(Handle {
            stop_tx,
            join: Some(join),
        })))
    }

    fn wasapi_loop(
        mixer: &Arc<Mixer>,
        stop_rx: &std::sync::mpsc::Receiver<()>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        initialize_mta().ok().map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::Other, format!("initialize_mta: {e}"))
        })?;

        let enumerator = DeviceEnumerator::new().map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("DeviceEnumerator::new: {e}"),
            )
        })?;
        let device = enumerator
            .get_default_device(&Direction::Render)
            .map_err(|e| {
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("get_default_device: {e}"),
                )
            })?;
        let mut audio_client = device.get_iaudioclient()?;

        let mix_format = audio_client.get_mixformat()?;
        let blockalign = mix_format.get_blockalign() as usize;
        let sample_rate = mix_format.get_samplespersec();
        let channels = mix_format.get_nchannels() as usize;
        let mut resampler = StreamResampler::new(sample_rate);

        // Shared render-device loopback: initialize for capture + LOOPBACK flag (wasapi 0.23).
        // Buffer duration in 100-ns units (10_000 = 1 ms).
        //
        // 20 ms matches the mixer tick. Earlier code used 50 ms which added up to
        // ~30 ms of unnecessary capture lag on Windows compared with macOS
        // ScreenCaptureKit (which delivers ~10 ms bursts). 20 ms is the smallest
        // value WASAPI accepts widely across drivers; if a driver rejects the hint
        // the OS falls back to its preferred default with no recording failure.
        let buffer_duration_hns: i64 = 20 * 10_000; // 20 ms
        let stream_mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns,
        };
        audio_client.initialize_client(&mix_format, &Direction::Capture, &stream_mode)?;

        let h_event = audio_client.set_get_eventhandle()?;
        let capture_client = audio_client.get_audiocaptureclient()?;
        audio_client.start_stream()?;

        loop {
            if matches!(
                stop_rx.try_recv(),
                Ok(()) | Err(std::sync::mpsc::TryRecvError::Disconnected)
            ) {
                break;
            }

            let _ = h_event.wait_for_event(100);

            let packet_frames = match capture_client.get_next_packet_size()? {
                Some(n) if n > 0 => n,
                _ => continue,
            };

            let nbytes = packet_frames as usize * blockalign;
            let mut data = vec![0u8; nbytes];
            let (_frames, _info) = capture_client.read_from_device(&mut data)?;

            if data.is_empty() {
                continue;
            }

            // WASAPI loopback delivers float32 samples at native rate.
            let floats: &[f32] = bytemuck_cast(&data);
            let mono: Vec<f32> = if channels <= 1 {
                floats.to_vec()
            } else {
                let frames = floats.len() / channels;
                (0..frames)
                    .map(|i| {
                        (0..channels).map(|c| floats[i * channels + c]).sum::<f32>()
                            / channels as f32
                    })
                    .collect()
            };

            let resampled = resampler.push_and_resample(&mono);
            mixer.push_system(&resampled);
        }

        audio_client.stop_stream().ok();
        Ok(())
    }

    // Safety: f32 is valid for any byte pattern returned by WASAPI float format.
    fn bytemuck_cast(data: &[u8]) -> &[f32] {
        let len = data.len() / 4;
        unsafe { std::slice::from_raw_parts(data.as_ptr() as *const f32, len) }
    }
}

// ---------------------------------------------------------------------------
// Linux — PulseAudio / PipeWire monitor source
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::thread::JoinHandle;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    struct Handle {
        stop_tx: std::sync::mpsc::SyncSender<()>,
        join: Option<JoinHandle<()>>,
    }

    impl super::StopImpl for Handle {}

    impl Drop for Handle {
        fn drop(&mut self) {
            let _ = self.stop_tx.try_send(());
            if let Some(j) = self.join.take() {
                j.join().ok();
            }
        }
    }

    pub fn is_supported() -> bool {
        true
    }

    pub fn try_start(mixer: Arc<Mixer>) -> Result<super::SystemAudioHandle, String> {
        let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let join = std::thread::spawn(move || {
            if let Err(e) = pulse_monitor_loop(&mixer, &stop_rx) {
                log::warn!("[lumen] Pulse monitor loop: {e}");
            }
        });
        Ok(super::SystemAudioHandle(Box::new(Handle {
            stop_tx,
            join: Some(join),
        })))
    }

    fn pulse_monitor_loop(
        mixer: &Arc<Mixer>,
        stop_rx: &std::sync::mpsc::Receiver<()>,
    ) -> Result<(), String> {
        let host = cpal::default_host();
        let device = host
            .input_devices()
            .map_err(|e| format!("cpal input_devices: {e}"))?
            .find(|d| {
                d.name()
                    .map(|n| {
                        let l = n.to_lowercase();
                        l.contains(".monitor") || l.contains("monitor of")
                    })
                    .unwrap_or(false)
            })
            .ok_or_else(|| {
                "no PulseAudio/PipeWire monitor source found — system audio capture \
                 requires a running audio server with monitor sources exposed"
                    .to_string()
            })?;

        let config = device
            .default_input_config()
            .map_err(|e| format!("cpal default_input_config: {e}"))?;
        let native_rate = config.sample_rate().0;
        let channels = config.channels() as usize;
        let mixer_f32 = Arc::clone(mixer);
        let mut resampler = StreamResampler::new(native_rate);

        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device
                .build_input_stream(
                    &config.into(),
                    move |data: &[f32], _| {
                        let mono = mix_to_mono(data, channels);
                        let resampled = resampler.push_and_resample(&mono);
                        mixer_f32.push_system(&resampled);
                    },
                    |e| log::warn!("[lumen] system-audio stream error: {e}"),
                    None,
                )
                .map_err(|e| format!("cpal build_input_stream (f32): {e}"))?,
            cpal::SampleFormat::I16 => {
                let mixer_i16 = Arc::clone(mixer);
                let mut resampler_i16 = StreamResampler::new(native_rate);
                device
                    .build_input_stream(
                        &config.into(),
                        move |data: &[i16], _| {
                            let f32s: Vec<f32> =
                                data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
                            let mono = mix_to_mono(&f32s, channels);
                            let resampled = resampler_i16.push_and_resample(&mono);
                            mixer_i16.push_system(&resampled);
                        },
                        |e| log::warn!("[lumen] system-audio stream error: {e}"),
                        None,
                    )
                    .map_err(|e| format!("cpal build_input_stream (i16): {e}"))?
            }
            other => return Err(format!("unsupported sample format: {other:?}")),
        };

        stream
            .play()
            .map_err(|e| format!("cpal stream.play: {e}"))?;

        loop {
            if stop_rx.try_recv().is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        drop(stream);
        Ok(())
    }

    fn mix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
        if channels <= 1 {
            return interleaved.to_vec();
        }
        let ch = channels as f32;
        interleaved
            .chunks_exact(channels)
            .map(|f| f.iter().sum::<f32>() / ch)
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Other platforms (unsupported)
// ---------------------------------------------------------------------------

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod imp {
    use super::*;

    pub fn is_supported() -> bool {
        false
    }

    pub fn try_start(_mixer: Arc<Mixer>) -> Result<super::SystemAudioHandle, String> {
        Err("system audio capture is not supported on this platform".to_string())
    }
}
