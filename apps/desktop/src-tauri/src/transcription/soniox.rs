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
//! segment. At recording Stop, Lumen sends one manual-finalize request and
//! drains through the server's `<fin>` acknowledgement before closing.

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
use serde_json::{json, Value};
use tauri::Emitter;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_with_config, tungstenite::Message, MaybeTlsStream, WebSocketStream,
};

use super::live_common::{
    emit_nonblocking, pcm16le_bytes, reconnect_backoff_ms, wall_clock_ms, PartialEvent,
    SegmentEvent, SAFETY_WAKE_MS,
};
use crate::{
    audio::AudioRingBuffer,
    cloud::types::{LiveCredentialRenewal, SonioxEndpointing},
    db::DbHandle,
    ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::LiveTranscriptBuffer,
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

const SONIOX_WS_URL: &str = "wss://stt-rt.soniox.com/transcribe-websocket";
const SONIOX_MODEL: &str = "stt-rt-v5";
const RECONNECT_MAX_ATTEMPTS: u32 = 6;
/// The endpoint-detection sentinel Soniox emits to close a segment.
const ENDPOINT_TOKEN: &str = "<end>";
/// Acknowledges that every token before a stop-time manual-finalize request is
/// immutable. This is Lumen's terminal drain barrier because this account did
/// not return `finished:true` after either documented empty-frame EOS variant.
const FINALIZE_TOKEN: &str = "<fin>";
/// Soniox's first-party examples pace 100–120 ms chunks. Coalescing the
/// capture frames also reduced completion variance in the credentialed probe.
const SONIOX_UPLINK_BATCH_MS: u64 = 100;
/// The measured stop-time `<fin>` has ranged from sub-second to about 11 s.
/// Keep this bounded so stopping a meeting can never reproduce a 44 s hang.
const FINAL_DRAIN_MS: u64 = 15_000;
/// Soniox can stream many already-final tokens before it emits an endpoint
/// sentinel. Waiting for the endpoint means live captions and speaker jobs lag
/// for the whole utterance. Flush finalized runs once they are long enough to
/// carry an acoustic embedding; endpoint/finished still flushes any tail.
const MAX_FINAL_RUN_MS_BEFORE_FLUSH: i64 = 1_200;

// ---------------------------------------------------------------------------
// Streamer
// ---------------------------------------------------------------------------

pub struct SonioxStreamer {
    api_key: String,
    managed_wss_url: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    endpointing: Option<SonioxEndpointing>,
    renewal: LiveCredentialRenewal,
}

impl SonioxStreamer {
    pub fn new(
        api_key: String,
        managed_wss_url: Option<String>,
        uplink: LiveTranscriptUplinkSettings,
        endpointing: Option<SonioxEndpointing>,
        renewal: LiveCredentialRenewal,
    ) -> Self {
        Self {
            api_key,
            managed_wss_url,
            uplink,
            endpointing,
            renewal,
        }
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
            self.managed_wss_url,
            self.renewal,
            app.clone(),
            meeting_id,
            ring,
            native_rate,
            language,
            self.uplink,
            self.endpointing,
            live_buffer,
            stop_rx,
        )) {
            log::error!("[soniox] stream failed: {e}");
            emit_nonblocking(&app, "transcription-error", e);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn stream_with_reconnect<R: tauri::Runtime>(
    mut api_key: String,
    mut managed_wss_url: Option<String>,
    renewal: LiveCredentialRenewal,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    endpointing: Option<SonioxEndpointing>,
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
    let result = 'stream: loop {
        if *stop_signal.borrow() {
            break Ok(());
        }
        match stream_once(
            api_key.clone(),
            managed_wss_url.clone(),
            app.clone(),
            meeting_id.clone(),
            ring.clone(),
            native_rate,
            language.clone(),
            uplink,
            endpointing.clone(),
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

        // LUM-0121: the managed direct credential is SINGLE-USE — a reconnect
        // must carry a fresh grant or it can never authenticate. Re-grant
        // failures consume reconnect attempts and back off like connection
        // failures (during a network blip the API is likely unreachable too).
        if matches!(renewal, LiveCredentialRenewal::Managed { .. }) {
            loop {
                if *stop_signal.borrow() {
                    break 'stream Ok(());
                }
                let renewal_for_mint = renewal.clone();
                let minted = tokio::task::spawn_blocking(move || {
                    crate::cloud::types::fresh_direct_credential(
                        &renewal_for_mint,
                        "soniox",
                        &|meeting_id| crate::cloud::api_client::mint_session_token(meeting_id),
                    )
                })
                .await
                .map_err(|e| format!("re-grant task: {e}"))
                .and_then(|inner| inner);
                match minted {
                    Ok(Some(fresh)) => {
                        api_key = fresh.token;
                        managed_wss_url = Some(fresh.wss_url);
                        break;
                    }
                    Ok(None) => break,
                    Err(e) => {
                        log::warn!(
                            "[soniox] managed re-grant failed (attempt {reconnect_attempt}): {e}"
                        );
                        if reconnect_attempt >= RECONNECT_MAX_ATTEMPTS {
                            break 'stream Err(format!(
                            "Soniox reconnect exhausted after {RECONNECT_MAX_ATTEMPTS} attempts (managed re-grant failing: {e})"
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
                                    break 'stream Ok(());
                                }
                            }
                        }
                    }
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

fn soniox_meeting_config(api_key: &str, endpointing: Option<&SonioxEndpointing>) -> Value {
    let enabled = endpointing.is_some_and(|settings| settings.enabled);
    let mut config = json!({
        "api_key": api_key,
        "model": SONIOX_MODEL,
        "audio_format": "pcm_s16le",
        "sample_rate": 16000,
        "num_channels": 1,
        "enable_speaker_diarization": true,
        "enable_language_identification": true,
        "enable_endpoint_detection": enabled,
    });
    if let Some(settings) = endpointing.filter(|settings| settings.enabled) {
        config["endpoint_latency_adjustment_level"] = json!(settings.latency_adjustment_level);
        config["endpoint_sensitivity"] = json!(settings.sensitivity);
        config["max_endpoint_delay_ms"] = json!(settings.max_delay_ms);
    }
    config
}

fn samples_for_duration_ms(ms: f64, native_rate: u32) -> usize {
    (ms.max(0.0) / 1_000.0 * native_rate as f64).round() as usize
}

fn uplink_frame_samples(native_rate: u32) -> usize {
    samples_for_duration_ms(SONIOX_UPLINK_BATCH_MS as f64, native_rate)
}

fn finalize_control_text() -> String {
    json!({ "type": "finalize" }).to_string()
}

#[allow(clippy::too_many_arguments)]
async fn stream_once<R: tauri::Runtime>(
    api_key: String,
    managed_wss_url: Option<String>,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    endpointing: Option<SonioxEndpointing>,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<StreamExit, String> {
    let endpoint = managed_wss_url.as_deref().unwrap_or(SONIOX_WS_URL);
    let (ws, _resp) = connect_async_with_config(endpoint, None, true)
        .await
        .map_err(|e| format!("soniox connect: {e}"))?;
    let (mut ws_tx, ws_rx) = ws.split();

    // First frame: the JSON config. Raw PCM needs sample_rate + num_channels.
    let mut config = soniox_meeting_config(&api_key, endpointing.as_ref());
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
            // At Stop, retain the receiver until Soniox acknowledges the
            // explicit finalization barrier or the bounded drain expires.
            let _ =
                tokio::time::timeout(Duration::from_millis(FINAL_DRAIN_MS + 250), &mut recv).await;
            if !recv.is_finished() {
                recv.abort();
            }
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
    let frame_samples = uplink_frame_samples(native_rate);
    let max_ring_samples = samples_for_duration_ms(uplink.max_ring_seconds * 1_000.0, native_rate);
    let skip_threshold_samples =
        samples_for_duration_ms(uplink.skip_after_seconds * 1_000.0, native_rate);
    let skip_keep_samples = samples_for_duration_ms(uplink.skip_keep_ms as f64, native_rate);
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);

    loop {
        if *stop_signal.borrow() {
            flush_and_finalize(&mut ws_tx, &ring, native_rate, frame_samples).await;
            return Ok(());
        }

        if frame_samples > 0 {
            let mut queued_samples = ring.len();
            if uplink.skip_to_live_enabled
                && queued_samples >= skip_threshold_samples.min(max_ring_samples)
            {
                let skipped = ring.skip_to_live(skip_keep_samples);
                if skipped > 0 {
                    log::warn!(
                        "[soniox] explicit skip-to-live: dropped {:.2}s backlog",
                        skipped as f64 / native_rate as f64
                    );
                }
                queued_samples = ring.len();
            } else if !uplink.skip_to_live_enabled && queued_samples > max_ring_samples {
                log::warn!(
                    "[soniox] lossless uplink backlog: {:.2}s retained; skip-to-live is disabled",
                    queued_samples as f64 / native_rate as f64
                );
            }

            let backlog_frames = queued_samples / frame_samples;
            for _ in 0..backlog_frames {
                let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                    break;
                };
                ws_tx
                    .send(Message::Binary(pcm16le_bytes(&samples, native_rate)))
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
                    flush_and_finalize(&mut ws_tx, &ring, native_rate, frame_samples).await;
                    return Ok(());
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

/// Drain every captured sample, then request one terminal finalization. The
/// `<fin>` acknowledgement is consumed by `receive_loop`; no periodic
/// finalization is used because Soniox documents its diarization trade-off.
async fn flush_and_finalize(
    ws_tx: &mut WsSink,
    ring: &Arc<AudioRingBuffer>,
    native_rate: u32,
    frame_samples: usize,
) {
    if frame_samples > 0 {
        while let Some(samples) = ring.try_drain_chunk(frame_samples) {
            let _ = ws_tx
                .send(Message::Binary(pcm16le_bytes(&samples, native_rate)))
                .await;
        }
    }
    let tail = ring.drain_all();
    if !tail.is_empty() {
        let _ = ws_tx
            .send(Message::Binary(pcm16le_bytes(&tail, native_rate)))
            .await;
    }
    let _ = ws_tx.send(Message::Text(finalize_control_text())).await;
    let _ = ws_tx.flush().await;
}

/// In-flight segment accumulated from Soniox final tokens until an endpoint
/// (`<end>`), a speaker change, or a long-enough already-final run closes it.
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
    fn duration_ms(&self) -> i64 {
        match (self.start_ms, self.end_ms) {
            (Some(start), Some(end)) => end.saturating_sub(start).max(0),
            _ => 0,
        }
    }
    fn reset(&mut self) {
        *self = SegmentAccum::default();
    }
}

fn should_flush_final_run(seg: &SegmentAccum, saw_final_token: bool) -> bool {
    saw_final_token && seg.duration_ms() >= MAX_FINAL_RUN_MS_BEFORE_FLUSH
}

async fn receive_loop<R: tauri::Runtime>(
    mut ws_rx: WsSource,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    let mut seg = SegmentAccum::default();
    let mut drain_deadline = None;

    loop {
        let msg = if let Some(deadline) = drain_deadline {
            tokio::select! {
                biased;
                m = ws_rx.next() => m,
                _ = tokio::time::sleep_until(deadline) => {
                    log::warn!("[soniox] stop-time finalization drain expired");
                    flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
                    return Ok(());
                }
            }
        } else {
            tokio::select! {
                biased;
                changed = stop_signal.changed() => {
                    if changed.is_err() || *stop_signal.borrow() {
                        drain_deadline =
                            Some(tokio::time::Instant::now() + Duration::from_millis(FINAL_DRAIN_MS));
                    }
                    continue;
                }
                m = ws_rx.next() => m,
            }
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
        let mut partial_tail_start_ms = None;
        let mut partial_tail_end_ms = None;
        let mut partial_tail_speaker = None;
        let mut saw_final_token = false;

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
                if tok_text == FINALIZE_TOKEN {
                    flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
                    if drain_deadline.is_some() {
                        return Ok(());
                    }
                    continue;
                }

                if is_final {
                    saw_final_token = true;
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
                    if partial_tail_start_ms.is_none() {
                        partial_tail_start_ms = tok.get("start_ms").and_then(|m| m.as_i64());
                    }
                    if let Some(end) = tok.get("end_ms").and_then(|m| m.as_i64()) {
                        partial_tail_end_ms = Some(end);
                    }
                    if speaker.is_some() {
                        partial_tail_speaker = speaker;
                    }
                }
            }
        }

        if should_flush_final_run(&seg, saw_final_token) {
            flush_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
        }

        // Emit a live partial = confirmed-but-unflushed text + provisional tail.
        let partial_text = format!("{}{}", seg.text, partial_tail);
        if !partial_text.trim().is_empty() {
            let (start_ms, end_ms) =
                partial_timing(&seg, partial_tail_start_ms, partial_tail_end_ms);
            let partial_speaker = seg.speaker.as_deref().or(partial_tail_speaker.as_deref());
            let speaker_id =
                resolve_partial_speaker(live_buffer.as_ref(), partial_speaker, start_ms, end_ms);
            let _ = app.emit(
                "transcript-partial",
                PartialEvent {
                    meeting_id: meeting_id.clone(),
                    start_ms,
                    end_ms,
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

fn partial_timing(
    seg: &SegmentAccum,
    provisional_start_ms: Option<i64>,
    provisional_end_ms: Option<i64>,
) -> (i64, i64) {
    let start_ms = seg.start_ms.or(provisional_start_ms).unwrap_or(0);
    let end_ms = provisional_end_ms.or(seg.end_ms).unwrap_or(start_ms);
    (start_ms, end_ms)
}

fn resolve_partial_speaker(
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    label: Option<&str>,
    start_ms: i64,
    end_ms: i64,
) -> Option<String> {
    let buf = live_buffer?;
    if buf.local_first() {
        return buf.local_speaker_at(start_ms, end_ms);
    }
    label.and_then(|label| buf.observe_partial_label(label).map(|r| r.cluster_id))
}

/// Commit the accumulated segment to the live buffer + emit `transcript-segment`.
fn flush_segment<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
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
    fn meeting_config_preserves_context_for_diarization() {
        let config = soniox_meeting_config("secret", None);
        assert_eq!(config["enable_endpoint_detection"], false);
        assert!(config.get("endpoint_latency_adjustment_level").is_none());
        assert!(config.get("endpoint_sensitivity").is_none());
        assert!(config.get("max_endpoint_delay_ms").is_none());
    }

    #[test]
    fn meeting_config_applies_the_managed_endpoint_latency_policy() {
        let config = soniox_meeting_config(
            "secret",
            Some(&crate::cloud::types::SonioxEndpointing {
                enabled: true,
                latency_adjustment_level: 2,
                sensitivity: 0.3,
                max_delay_ms: 1_500,
            }),
        );
        assert_eq!(config["enable_endpoint_detection"], true);
        assert_eq!(config["endpoint_latency_adjustment_level"], 2);
        assert_eq!(config["endpoint_sensitivity"], 0.3);
        assert_eq!(config["max_endpoint_delay_ms"], 1_500);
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
    fn direct_uplink_coalesces_capture_into_recommended_100ms_batches() {
        assert_eq!(uplink_frame_samples(16_000), 1_600);
        assert_eq!(uplink_frame_samples(48_000), 4_800);
    }

    #[test]
    fn stop_control_uses_the_documented_manual_finalize_barrier() {
        assert_eq!(finalize_control_text(), r#"{"type":"finalize"}"#);
        assert_eq!(FINALIZE_TOKEN, "<fin>");
    }

    #[test]
    fn final_runs_flush_before_endpoint_once_embed_length() {
        let mut seg = SegmentAccum {
            text: "hello world".into(),
            start_ms: Some(1_000),
            end_ms: Some(2_199),
            speaker: Some("1".into()),
            language: Some("en".into()),
        };
        assert!(
            !should_flush_final_run(&seg, true),
            "just under the acoustic turn minimum stays buffered"
        );
        seg.end_ms = Some(2_200);
        assert!(
            should_flush_final_run(&seg, true),
            "finalized text at the acoustic turn minimum flushes without waiting for endpoint"
        );
        assert!(
            !should_flush_final_run(&seg, false),
            "partials alone never force a final flush"
        );
    }

    #[test]
    fn provisional_tail_keeps_live_timing_after_final_flush() {
        let seg = SegmentAccum::default();
        assert_eq!(
            partial_timing(&seg, Some(45_120), Some(46_040)),
            (45_120, 46_040)
        );

        let seg = SegmentAccum {
            text: "confirmed".into(),
            start_ms: Some(40_000),
            end_ms: Some(44_900),
            speaker: Some("1".into()),
            language: Some("en".into()),
        };
        assert_eq!(
            partial_timing(&seg, Some(45_120), Some(46_040)),
            (40_000, 46_040)
        );
    }
}
