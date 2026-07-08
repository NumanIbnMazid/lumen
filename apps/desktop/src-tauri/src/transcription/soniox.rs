//! Live streaming transcription — **Soniox** real-time WebSocket (`stt-rt-v5`).
//!
//! Second live STT backend behind the dashboard/settings `transcription_backend`
//! switch (LUM-0061 A2). Mirrors the Speechmatics streamer's integration
//! contract exactly — same `run(...)` signature, same audio ring drain, same
//! `LiveTranscriptBuffer::push_final_segment` + `transcript-segment` /
//! `transcript-partial` events — so the frontend needs zero changes to render a
//! Soniox session.
//!
//! Protocol (verified against soniox.com/docs, 2026): connect to
//! `wss://stt-rt.soniox.com/transcribe-websocket`, send one JSON config frame
//! (api_key + model + audio_format `s16le` + sample_rate/num_channels +
//! language_hints + diarization/language-id/endpoint flags), then stream raw
//! 16 kHz mono PCM binary frames. The server replies with `{ tokens: [...] }`
//! messages; tokens carry `is_final`, `speaker`, `language`, `start_ms`,
//! `end_ms`. Endpoint detection emits a final `"<end>"` token that closes a
//! segment. End the stream with an empty text frame; the server sends a final
//! `{ finished: true }` and closes.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

use futures_util::{
    stream::{SplitSink, SplitStream},
    SinkExt, StreamExt,
};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::Emitter;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_with_config, tungstenite::Message, MaybeTlsStream, WebSocketStream,
};

use crate::{
    audio::AudioRingBuffer, db::DbHandle, ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::LiveTranscriptBuffer,
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

const SONIOX_WS_URL: &str = "wss://stt-rt.soniox.com/transcribe-websocket";
const SONIOX_MODEL: &str = "stt-rt-v5";
const FRAME_MS: u64 = 20;
const SAFETY_WAKE_MS: u64 = 200;
const RECONNECT_MAX_ATTEMPTS: u32 = 6;
/// The endpoint-detection sentinel Soniox emits to close a segment.
const ENDPOINT_TOKEN: &str = "<end>";

// ---------------------------------------------------------------------------
// Event payloads — identical JSON shape to the Speechmatics streamer's so the
// frontend `transcript-segment` / `transcript-partial` listeners are reused.
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
struct SegmentEvent {
    id: String,
    meeting_id: String,
    start_ms: i64,
    end_ms: i64,
    text: String,
    language: String,
    speaker_id: Option<String>,
    server_emitted_at_ms: i64,
}

#[derive(Clone, Serialize)]
struct PartialEvent {
    meeting_id: String,
    start_ms: i64,
    end_ms: i64,
    text: String,
    language: String,
    speaker_id: Option<String>,
    server_emitted_at_ms: i64,
}

fn wall_clock_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Emit off the async runtime so a stop-time join can never deadlock the
/// WebView (same guard the Speechmatics streamer uses).
fn emit_nonblocking<S: Serialize + Send + 'static + Clone>(
    app: &tauri::AppHandle,
    event: &'static str,
    payload: S,
) {
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = app.emit(event, payload);
    });
}

fn seconds_to_frames(seconds: f64) -> usize {
    ((seconds * 1000.0) / FRAME_MS as f64).ceil().max(1.0) as usize
}

fn duration_ms_to_frames(ms: f64) -> usize {
    (ms / FRAME_MS as f64).ceil().max(1.0) as usize
}

/// Bounded exponential backoff, capped at 8 s (matches Speechmatics).
fn reconnect_backoff_ms(attempt: u32) -> u64 {
    let base = 500u64;
    base.saturating_mul(1 << (attempt.saturating_sub(1)).min(4))
        .min(8_000)
}

/// Resample native-rate i16 PCM to 16 kHz mono and encode as little-endian
/// i16 bytes — Soniox `s16le`. 16 kHz audio passes straight through.
fn encode_frame_bytes(samples: &[i16], native_rate: u32) -> Vec<u8> {
    if native_rate == 16_000 {
        return samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    }
    crate::audio::resample_to_16k(samples, native_rate)
        .iter()
        .flat_map(|&s| {
            let i = (s * 32767.0).clamp(-32768.0, 32767.0) as i16;
            i.to_le_bytes()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Streamer
// ---------------------------------------------------------------------------

pub struct SonioxStreamer {
    api_key: String,
    uplink: LiveTranscriptUplinkSettings,
}

impl SonioxStreamer {
    pub fn new(api_key: String, uplink: LiveTranscriptUplinkSettings) -> Self {
        Self { api_key, uplink }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run(
        self,
        app: tauri::AppHandle,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        _db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
        stop_rx: mpsc::Receiver<()>,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("soniox tokio rt");

        if let Err(e) = rt.block_on(stream_with_reconnect(
            self.api_key,
            app.clone(),
            meeting_id,
            ring,
            native_rate,
            language,
            self.uplink,
            live_buffer,
            stop_rx,
        )) {
            log::error!("[soniox] stream failed: {e}");
            emit_nonblocking(&app, "transcription-error", e);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn stream_with_reconnect(
    api_key: String,
    app: tauri::AppHandle,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_rx: mpsc::Receiver<()>,
) -> Result<(), String> {
    // Bridge the sync stop channel onto an async watch the loops can select on.
    let stop_thread_exit = Arc::new(AtomicBool::new(false));
    let stop_thread_exit_clone = Arc::clone(&stop_thread_exit);
    let (stop_tx, mut stop_signal) = tokio::sync::watch::channel(false);
    let stop_thread = std::thread::spawn(move || {
        while !stop_thread_exit_clone.load(Ordering::Relaxed) {
            match stop_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = stop_tx.send(true);
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    });

    let mut reconnect_attempt = 0u32;
    let result = loop {
        if *stop_signal.borrow() {
            break Ok(());
        }
        match stream_once(
            api_key.clone(),
            app.clone(),
            meeting_id.clone(),
            ring.clone(),
            native_rate,
            language.clone(),
            uplink,
            live_buffer.clone(),
            &mut stop_signal,
        )
        .await
        {
            Ok(StreamExit::Stopped) => break Ok(()),
            Ok(StreamExit::Reconnect) => {}
            Err(err) => {
                if *stop_signal.borrow() {
                    break Ok(());
                }
                if is_non_retryable_error(&err) {
                    break Err(err);
                }
                log::warn!("[soniox] live stream dropped: {err}");
            }
        }

        if *stop_signal.borrow() {
            break Ok(());
        }
        if reconnect_attempt >= RECONNECT_MAX_ATTEMPTS {
            break Err(format!(
                "Soniox reconnect exhausted after {RECONNECT_MAX_ATTEMPTS} attempts"
            ));
        }
        reconnect_attempt += 1;

        let backoff = reconnect_backoff_ms(reconnect_attempt);
        let sleep = tokio::time::sleep(Duration::from_millis(backoff));
        tokio::pin!(sleep);
        tokio::select! {
            _ = &mut sleep => {}
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    break Ok(());
                }
            }
        }
    };

    stop_thread_exit.store(true, Ordering::Relaxed);
    let _ = stop_thread.join();
    result
}

enum StreamExit {
    Stopped,
    Reconnect,
}

/// A 4xx auth/config error must not be retried — it will just fail identically.
fn is_non_retryable_error(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("401")
        || e.contains("403")
        || e.contains("unauthorized")
        || e.contains("invalid api key")
        || e.contains("api key")
}

#[allow(clippy::too_many_arguments)]
async fn stream_once(
    api_key: String,
    app: tauri::AppHandle,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<StreamExit, String> {
    let (ws, _resp) = connect_async_with_config(SONIOX_WS_URL, None, true)
        .await
        .map_err(|e| format!("soniox connect: {e}"))?;
    let (mut ws_tx, ws_rx) = ws.split();

    // First frame: the JSON config. Raw PCM needs sample_rate + num_channels.
    let mut config = json!({
        "api_key": api_key,
        "model": SONIOX_MODEL,
        "audio_format": "s16le",
        "sample_rate": 16000,
        "num_channels": 1,
        "enable_speaker_diarization": true,
        "enable_language_identification": true,
        "enable_endpoint_detection": true,
    });
    // A configured language biases recognition; "auto"/none lets Soniox
    // auto-detect and code-switch across languages (multilingual-first).
    if let Some(lang) = language
        .as_deref()
        .filter(|l| !l.is_empty() && *l != "auto")
    {
        config["language_hints"] = json!([lang]);
    }
    ws_tx
        .send(Message::Text(config.to_string()))
        .await
        .map_err(|e| format!("soniox config send: {e}"))?;

    let stop_for_recv = stop_signal.clone();
    let mut recv = tokio::spawn(receive_loop(
        ws_rx,
        app.clone(),
        meeting_id.clone(),
        live_buffer.clone(),
        stop_for_recv,
    ));

    let send = send_audio_loop(ws_tx, ring, native_rate, uplink, stop_signal.clone());
    tokio::pin!(send);

    tokio::select! {
        send_res = &mut send => {
            // Sender finished (stop or send error). Let the receiver drain the
            // server's final tokens briefly, then tear down (dropping the handle
            // detaches the task; the closed sink makes its socket read end soon).
            let _ = tokio::time::timeout(Duration::from_millis(1500), &mut recv).await;
            match send_res {
                Ok(()) if *stop_signal.borrow() => Ok(StreamExit::Stopped),
                Ok(()) => Ok(StreamExit::Reconnect),
                Err(e) => Err(e),
            }
        }
        recv_res = &mut recv => {
            match recv_res {
                Ok(Ok(())) if *stop_signal.borrow() => Ok(StreamExit::Stopped),
                Ok(Ok(())) => Ok(StreamExit::Reconnect),
                Ok(Err(e)) => Err(e),
                Err(e) => Err(format!("soniox recv join: {e}")),
            }
        }
    }
}

/// Drains the audio ring into Soniox as raw `s16le` binary frames. Identical
/// notify-driven backpressure model as the Speechmatics uplink: coalesced
/// wakes, ring cap, and skip-to-live so fast speech can't build unbounded lag.
async fn send_audio_loop(
    mut ws_tx: WsSink,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    uplink: LiveTranscriptUplinkSettings,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    let frame_samples = (FRAME_MS as f64 / 1000.0 * native_rate as f64) as usize;
    let max_ring_frames = seconds_to_frames(uplink.max_ring_seconds);
    let skip_threshold_frames = seconds_to_frames(uplink.skip_after_seconds);
    let skip_keep_frames = duration_ms_to_frames(uplink.skip_keep_ms as f64);
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);

    loop {
        if *stop_signal.borrow() {
            // Flush remaining audio then signal end-of-stream (empty frame).
            if frame_samples > 0 {
                while let Some(samples) = ring.try_drain_chunk(frame_samples) {
                    let _ = ws_tx
                        .send(Message::Binary(encode_frame_bytes(&samples, native_rate)))
                        .await;
                }
            }
            let _ = ws_tx.send(Message::Text(String::new())).await;
            let _ = ws_tx.flush().await;
            return Ok(());
        }

        if frame_samples > 0 {
            let max_ring_samples = frame_samples.saturating_mul(max_ring_frames);
            ring.trim_to_max_samples(max_ring_samples);

            let mut backlog_frames = ring.len() / frame_samples;
            if uplink.skip_to_live_enabled && backlog_frames >= skip_threshold_frames {
                let keep_samples = frame_samples.saturating_mul(skip_keep_frames);
                let skipped = ring.skip_to_live(keep_samples);
                if skipped > 0 {
                    log::warn!(
                        "[soniox] skip-to-live: dropped {:.2}s backlog",
                        skipped as f64 / native_rate as f64
                    );
                }
                backlog_frames = ring.len() / frame_samples;
            }

            for _ in 0..backlog_frames {
                let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                    break;
                };
                ws_tx
                    .send(Message::Binary(encode_frame_bytes(&samples, native_rate)))
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }

        let sleep = tokio::time::sleep(safety_wake);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    if frame_samples > 0 {
                        while let Some(samples) = ring.try_drain_chunk(frame_samples) {
                            let _ = ws_tx
                                .send(Message::Binary(encode_frame_bytes(&samples, native_rate)))
                                .await;
                        }
                    }
                    let _ = ws_tx.send(Message::Text(String::new())).await;
                    let _ = ws_tx.flush().await;
                    return Ok(());
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

/// In-flight segment accumulated from Soniox final tokens until an endpoint
/// (`<end>`) token or a speaker change closes it.
#[derive(Default)]
struct SegmentAccum {
    text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    speaker: Option<String>,
    language: Option<String>,
}

impl SegmentAccum {
    fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
    fn reset(&mut self) {
        *self = SegmentAccum::default();
    }
}

async fn receive_loop(
    mut ws_rx: WsSource,
    app: tauri::AppHandle,
    meeting_id: String,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    let mut seg = SegmentAccum::default();

    loop {
        let msg = tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
                    return Ok(());
                }
                continue;
            }
            m = ws_rx.next() => m,
        };

        let Some(msg) = msg else {
            // Socket closed by server.
            flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
            return Ok(());
        };
        let msg = msg.map_err(|e| format!("soniox recv: {e}"))?;
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => {
                flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
                return Ok(());
            }
            _ => continue,
        };

        let v: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => continue,
        };

        if let Some(code) = v.get("error_code").and_then(|c| c.as_i64()) {
            let msg = v
                .get("error_message")
                .and_then(|m| m.as_str())
                .unwrap_or("unknown");
            return Err(format!("soniox error {code}: {msg}"));
        }

        // Provisional (non-final) text for the live partial caption.
        let mut partial_tail = String::new();

        if let Some(tokens) = v.get("tokens").and_then(|t| t.as_array()) {
            for tok in tokens {
                let tok_text = tok.get("text").and_then(|t| t.as_str()).unwrap_or("");
                let is_final = tok
                    .get("is_final")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false);
                let speaker = tok
                    .get("speaker")
                    .map(|s| match s {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .filter(|s| !s.is_empty() && s != "null");

                // Endpoint sentinel → close the current segment.
                if tok_text == ENDPOINT_TOKEN {
                    flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
                    continue;
                }

                if is_final {
                    // A speaker switch closes the prior segment first so two
                    // voices never collapse into one row.
                    if let (Some(prev), Some(cur)) = (seg.speaker.as_ref(), speaker.as_ref()) {
                        if prev != cur && !seg.is_empty() {
                            flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
                        }
                    }
                    seg.text.push_str(tok_text);
                    if seg.start_ms.is_none() {
                        seg.start_ms = tok.get("start_ms").and_then(|m| m.as_i64());
                    }
                    if let Some(end) = tok.get("end_ms").and_then(|m| m.as_i64()) {
                        seg.end_ms = Some(end);
                    }
                    if speaker.is_some() {
                        seg.speaker = speaker;
                    }
                    if let Some(lang) = tok.get("language").and_then(|l| l.as_str()) {
                        seg.language = Some(lang.to_string());
                    }
                } else {
                    partial_tail.push_str(tok_text);
                }
            }
        }

        // Emit a live partial = confirmed-but-unflushed text + provisional tail.
        let partial_text = format!("{}{}", seg.text, partial_tail);
        if !partial_text.trim().is_empty() {
            let speaker_id = resolve_partial_speaker(live_buffer.as_ref(), seg.speaker.as_deref());
            let _ = app.emit(
                "transcript-partial",
                PartialEvent {
                    meeting_id: meeting_id.clone(),
                    start_ms: seg.start_ms.unwrap_or(0),
                    end_ms: seg.end_ms.unwrap_or(0),
                    text: partial_text.trim().to_string(),
                    language: seg.language.clone().unwrap_or_else(|| "en".to_string()),
                    speaker_id,
                    server_emitted_at_ms: wall_clock_ms(),
                },
            );
        }

        if v.get("finished").and_then(|f| f.as_bool()).unwrap_or(false) {
            flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
            return Ok(());
        }
    }
}

fn resolve_partial_speaker(
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    label: Option<&str>,
) -> Option<String> {
    match (live_buffer, label) {
        (Some(buf), Some(label)) => buf.observe_partial_label(label).map(|r| r.cluster_id),
        _ => None,
    }
}

/// Commit the accumulated segment to the live buffer + emit `transcript-segment`.
fn flush_segment(
    app: &tauri::AppHandle,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    seg: &mut SegmentAccum,
) {
    if seg.is_empty() {
        seg.reset();
        return;
    }
    let start_ms = seg.start_ms.unwrap_or(0);
    let end_ms = seg.end_ms.unwrap_or(start_ms);
    let text = seg.text.trim().to_string();
    let language = seg.language.clone();

    let Some(buf) = live_buffer else {
        seg.reset();
        return;
    };
    let (row, is_new_speaker) = buf.push_final_segment(
        start_ms,
        end_ms,
        text.clone(),
        language.clone(),
        None,
        seg.speaker.as_deref(),
    );
    if is_new_speaker {
        emit_nonblocking(app, "speaker-updated", meeting_id.to_string());
    }
    emit_nonblocking(
        app,
        "transcript-segment",
        SegmentEvent {
            id: row.id,
            meeting_id: meeting_id.to_string(),
            start_ms,
            end_ms,
            text,
            language: language.unwrap_or_else(|| "en".to_string()),
            speaker_id: row.speaker_id,
            server_emitted_at_ms: wall_clock_ms(),
        },
    );
    seg.reset();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_backoff_is_bounded_exponential() {
        assert_eq!(reconnect_backoff_ms(1), 500);
        assert_eq!(reconnect_backoff_ms(2), 1_000);
        assert_eq!(reconnect_backoff_ms(3), 2_000);
        assert_eq!(reconnect_backoff_ms(4), 4_000);
        assert_eq!(reconnect_backoff_ms(5), 8_000);
        assert_eq!(reconnect_backoff_ms(9), 8_000);
    }

    #[test]
    fn auth_errors_are_non_retryable() {
        assert!(is_non_retryable_error(
            "soniox connect: HTTP 401 Unauthorized"
        ));
        assert!(is_non_retryable_error("invalid api key"));
        assert!(!is_non_retryable_error("soniox recv: connection reset"));
    }

    #[test]
    fn frame_encoding_passes_through_16k() {
        let samples = [0i16, 256, -256, 32767, -32768];
        let bytes = encode_frame_bytes(&samples, 16_000);
        assert_eq!(bytes.len(), samples.len() * 2);
        assert_eq!(&bytes[0..2], &0i16.to_le_bytes());
        assert_eq!(&bytes[6..8], &32767i16.to_le_bytes());
    }
}
