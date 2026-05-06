//! Spike: prove `screencapturekit` delivers system-audio PCM buffers.
//!
//! Per brief `briefs/0005-system-audio.md`, step 1. This binary:
//!   * Creates an SCStream that captures the smallest legal display region
//!     (2x2 px) plus audio at 48 kHz stereo Float32.
//!   * Receives `SCStreamOutputType::Audio` callbacks and prints the buffer
//!     count, channel layout, sample count, peak and RMS over a rolling
//!     ~1 s window.
//!   * Exits after ~12 s.
//!
//! Run something audible (browser tab, music app) before launching, otherwise
//! you'll just see silence.
//!
//! Permissions: macOS will prompt for Screen Recording on first run. After
//! granting, you must re-launch the binary; the OS does not retro-permit a
//! running process.

use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

use screencapturekit::prelude::*;

const RUN_FOR: Duration = Duration::from_secs(12);
const REPORT_EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Window {
    sample_count: u64,
    sum_sq: f64,
    peak: f32,
    callback_count: u64,
    last_channels: u32,
    last_buffers: usize,
}

struct Handler {
    window: Arc<Mutex<Window>>,
    total_callbacks: Arc<AtomicU64>,
}

impl SCStreamOutputTrait for Handler {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, of_type: SCStreamOutputType) {
        if !matches!(of_type, SCStreamOutputType::Audio) {
            return;
        }
        self.total_callbacks.fetch_add(1, Ordering::Relaxed);

        let Some(list) = sample.audio_buffer_list() else {
            return;
        };

        let mut win = self.window.lock().unwrap();
        win.callback_count += 1;
        win.last_buffers = list.num_buffers();

        for buf in list.iter() {
            win.last_channels = buf.number_channels;
            let bytes = buf.data();
            // SCK delivers Float32 LE PCM. 4 bytes per sample. Mixed channels
            // are either interleaved (single buffer, channels=N) or planar
            // (N buffers, channels=1 each); peak/RMS treats them uniformly.
            let mut i = 0;
            while i + 4 <= bytes.len() {
                let s = f32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
                let a = s.abs();
                if a > win.peak {
                    win.peak = a;
                }
                win.sum_sq += (s as f64) * (s as f64);
                win.sample_count += 1;
                i += 4;
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("[spike] requesting shareable content (will trigger permission prompt if needed) …");
    let content = SCShareableContent::get()?;
    let display = content
        .displays()
        .into_iter()
        .next()
        .ok_or("no displays available")?;
    println!("[spike] using display id={}", display.display_id());

    let filter = SCContentFilter::create()
        .with_display(&display)
        .with_excluding_windows(&[])
        .build();

    // Tiny capture region — we only want audio. ScreenCaptureKit has been
    // reported to drop audio when no display content is being captured, so we
    // configure a minimal frame as insurance. Performance cost is negligible.
    let config = SCStreamConfiguration::new()
        .with_width(2)
        .with_height(2)
        .with_captures_audio(true)
        .with_sample_rate(48_000)
        .with_channel_count(2)
        .with_excludes_current_process_audio(true);

    let window = Arc::new(Mutex::new(Window::default()));
    let total = Arc::new(AtomicU64::new(0));
    let handler = Handler {
        window: Arc::clone(&window),
        total_callbacks: Arc::clone(&total),
    };

    let mut stream = SCStream::new(&filter, &config);
    // Subscribe to Audio output. (Screen handler omitted — we ignore frames.)
    stream.add_output_handler(handler, SCStreamOutputType::Audio);

    println!("[spike] starting capture for {:?} …", RUN_FOR);
    stream.start_capture()?;

    let start = Instant::now();
    let mut next_report = start + REPORT_EVERY;
    while start.elapsed() < RUN_FOR {
        std::thread::sleep(Duration::from_millis(50));
        if Instant::now() >= next_report {
            let mut win = window.lock().unwrap();
            let rms = if win.sample_count > 0 {
                (win.sum_sq / win.sample_count as f64).sqrt() as f32
            } else {
                0.0
            };
            println!(
                "[spike] +{:>4.1}s  cb={:>3}  buffers={}  ch={}  samples={:>6}  peak={:.4}  rms={:.4}",
                start.elapsed().as_secs_f32(),
                win.callback_count,
                win.last_buffers,
                win.last_channels,
                win.sample_count,
                win.peak,
                rms,
            );
            *win = Window::default();
            next_report += REPORT_EVERY;
        }
    }

    stream.stop_capture()?;
    println!(
        "[spike] done. total audio callbacks = {}",
        total.load(Ordering::Relaxed)
    );
    Ok(())
}
