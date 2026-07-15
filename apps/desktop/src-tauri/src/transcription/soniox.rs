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
use serde_json::{json, Value};
use tauri::Emitter;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_with_config, tungstenite::Message, MaybeTlsStream, WebSocketStream,
};

use super::live_common::{
    duration_ms_to_frames, emit_nonblocking, pcm16le_bytes, reconnect_backoff_ms,
    seconds_to_frames, wall_clock_ms, PartialEvent, SegmentEvent, FRAME_MS, SAFETY_WAKE_MS,
};
use crate::{
    audio::AudioRingBuffer, db::DbHandle, ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::LiveTranscriptBuffer,
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

const SONIOX_WS_URL: &str = "wss://stt-rt.soniox.com/transcribe-websocket";
const SONIOX_MODEL: &str = "stt-rt-v5";
const RECONNECT_MAX_ATTEMPTS: u32 = 6;
/// The endpoint-detection sentinel Soniox emits to close a segment.
const ENDPOINT_TOKEN: &str = "<end>";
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

fn soniox_meeting_config(api_key: &str) -> Value {
    json!({
        "api_key": api_key,
        "model": SONIOX_MODEL,
        "audio_format": "pcm_s16le",
        "sample_rate": 16000,
        "num_channels": 1,
        "enable_speaker_diarization": true,
        "enable_language_identification": true,
        // Endpoint detection is intended for voice-agent response latency.
        // Soniox documents that early finalization reduces diarization quality;
        // live partials keep meeting captions responsive without that tradeoff.
        "enable_endpoint_detection": false,
    })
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
    let mut config = soniox_meeting_config(&api_key);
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
                        .send(Message::Binary(pcm16le_bytes(&samples, native_rate)))
                        .await;
                }
            }
            let _ = ws_tx.send(Message::Text(String::new())).await;
            let _ = ws_tx.flush().await;
            return Ok(());
        }

        if frame_samples > 0 {
            let max_ring_samples = frame_samples.saturating_mul(max_ring_frames);
            let trimmed = ring.trim_to_max_samples(max_ring_samples);
            if trimmed > 0 {
                // Dropped audio is unrecoverable (Soniox clocks by audio
                // position) — losing it silently hid real uplink stalls.
                log::warn!(
                    "[soniox] uplink ring dropped {:.2}s of audio (cap {:.1}s) — uplink cannot keep up",
                    trimmed as f64 / native_rate as f64,
                    uplink.max_ring_seconds
                );
            }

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
                    if frame_samples > 0 {
                        while let Some(samples) = ring.try_drain_chunk(frame_samples) {
                            let _ = ws_tx
                                .send(Message::Binary(pcm16le_bytes(&samples, native_rate)))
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

/// A speaker boundary inside an unlabeled run is only trusted at a silence gap
/// of at least this size; without one, the whole unlabeled tail is treated as
/// the NEW speaker's leading words (Soniox diarization labels lag token
/// emission at turn starts — the first words of a turn arrive label-less).
const BOUNDARY_SPLIT_GAP_MS: i64 = 400;
/// Bound the unlabeled tail so a label drought cannot defer flushing forever.
const MAX_PENDING_UNLABELED_MS: i64 = 3_000;

/// One final Soniox token as consumed by the segment accumulator.
#[derive(Clone, Debug)]
struct FinalToken {
    text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    speaker: Option<String>,
    language: Option<String>,
}

/// In-flight segment accumulated from Soniox final tokens until an endpoint
/// (`<end>`), a speaker change, or a long-enough already-final run closes it.
///
/// Speaker-boundary correctness (LUM-0101 owner report — words bleeding across
/// speaker lines): the old accumulator cut a segment only when two consecutive
/// final tokens BOTH carried (different) labels; unlabeled boundary tokens were
/// appended to the previous speaker's text and then committed under whichever
/// label arrived last. Now unlabeled tokens buffer in a pending tail once a
/// speaker is known: a same-speaker label absorbs the tail, a different label
/// splits it at its largest silence gap (>= BOUNDARY_SPLIT_GAP_MS) so each
/// side's words stay on their own speaker's row, and with no usable gap the
/// tail follows the NEW label (labels lag token emission at turn starts).
#[derive(Default)]
struct SegmentAccum {
    text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    speaker: Option<String>,
    language: Option<String>,
    pending: Vec<FinalToken>,
}

impl SegmentAccum {
    fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
    /// Duration of the LABELED portion — drives duration-based flushing.
    fn duration_ms(&self) -> i64 {
        match (self.start_ms, self.end_ms) {
            (Some(start), Some(end)) => end.saturating_sub(start).max(0),
            _ => 0,
        }
    }
    /// Clear the committed portion. The pending tail SURVIVES (it belongs to
    /// the next segment after a speaker-change flush) and so does the speaker
    /// (unlabeled continuations keep their attribution context).
    fn reset(&mut self) {
        self.text.clear();
        self.start_ms = None;
        self.end_ms = None;
        self.language = None;
    }

    /// Confirmed-but-unflushed text incl. the buffered tail (for partials).
    fn confirmed_text(&self) -> String {
        let mut out = self.text.clone();
        for p in &self.pending {
            out.push_str(&p.text);
        }
        out
    }

    fn confirmed_start_ms(&self) -> Option<i64> {
        self.start_ms
            .or_else(|| self.pending.first().and_then(|p| p.start_ms))
    }

    fn confirmed_end_ms(&self) -> Option<i64> {
        self.pending.last().and_then(|p| p.end_ms).or(self.end_ms)
    }

    fn append(&mut self, tok: FinalToken) {
        self.text.push_str(&tok.text);
        if self.start_ms.is_none() {
            self.start_ms = tok.start_ms;
        }
        if tok.end_ms.is_some() {
            self.end_ms = tok.end_ms;
        }
        if tok.language.is_some() {
            self.language = tok.language;
        }
    }

    fn absorb_pending(&mut self) {
        for p in std::mem::take(&mut self.pending) {
            self.append(p);
        }
    }

    fn pending_duration_ms(&self) -> i64 {
        match (
            self.pending.first().and_then(|p| p.start_ms),
            self.pending.last().and_then(|p| p.end_ms),
        ) {
            (Some(start), Some(end)) => end.saturating_sub(start).max(0),
            _ => 0,
        }
    }

    /// Split the tail at its largest silence gap (>= BOUNDARY_SPLIT_GAP_MS):
    /// before-gap tokens are absorbed into the current (old-speaker) segment;
    /// the remainder stays pending for the new speaker. No usable gap → the
    /// whole tail stays pending (follows the new label).
    fn split_pending_at_boundary(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let mut best_gap = 0i64;
        let mut best_idx = 0usize;
        let mut prev_end = self.end_ms;
        for (i, p) in self.pending.iter().enumerate() {
            if let (Some(prev), Some(start)) = (prev_end, p.start_ms) {
                let gap = start - prev;
                if gap > best_gap {
                    best_gap = gap;
                    best_idx = i;
                }
            }
            if p.end_ms.is_some() {
                prev_end = p.end_ms;
            }
        }
        if best_gap < BOUNDARY_SPLIT_GAP_MS {
            return;
        }
        let rest = self.pending.split_off(best_idx);
        for p in std::mem::take(&mut self.pending) {
            self.append(p);
        }
        self.pending = rest;
    }

    /// Push one FINAL token. `Some(tok)` means: the previous speaker's segment
    /// is complete — the caller must flush it, then hand `tok` back through
    /// `adopt_new_speaker`.
    fn push_final(&mut self, tok: FinalToken) -> Option<FinalToken> {
        match tok.speaker.as_deref() {
            None => {
                if self.speaker.is_none() {
                    // No attribution context yet — nothing to mis-attribute.
                    self.append(tok);
                } else {
                    self.pending.push(tok);
                    if self.pending_duration_ms() > MAX_PENDING_UNLABELED_MS {
                        self.absorb_pending();
                    }
                }
                None
            }
            Some(sp) => {
                if self.speaker.as_deref().is_some_and(|prev| prev != sp) {
                    // Speaker change: settle which side of the boundary owns
                    // the unlabeled tail, then let the caller flush.
                    self.split_pending_at_boundary();
                    Some(tok)
                } else {
                    self.absorb_pending();
                    self.speaker = tok.speaker.clone();
                    self.append(tok);
                    None
                }
            }
        }
    }

    /// After the caller flushed the previous speaker's segment: adopt the new
    /// speaker, pull in their unlabeled leading words, then the labeled token.
    fn adopt_new_speaker(&mut self, tok: FinalToken) {
        self.speaker = tok.speaker.clone();
        self.absorb_pending();
        self.append(tok);
    }
}

fn should_flush_final_run(seg: &SegmentAccum, saw_final_token: bool) -> bool {
    saw_final_token && seg.duration_ms() >= MAX_FINAL_RUN_MS_BEFORE_FLUSH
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

                if is_final {
                    saw_final_token = true;
                    // The accumulator owns segment cutting: it buffers
                    // unlabeled boundary tokens and closes the previous
                    // speaker's segment when a label flip proves a turn
                    // change, so neither side's words leak across the cut.
                    let final_tok = FinalToken {
                        text: tok_text.to_string(),
                        start_ms: tok.get("start_ms").and_then(|m| m.as_i64()),
                        end_ms: tok.get("end_ms").and_then(|m| m.as_i64()),
                        speaker,
                        language: tok
                            .get("language")
                            .and_then(|l| l.as_str())
                            .map(str::to_string),
                    };
                    if let Some(deferred) = seg.push_final(final_tok) {
                        flush_labeled_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
                        seg.adopt_new_speaker(deferred);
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
            // Cadence flush: commit only the LABELED run. The pending tail may
            // be the next speaker's unlabeled leading words — absorbing it here
            // would reintroduce the boundary bleed at flush moments.
            flush_labeled_segment(&app, &meeting_id, live_buffer.as_ref(), &mut seg);
        }

        // Emit a live partial = confirmed-but-unflushed text + provisional tail.
        let partial_text = format!("{}{}", seg.confirmed_text(), partial_tail);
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
    let start_ms = seg
        .confirmed_start_ms()
        .or(provisional_start_ms)
        .unwrap_or(0);
    let end_ms = provisional_end_ms
        .or(seg.confirmed_end_ms())
        .unwrap_or(start_ms);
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

/// Terminal flush (endpoint / duration / finished / teardown): the unlabeled
/// tail has nowhere better to go, so absorb it, then commit.
fn flush_segment(
    app: &tauri::AppHandle,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    seg: &mut SegmentAccum,
) {
    seg.absorb_pending();
    flush_labeled_segment(app, meeting_id, live_buffer, seg);
}

/// Commit ONLY the labeled portion — the pending tail survives for the next
/// segment (used at a speaker-change cut).
fn flush_labeled_segment(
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
    fn meeting_config_preserves_context_for_diarization() {
        let config = soniox_meeting_config("secret");
        assert_eq!(config["enable_endpoint_detection"], false);
        assert!(config.get("endpoint_latency_adjustment_level").is_none());
        assert!(config.get("endpoint_sensitivity").is_none());
        assert!(config.get("max_endpoint_delay_ms").is_none());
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
    fn final_runs_flush_before_endpoint_once_embed_length() {
        let mut seg = SegmentAccum {
            text: "hello world".into(),
            start_ms: Some(1_000),
            end_ms: Some(2_199),
            speaker: Some("1".into()),
            language: Some("en".into()),
            pending: Vec::new(),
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
            pending: Vec::new(),
        };
        assert_eq!(
            partial_timing(&seg, Some(45_120), Some(46_040)),
            (40_000, 46_040)
        );
    }

    fn tok(text: &str, start_ms: i64, end_ms: i64, speaker: Option<&str>) -> FinalToken {
        FinalToken {
            text: text.to_string(),
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
            speaker: speaker.map(str::to_string),
            language: None,
        }
    }

    /// Simulates the receive-loop contract around push_final: on a deferred
    /// token, commit the labeled portion and adopt the new speaker.
    fn drive(seg: &mut SegmentAccum, t: FinalToken) -> Option<(String, Option<String>)> {
        seg.push_final(t).map(|deferred| {
            let committed = (seg.text.trim().to_string(), seg.speaker.clone());
            seg.reset();
            seg.adopt_new_speaker(deferred);
            committed
        })
    }

    #[test]
    fn unlabeled_boundary_words_follow_the_new_speaker_label() {
        let mut seg = SegmentAccum::default();
        assert!(drive(&mut seg, tok("Thanks everyone.", 0, 900, Some("1"))).is_none());
        // New turn starts — Soniox has not labeled the first words yet.
        assert!(drive(&mut seg, tok(" Well", 950, 1_150, None)).is_none());
        assert!(drive(&mut seg, tok(" actually", 1_150, 1_500, None)).is_none());
        // Label arrives late, on the third word of the new turn.
        let committed = drive(&mut seg, tok(" I disagree", 1_500, 2_100, Some("2")));
        assert_eq!(
            committed,
            Some(("Thanks everyone.".to_string(), Some("1".to_string())))
        );
        assert_eq!(seg.confirmed_text().trim(), "Well actually I disagree");
        assert_eq!(seg.speaker.as_deref(), Some("2"));
        assert_eq!(seg.confirmed_start_ms(), Some(950));
    }

    #[test]
    fn unlabeled_tail_splits_at_a_silence_gap() {
        let mut seg = SegmentAccum::default();
        drive(&mut seg, tok("So that is the plan", 0, 1_000, Some("1")));
        // Old speaker trails off (contiguous), then 600ms silence, then new speaker.
        drive(&mut seg, tok(" okay.", 1_050, 1_400, None));
        drive(&mut seg, tok(" Right,", 2_000, 2_300, None));
        let committed = drive(&mut seg, tok(" my turn", 2_300, 2_900, Some("2")));
        assert_eq!(
            committed,
            Some((
                "So that is the plan okay.".to_string(),
                Some("1".to_string())
            ))
        );
        assert_eq!(seg.confirmed_text().trim(), "Right, my turn");
        assert_eq!(seg.speaker.as_deref(), Some("2"));
    }

    #[test]
    fn same_speaker_label_absorbs_the_unlabeled_tail() {
        let mut seg = SegmentAccum::default();
        drive(&mut seg, tok("One", 0, 300, Some("1")));
        drive(&mut seg, tok(" two", 300, 600, None));
        assert!(drive(&mut seg, tok(" three", 600, 900, Some("1"))).is_none());
        assert_eq!(seg.text, "One two three");
        assert!(seg.pending.is_empty());
    }

    #[test]
    fn terminal_flush_absorbs_the_tail_into_the_current_speaker() {
        let mut seg = SegmentAccum::default();
        drive(&mut seg, tok("Hello", 0, 400, Some("1")));
        drive(&mut seg, tok(" world", 400, 800, None));
        seg.absorb_pending();
        assert_eq!(seg.text, "Hello world");
        assert_eq!(seg.speaker.as_deref(), Some("1"));
    }

    #[test]
    fn pending_tail_is_bounded_by_a_label_drought() {
        let mut seg = SegmentAccum::default();
        drive(&mut seg, tok("Start", 0, 500, Some("1")));
        drive(&mut seg, tok(" a", 500, 2_000, None));
        drive(
            &mut seg,
            tok(" very long unlabeled run", 2_000, 4_000, None),
        );
        // Tail exceeded 3s → absorbed into the labeled segment (bounded staleness).
        assert!(seg.pending.is_empty());
        assert_eq!(seg.end_ms, Some(4_000));
        assert_eq!(seg.confirmed_text(), "Start a very long unlabeled run");
    }

    #[test]
    fn label_less_streams_accumulate_directly() {
        let mut seg = SegmentAccum::default();
        drive(&mut seg, tok("No", 0, 200, None));
        drive(&mut seg, tok(" labels", 200, 500, None));
        assert_eq!(seg.text, "No labels");
        assert!(seg.pending.is_empty());
        assert!(seg.speaker.is_none());
    }
}
