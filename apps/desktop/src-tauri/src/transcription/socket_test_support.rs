use std::time::Duration;

use futures_util::SinkExt;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::db::TranscriptSegmentRow;

pub type TestWebSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Drive a production receive loop with provider-shaped JSON over a real
/// in-process WebSocket. The fixture is deliberately generic: each adapter
/// still parses its own raw protocol instead of sharing a normalized shortcut.
pub async fn scripted_provider_websocket(
    script: Vec<serde_json::Value>,
) -> (TestWebSocket, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind scripted provider websocket");
    let address = listener
        .local_addr()
        .expect("scripted provider websocket address");
    let vendor = tokio::spawn(async move {
        let (stream, _) = listener
            .accept()
            .await
            .expect("accept scripted provider client");
        let mut websocket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("accept scripted provider handshake");
        for value in script {
            websocket
                .send(Message::Text(value.to_string()))
                .await
                .expect("send scripted provider event");
        }
        let _ = websocket.close(None).await;
    });

    let stream = TcpStream::connect(address)
        .await
        .expect("connect scripted provider client");
    let (websocket, _) = tokio::time::timeout(
        Duration::from_secs(3),
        tokio_tungstenite::client_async(format!("ws://{address}"), MaybeTlsStream::Plain(stream)),
    )
    .await
    .expect("scripted provider handshake timeout")
    .expect("scripted provider handshake");
    (websocket, vendor)
}

pub fn assert_cross_vendor_aba_rows(
    rows: &[TranscriptSegmentRow],
    expected_text: &[&str],
    expected_owners: [&str; 3],
) {
    assert_eq!(rows.len(), 3, "one immutable row per A/B/A turn: {rows:?}");
    assert_eq!(
        rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>(),
        expected_text,
        "accepted words must appear once and in provider order"
    );
    assert_eq!(
        rows.iter()
            .map(|row| row.speaker_id.as_deref())
            .collect::<Vec<_>>(),
        expected_owners.map(Some),
        "the recalled brief B turn must own its immutable middle row"
    );
    let keys = rows
        .iter()
        .map(|row| row.turn_key.as_deref().expect("accepted final turn key"))
        .collect::<Vec<_>>();
    assert!(
        keys.iter()
            .all(|key| crate::db::transcript_document::is_valid_turn_key(key)),
        "every accepted final needs valid immutable membership: {keys:?}"
    );
    assert_ne!(keys[0], keys[1], "A and B cannot share membership");
    assert_ne!(
        keys[1], keys[2],
        "B and returning A cannot share membership"
    );
    assert_ne!(keys[0], keys[2], "A/B/A contains three distinct turns");
}

pub fn assert_no_raw_provider_label(serialized: &str, labels: &[&str]) {
    for label in labels {
        assert!(
            !serialized.contains(label),
            "raw provider label escaped the epoch-scoped evidence boundary: {label}"
        );
    }
}

/// Complete a real loopback WebSocket handshake, then keep the peer alive
/// without reading any data. Small kernel buffers make the zero-window
/// transition deterministic while the production 10-second PCM ceiling stays
/// enabled.
pub async fn stalling_websocket() -> (TestWebSocket, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind stalling websocket");
    let address = listener.local_addr().expect("stalling websocket address");
    let vendor = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept stalling client");
        let _ = socket2::SockRef::from(&stream).set_recv_buffer_size(4 * 1_024);
        let _websocket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("accept websocket handshake");
        std::future::pending::<()>().await;
    });

    let stream = TcpStream::connect(address)
        .await
        .expect("connect stalling websocket");
    let _ = socket2::SockRef::from(&stream).set_send_buffer_size(4 * 1_024);
    let request = format!("ws://{address}");
    let (websocket, _) = tokio::time::timeout(
        Duration::from_secs(3),
        tokio_tungstenite::client_async(request, MaybeTlsStream::Plain(stream)),
    )
    .await
    .expect("websocket handshake timeout")
    .expect("websocket handshake");
    (websocket, vendor)
}

pub fn adverse_pcm(seconds: usize, rate: u32) -> Vec<i16> {
    (0..seconds.saturating_mul(rate as usize))
        .map(|index| ((index % 2_000) as i16) - 1_000)
        .collect()
}

pub fn saturate_ring(
    ring: std::sync::Arc<crate::audio::AudioRingBuffer>,
    rate: u32,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let chunk = adverse_pcm(1, rate);
        loop {
            ring.push(&chunk);
            // Keep the ring saturated without barging the sender off the ring's
            // synchronous mutex. `yield_now` yields the task, not the thread, so
            // this producer re-acquired the lock almost immediately and `push`
            // holds it across a 16k extend plus a 16k drain — measured at 3418
            // of 3420 in-poll samples parked on that mutex, which starved the
            // sender for ~31 s and made the stall tests time out on an *idle*
            // machine while passing on a loaded one. One millisecond still
            // pushes about a thousand times realtime, so the ring stays pinned
            // at its hard limit and every test premise here is unchanged
            // (LUM-0239).
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    })
}
