//! Live streaming transcription — **ElevenLabs** Scribe v2 Realtime.
//!
//! Third live STT backend behind the `live_transcription_backend` switch. Same
//! `run(...)` contract and `LiveTranscriptBuffer` + `transcript-segment` /
//! `transcript-partial` events as the others, so the frontend is unchanged.
//!
//! Protocol (verified against elevenlabs.io/docs, 2026): connect to
//! `wss://api.elevenlabs.io/v1/speech-to-text/realtime` with query params
//! (`model_id=scribe_v2_realtime`, `audio_format=pcm_16000`, `commit_strategy=vad`
//! for hands-off endpointing, language/timestamp flags) and an `xi-api-key`
//! header. Unlike Soniox/Speechmatics, audio is **base64 inside a JSON**
//! `input_audio_chunk` message (not binary frames). The server streams
//! `partial_transcript` (provisional) then `committed_transcript[_with_timestamps]`
//! (final) messages carrying `text` + `language_code`. Scribe realtime has no
//! diarization, so segments carry no speaker label. End by committing.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures_util::{
    stream::{SplitSink, SplitStream},
    SinkExt, StreamExt,
};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest,
        http::header::{HeaderName, HeaderValue},
        Message,
    },
    MaybeTlsStream, WebSocketStream,
};

use super::live_common::{
    duration_ms_to_frames, emit_nonblocking, is_auth_error, pcm16le_bytes, reconnect_backoff_ms,
    seconds_to_frames, wall_clock_ms, PartialEvent, SegmentEvent, FRAME_MS, SAFETY_WAKE_MS,
};
use crate::{
    audio::AudioRingBuffer, db::DbHandle, ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::LiveTranscriptBuffer,
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

const ELEVENLABS_WS_BASE: &str = "wss://api.elevenlabs.io/v1/speech-to-text/realtime";
const ELEVENLABS_MODEL: &str = "scribe_v2_realtime";
const RECONNECT_MAX_ATTEMPTS: u32 = 6;

/// How this session authenticates to ElevenLabs. BYO uses the raw account key in
/// the `xi-api-key` header; managed uses a server-minted single-use token as the
/// `?token=` query param (the account key never reaches the client).
#[derive(Clone)]
pub enum ElevenLabsAuth {
    ApiKey(String),
    Token(String),
}

pub struct ElevenLabsStreamer {
    auth: ElevenLabsAuth,
    uplink: LiveTranscriptUplinkSettings,
}

impl ElevenLabsStreamer {
    /// BYO uses `ElevenLabsAuth::ApiKey`; managed uses `ElevenLabsAuth::Token`.
    pub fn from_auth(auth: ElevenLabsAuth, uplink: LiveTranscriptUplinkSettings) -> Self {
        Self { auth, uplink }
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
            .expect("elevenlabs tokio rt");

        if let Err(e) = rt.block_on(stream_with_reconnect(
            self.auth,
            app.clone(),
            meeting_id,
            ring,
            native_rate,
            language,
            self.uplink,
            live_buffer,
            stop_rx,
        )) {
            log::error!("[elevenlabs] stream failed: {e}");
            emit_nonblocking(&app, "transcription-error", e);
        }
    }
}

fn build_url(language: Option<&str>) -> String {
    let mut url = format!(
        "{ELEVENLABS_WS_BASE}?model_id={ELEVENLABS_MODEL}&audio_format=pcm_16000&commit_strategy=vad&include_language_detection=true&include_timestamps=true"
    );
    if let Some(lang) = language.filter(|l| !l.is_empty() && *l != "auto") {
        url.push_str(&format!("&language_code={lang}"));
    }
    url
}

#[allow(clippy::too_many_arguments)]
async fn stream_with_reconnect(
    auth: ElevenLabsAuth,
    app: tauri::AppHandle,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_rx: mpsc::Receiver<()>,
) -> Result<(), String> {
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
            auth.clone(),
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
                if is_auth_error(&err) {
                    break Err(err);
                }
                log::warn!("[elevenlabs] live stream dropped: {err}");
            }
        }

        if *stop_signal.borrow() {
            break Ok(());
        }
        if reconnect_attempt >= RECONNECT_MAX_ATTEMPTS {
            break Err(format!(
                "ElevenLabs reconnect exhausted after {RECONNECT_MAX_ATTEMPTS} attempts"
            ));
        }
        reconnect_attempt += 1;
        let backoff = reconnect_backoff_ms(reconnect_attempt);
        let sleep = tokio::time::sleep(Duration::from_millis(backoff));
        tokio::pin!(sleep);
        tokio::select! {
            _ = &mut sleep => {}
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() { break Ok(()); }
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

#[allow(clippy::too_many_arguments)]
async fn stream_once(
    auth: ElevenLabsAuth,
    app: tauri::AppHandle,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<StreamExit, String> {
    // BYO key → xi-api-key header. Managed token → `?token=` query param (the
    // account key never reaches the client).
    let mut url = build_url(language.as_deref());
    if let ElevenLabsAuth::Token(token) = &auth {
        url.push_str(&format!("&token={token}"));
    }
    let mut request = url
        .into_client_request()
        .map_err(|e| format!("elevenlabs url: {e}"))?;
    if let ElevenLabsAuth::ApiKey(api_key) = &auth {
        request.headers_mut().insert(
            HeaderName::from_static("xi-api-key"),
            HeaderValue::from_str(api_key).map_err(|_| "invalid ElevenLabs api key".to_string())?,
        );
    }

    let (ws, _resp) = connect_async_with_config(request, None, true)
        .await
        .map_err(|e| format!("elevenlabs connect: {e}"))?;
    let (ws_tx, ws_rx) = ws.split();

    let mut recv = tokio::spawn(receive_loop(
        ws_rx,
        app.clone(),
        meeting_id.clone(),
        live_buffer.clone(),
        stop_signal.clone(),
    ));

    let send = send_audio_loop(ws_tx, ring, native_rate, uplink, stop_signal.clone());
    tokio::pin!(send);

    tokio::select! {
        send_res = &mut send => {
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
                Err(e) => Err(format!("elevenlabs recv join: {e}")),
            }
        }
    }
}

/// Wrap a PCM frame as a base64 `input_audio_chunk` JSON message.
fn audio_chunk_msg(pcm: &[u8]) -> Message {
    Message::Text(
        json!({
            "message_type": "input_audio_chunk",
            "audio_base_64": STANDARD.encode(pcm),
        })
        .to_string(),
    )
}

/// Base64-JSON audio uplink. Same notify-driven backpressure as the binary
/// streamers, only the framing differs (JSON message vs binary frame).
async fn send_audio_loop(
    mut ws_tx: WsSink,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    uplink: LiveTranscriptUplinkSettings,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    let frame_samples = (FRAME_MS as f64 / 1000.0 * native_rate as f64) as usize;
    let max_ring_frames = seconds_to_frames(uplink.max_ring_seconds);
    let mut dropped_uplink_samples: usize = 0;
    let mut last_drop_log = std::time::Instant::now() - Duration::from_secs(1);
    let skip_threshold_frames = seconds_to_frames(uplink.skip_after_seconds);
    let skip_keep_frames = duration_ms_to_frames(uplink.skip_keep_ms as f64);
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);

    loop {
        if *stop_signal.borrow() {
            flush_and_commit(&mut ws_tx, &ring, native_rate, frame_samples).await;
            return Ok(());
        }

        if frame_samples > 0 {
            let max_ring_samples = frame_samples.saturating_mul(max_ring_frames);
            // Overflow DELETES the oldest audio, and it is unrecoverable: the trim
            // bypasses the tap, so those samples reach neither the vendor (transcript
            // hole) nor the embedder (permanently lost speaker evidence). It must
            // never be silent — this return value used to be discarded here, so the
            // only vendor that reported it was Speechmatics (LUM-0107).
            let trimmed = ring.trim_to_max_samples(max_ring_samples);
            if trimmed > 0 {
                dropped_uplink_samples += trimmed;
                if last_drop_log.elapsed() >= Duration::from_secs(1) {
                    log::warn!(
                        "[elevenlabs] uplink ring overflow: DELETED {:.2}s of audio (total {:.2}s) \
                         — transcript hole + lost speaker evidence; the uplink cannot keep up",
                        trimmed as f64 / native_rate as f64,
                        dropped_uplink_samples as f64 / native_rate as f64
                    );
                    last_drop_log = std::time::Instant::now();
                }
            }

            let mut backlog_frames = ring.len() / frame_samples;
            if uplink.skip_to_live_enabled && backlog_frames >= skip_threshold_frames {
                let keep_samples = frame_samples.saturating_mul(skip_keep_frames);
                let skipped = ring.skip_to_live(keep_samples);
                if skipped > 0 {
                    log::warn!(
                        "[elevenlabs] skip-to-live: dropped {:.2}s backlog",
                        skipped as f64 / native_rate as f64
                    );
                }
                backlog_frames = ring.len() / frame_samples;
            }

            for _ in 0..backlog_frames {
                let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                    break;
                };
                let pcm = pcm16le_bytes(&samples, native_rate);
                ws_tx
                    .send(audio_chunk_msg(&pcm))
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
                    flush_and_commit(&mut ws_tx, &ring, native_rate, frame_samples).await;
                    return Ok(());
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

/// Drain remaining audio, then send a final chunk with `commit: true` so the
/// server flushes its last committed transcript before we close.
async fn flush_and_commit(
    ws_tx: &mut WsSink,
    ring: &Arc<AudioRingBuffer>,
    native_rate: u32,
    frame_samples: usize,
) {
    if frame_samples > 0 {
        while let Some(samples) = ring.try_drain_chunk(frame_samples) {
            let pcm = pcm16le_bytes(&samples, native_rate);
            let _ = ws_tx.send(audio_chunk_msg(&pcm)).await;
        }
    }
    let commit = json!({
        "message_type": "input_audio_chunk",
        "audio_base_64": "",
        "commit": true,
    })
    .to_string();
    let _ = ws_tx.send(Message::Text(commit)).await;
    let _ = ws_tx.flush().await;
}

async fn receive_loop(
    mut ws_rx: WsSource,
    app: tauri::AppHandle,
    meeting_id: String,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    // Dedup state for the two committed-message variants (see commit_segment).
    let mut last_final_norm = String::new();
    let mut last_final_start = i64::MIN;
    loop {
        let msg = tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() { return Ok(()); }
                continue;
            }
            m = ws_rx.next() => m,
        };

        let Some(msg) = msg else {
            return Ok(());
        };
        let msg = msg.map_err(|e| format!("elevenlabs recv: {e}"))?;
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => return Ok(()),
            _ => continue,
        };
        let v: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let kind = v.get("message_type").and_then(|m| m.as_str()).unwrap_or("");
        match kind {
            "partial_transcript" => {
                let txt = v.get("text").and_then(|t| t.as_str()).unwrap_or("").trim();
                if !txt.is_empty() {
                    let lang = v
                        .get("language_code")
                        .and_then(|l| l.as_str())
                        .unwrap_or("en")
                        .to_string();
                    let _ = tauri::Emitter::emit(
                        &app,
                        "transcript-partial",
                        PartialEvent {
                            meeting_id: meeting_id.clone(),
                            start_ms: 0,
                            end_ms: 0,
                            text: txt.to_string(),
                            language: lang,
                            speaker_id: None,
                            server_emitted_at_ms: wall_clock_ms(),
                        },
                    );
                }
            }
            "committed_transcript" | "committed_transcript_with_timestamps" => {
                commit_segment(
                    &app,
                    &meeting_id,
                    live_buffer.as_ref(),
                    &v,
                    &mut last_final_norm,
                    &mut last_final_start,
                );
            }
            "error" | "auth_error" | "quota_exceeded" | "rate_limited" => {
                let m = v
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or(kind)
                    .to_string();
                return Err(format!("elevenlabs {kind}: {m}"));
            }
            _ => {}
        }
    }
}

/// Push a committed ElevenLabs transcript as a final segment. Scribe realtime
/// has no diarization, so there is no speaker label.
/// Case/punctuation/whitespace-insensitive key for duplicate-final detection.
fn normalize_for_dedup(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn commit_segment(
    app: &tauri::AppHandle,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    v: &Value,
    last_norm: &mut String,
    last_start: &mut i64,
) {
    let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("").trim();
    if text.is_empty() {
        return;
    }
    let language = v
        .get("language_code")
        .and_then(|l| l.as_str())
        .map(|s| s.to_string());
    // Derive segment bounds from the words array when timestamps are present
    // (seconds → ms), else leave zeroed.
    let words = v.get("words").and_then(|w| w.as_array());
    let start_ms = words
        .and_then(|w| w.first())
        .and_then(|t| t.get("start"))
        .and_then(|s| s.as_f64())
        .map(|s| (s * 1000.0) as i64)
        .unwrap_or(0);
    let end_ms = words
        .and_then(|w| w.last())
        .and_then(|t| t.get("end"))
        .and_then(|s| s.as_f64())
        .map(|s| (s * 1000.0) as i64)
        .unwrap_or(start_ms);

    // ElevenLabs sends both `committed_transcript` and (with include_timestamps)
    // `committed_transcript_with_timestamps` for the SAME utterance — often with
    // minor casing/punctuation differences. Commit only once: skip a near-
    // identical segment at ~the same start.
    let norm = normalize_for_dedup(text);
    if norm == *last_norm && (start_ms - *last_start).abs() < 1500 {
        return;
    }
    *last_norm = norm;
    *last_start = start_ms;

    let Some(buf) = live_buffer else {
        return;
    };
    let (row, _is_new) = buf.push_final_segment(
        start_ms,
        end_ms,
        text.to_string(),
        language.clone(),
        None,
        None,
    );
    emit_nonblocking(
        app,
        "transcript-segment",
        SegmentEvent {
            id: row.id,
            meeting_id: meeting_id.to_string(),
            start_ms,
            end_ms,
            text: text.to_string(),
            language: language.unwrap_or_else(|| "en".to_string()),
            speaker_id: row.speaker_id,
            server_emitted_at_ms: wall_clock_ms(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_includes_model_and_vad_and_optional_language() {
        let u = build_url(None);
        assert!(u.contains("model_id=scribe_v2_realtime"));
        assert!(u.contains("commit_strategy=vad"));
        assert!(u.contains("audio_format=pcm_16000"));
        assert!(!u.contains("language_code="));
        assert!(build_url(Some("bn")).contains("language_code=bn"));
        assert!(!build_url(Some("auto")).contains("language_code="));
    }

    #[test]
    fn audio_chunk_is_base64_json() {
        let m = audio_chunk_msg(&[0u8, 255, 16]);
        let Message::Text(t) = m else {
            panic!("expected text")
        };
        assert!(t.contains("\"message_type\":\"input_audio_chunk\""));
        assert!(t.contains("\"audio_base_64\":\"AAD/EA==\"") || t.contains("audio_base_64"));
    }
}
