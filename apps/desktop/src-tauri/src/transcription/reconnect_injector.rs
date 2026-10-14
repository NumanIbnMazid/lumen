//! LUM-0088 reconnect injector — the live-behavior test unit tests can't be:
//! a mid-stream socket kill against a loopback mock vendor, asserting the
//! LUM-0121 managed re-grant path re-mints ONCE via `/session/token` and the
//! caption stream resumes on the fresh credential. Everything runs in-process:
//! mock Soniox WSS (drops connection 1 abruptly, serves connection 2, acks the
//! stop-time finalize), mock API (serves exactly one Direct grant), and the
//! real `stream_with_reconnect` under a Tauri mock runtime.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::{
    handshake::server::{Request, Response},
    http::header::AUTHORIZATION,
    Message,
};

use crate::audio::AudioRingBuffer;
use crate::cloud::types::LiveCredentialRenewal;
use crate::ipc::settings::LiveTranscriptUplinkSettings;
use crate::live_transcript_buffer::LiveTranscriptBuffer;

const INITIAL_TOKEN: &str = "initial-token";
const REMINTED_TOKEN: &str = "reminted-token";

fn tokens_frame(text: &str, start_ms: i64, end_ms: i64) -> String {
    serde_json::json!({
        "tokens": [
            { "text": text, "is_final": true, "start_ms": start_ms, "end_ms": end_ms, "speaker": "1" },
            { "text": "<end>", "is_final": true }
        ]
    })
    .to_string()
}

/// Accept one connection and return the key it came with: the `Authorization`
/// header of the opening request. The start request must carry no key
/// (LUM-0337).
#[expect(
    clippy::result_large_err,
    reason = "tokio-tungstenite's header callback owns the fixed handshake response type"
)]
async fn accept_with_key(
    stream: tokio::net::TcpStream,
) -> (
    tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    String,
) {
    let header = Arc::new(Mutex::new(None::<String>));
    let seen = Arc::clone(&header);
    let mut ws = tokio_tungstenite::accept_hdr_async(
        stream,
        move |request: &Request, response: Response| {
            *seen.lock().unwrap() = request
                .headers()
                .get(AUTHORIZATION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            Ok(response)
        },
    )
    .await
    .expect("ws");
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => {
                let v: serde_json::Value = serde_json::from_str(&text).expect("config json");
                assert!(
                    v.get("api_key").is_none(),
                    "a key in the start request: {v}"
                );
                break;
            }
            Some(Ok(_)) => continue,
            other => panic!("expected config frame, got {other:?}"),
        }
    }
    let key = header
        .lock()
        .unwrap()
        .take()
        .expect("Authorization header")
        .strip_prefix("Bearer ")
        .expect("Bearer key")
        .to_string();
    (ws, key)
}

/// Connection 1: serve one committed segment, then kill the socket abruptly.
/// Connection 2: serve another segment, then ack the finalize barrier.
async fn run_mock_soniox(listener: tokio::net::TcpListener, seen_keys: Arc<Mutex<Vec<String>>>) {
    // --- connection 1: caption, then abrupt drop (the injected failure) ---
    let (stream, _) = listener.accept().await.expect("accept 1");
    let (mut ws, key) = accept_with_key(stream).await;
    seen_keys.lock().unwrap().push(key);
    ws.send(Message::Text(tokens_frame(
        "hello from first leg. ",
        0,
        900,
    )))
    .await
    .expect("send 1");
    // Give the client a beat to commit, then hard-drop with no close frame.
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    drop(ws);

    // --- connection 2: must arrive with the RE-MINTED credential ---
    let (stream, _) = listener.accept().await.expect("accept 2");
    let (mut ws, key) = accept_with_key(stream).await;
    seen_keys.lock().unwrap().push(key);
    ws.send(Message::Text(tokens_frame(
        "resumed after regrant. ",
        1_000,
        1_900,
    )))
    .await
    .expect("send 2");
    // Serve until the stop-time manual-finalize request, then ack with <fin>.
    while let Some(msg) = ws.next().await {
        match msg {
            Ok(Message::Text(text)) if text.contains("finalize") => {
                let _ = ws
                    .send(Message::Text(
                        serde_json::json!({
                            "tokens": [ { "text": "<fin>", "is_final": true } ]
                        })
                        .to_string(),
                    ))
                    .await;
            }
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

/// Minimal one-shot HTTP responder for `/session/token`: every POST mints the
/// same fresh Direct grant pointing back at the loopback mock vendor.
fn run_mock_api(listener: std::net::TcpListener, hits: Arc<AtomicUsize>, vendor_ws_url: String) {
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buf = [0u8; 4096];
            let mut req = Vec::new();
            // Read headers (+ small JSON body) — enough for this mock.
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        req.extend_from_slice(&buf[..n]);
                        if req.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            hits.fetch_add(1, Ordering::SeqCst);
            let body = serde_json::json!({
                "sessionId": "m-injector",
                "token": REMINTED_TOKEN,
                "wssUrl": vendor_ws_url,
                "expiresAtMs": 9_999_999_999_999_i64,
                "region": "eu1",
                "minutesRemaining": 100,
                "warn": false,
                "grant": {
                    "mode": "direct",
                    "vendor": "soniox",
                    "token": REMINTED_TOKEN,
                    "wssUrl": vendor_ws_url,
                    "expiresAtMs": 9_999_999_999_999_i64
                }
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[expect(
    clippy::await_holding_lock,
    reason = "this integration test intentionally serializes process-global auth and environment state"
)]
async fn socket_drop_mid_stream_reminfs_once_and_captions_resume() {
    // Serializes the process-global auth session + LUMEN_TEST_* env.
    let env_guard = crate::sync_util::test_env_lock();
    let _session = crate::sync::supabase_auth::test_session_guard();
    crate::sync::supabase_auth::test_reset_session_and_disk();

    let data_dir = std::env::temp_dir().join(format!("lumen-injector-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&data_dir).unwrap();

    // Loopback mock vendor.
    let vendor_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vendor_port = vendor_listener.local_addr().unwrap().port();
    let vendor_ws_url = format!("ws://127.0.0.1:{vendor_port}");
    let seen_keys = Arc::new(Mutex::new(Vec::new()));
    let vendor = tokio::spawn(run_mock_soniox(vendor_listener, Arc::clone(&seen_keys)));

    // Loopback mock API serving the re-grant.
    let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let api_port = api_listener.local_addr().unwrap().port();
    let api_hits = Arc::new(AtomicUsize::new(0));
    run_mock_api(api_listener, Arc::clone(&api_hits), vendor_ws_url.clone());

    // Debug-replay auth: static bearer + API base for `mint_session_token`.
    // Removed again when `_env` drops. Leaving them set put every later test in
    // this process into replay mode, which is what made an unrelated cloud-sync
    // status test fail one run in three.
    let _env = crate::sync_util::TestEnvVars::set_with_guard(
        &[
            ("LUMEN_TEST_REPLAY", "1".to_string()),
            ("LUMEN_TEST_DATA_DIR", data_dir.display().to_string()),
            ("LUMEN_TEST_API_TOKEN", "injector-bearer".to_string()),
            ("LUMEN_TEST_API_USER_ID", "u-injector".to_string()),
            ("LUMEN_TEST_API_URL", format!("http://127.0.0.1:{api_port}")),
        ],
        env_guard,
    );
    assert!(crate::sync::supabase_auth::seed_debug_api_session_from_env());

    let ring = Arc::new(AudioRingBuffer::new());
    ring.push(&vec![0i16; 16_000]); // 1 s of silence so the uplink has work
    let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-injector".into()));
    let turn_tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
        16_000, 30,
    ));
    ring.set_turn_tap(Arc::clone(&turn_tap));
    live_buffer.attach_turn_tap(turn_tap);
    let app = tauri::test::mock_app();
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();

    // Stop once captions from BOTH connections have committed.
    let watcher_buffer = Arc::clone(&live_buffer);
    let watcher = tokio::spawn(async move {
        for _ in 0..200 {
            let texts: Vec<String> = watcher_buffer
                .snapshot_segments()
                .into_iter()
                .map(|segment| segment.text)
                .collect();
            let joined = texts.join(" ");
            if joined.contains("hello from first leg") && joined.contains("resumed after regrant") {
                let _ = stop_tx.send(());
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let _ = stop_tx.send(());
        false
    });

    let uplink = LiveTranscriptUplinkSettings {
        skip_to_live_enabled: false,
        max_ring_seconds: 60.0,
        skip_after_seconds: 30.0,
        skip_keep_ms: 2_000,
    };
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        super::soniox::stream_with_reconnect(
            INITIAL_TOKEN.to_string(),
            Some(vendor_ws_url.clone()),
            LiveCredentialRenewal::Managed {
                meeting_id: "m-injector".into(),
            },
            app.handle().clone(),
            "m-injector".into(),
            Arc::clone(&ring),
            16_000,
            None,
            uplink,
            None,
            Some(Arc::clone(&live_buffer)),
            stop_rx,
            None,
        ),
    )
    .await
    .expect("injector timed out — reconnect/re-grant path wedged");

    let captions_resumed = watcher.await.unwrap();
    let vendor_outcome = vendor.await;

    // `_env` restores these on drop; the manual loop that used to be here
    // removed them unconditionally, which is wrong if the process had real
    // values.
    crate::sync::supabase_auth::test_reset_session_and_disk();
    std::fs::remove_dir_all(&data_dir).ok();

    // The mock vendor checks the opening request and the start request
    // itself; its own failure says why better than a stalled caption does.
    vendor_outcome.expect("the mock Soniox vendor failed");
    assert!(result.is_ok(), "stream ended with error: {result:?}");
    assert!(
        captions_resumed,
        "captions from both connections never committed"
    );
    assert_eq!(
        *seen_keys.lock().unwrap(),
        vec![INITIAL_TOKEN.to_string(), REMINTED_TOKEN.to_string()],
        "connection 2 must authenticate with the re-minted credential"
    );
    assert_eq!(
        api_hits.load(Ordering::SeqCst),
        1,
        "exactly one re-grant for one drop"
    );
    let rows = live_buffer.snapshot_segments();
    assert_eq!(rows.len(), 2, "both socket epochs must commit: {rows:?}");
    assert_eq!((rows[0].start_ms, rows[0].end_ms), (0, 900));
    assert_eq!(
        (rows[1].start_ms, rows[1].end_ms),
        (2_000, 2_900),
        "the second socket's 1000..1900 clock must be normalized exactly once from the 1000ms drain origin"
    );
    assert!(rows.iter().all(|row| row.turn_key.is_some()));
    assert_ne!(
        rows[0].turn_key, rows[1].turn_key,
        "a recycled raw provider label must not reuse membership across reconnect epochs"
    );
}
