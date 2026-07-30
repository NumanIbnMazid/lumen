use std::time::Duration;

use tokio::net::TcpStream;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub type TestWebSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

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
            tokio::task::yield_now().await;
        }
    })
}
