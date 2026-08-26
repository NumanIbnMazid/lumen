//! LUM-0157 stop-wedge injector — the live-behaviour test the unit suite cannot
//! be: a **real** loopback WebSocket peer that completes the handshake and then
//! stops reading, which is what collapses the TCP window and makes a write pend
//! indefinitely. No fake sink is involved anywhere in this file; the wedge is
//! produced by the operating system, exactly as a dead vendor produces it.
//!
//! Two bounds are under test, and they are different bounds:
//!
//! 1. [`stop_flush_wedge_is_bounded_by_the_stop_flush_budget`] — the socket
//!    wedges *inside* `flush_and_finalize`. Covered by the timeout session 4
//!    restored. Until now nothing had ever exercised it: the QA live run
//!    reported "no hang occurred, so the new unconditional timeout was never
//!    exercised — 'stopping can no longer hang' is UNTESTED".
//!
//! 2. [`a_socket_wedged_before_stop_still_releases_the_streamer_slot`] — the
//!    socket wedges in the ordinary send loop, *before* Stop. That is the strict
//!    superset, it is not covered by (1), and before LUM-0157 it hung forever:
//!    the send loop never reaches its stop check, so `flush_and_finalize` and
//!    its timeout are never entered; `finalize_sent` is never armed, so
//!    `receive_loop` sits in its untimed arm; neither arm of `stream_once`'s
//!    `select!` can complete; `stop_and_join` blocks on `h.join()` for the life
//!    of the process and every later recording is refused. This test drives the
//!    real `TranscriptionHandle::start_soniox` / `stop_and_join` pair, so what
//!    it measures is the thing the kick-off retry budget is derived from.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use crate::audio::AudioRingBuffer;
use crate::cloud::types::LiveCredentialRenewal;
use crate::db::DbHandle;
use crate::ipc::settings::LiveTranscriptUplinkSettings;
use crate::live_transcript_buffer::LiveTranscriptBuffer;

const RATE: u32 = 16_000;

/// Enough audio that the write cannot be absorbed by any plausible loopback
/// socket buffer (16 kHz × 2 bytes × 300 s ≈ 9.6 MB, against a macOS
/// auto-tuned send buffer whose ceiling is well under 1 MB). Sized by exclusion
/// rather than by taste: if the harness cannot wedge the socket, the assertions
/// below say so instead of passing trivially.
const WEDGE_SECONDS: usize = 300;

fn wedge_payload() -> Vec<i16> {
    // Non-silent, non-constant so nothing downstream can special-case it.
    (0..WEDGE_SECONDS * RATE as usize)
        .map(|i| ((i % 2_000) as i16) - 1_000)
        .collect()
}

async fn raw_peer_that_never_upgrades() -> (u16, Arc<AtomicBool>, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind raw peer");
    let port = listener.local_addr().expect("raw peer address").port();
    let connected = Arc::new(AtomicBool::new(false));
    let peer_connected = Arc::clone(&connected);
    let peer = tokio::spawn(async move {
        let (_stream, _) = listener.accept().await.expect("accept raw client");
        peer_connected.store(true, Ordering::Relaxed);
        std::future::pending::<()>().await;
    });
    (port, connected, peer)
}

async fn wait_connected(connected: &AtomicBool) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !connected.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("client did not reach raw peer");
}

async fn stop_handle_within(handle: Arc<super::TranscriptionHandle>, bound: Duration) {
    tokio::time::timeout(
        bound,
        tokio::task::spawn_blocking(move || handle.stop_and_join()),
    )
    .await
    .expect("stop_and_join exceeded connect-cancellation bound")
    .expect("stop join task");
}

/// A vendor that completes the WebSocket handshake, optionally reads for a
/// while, and then **stops reading entirely** — never acknowledging the
/// stop-time `<fin>` barrier either. Parking the reader is what produces real
/// backpressure; nothing here is simulated.
async fn run_stalling_vendor(
    listener: tokio::net::TcpListener,
    stall: Arc<AtomicBool>,
    bytes_read: Arc<AtomicUsize>,
) {
    let Ok((stream, _)) = listener.accept().await else {
        return;
    };
    // A small test-only receive window makes the dead-peer transition
    // deterministic without bypassing the production 10-second ring ceiling.
    let _ = socket2::SockRef::from(&stream).set_recv_buffer_size(4 * 1_024);
    let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    loop {
        if stall.load(Ordering::Relaxed) {
            // Hold the connection open and read nothing. The client's kernel
            // send buffer fills, the window closes, and its next write pends.
            std::future::pending::<()>().await;
        }
        tokio::select! {
            msg = ws.next() => match msg {
                Some(Ok(tokio_tungstenite::tungstenite::Message::Binary(bytes))) => {
                    bytes_read.fetch_add(bytes.len(), Ordering::Relaxed);
                }
                Some(Ok(_)) => {}
                _ => return,
            },
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
    }
}

/// (1) The stop-time flush wedges. `flush_and_finalize` must still return, must
/// arm the `<fin>` barrier on the wedged path, and must type the loss.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_flush_wedge_is_bounded_by_the_stop_flush_budget() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stall = Arc::new(AtomicBool::new(true)); // never reads, from the start
    let bytes_read = Arc::new(AtomicUsize::new(0));
    let vendor = tokio::spawn(run_stalling_vendor(
        listener,
        Arc::clone(&stall),
        Arc::clone(&bytes_read),
    ));

    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}"))
        .await
        .expect("connect to stalling vendor");
    let (mut ws_tx, _ws_rx) = futures_util::StreamExt::split(ws);

    let ring = Arc::new(AudioRingBuffer::new());
    ring.push(&wedge_payload());
    let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-stop-wedge".into()));
    let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);

    let backlog_ms = super::live_common::samples_to_ms(ring.len(), RATE);
    let budget = super::soniox::stop_flush_budget_for_test(backlog_ms);

    let started = Instant::now();
    super::soniox::flush_and_finalize_for_test(
        &mut ws_tx,
        &ring,
        RATE,
        // 100 ms frames at 16 kHz — the shipped uplink batch size.
        RATE as usize / 10,
        Some(&live_buffer),
        &finalize_tx,
    )
    .await;
    let elapsed = started.elapsed();
    vendor.abort();

    let evidence = live_buffer.stream_evidence_snapshot();
    println!(
        "[stop-wedge] flush_and_finalize returned in {:.2}s (budget {:.2}s); \
         vendor read {} bytes; dropped {:.2}s; signals {:?}",
        elapsed.as_secs_f64(),
        budget.as_secs_f64(),
        bytes_read.load(Ordering::Relaxed),
        evidence.dropped_audio_ms as f64 / 1_000.0,
        evidence.degradation_signals,
    );

    // Harness sanity first: if the socket absorbed everything there was no
    // wedge and the rest of this test proves nothing.
    assert!(
        evidence
            .degradation_signals
            .iter()
            .any(|s| s == "soniox_stop_flush_wedged"),
        "harness did not wedge the socket (buffers absorbed {WEDGE_SECONDS}s of audio); \
         signals {:?}",
        evidence.degradation_signals
    );

    // THE BOUND. Returning at all is the property; returning inside the budget
    // is what keeps `WORST_CASE_STOP_HOLD_MS` honest.
    assert!(
        elapsed <= budget + Duration::from_secs(2),
        "stop-time flush must be bounded by its budget: took {:.2}s against {:.2}s",
        elapsed.as_secs_f64(),
        budget.as_secs_f64()
    );

    // The `<fin>` barrier must be armed even on the wedged path — leaving it
    // unarmed is precisely what turned a slow socket into a permanent stall.
    assert!(
        *finalize_rx.borrow(),
        "finalize_sent must be armed on the wedged path"
    );
    assert!(
        evidence.dropped_audio_ms > 0,
        "audio abandoned by the wedge must be accounted, got {evidence:?}"
    );
    assert_eq!(evidence.completion_state, "incomplete");
}

/// (2) The socket wedges *before* Stop. The streamer slot must still be
/// released, inside the constant the kick-off retry budget is derived from.
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn a_socket_wedged_before_stop_still_releases_the_streamer_slot() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stall = Arc::new(AtomicBool::new(false)); // reads normally at first
    let bytes_read = Arc::new(AtomicUsize::new(0));
    let vendor = tokio::spawn(run_stalling_vendor(
        listener,
        Arc::clone(&stall),
        Arc::clone(&bytes_read),
    ));

    let ring = Arc::new(AudioRingBuffer::new());
    let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-run-wedge".into()));
    // Attach the acoustic tap so BOTH uplink clocks are observable: the tap
    // clock advances when a chunk leaves the ring, the wire clock only when the
    // socket accepts it. Their divergence is the LUM-0090 B3 instrument and
    // this is the scenario it was built for.
    let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
        RATE,
        (WEDGE_SECONDS * 2) as u32,
    ));
    ring.set_turn_tap(Arc::clone(&tap));
    live_buffer.attach_turn_tap(Arc::clone(&tap));
    let app = tauri::test::mock_app();
    let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));

    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_soniox(
            app.handle().clone(),
            "m-run-wedge".to_string(),
            Arc::clone(&ring),
            RATE,
            None,
            "replay-key".to_string(),
            Some(format!("ws://127.0.0.1:{port}")),
            LiveTranscriptUplinkSettings {
                skip_to_live_enabled: false,
                // The hard ceiling remains active; the mock's small receive
                // window creates backpressure inside the supported bound.
                max_ring_seconds: (WEDGE_SECONDS * 2) as f64,
                skip_after_seconds: 1.0,
                skip_keep_ms: 2_000,
            },
            None,
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("streamer started");
    assert_eq!(handle.active_backend().as_deref(), Some("soniox"));

    // Prove the connection is genuinely healthy first — a socket that never
    // worked is a different bug, and a wedge that was there from the start
    // would not exercise the transition this defect needs.
    ring.push(&vec![0i16; RATE as usize]); // 1 s
    for _ in 0..100 {
        if bytes_read.load(Ordering::Relaxed) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let healthy_bytes = bytes_read.load(Ordering::Relaxed);
    stall.store(true, Ordering::Relaxed);

    // Now hand the uplink far more audio than any socket buffer can take, and
    // keep the ring poked at realtime so the send loop actually iterates.
    ring.push(&wedge_payload());
    let feeding = Arc::new(AtomicBool::new(true));
    let feed_ring = Arc::clone(&ring);
    let feed_flag = Arc::clone(&feeding);
    let feeder = std::thread::spawn(move || {
        let tick = vec![0i16; RATE as usize / 50];
        while feed_flag.load(Ordering::Relaxed) {
            feed_ring.push(&tick);
            std::thread::sleep(Duration::from_millis(20));
        }
    });

    // Keep producing long enough to exhaust the host's effective socket
    // buffers while the production ring ceiling remains active.
    tokio::time::sleep(Duration::from_secs(18)).await;
    feeding.store(false, Ordering::Relaxed);
    let _ = feeder.join();

    let stop_handle = Arc::clone(&handle);
    let started = Instant::now();
    // Bounded so a regression fails in finite time instead of hanging the suite
    // — which is exactly how this defect would present.
    let joined = tokio::time::timeout(
        Duration::from_millis(super::soniox::WORST_CASE_STOP_HOLD_MS + 20_000),
        tokio::task::spawn_blocking(move || stop_handle.stop_and_join()),
    )
    .await;
    let elapsed = started.elapsed();
    vendor.abort();

    let evidence = live_buffer.stream_evidence_snapshot();
    println!(
        "[run-wedge] stop_and_join returned in {:.2}s (bound {:.2}s); vendor read {} bytes \
         before stalling; wire clock {:?}ms / {:?} bytes; tap clock {:?}ms; signals {:?}",
        elapsed.as_secs_f64(),
        super::soniox::WORST_CASE_STOP_HOLD_MS as f64 / 1_000.0,
        bytes_read.load(Ordering::Relaxed),
        evidence.uplink_wire_audio_ms,
        evidence.uplink_wire_bytes,
        evidence.sent_audio_ms,
        evidence.degradation_signals,
    );

    assert!(
        joined.is_ok(),
        "stop_and_join never returned — the streamer slot is leaked for the life of the \
         process and every later recording is refused (elapsed {:.1}s)",
        elapsed.as_secs_f64()
    );
    joined.unwrap().expect("stop join task");

    // Harness sanity: the vendor must have read something before stalling, or
    // the connection was never healthy and this proves nothing.
    assert!(
        healthy_bytes > 0,
        "vendor never read any audio before stalling — the socket was never healthy, so this \
         run did not exercise a healthy→wedged transition"
    );
    // The instrument itself, under the condition it exists for: audio left the
    // ring (tap clock) that the socket never accepted (wire clock). Persisted,
    // so the next real failure is attributable without the rotated log.
    let tap_ms = evidence.sent_audio_ms.unwrap_or(0);
    let wire_ms = evidence.uplink_wire_audio_ms.unwrap_or(0);
    assert!(
        tap_ms > wire_ms,
        "the wire clock must lag the tap clock under a wedged socket — that gap is the only \
         durable evidence separating 'never read from the ring' from 'read but not \
         transmitted' (tap {tap_ms}ms, wire {wire_ms}ms)"
    );
    assert!(
        evidence.degradation_signals.iter().any(|s| {
            matches!(
                s.as_str(),
                "soniox_uplink_write_dropped_audio"
                    | "soniox_uplink_flush_dropped_audio"
                    | "soniox_stop_hold_exceeded"
            )
        }),
        "harness did not wedge the socket before Stop; signals {:?}",
        evidence.degradation_signals
    );
    assert!(
        evidence.dropped_audio_ms > 0,
        "audio removed before the zero-window failure must be durably typed"
    );

    // THE BOUND, and the reason the kick-off retry budget can be derived from
    // it: the slot is released, and it is released inside the declared hold.
    assert!(
        handle.active_backend().is_none(),
        "active_backend must be cleared or try_begin_kickoff refuses forever"
    );
    assert!(
        elapsed
            <= Duration::from_millis(super::soniox::WORST_CASE_STOP_HOLD_MS)
                + Duration::from_secs(5),
        "stop must complete inside WORST_CASE_STOP_HOLD_MS (+teardown): took {:.2}s",
        elapsed.as_secs_f64()
    );
}

/// A healthy Speechmatics Stop must serialize tail PCM before EndOfStream and
/// wait for the provider's terminal transcript before releasing the handle.
/// This catches the former sender/receiver race where both watched Stop and
/// whichever future won cancelled the other.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn speechmatics_healthy_stop_preserves_tail_and_waits_for_end_of_transcript() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (audio_seen_tx, audio_seen_rx) = tokio::sync::oneshot::channel();
    let vendor = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("Speechmatics accept");
        let mut ws = tokio_tungstenite::accept_async(stream)
            .await
            .expect("Speechmatics websocket");
        let mut audio_seen_tx = Some(audio_seen_tx);
        while let Some(message) = ws.next().await {
            match message.expect("Speechmatics client message") {
                Message::Text(text) => {
                    let value: serde_json::Value =
                        serde_json::from_str(&text).expect("Speechmatics JSON");
                    match value.get("message").and_then(serde_json::Value::as_str) {
                        Some("StartRecognition") => {
                            ws.send(Message::Text(
                                serde_json::json!({"message":"RecognitionStarted"}).to_string(),
                            ))
                            .await
                            .expect("RecognitionStarted");
                        }
                        Some("EndOfStream") => {
                            ws.send(Message::Text(
                                serde_json::json!({
                                    "message":"AddTranscript",
                                    "metadata":{
                                        "start_time":0.0,
                                        "end_time":1.0,
                                        "transcript":"tail preserved"
                                    },
                                    "results":[{
                                        "type":"word",
                                        "start_time":0.0,
                                        "end_time":1.0,
                                        "alternatives":[{
                                            "content":"tail preserved",
                                            "speaker":"S1",
                                            "confidence":0.99
                                        }]
                                    }]
                                })
                                .to_string(),
                            ))
                            .await
                            .expect("terminal transcript");
                            ws.send(Message::Text(
                                serde_json::json!({"message":"EndOfTranscript"}).to_string(),
                            ))
                            .await
                            .expect("EndOfTranscript");
                            return;
                        }
                        _ => {}
                    }
                }
                Message::Binary(_) => {
                    if let Some(sender) = audio_seen_tx.take() {
                        let _ = sender.send(());
                    }
                }
                _ => {}
            }
        }
    });

    let ring = Arc::new(AudioRingBuffer::new());
    ring.push(&super::socket_test_support::adverse_pcm(1, RATE));
    let live_buffer = Arc::new(LiveTranscriptBuffer::new(
        "speechmatics-healthy-stop".into(),
    ));
    let app = tauri::test::mock_app();
    let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_speechmatics(
            app.handle().clone(),
            "speechmatics-healthy-stop".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            "test-key".to_string(),
            Some(format!("ws://127.0.0.1:{port}")),
            "eu1".to_string(),
            "enhanced".to_string(),
            0.7,
            "speed".to_string(),
            0.82,
            8,
            LiveTranscriptUplinkSettings {
                skip_to_live_enabled: false,
                max_ring_seconds: 4.0,
                skip_after_seconds: 4.0,
                skip_keep_ms: 500,
            },
            db,
            Some(Arc::clone(&live_buffer)),
        )
        .expect("Speechmatics started");

    tokio::time::timeout(Duration::from_secs(4), audio_seen_rx)
        .await
        .expect("Speechmatics sent no audio")
        .expect("audio witness closed");
    let join_handle = Arc::clone(&handle);
    tokio::time::timeout(
        Duration::from_secs(10),
        tokio::task::spawn_blocking(move || join_handle.stop_and_join()),
    )
    .await
    .expect("healthy Speechmatics Stop exceeded finalization bound")
    .expect("Speechmatics stop join");
    vendor.await.expect("Speechmatics vendor task");

    assert!(handle.active_backend().is_none());
    let evidence = live_buffer.stream_evidence_snapshot();
    assert_eq!(evidence.completion_state, "complete", "{evidence:?}");
    assert!(
        live_buffer
            .snapshot_segments()
            .iter()
            .any(|segment| segment.text.contains("tail preserved")),
        "terminal provider transcript was cancelled at Stop"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn elevenlabs_silent_peer_stop_is_bounded_and_releases_the_slot() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let connected = Arc::new(AtomicBool::new(false));
    let connected_vendor = Arc::clone(&connected);
    let vendor = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("ElevenLabs accept");
        let _ = socket2::SockRef::from(&stream).set_recv_buffer_size(4 * 1_024);
        let _websocket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("ElevenLabs websocket");
        connected_vendor.store(true, Ordering::Relaxed);
        std::future::pending::<()>().await;
    });

    let ring = Arc::new(AudioRingBuffer::new());
    let live_buffer = Arc::new(LiveTranscriptBuffer::new("elevenlabs-silent-stop".into()));
    let app = tauri::test::mock_app();
    let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_elevenlabs(
            app.handle().clone(),
            "elevenlabs-silent-stop".to_string(),
            Arc::clone(&ring),
            RATE,
            Some("en".to_string()),
            super::elevenlabs::ElevenLabsAuth::ApiKey("test-key".to_string()),
            Some(format!("ws://127.0.0.1:{port}/realtime")),
            LiveTranscriptUplinkSettings {
                skip_to_live_enabled: false,
                max_ring_seconds: 4.0,
                skip_after_seconds: 4.0,
                skip_keep_ms: 500,
            },
            LiveCredentialRenewal::Reusable,
            db,
            Some(Arc::clone(&live_buffer)),
        )
        .expect("ElevenLabs started");

    tokio::time::timeout(Duration::from_secs(3), async {
        while !connected.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("ElevenLabs did not connect");
    let producer = super::socket_test_support::saturate_ring(Arc::clone(&ring), RATE);
    tokio::time::sleep(Duration::from_millis(250)).await;

    let stop_handle = Arc::clone(&handle);
    tokio::time::timeout(
        Duration::from_secs(8),
        tokio::task::spawn_blocking(move || stop_handle.stop_and_join()),
    )
    .await
    .expect("ElevenLabs Stop exceeded socket/finalization bounds")
    .expect("ElevenLabs stop join");
    producer.abort();
    vendor.abort();

    assert!(handle.active_backend().is_none());
    let evidence = live_buffer.stream_evidence_snapshot();
    assert!(evidence.dropped_audio_ms > 0, "{evidence:?}");
    assert_eq!(evidence.completion_state, "incomplete", "{evidence:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_stop_before_ready_is_prompt_typed_and_releases_the_slot() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let connected = Arc::new(AtomicBool::new(false));
    let connected_vendor = Arc::clone(&connected);
    let vendor = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("relay accept");
        let _websocket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("relay websocket");
        connected_vendor.store(true, Ordering::Relaxed);
        std::future::pending::<()>().await;
    });

    let ring = Arc::new(AudioRingBuffer::new());
    ring.push(&super::socket_test_support::adverse_pcm(5, RATE));
    let live_buffer = Arc::new(LiveTranscriptBuffer::new("relay-not-ready-stop".into()));
    let app = tauri::test::mock_app();
    let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_relay(
            app.handle().clone(),
            "relay-not-ready-stop".to_string(),
            Arc::clone(&ring),
            RATE,
            format!("ws://127.0.0.1:{port}/live-relay"),
            "single-use-ticket".to_string(),
            "soniox".to_string(),
            LiveTranscriptUplinkSettings {
                skip_to_live_enabled: false,
                max_ring_seconds: 4.0,
                skip_after_seconds: 4.0,
                skip_keep_ms: 500,
            },
            db,
            Some(Arc::clone(&live_buffer)),
        )
        .expect("relay started");
    tokio::time::timeout(Duration::from_secs(3), async {
        while !connected.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("relay did not connect");

    let started = Instant::now();
    let stop_handle = Arc::clone(&handle);
    tokio::time::timeout(
        Duration::from_secs(3),
        tokio::task::spawn_blocking(move || stop_handle.stop_and_join()),
    )
    .await
    .expect("relay Stop waited for the full readiness/finalization timeout")
    .expect("relay stop join");
    vendor.abort();

    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(handle.active_backend().is_none());
    let evidence = live_buffer.stream_evidence_snapshot();
    assert!(evidence.dropped_audio_ms >= 4_900, "{evidence:?}");
    assert!(
        evidence
            .degradation_signals
            .iter()
            .any(|signal| signal == "relay_stop_before_ready_dropped_audio"),
        "{evidence:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_post_connect_error_never_reuses_the_single_use_ticket() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let accepts = Arc::new(AtomicUsize::new(0));
    let vendor_accepts = Arc::clone(&accepts);
    let vendor = tokio::spawn(async move {
        loop {
            let accepted =
                tokio::time::timeout(Duration::from_millis(1_500), listener.accept()).await;
            let Ok(Ok((stream, _))) = accepted else {
                return;
            };
            vendor_accepts.fetch_add(1, Ordering::Relaxed);
            let mut websocket = tokio_tungstenite::accept_async(stream)
                .await
                .expect("relay websocket");
            websocket
                .send(Message::Text(
                    serde_json::json!({
                        "t":"error",
                        "code":"upstream_closed",
                        "message":"upstream closed"
                    })
                    .to_string(),
                ))
                .await
                .expect("relay error frame");
        }
    });

    let ring = Arc::new(AudioRingBuffer::new());
    let live_buffer = Arc::new(LiveTranscriptBuffer::new("relay-single-use-error".into()));
    let app = tauri::test::mock_app();
    let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_relay(
            app.handle().clone(),
            "relay-single-use-error".to_string(),
            ring,
            RATE,
            format!("ws://127.0.0.1:{port}/live-relay"),
            "spent-on-first-upgrade".to_string(),
            "soniox".to_string(),
            LiveTranscriptUplinkSettings {
                skip_to_live_enabled: false,
                max_ring_seconds: 4.0,
                skip_after_seconds: 4.0,
                skip_keep_ms: 500,
            },
            db,
            Some(Arc::clone(&live_buffer)),
        )
        .expect("relay started");

    tokio::time::timeout(Duration::from_secs(1), async {
        while accepts.load(Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("relay never connected");
    // The old implementation retried after 500 ms with the already-consumed
    // ticket. Waiting past that backoff makes the accept count the assertion.
    tokio::time::sleep(Duration::from_millis(900)).await;
    handle.stop_and_join();
    vendor.await.expect("relay vendor task");

    assert_eq!(
        accepts.load(Ordering::Relaxed),
        1,
        "a connected relay ticket must never be presented a second time"
    );
    assert!(handle.active_backend().is_none());
    assert_eq!(
        live_buffer.stream_evidence_snapshot().completion_state,
        "incomplete"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn every_vendor_cancels_a_stuck_upgrade_and_persists_pre_stream_hard_limit_loss() {
    let app = tauri::test::mock_app();
    let settings = LiveTranscriptUplinkSettings {
        skip_to_live_enabled: false,
        max_ring_seconds: 4.0,
        skip_after_seconds: 4.0,
        skip_keep_ms: 500,
    };

    // Speechmatics
    {
        let (port, connected, peer) = raw_peer_that_never_upgrades().await;
        let ring = Arc::new(AudioRingBuffer::new());
        let buffer = Arc::new(LiveTranscriptBuffer::new("sm-no-upgrade".into()));
        let handle = Arc::new(super::TranscriptionHandle::new());
        handle
            .start_speechmatics(
                app.handle().clone(),
                "sm-no-upgrade".to_string(),
                Arc::clone(&ring),
                RATE,
                Some("en".to_string()),
                "test-key".to_string(),
                Some(format!("ws://127.0.0.1:{port}/v2")),
                "eu1".to_string(),
                "enhanced".to_string(),
                0.7,
                "speed".to_string(),
                0.82,
                8,
                settings,
                Arc::new(DbHandle::open_in_memory().expect("Speechmatics db")),
                Some(Arc::clone(&buffer)),
            )
            .expect("Speechmatics start");
        wait_connected(&connected).await;
        ring.push(&super::socket_test_support::adverse_pcm(30, RATE));
        stop_handle_within(Arc::clone(&handle), Duration::from_secs(3)).await;
        peer.abort();
        assert!(handle.active_backend().is_none());
        assert!(
            buffer.stream_evidence_snapshot().dropped_audio_ms >= 29_900,
            "{:?}",
            buffer.stream_evidence_snapshot()
        );
    }

    // ElevenLabs
    {
        let (port, connected, peer) = raw_peer_that_never_upgrades().await;
        let ring = Arc::new(AudioRingBuffer::new());
        let buffer = Arc::new(LiveTranscriptBuffer::new("el-no-upgrade".into()));
        let handle = Arc::new(super::TranscriptionHandle::new());
        handle
            .start_elevenlabs(
                app.handle().clone(),
                "el-no-upgrade".to_string(),
                Arc::clone(&ring),
                RATE,
                Some("en".to_string()),
                super::elevenlabs::ElevenLabsAuth::ApiKey("test-key".to_string()),
                Some(format!("ws://127.0.0.1:{port}/realtime")),
                settings,
                LiveCredentialRenewal::Reusable,
                Arc::new(DbHandle::open_in_memory().expect("ElevenLabs db")),
                Some(Arc::clone(&buffer)),
            )
            .expect("ElevenLabs start");
        wait_connected(&connected).await;
        ring.push(&super::socket_test_support::adverse_pcm(30, RATE));
        stop_handle_within(Arc::clone(&handle), Duration::from_secs(3)).await;
        peer.abort();
        assert!(handle.active_backend().is_none());
        assert!(
            buffer.stream_evidence_snapshot().dropped_audio_ms >= 29_900,
            "{:?}",
            buffer.stream_evidence_snapshot()
        );
    }

    // Soniox
    {
        let (port, connected, peer) = raw_peer_that_never_upgrades().await;
        let ring = Arc::new(AudioRingBuffer::new());
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-no-upgrade".into()));
        let handle = Arc::new(super::TranscriptionHandle::new());
        handle
            .start_soniox(
                app.handle().clone(),
                "soniox-no-upgrade".to_string(),
                Arc::clone(&ring),
                RATE,
                Some("en".to_string()),
                "test-key".to_string(),
                Some(format!("ws://127.0.0.1:{port}/realtime")),
                settings,
                None,
                LiveCredentialRenewal::Reusable,
                Arc::new(DbHandle::open_in_memory().expect("Soniox db")),
                Some(Arc::clone(&buffer)),
            )
            .expect("Soniox start");
        wait_connected(&connected).await;
        ring.push(&super::socket_test_support::adverse_pcm(30, RATE));
        stop_handle_within(Arc::clone(&handle), Duration::from_secs(3)).await;
        peer.abort();
        assert!(handle.active_backend().is_none());
        assert!(
            buffer.stream_evidence_snapshot().dropped_audio_ms >= 29_900,
            "{:?}",
            buffer.stream_evidence_snapshot()
        );
    }

    // Managed relay
    {
        let (port, connected, peer) = raw_peer_that_never_upgrades().await;
        let ring = Arc::new(AudioRingBuffer::new());
        let buffer = Arc::new(LiveTranscriptBuffer::new("relay-no-upgrade".into()));
        let handle = Arc::new(super::TranscriptionHandle::new());
        handle
            .start_relay(
                app.handle().clone(),
                "relay-no-upgrade".to_string(),
                Arc::clone(&ring),
                RATE,
                format!("ws://127.0.0.1:{port}/live-relay"),
                "single-use-ticket".to_string(),
                "soniox".to_string(),
                settings,
                Arc::new(DbHandle::open_in_memory().expect("relay db")),
                Some(Arc::clone(&buffer)),
            )
            .expect("relay start");
        wait_connected(&connected).await;
        ring.push(&super::socket_test_support::adverse_pcm(30, RATE));
        stop_handle_within(Arc::clone(&handle), Duration::from_secs(3)).await;
        peer.abort();
        assert!(handle.active_backend().is_none());
        assert!(
            buffer.stream_evidence_snapshot().dropped_audio_ms >= 29_900,
            "{:?}",
            buffer.stream_evidence_snapshot()
        );
    }
}

/// A vendor that behaves normally but takes `hold` to acknowledge the stop-time
/// `<fin>` barrier. That is the real mechanism by which the streamer slot stays
/// held after Stop, and the only thing that can make a new kick-off wait.
async fn run_slow_finalize_vendor(listener: tokio::net::TcpListener, hold: Duration) {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::Message;

    let Ok((stream, _)) = listener.accept().await else {
        return;
    };
    let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    while let Some(Ok(msg)) = ws.next().await {
        if let Message::Text(text) = msg {
            if text.contains("finalize") {
                tokio::time::sleep(hold).await;
                let _ = ws
                    .send(Message::Text(
                        serde_json::json!({ "tokens": [{ "text": "<fin>", "is_final": true }] })
                            .to_string(),
                    ))
                    .await;
                return;
            }
        }
    }
}

/// (3) The kick-off retry `waiting` branch — **never exercised** until now.
///
/// QA could not induce it in the running app: on both vendors the slot is
/// released 1.33–1.35 s after Stop, so the wait never happens naturally and the
/// banner copy had never rendered from a real wait. Here the wait is induced
/// deterministically by a real vendor that is slow to acknowledge `<fin>`, and
/// the assertion is on the *shipped* emitter and the *shipped* copy string, via
/// the same `wait_for_streamer_slot` production runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn a_held_streamer_makes_the_next_kickoff_wait_and_then_start() {
    use tauri::Listener;

    const VENDOR_FINALIZE_HOLD: Duration = Duration::from_secs(3);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let vendor = tokio::spawn(run_slow_finalize_vendor(listener, VENDOR_FINALIZE_HOLD));

    let ring = Arc::new(AudioRingBuffer::new());
    ring.push(&vec![0i16; RATE as usize]); // 1 s, so the uplink has real work
    let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-held".into()));
    let app = tauri::test::mock_app();
    let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));

    // Capture the real `live-captions-kickoff-state` events the UI listens to.
    let seen: Arc<std::sync::Mutex<Vec<serde_json::Value>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen_for_listener = Arc::clone(&seen);
    app.handle()
        .listen("live-captions-kickoff-state", move |event| {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(event.payload()) {
                seen_for_listener.lock().unwrap().push(value);
            }
        });

    let handle = Arc::new(super::TranscriptionHandle::new());
    handle
        .start_soniox(
            app.handle().clone(),
            "m-held".to_string(),
            Arc::clone(&ring),
            RATE,
            None,
            "replay-key".to_string(),
            Some(format!("ws://127.0.0.1:{port}")),
            LiveTranscriptUplinkSettings {
                skip_to_live_enabled: false,
                max_ring_seconds: 2.0,
                skip_after_seconds: 1.0,
                skip_keep_ms: 2_000,
            },
            None,
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&live_buffer)),
        )
        .expect("streamer started");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(
        !handle.try_begin_kickoff(),
        "a live backend must refuse a second kick-off — otherwise there is nothing to wait for"
    );

    // Stop: the slot stays held until the vendor acknowledges `<fin>`.
    let stopper_handle = Arc::clone(&handle);
    let stopping = tokio::task::spawn_blocking(move || stopper_handle.stop_and_join());

    // The user presses Record again, right now. This is the production wait.
    let waiter_handle = Arc::clone(&handle);
    let waiter_app = app.handle().clone();
    let started = Instant::now();
    let (announced, attempt, waited_ms) = tokio::time::timeout(
        Duration::from_secs(60),
        tokio::task::spawn_blocking(move || {
            crate::ipc::transcription::wait_for_streamer_slot_for_test(
                &waiter_app,
                "m-next",
                &waiter_handle,
            )
        }),
    )
    .await
    .expect("kick-off wait never completed")
    .expect("wait task");
    let elapsed = started.elapsed();
    let _ = stopping.await;
    vendor.abort();
    // Sampled before releasing it: acquiring the slot is what `try_begin_kickoff`
    // reserves, and the caller owns the matching `end_kickoff`.
    let reserved_after_acquire = handle.kickoff_in_flight();
    handle.end_kickoff();

    let events = seen.lock().unwrap().clone();
    let waiting: Vec<&serde_json::Value> =
        events.iter().filter(|e| e["status"] == "waiting").collect();
    println!(
        "[kickoff-wait] slot acquired on attempt {attempt} after {waited_ms} ms \
         (wall {:.2}s); {} waiting event(s) emitted",
        elapsed.as_secs_f64(),
        waiting.len()
    );

    // 1. The branch was actually reached — this is the part QA could not induce.
    assert!(
        announced,
        "the wait branch never ran, so the banner copy is still unexercised"
    );
    assert!(
        !waiting.is_empty(),
        "no `waiting` event reached the frontend channel; events {events:?}"
    );

    // 2. The copy is the shipped copy, verbatim, and carries what the banner
    //    needs. A banner that renders the wrong string is the same defect as one
    //    that never renders.
    let first = waiting[0];
    assert_eq!(
        first["message"],
        "Finishing the previous session — live captions will start in a moment."
    );
    assert_eq!(first["reason"], "previous_session_draining");
    assert_eq!(first["meetingId"], "m-next");
    assert_eq!(first["attempt"], 1);
    assert!(first["retryInMs"].as_u64().unwrap_or(0) > 0);
    assert!(first["maxAttempts"].as_u64().unwrap_or(0) > 1);

    // 3. It RESOLVES. A wait that never ends is the trap in a new costume.
    assert!(
        attempt > 1 && waited_ms > 0,
        "the slot was acquired on the first attempt — the hold did not take effect"
    );
    assert!(
        reserved_after_acquire,
        "acquiring the slot must reserve the kick-off"
    );
    assert!(
        elapsed >= VENDOR_FINALIZE_HOLD,
        "the wait must have spanned the real vendor hold, not returned early"
    );
}

/// The kick-off retry budget is *derived* from the stop hold. That derivation is
/// only meaningful if the last retry attempt lands strictly after the hold
/// expires — the exact arithmetic that was wrong (25.0 s budget vs a 25.2 s
/// hold) and that reintroduced the retry trap in a louder form. Asserted on the
/// real constants, not on mirrored literals.
#[test]
fn the_kickoff_retry_budget_outlasts_the_measured_stop_hold() {
    let hold_ms = super::soniox::WORST_CASE_STOP_HOLD_MS;
    let last_attempt_ms = crate::ipc::transcription::kickoff_last_attempt_ms_for_test();
    assert!(
        last_attempt_ms > hold_ms,
        "the final retry attempt lands at {last_attempt_ms} ms, before the vendor can release \
         the slot at {hold_ms} ms — the kick-off would fail for an entirely predictable reason"
    );
}
