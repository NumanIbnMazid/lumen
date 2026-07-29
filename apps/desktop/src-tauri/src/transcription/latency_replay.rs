//! LUM-0157 latency replay — produce an **actual distribution** of live caption
//! latency instead of a peak.
//!
//! Why this file exists. The shipped gauge only logs above
//! `ARRIVAL_LAG_WARN_MS = 2_000` (`live_transcript_buffer.rs`), so no median has
//! ever been computable from it: a session whose true median is 0.4 s and one
//! whose true median is 1.9 s emit byte-identical logs. The previous QA run
//! reported "n=6, censored at 2 s" and correctly refused to call it a
//! distribution. `LiveTranscriptBuffer` now records **every** commit-latency
//! observation; this replay reads them out.
//!
//! Method traps this file is written around, both verified previously:
//! * `transcript_segment` rows are bulk-written at Stop, so `created_at` cannot
//!   be used to measure live latency. The distribution is taken from the live
//!   buffer, in-process, while the session is still open.
//! * A 90 s clip on an idle machine cannot exercise a sustained-load failure. The
//!   input here is a **real 37-minute meeting** at its native 48 kHz, so the
//!   resampler, the ring and the send loop all run the production path under the
//!   duration that produced the incident.
//!
//! What it does NOT measure, stated up front: the vendor is a loopback mock, so
//! link 3 (vendor finalization) is synthetic. Everything through the socket write
//! is real. Treat the vendor column as a control, not as a Soniox measurement.
//!
//! Run it (ignored by default because it is realtime-paced):
//! ```text
//! LUMEN_REPLAY_WAV=/path/to/meeting.wav \
//!   cargo test --bin lumen latency_replay -- --ignored --nocapture --test-threads=1
//! ```
//! `LUMEN_REPLAY_SECONDS` caps the run; `LUMEN_REPLAY_CONSUME_RATE` sets the mock
//! vendor's consumption rate relative to realtime (default 1.0).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use crate::audio::AudioRingBuffer;
use crate::cloud::types::LiveCredentialRenewal;
use crate::ipc::settings::LiveTranscriptUplinkSettings;
use crate::live_transcript_buffer::LiveTranscriptBuffer;

/// Mock vendor pacing the *content* clock: consumes audio at `consume_rate` ×
/// realtime and emits one final per second of consumed audio, timestamped on the
/// audio clock so the commit seam sees a realistic `end_ms`.
async fn run_pacing_vendor(
    listener: tokio::net::TcpListener,
    consume_rate: f64,
    wire_rate: u32,
    audio_ms_consumed: Arc<AtomicUsize>,
) {
    let Ok((stream, _)) = listener.accept().await else {
        return;
    };
    let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    let mut audio_ms = 0u64;
    let mut emitted_ms = 0i64;
    while let Some(Ok(msg)) = ws.next().await {
        match msg {
            Message::Binary(bytes) => {
                let frame_ms = (bytes.len() as u64 / 2) * 1_000 / u64::from(wire_rate);
                audio_ms += frame_ms;
                audio_ms_consumed.store(audio_ms as usize, Ordering::Relaxed);
                if consume_rate > 0.0 {
                    tokio::time::sleep(Duration::from_secs_f64(
                        frame_ms as f64 / 1_000.0 / consume_rate,
                    ))
                    .await;
                }
                while emitted_ms + 1_000 <= audio_ms as i64 {
                    emitted_ms += 1_000;
                    let frame = serde_json::json!({
                        "final_audio_proc_ms": emitted_ms,
                        "total_audio_proc_ms": audio_ms as i64,
                        "tokens": [
                            { "text": "replay ", "is_final": true,
                              "start_ms": emitted_ms - 1_000, "end_ms": emitted_ms,
                              "speaker": "1" },
                            { "text": "<end>", "is_final": true }
                        ]
                    })
                    .to_string();
                    if ws.send(Message::Text(frame)).await.is_err() {
                        return;
                    }
                }
            }
            Message::Text(text) if text.contains("finalize") => {
                let ack = serde_json::json!({ "tokens": [{ "text": "<fin>", "is_final": true }] })
                    .to_string();
                let _ = ws.send(Message::Text(ack)).await;
                return;
            }
            Message::Close(_) => return,
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
#[ignore = "realtime-paced; needs LUMEN_REPLAY_WAV. Run explicitly with --ignored."]
async fn live_caption_latency_distribution_over_a_real_meeting() {
    let Ok(wav_path) = std::env::var("LUMEN_REPLAY_WAV") else {
        println!("[latency-replay] LUMEN_REPLAY_WAV unset — nothing to measure, skipping");
        return;
    };
    let cap_seconds: Option<u64> = std::env::var("LUMEN_REPLAY_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok());
    let consume_rate: f64 = std::env::var("LUMEN_REPLAY_CONSUME_RATE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);

    let spec = hound::WavReader::open(&wav_path)
        .unwrap_or_else(|e| panic!("open {wav_path}: {e}"))
        .spec();
    assert_eq!(spec.channels, 1, "replay input must be mono");
    let native_rate = spec.sample_rate;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let consumed = Arc::new(AtomicUsize::new(0));
    // The wire is always 16 kHz — `pcm16le_bytes` resamples. A 48 kHz source
    // therefore also exercises the resampler on the hot send path, which every
    // previous replay (16 kHz fixture) skipped entirely.
    let vendor = tokio::spawn(run_pacing_vendor(
        listener,
        consume_rate,
        16_000,
        Arc::clone(&consumed),
    ));

    let ring = Arc::new(AudioRingBuffer::new());
    let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-latency".into()));
    let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
        native_rate,
        30,
    ));
    ring.set_turn_tap(Arc::clone(&tap));
    live_buffer.attach_turn_tap(Arc::clone(&tap));
    let app = tauri::test::mock_app();
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();

    // File-as-mic at real-time pace, 20 ms per tick, streamed rather than
    // buffered so a 37-minute 48 kHz meeting does not need 200 MB resident.
    let feeding = Arc::new(AtomicBool::new(true));
    let feed_flag = Arc::clone(&feeding);
    let feed_ring = Arc::clone(&ring);
    let fed_samples = Arc::new(AtomicUsize::new(0));
    let fed_for_thread = Arc::clone(&fed_samples);
    let path_for_thread = wav_path.clone();
    let feeder = std::thread::spawn(move || {
        let mut reader = hound::WavReader::open(&path_for_thread).expect("reopen wav");
        let mut samples = reader.samples::<i16>();
        let tick = native_rate as usize / 50; // 20 ms
        let max_samples = cap_seconds.map(|s| s as usize * native_rate as usize);
        let mut next = std::time::Instant::now();
        let mut chunk = Vec::with_capacity(tick);
        while feed_flag.load(Ordering::Relaxed) {
            chunk.clear();
            for _ in 0..tick {
                match samples.next() {
                    Some(Ok(sample)) => chunk.push(sample),
                    _ => break,
                }
            }
            if chunk.is_empty() {
                break;
            }
            feed_ring.push(&chunk);
            let total = fed_for_thread.fetch_add(chunk.len(), Ordering::Relaxed) + chunk.len();
            if max_samples.is_some_and(|max| total >= max) {
                break;
            }
            next += Duration::from_millis(20);
            let now = std::time::Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            } else {
                next = now;
            }
        }
        let _ = stop_tx.send(());
    });

    let uplink = LiveTranscriptUplinkSettings {
        skip_to_live_enabled: false, // the shipped default — the failing config
        max_ring_seconds: 2.0,       // the shipped default
        skip_after_seconds: 1.0,
        skip_keep_ms: 2_000,
    };

    // Sample the distribution periodically too, so a run that is killed part-way
    // still leaves a usable record instead of nothing.
    let progress_buffer = Arc::clone(&live_buffer);
    let progress_ring = Arc::clone(&ring);
    let progressing = Arc::new(AtomicBool::new(true));
    let progress_flag = Arc::clone(&progressing);
    let progress = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            if !progress_flag.load(Ordering::Relaxed) {
                return;
            }
            let evidence = progress_buffer.stream_evidence_snapshot();
            if let Some(d) = progress_buffer.commit_latency_distribution() {
                println!(
                    "[latency-replay] n={} p50={}ms p90={}ms p99={}ms max={}ms | uplink p50={}ms \
                     | ring {:.2}s | tap {:?}ms wire {:?}ms | dropped {:.2}s",
                    d.samples,
                    d.p50_ms,
                    d.p90_ms,
                    d.p99_ms,
                    d.max_ms,
                    d.uplink_p50_ms,
                    progress_ring.len() as f64 / native_rate.max(1) as f64,
                    evidence.sent_audio_ms,
                    evidence.uplink_wire_audio_ms,
                    evidence.dropped_audio_ms as f64 / 1_000.0,
                );
            }
        }
    });

    let result = super::soniox::stream_with_reconnect(
        "replay-key".to_string(),
        Some(format!("ws://127.0.0.1:{port}")),
        LiveCredentialRenewal::Reusable,
        app.handle().clone(),
        "m-latency".into(),
        Arc::clone(&ring),
        native_rate,
        None,
        uplink,
        None,
        Some(Arc::clone(&live_buffer)),
        stop_rx,
    )
    .await;

    feeding.store(false, Ordering::Relaxed);
    progressing.store(false, Ordering::Relaxed);
    let _ = feeder.join();
    progress.abort();
    vendor.abort();

    let evidence = live_buffer.stream_evidence_snapshot();
    let distribution = live_buffer
        .commit_latency_distribution()
        .expect("no commits at all — the replay never produced a transcript");
    let fed_ms = fed_samples.load(Ordering::Relaxed) as f64 / native_rate as f64;

    println!("\n[latency-replay] ===== RESULT =====");
    println!("source                 {wav_path} ({native_rate} Hz, {fed_ms:.1}s fed)");
    println!("mock vendor consume    {consume_rate:.2}x realtime");
    println!(
        "committed lines        {}",
        live_buffer.committed_line_count()
    );
    println!(
        "end-to-end latency     n={} p50={}ms p90={}ms p99={}ms max={}ms",
        distribution.samples,
        distribution.p50_ms,
        distribution.p90_ms,
        distribution.p99_ms,
        distribution.max_ms
    );
    println!(
        "uplink share           p50={}ms | peak backlog {:?}ms",
        distribution.uplink_p50_ms, evidence.uplink_backlog_peak_ms
    );
    println!(
        "tap clock              {:?}ms   (audio taken from the ring)",
        evidence.sent_audio_ms
    );
    println!(
        "wire clock             {:?}ms / {:?} bytes   (audio the socket accepted)",
        evidence.uplink_wire_audio_ms, evidence.uplink_wire_bytes
    );
    println!(
        "dropped                {:.2}s   signals {:?}   state {}",
        evidence.dropped_audio_ms as f64 / 1_000.0,
        evidence.degradation_signals,
        evidence.completion_state
    );
    println!(
        "persisted percentiles  p50={:?} p90={:?} p99={:?} n={:?}",
        evidence.final_arrival_p50_ms,
        evidence.final_arrival_p90_ms,
        evidence.final_arrival_p99_ms,
        evidence.final_arrival_samples
    );
    println!("[latency-replay] =================\n");

    assert!(result.is_ok(), "replay stream failed: {result:?}");
    // The distribution has to be a distribution, not two samples with a median
    // drawn through them. This project has already been burned by that.
    assert!(
        distribution.samples >= 30,
        "only {} latency samples — not a distribution",
        distribution.samples
    );
    // And it must be uncensored: if every retained sample were above the warn
    // floor we would be reading the old gauge again.
    assert!(
        distribution.p50_ms < 2_000 || distribution.samples > 100,
        "distribution looks censored at the warn floor: p50 {}ms over {} samples",
        distribution.p50_ms,
        distribution.samples
    );
}
