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

use std::sync::{Arc, Mutex};

use hound::WavWriter;

use crate::audio::AudioRingBuffer;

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
/// Returns `None` if the platform is unsupported, permission was denied,
/// or no suitable output-monitor device was found.
pub fn try_start(
    ring: Arc<AudioRingBuffer>,
    writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
    rms_out: Arc<Mutex<f32>>,
) -> Option<SystemAudioHandle> {
    imp::try_start(ring, writer, rms_out)
}

/// Whether this platform has a system audio implementation at all.
#[allow(dead_code)] // wired into a future Settings-UI capability check
pub fn is_supported() -> bool {
    imp::is_supported()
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

    // SCK delivers float32 PCM at 48 kHz stereo by default. We mix to mono and
    // resample on the way through `push_audio`.
    const SCK_SAMPLE_RATE: u32 = 48_000;

    // ── SCStream output handler ───────────────────────────────────────────────

    struct AudioHandler {
        ring: Arc<AudioRingBuffer>,
        writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
        rms_out: Arc<Mutex<f32>>,
    }

    impl SCStreamOutputTrait for AudioHandler {
        fn did_output_sample_buffer(&self, sample: CMSampleBuffer, of_type: SCStreamOutputType) {
            if !matches!(of_type, SCStreamOutputType::Audio) {
                return;
            }

            // The crate exposes a safe wrapper that retains the underlying
            // CMBlockBuffer and gives us access to the AudioBufferList.
            let Ok(buffer_list) = sample.get_audio_buffer_list() else {
                return;
            };

            // ScreenCaptureKit may deliver either:
            //   - 1 buffer with N interleaved channels, or
            //   - N buffers with 1 channel each (planar)
            // We collect all bytes from all buffers, then deinterleave / mix
            // to mono based on channel count from the first buffer.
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

            // Decode each buffer's bytes as little-endian f32.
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

            // Build a flat mono vector regardless of layout.
            let mono: Vec<f32> = if total_buffers > 1 {
                // Planar: average across buffers, frame-by-frame.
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
                // Interleaved: average each frame's channels.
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

            push_audio(
                &mono,
                SCK_SAMPLE_RATE,
                &self.writer,
                &self.rms_out,
                &self.ring,
            );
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

    pub fn try_start(
        ring: Arc<AudioRingBuffer>,
        writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
        rms_out: Arc<Mutex<f32>>,
    ) -> Option<super::SystemAudioHandle> {
        // ScreenCaptureKit will trigger the "Screen & System Audio Recording"
        // permission prompt on first use. If permission is denied the call
        // returns Err and we silently fall back to mic-only.
        let content = SCShareableContent::get().ok()?;
        let displays = content.displays();
        let display = displays.into_iter().next()?;

        let filter = SCContentFilter::new().with_display_excluding_windows(&display, &[]);

        // Each setter returns Result; chaining with ? gives us a clean failure
        // path if any property is rejected by SCK.
        let config = SCStreamConfiguration::new()
            .set_captures_audio(true)
            .ok()?
            .set_excludes_current_process_audio(false)
            .ok()?
            // 2x2 px display capture is the smallest legal region; SCK has been
            // observed to drop audio when no display content is being captured.
            .set_width(2)
            .ok()?
            .set_height(2)
            .ok()?;

        let mut stream = SCStream::new(&filter, &config);
        stream.add_output_handler(
            AudioHandler {
                ring,
                writer,
                rms_out,
            },
            SCStreamOutputType::Audio,
        );
        stream.start_capture().ok()?;

        Some(super::SystemAudioHandle(Box::new(Handle { stream })))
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

    pub fn try_start(
        ring: Arc<AudioRingBuffer>,
        writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
        rms_out: Arc<Mutex<f32>>,
    ) -> Option<super::SystemAudioHandle> {
        let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);

        let join = std::thread::spawn(move || {
            if let Err(e) = wasapi_loop(&ring, &writer, &rms_out, &stop_rx) {
                eprintln!("[lumen] WASAPI loopback: {e}");
            }
        });

        Some(super::SystemAudioHandle(Box::new(Handle {
            stop_tx,
            join: Some(join),
        })))
    }

    fn wasapi_loop(
        ring: &Arc<AudioRingBuffer>,
        writer: &Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
        rms_out: &Arc<Mutex<f32>>,
        stop_rx: &std::sync::mpsc::Receiver<()>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        initialize_mta()?;

        let device = get_default_device(&Direction::Render)?;
        let mut audio_client = device.get_iaudioclient()?;

        let (_, mix_format) = audio_client.get_mixformat()?;
        let blockalign = mix_format.get_blockalign();
        let sample_rate = mix_format.get_samplespersec();
        let channels = mix_format.get_nchannels() as usize;

        let desired_period_ns = 200_0000i64; // 200 ms in 100-ns units
        audio_client.initialize_client(
            &mix_format,
            desired_period_ns,
            &Direction::Capture,
            &ShareMode::Shared,
            true, // loopback
        )?;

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

            h_event.wait_for_event(100)?;

            let (data, _flags) = capture_client
                .get_next_packet_size()
                .and_then(|count| {
                    if count > 0 {
                        capture_client.read_from_device(blockalign as usize, count)
                    } else {
                        Ok((vec![], 0))
                    }
                })
                .unwrap_or_default();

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

            push_audio(&mono, sample_rate, writer, rms_out, ring);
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
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    struct Handle {
        _stream: cpal::Stream,
    }
    impl super::StopImpl for Handle {}

    pub fn is_supported() -> bool {
        true
    }

    pub fn try_start(
        ring: Arc<AudioRingBuffer>,
        writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
        rms_out: Arc<Mutex<f32>>,
    ) -> Option<super::SystemAudioHandle> {
        let host = cpal::default_host();

        // PulseAudio/PipeWire monitor sources appear in cpal's input device
        // list with ".monitor" in their name (PipeWire) or "Monitor of" in
        // their description (PulseAudio).
        let device = host.input_devices().ok()?.find(|d| {
            d.name()
                .map(|n| {
                    let l = n.to_lowercase();
                    l.contains(".monitor") || l.contains("monitor of")
                })
                .unwrap_or(false)
        })?;

        let config = device.default_input_config().ok()?;
        let native_rate = config.sample_rate().0;
        let channels = config.channels() as usize;

        let ring2 = Arc::clone(&ring);
        let writer2 = Arc::clone(&writer);
        let rms2 = Arc::clone(&rms_out);

        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device
                .build_input_stream(
                    &config.into(),
                    move |data: &[f32], _| {
                        let mono = mix_to_mono(data, channels);
                        push_audio(&mono, native_rate, &writer2, &rms2, &ring2);
                    },
                    |e| eprintln!("[lumen] system-audio stream error: {e}"),
                    None,
                )
                .ok()?,
            cpal::SampleFormat::I16 => {
                let ring3 = Arc::clone(&ring);
                let writer3 = Arc::clone(&writer);
                let rms3 = Arc::clone(&rms_out);
                device
                    .build_input_stream(
                        &config.into(),
                        move |data: &[i16], _| {
                            let f32s: Vec<f32> =
                                data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
                            let mono = mix_to_mono(&f32s, channels);
                            push_audio(&mono, native_rate, &writer3, &rms3, &ring3);
                        },
                        |e| eprintln!("[lumen] system-audio stream error: {e}"),
                        None,
                    )
                    .ok()?
            }
            _ => return None,
        };

        stream.play().ok()?;
        Some(super::SystemAudioHandle(Box::new(Handle {
            _stream: stream,
        })))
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

    pub fn try_start(
        _ring: Arc<AudioRingBuffer>,
        _writer: Arc<Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>>,
        _rms_out: Arc<Mutex<f32>>,
    ) -> Option<super::SystemAudioHandle> {
        None
    }
}

// ---------------------------------------------------------------------------
// Shared audio helper (used by all platform impls)
// ---------------------------------------------------------------------------

/// Resample mono f32 from `native_rate` to 16 kHz, convert to i16,
/// write to WAV writer and push to ring buffer.
fn push_audio(
    mono: &[f32],
    native_rate: u32,
    writer: &Mutex<WavWriter<std::io::BufWriter<std::fs::File>>>,
    rms_out: &Mutex<f32>,
    ring: &AudioRingBuffer,
) {
    if mono.is_empty() {
        return;
    }

    let sum_sq: f32 = mono.iter().map(|s| s * s).sum();
    *rms_out.lock().unwrap() = (sum_sq / mono.len() as f32).sqrt();

    let resampled = resample_to_16k(mono, native_rate);
    let i16_samples: Vec<i16> = resampled
        .iter()
        .map(|&s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect();

    {
        let mut w = writer.lock().unwrap();
        for &s in &i16_samples {
            let _ = w.write_sample(s);
        }
    }
    ring.push(&i16_samples);
}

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
