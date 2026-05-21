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
    tungstenite::{
        client::IntoClientRequest,
        http::header::{HeaderValue, AUTHORIZATION},
        Message,
    },
    MaybeTlsStream, WebSocketStream,
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

use super::TranscriptSegmentEvent;
use crate::{
    audio::AudioRingBuffer, db::DbHandle, ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::LiveTranscriptBuffer,
};

/// Emit from the Speechmatics worker without blocking that thread on WebView2
/// dispatch. Synchronous `Emitter::emit` can deadlock on Windows when the
/// WebView is waiting on `stop_recording` while this thread still runs ASR
/// teardown that tries to emit.
fn emit_nonblocking(
    app: &tauri::AppHandle,
    event: &'static str,
    payload: impl Serialize + Clone + Send + 'static,
) {
    let app = app.clone();
    let _ = tauri::async_runtime::spawn(async move {
        let _ = app.emit(event, payload);
    });
}

/// Maps **batch** portal region (e.g. `eu1`, `us1`) to the **realtime** hostname.
/// Batch uses `{region}.asr.api.speechmatics.com` but RT uses fixed hosts per Speechmatics docs
/// (`eu.rt`, `us.rt`, …) — *not* `{region}.rt`, so `eu1.rt` fails DNS.
fn realtime_ws_host_for_batch_region(batch_region_slug: &str) -> &'static str {
    match batch_region_slug.trim().to_ascii_lowercase().as_str() {
        // SaaS RT endpoints (see Speechmatics Authentication → Supported endpoints).
        "eu1" | "uk" => "eu.rt.speechmatics.com",
        "us1" | "us2" => "us.rt.speechmatics.com",
        "eu2" => "eu2.rt.speechmatics.com",
        "au1" => "au.rt.speechmatics.com",
        // Unknown slug: default to EU RT (same family as eu1 keys).
        _ => "eu.rt.speechmatics.com",
    }
}

fn realtime_ws_endpoint(region_slug: &str) -> String {
    let trimmed = region_slug.trim();
    let region = if trimmed.is_empty() { "eu1" } else { trimmed };
    let host = realtime_ws_host_for_batch_region(region);
    format!("wss://{}/v2", host)
}
// Audio frame size on the wire — the industry-recommended sweet spot for
// streaming STT over WebSocket (Speechmatics's own example client uses 256 ms
// chunks, Deepgram recommends 20-100 ms; below 20 ms only adds per-frame
// WebSocket framing and tokio scheduling overhead because the server
// re-buffers before running inference). The dominant wire-side latency win
// on this codebase is `disable_nagle: true` on the WebSocket connect, not
// shrinking this further.
const FRAME_MS: u64 = 20;
/// Safety-net wake when no audio has arrived for a while: lets the loop run
/// its periodic backlog-management and stop checks even if the mixer is
/// silent. The real driver is `AudioRingBuffer::wait_for_push`, which fires
/// within microseconds of every mixer push.
const SAFETY_WAKE_MS: u64 = 200;
/// Speechmatics allows at most 50 `speaker_identifiers` across all enrolled speakers.
const MAX_SPEECHMATICS_ENROLLMENT_IDENTIFIERS: usize = 50;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const RECONNECT_BASE_BACKOFF_MS: u64 = 500;
const RECONNECT_MAX_BACKOFF_MS: u64 = 8_000;
const RECONNECT_MAX_ATTEMPTS: u32 = 8;

enum StreamExit {
    Stopped,
    Reconnect,
}

#[derive(Clone, serde::Serialize)]
struct TranscriptPartialEvent {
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

#[derive(Clone)]
struct Enrollment {
    label: String,
    identifiers: Vec<String>,
}

pub struct SpeechmaticsStreamer {
    api_key: String,
    region: String,
    /// Speechmatics `operating_point` (`enhanced` or `standard`), validated at
    /// construction so we never send an unknown value to the realtime API
    /// (which would 400 the handshake).
    operating_point: String,
    /// Speechmatics `max_delay` seconds (0.7 low-latency vs 2.0 smoother).
    max_delay: f64,
    uplink: LiveTranscriptUplinkSettings,
}

fn duration_ms_to_frames(ms: f64) -> usize {
    ((ms / FRAME_MS as f64).ceil().max(1.0)) as usize
}

fn seconds_to_frames(seconds: f64) -> usize {
    duration_ms_to_frames(seconds * 1000.0)
}

impl SpeechmaticsStreamer {
    pub fn new(
        api_key: String,
        region: String,
        live_caption_mode: String,
        live_transcript_max_delay: f64,
        uplink: LiveTranscriptUplinkSettings,
    ) -> Self {
        // `enhanced` is the long-standing Lumen default and what the
        // post-meeting batch job also uses. We fall back to it whenever the
        // caller passes anything other than the explicit string `"standard"`.
        let operating_point = match live_caption_mode.trim().to_ascii_lowercase().as_str() {
            "standard" => "standard".to_string(),
            _ => "enhanced".to_string(),
        };
        Self {
            api_key,
            region,
            operating_point,
            max_delay: live_transcript_max_delay,
            uplink,
        }
    }

    /// Blocks the calling thread until the stream ends (EndOfTranscript) or
    /// an unrecoverable error occurs.  Errors are emitted as Tauri events so
    /// the UI can surface them.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        self,
        app: tauri::AppHandle,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
        stop_rx: mpsc::Receiver<()>,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("speechmatics tokio rt");

        if let Err(e) = rt.block_on(stream_with_reconnect(
            self.api_key,
            app.clone(),
            meeting_id,
            ring,
            native_rate,
            language,
            self.region.clone(),
            self.operating_point.clone(),
            self.max_delay,
            self.uplink,
            db,
            live_buffer,
            stop_rx,
        )) {
            log::error!("[speechmatics] stream failed: {}", e);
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
    region_slug: String,
    operating_point: String,
    max_delay: f64,
    uplink: LiveTranscriptUplinkSettings,
    db: Arc<DbHandle>,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_rx: mpsc::Receiver<()>,
) -> Result<(), String> {
    let stop_thread_exit = Arc::new(AtomicBool::new(false));
    let stop_thread_exit_clone = Arc::clone(&stop_thread_exit);
    let (stop_tx, mut stop_signal) = tokio::sync::watch::channel(false);
    let stop_thread = std::thread::spawn(move || {
        while !stop_thread_exit_clone.load(Ordering::Relaxed) {
            match stop_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = stop_tx.send(true);
                    break;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    });

    let mut reconnect_attempt = 0u32;
    loop {
        if *stop_signal.borrow() {
            break;
        }

        match stream_once(
            api_key.clone(),
            app.clone(),
            meeting_id.clone(),
            ring.clone(),
            native_rate,
            language.clone(),
            region_slug.clone(),
            operating_point.clone(),
            max_delay,
            uplink,
            db.clone(),
            live_buffer.clone(),
            &mut stop_signal,
        )
        .await
        {
            Ok(StreamExit::Stopped) => break,
            Ok(StreamExit::Reconnect) => {}
            Err(err) => {
                if *stop_signal.borrow() {
                    break;
                }
                if is_non_retryable_error(&err) {
                    stop_thread_exit.store(true, Ordering::Relaxed);
                    let _ = stop_thread.join();
                    return Err(err);
                }
                log::warn!("[speechmatics] live stream dropped: {}", err);
            }
        }

        if *stop_signal.borrow() {
            break;
        }
        if reconnect_attempt >= RECONNECT_MAX_ATTEMPTS {
            stop_thread_exit.store(true, Ordering::Relaxed);
            let _ = stop_thread.join();
            return Err(format!(
                "Speechmatics reconnect exhausted after {} attempts",
                RECONNECT_MAX_ATTEMPTS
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
                    break;
                }
            }
        }
    }

    stop_thread_exit.store(true, Ordering::Relaxed);
    let _ = stop_thread.join();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn stream_once(
    api_key: String,
    app: tauri::AppHandle,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    region_slug: String,
    _operating_point: String,
    max_delay: f64,
    uplink: LiveTranscriptUplinkSettings,
    db: Arc<DbHandle>,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<StreamExit, String> {
    // Use the caller-supplied language as the primary, ignoring stale "auto"
    // values. Fall back to "en" when nothing is set.
    // NOTE: language_identification_config (code-switching) is a batch-API-only
    // feature; it is not accepted by the real-time endpoint. Mixed-language
    // support is tracked in docs/12-FUTURE_IMPROVEMENTS.md.
    let primary = language
        .as_deref()
        .filter(|l| !l.is_empty() && *l != "auto")
        .unwrap_or("en");

    // `SPEECHMATICS_RT_URL` overrides wss host (same region-scoping rules as batch).
    let endpoint_url = match std::env::var("SPEECHMATICS_RT_URL") {
        Ok(s) => {
            let t = s.trim();
            if t.is_empty() {
                realtime_ws_endpoint(&region_slug)
            } else {
                t.to_string()
            }
        }
        Err(_) => realtime_ws_endpoint(&region_slug),
    };

    // Build the WebSocket upgrade request with the auth header.
    let mut request = endpoint_url
        .into_client_request()
        .map_err(|e| format!("Speechmatics URL: {e}"))?;
    request.headers_mut().insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {api_key}"))
            .map_err(|_| "Invalid Speechmatics API key format".to_string())?,
    );

    if *stop_signal.borrow() {
        return Ok(StreamExit::Stopped);
    }
    // `disable_nagle = true` → set TCP_NODELAY on the underlying socket. Without
    // this the kernel will coalesce our 20 ms PCM frames (640 bytes each) with
    // Nagle's algorithm, adding **up to ~40 ms of pure-kernel buffering** to
    // every send and corresponding lag to every partial we get back. This is
    // the single biggest wire-side latency knob on the audio uplink — bigger
    // than the mixer tick, bigger than the WASAPI hint, bigger than the chunk
    // size — and Speechmatics' own SDKs all set it. See
    // <https://docs.rs/tokio-tungstenite/0.21.0/tokio_tungstenite/fn.connect_async_with_config.html>
    // for the parameter semantics.
    let connect = tokio_tungstenite::connect_async_with_config(request, None, true);
    tokio::pin!(connect);
    let (ws, _) = tokio::select! {
        connected = &mut connect => connected.map_err(|e| format!("Speechmatics connect: {e}"))?,
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::Reconnect);
        }
    };

    let (mut ws_tx, mut ws_rx) = ws.split();

    // ── 1. Handshake ────────────────────────────────────────────────────────

    let known_speakers = build_speechmatics_enrollments(&db).unwrap_or_default();
    let diarization_cfg = if known_speakers.is_empty() {
        json!({
            "get_speakers": true
        })
    } else {
        let speakers_payload: Vec<Value> = known_speakers
            .iter()
            .map(|s| {
                json!({
                    "label": s.label,
                    "speaker_identifiers": s.identifiers
                })
            })
            .collect();
        json!({
            "get_speakers": true,
            "speakers": speakers_payload
        })
    };
    // Pin to `enhanced` always. We tried respecting the user's `standard`
    // choice for speed, but Speechmatics' standard operating point emits
    // weaker `speaker_identifiers` on its `SpeakersResult` payloads, which
    // silently broke cross-session voice matching: the very first meeting
    // (where the user enrolls a name) was being recorded with standard
    // mode, so the identifiers stashed for that voice profile were too
    // soft for `enhanced`-trained matching in subsequent meetings to lock
    // on. Pinning enhanced means enrollment quality is consistent across
    // sessions. The per-frame inference cost vs standard is small relative
    // to the 0.7 s `max_delay` floor — caption latency is dominated by
    // that floor plus network RTT, not by operating-point inference.
    //
    // `max_delay_mode = "fixed"` keeps the worst-case server-side budget
    // strictly at 0.7 s; `"flexible"` lets Speechmatics stretch toward
    // 4 s on ambiguous speech, which is what users perceive as captions
    // "arriving in big chunks every 1-2 seconds".
    let effective_operating_point = "enhanced";
    let max_delay_mode = "fixed";

    ws_tx
        .send(Message::Text(
            json!({
                "message": "StartRecognition",
                "audio_format": {
                    "type": "raw",
                    "encoding": "pcm_s16le",
                    "sample_rate": 16000
                },
                "transcription_config": {
                    "language": primary,
                    "operating_point": effective_operating_point,
                    "diarization": "speaker",
                    "speaker_diarization_config": diarization_cfg,
                    "enable_partials": true,
                    "max_delay": max_delay,
                    "max_delay_mode": max_delay_mode
                }
            })
            .to_string(),
        ))
        .await
        .map_err(|e| e.to_string())?;

    let wait_for_handshake = async {
        loop {
            match ws_rx.next().await {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap_or_default();
                    match v["message"].as_str() {
                        Some("RecognitionStarted") => return Ok::<(), String>(()),
                        Some("Error") => {
                            return Err(format!(
                                "Speechmatics: {}",
                                v["reason"].as_str().unwrap_or("unknown error")
                            ))
                        }
                        _ => {}
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(format!("Speechmatics handshake receive: {e}")),
                None => return Err("Speechmatics: connection closed during handshake".into()),
            }
        }
    };
    tokio::pin!(wait_for_handshake);
    tokio::select! {
        handshake = tokio::time::timeout(HANDSHAKE_TIMEOUT, &mut wait_for_handshake) => {
            match handshake {
                Ok(result) => result?,
                Err(_) => return Err(format!("Speechmatics handshake timed out after {:?}", HANDSHAKE_TIMEOUT)),
            }
        }
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::Reconnect);
        }
    };

    // ── 2. Stream audio + receive transcripts ────────────────────────────────
    //
    // Send and receive run as separate tokio tasks. Combining them into one
    // `tokio::select!` loop would mean every `ws_tx.send().await` yielded
    // but the receive arm could not be polled until the send arm returned —
    // worst-case that delays incoming partials by ~5-25 ms per drain pass.
    // Split tasks let the receive loop service partials with zero wait on
    // the send side.
    let send_signal = stop_signal.clone();
    let send_handle = tokio::spawn(send_audio_loop(
        ws_tx,
        Arc::clone(&ring),
        native_rate,
        uplink,
        send_signal,
    ));

    let recv_result = recv_messages_loop(
        ws_rx,
        meeting_id.clone(),
        Arc::clone(&db),
        app.clone(),
        live_buffer.clone(),
        stop_signal,
    )
    .await;

    // The receive loop has exited (clean Stopped, Reconnect, or error). If
    // the send task is still mid-flight, abort it so its `ws_tx` drops and
    // the underlying WebSocket closes promptly.
    send_handle.abort();
    let _ = send_handle.await;

    recv_result
}

/// Drains the audio ring buffer into Speechmatics. Owns the WebSocket sink
/// for the lifetime of this task.
///
/// The loop is **notify-driven**: it awaits `AudioRingBuffer::wait_for_push`
/// which the mixer fires (via `notify_one`) every time it pushes a fresh
/// chunk. That eliminates the up-to-20 ms alignment lag the prior
/// fixed-ticker design carried (mixer ticks at 20 ms, send ticked at 20 ms,
/// independent clocks → avg 10 ms of pure waiting per chunk).
///
/// A slow safety-net interval (`SAFETY_WAKE_MS`) still fires so backlog
/// management (`skip_to_live`, `trim_to_max_samples`) runs even during
/// long silences, and the stop signal is responded to within ~200 ms.
///
/// Exits cleanly after sending `EndOfStream` when `stop_signal` flips, or
/// returns on a send error (caller aborts on receive-side exit anyway).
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
    let mut seq_no = 0u64;
    let mut last_backlog_log = std::time::Instant::now() - Duration::from_secs(10);

    loop {
        if *stop_signal.borrow() {
            flush_eos(&mut ws_tx, &ring, native_rate, &mut seq_no).await?;
            return Ok(());
        }

        if frame_samples > 0 {
            let max_ring_samples = frame_samples.saturating_mul(max_ring_frames);
            let trimmed = ring.trim_to_max_samples(max_ring_samples);
            if trimmed > 0 && last_backlog_log.elapsed() >= Duration::from_secs(1) {
                log::warn!(
                    "[speechmatics] uplink ring capped: dropped {:.2}s stale audio",
                    trimmed as f64 / native_rate as f64
                );
                last_backlog_log = std::time::Instant::now();
            }

            let mut backlog_frames = ring.len() / frame_samples;
            if uplink.skip_to_live_enabled && backlog_frames >= skip_threshold_frames {
                let keep_samples = frame_samples.saturating_mul(skip_keep_frames);
                let skipped = ring.skip_to_live(keep_samples);
                if skipped > 0 && last_backlog_log.elapsed() >= Duration::from_secs(1) {
                    log::warn!(
                        "[speechmatics] skip-to-live: dropped {:.2}s backlog (fast speech / uplink lag)",
                        skipped as f64 / native_rate as f64
                    );
                    last_backlog_log = std::time::Instant::now();
                }
                backlog_frames = ring.len() / frame_samples;
            }

            // Drain every full frame currently in the ring before sleeping.
            // Notify-driven wakes coalesce many pushes into one wake, so the
            // backlog here can be anywhere from 1 to a handful of frames —
            // we send them all in one shot to keep latency tight.
            for _ in 0..backlog_frames {
                let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                    break;
                };
                ws_tx
                    .send(Message::Binary(encode_frame_bytes(&samples, native_rate)))
                    .await
                    .map_err(|e| e.to_string())?;
                seq_no += 1;
            }
        }

        // Wait for the next mixer push, a stop, or a safety wake (~200 ms)
        // so backlog management still runs during long silences.
        let sleep = tokio::time::sleep(safety_wake);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    flush_eos(&mut ws_tx, &ring, native_rate, &mut seq_no).await?;
                    return Ok(());
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

/// Flushes any remaining ring-buffered audio and emits the `EndOfStream`
/// control frame so Speechmatics can drain its server-side buffer and reply
/// with `EndOfTranscript`.
async fn flush_eos(
    ws_tx: &mut WsSink,
    ring: &AudioRingBuffer,
    native_rate: u32,
    seq_no: &mut u64,
) -> Result<(), String> {
    let tail = ring.drain_all();
    if !tail.is_empty() {
        ws_tx
            .send(Message::Binary(encode_frame_bytes(&tail, native_rate)))
            .await
            .map_err(|e| e.to_string())?;
        *seq_no += 1;
    }
    ws_tx
        .send(Message::Text(
            json!({ "message": "EndOfStream", "last_seq_no": *seq_no }).to_string(),
        ))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Processes incoming Speechmatics messages with no contention from the
/// send path. Each `AddPartialTranscript` reaches the WebView in the same
/// tick it arrives on the WebSocket.
async fn recv_messages_loop(
    mut ws_rx: WsSource,
    meeting_id: String,
    db: Arc<DbHandle>,
    app: tauri::AppHandle,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<StreamExit, String> {
    // Last partial text we forwarded to the WebView. Speechmatics re-emits
    // partials on its own internal cadence — when no new word has been
    // recognised the body is byte-identical to the previous one. Filtering
    // those here avoids ~30-50% of the Tauri IPC volume during fast speech
    // (where each duplicate would otherwise wake every transcript subscriber
    // and force a React render the frontend would then short-circuit again).
    let mut last_partial_text: String = String::new();
    let mut last_partial_speaker: Option<String> = None;
    loop {
        match ws_rx.next().await {
            Some(Ok(Message::Text(t))) => {
                let v: Value = serde_json::from_str(&t).unwrap_or_default();
                match v["message"].as_str() {
                    Some("AddTranscript") => {
                        // A final lands → reset partial-dedupe state. The next
                        // partial belongs to a new in-flight utterance.
                        last_partial_text.clear();
                        last_partial_speaker = None;
                        emit_segment(&v, &meeting_id, &db, &app, live_buffer.as_ref());
                    }
                    Some("AddPartialTranscript") => {
                        let text = v["metadata"]["transcript"]
                            .as_str()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let speaker = v["results"]
                            .as_array()
                            .and_then(|r| r.iter().find(|w| w["type"] == "word"))
                            .and_then(|w| w["alternatives"][0]["speaker"].as_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        if text.is_empty() {
                            continue;
                        }
                        if text == last_partial_text && speaker == last_partial_speaker {
                            continue;
                        }
                        last_partial_text = text;
                        last_partial_speaker = speaker;
                        emit_partial(&v, &meeting_id, &app, live_buffer.as_ref());
                    }
                    Some("SpeakersResult") => {
                        persist_speakers_result(
                            &v,
                            &meeting_id,
                            &db,
                            live_buffer.as_ref(),
                            Some(&app),
                        );
                    }
                    Some("EndOfTranscript") => return Ok(StreamExit::Stopped),
                    Some("Error") => {
                        return Err(format!(
                            "Speechmatics: {}",
                            v["reason"].as_str().unwrap_or("unknown")
                        ));
                    }
                    _ => {}
                }
            }
            None | Some(Err(_)) => {
                if *stop_signal.borrow() {
                    return Ok(StreamExit::Stopped);
                }
                return Ok(StreamExit::Reconnect);
            }
            _ => {}
        }
    }
}

fn reconnect_backoff_ms(attempt: u32) -> u64 {
    if attempt == 0 {
        return 0;
    }
    let shift = attempt.saturating_sub(1).min(16);
    let factor = 1u64 << shift;
    (RECONNECT_BASE_BACKOFF_MS.saturating_mul(factor)).min(RECONNECT_MAX_BACKOFF_MS)
}

fn is_non_retryable_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("401")
        || lower.contains("403")
        || lower.contains("unauthorized")
        || lower.contains("forbidden")
        || lower.contains("invalid speechmatics api key")
}

fn build_speechmatics_enrollments(db: &Arc<DbHandle>) -> Result<Vec<Enrollment>, String> {
    let raw = db
        .get_enrollments_by_vendor("speechmatics")
        .map_err(|e| e.to_string())?;
    let mut out: Vec<Enrollment> = Vec::new();
    let mut seen_identifiers: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut total_identifiers = 0usize;
    for e in raw {
        let label = e.profile_name.trim();
        if label.is_empty() || !is_valid_speechmatics_enrollment_label(label) {
            continue;
        }
        let mut identifiers: Vec<String> = Vec::new();
        for id in e.identifiers {
            let trimmed = id.trim();
            if trimmed.is_empty() || seen_identifiers.contains(trimmed) {
                continue;
            }
            if total_identifiers >= MAX_SPEECHMATICS_ENROLLMENT_IDENTIFIERS {
                break;
            }
            seen_identifiers.insert(trimmed.to_string());
            identifiers.push(trimmed.to_string());
            total_identifiers += 1;
        }
        if identifiers.is_empty() {
            continue;
        }
        out.push(Enrollment {
            label: label.to_string(),
            identifiers,
        });
        if total_identifiers >= MAX_SPEECHMATICS_ENROLLMENT_IDENTIFIERS {
            break;
        }
    }
    Ok(out)
}

/// Speechmatics rejects enrollment labels that look like internal diarization tags (S1, S2, …).
fn is_valid_speechmatics_enrollment_label(label: &str) -> bool {
    let t = label.trim();
    if t.len() < 2 {
        return true;
    }
    let upper = t.to_ascii_uppercase();
    let Some(rest) = upper.strip_prefix('S') else {
        return true;
    };
    !(rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty())
}

fn speechmatics_item_identifiers(item: &Value) -> Vec<String> {
    item["speaker_identifiers"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn persist_speakers_result(
    v: &Value,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    app: Option<&tauri::AppHandle>,
) {
    let mut ui_refresh = false;
    if let Some(buf) = live_buffer {
        ui_refresh |= apply_speakers_result_to_live_buffer(v, meeting_id, db, buf);
        buf.queue_speakers_result(v.clone());
    } else {
        ui_refresh |= persist_speakers_result_db(v, meeting_id, db);
    }
    if ui_refresh {
        if let Some(app) = app {
            emit_nonblocking(app, "speaker-updated", meeting_id.to_string());
        }
    }
}

fn apply_speakers_result_to_live_buffer(
    v: &Value,
    _meeting_id: &str,
    db: &Arc<DbHandle>,
    buf: &LiveTranscriptBuffer,
) -> bool {
    let Some(items) = v["speakers"].as_array() else {
        return false;
    };
    let mut changed = false;
    for item in items {
        let Some(label) = item["label"].as_str() else {
            continue;
        };
        let identifiers = speechmatics_item_identifiers(item);
        if identifiers.is_empty() {
            continue;
        }
        if buf.merge_pending_identifiers_for_label(label, &identifiers) {
            changed = true;
        }
        // Two-step lookup, matching what Speechmatics' realtime API actually does:
        //
        //   1. `lookup_voice_profile_for_speechmatics_identifiers` — covers the
        //      case where Speechmatics happens to re-emit one of the *original*
        //      enrollment identifiers (rare in practice but valid).
        //
        //   2. `lookup_enrolled_voice_profile_by_label` — covers the dominant
        //      cross-session match path. When `StartRecognition` shipped the
        //      enrollment `{label: "Alice", speaker_identifiers: [...]}` and
        //      Speechmatics decides this session's diarized speaker IS Alice,
        //      it echoes back `label: "Alice"` with NEW per-session voice-print
        //      identifiers (not the original enrollment IDs). The label echo
        //      is Speechmatics' confirmed biometric match — looking up the
        //      original IDs would (and did) miss every cross-session match.
        //      Safety: the lookup requires the matching profile to already
        //      have a `voice_profile_identifier` row, so generic Speechmatics
        //      labels (S1/Speaker 2/etc., which `is_valid_speechmatics_enrollment_label`
        //      refuses to enroll) cannot reach a profile through this path.
        let by_identifier = db
            .lookup_voice_profile_for_speechmatics_identifiers(&identifiers)
            .ok()
            .flatten();
        let matched_via_identifier = by_identifier.is_some();
        let matched = by_identifier.clone().or_else(|| {
            db.lookup_enrolled_voice_profile_by_label(label)
                .ok()
                .flatten()
        });
        match matched {
            Some((vp_id, vp_name)) => {
                if buf.apply_voice_profile_recognition_for_label(label, &vp_id, &vp_name) {
                    changed = true;
                }
                // Enrollment-strengthening pollution guard (user-reported
                // misidentification fix).
                //
                // We only strengthen the matched profile's
                // `voice_profile_identifier` rows when the match came via
                // *biometric* identifier overlap, NOT when the match came
                // via label-echo alone. Reason: Speechmatics's biometric
                // matcher sometimes echoes the same enrolled name (e.g.
                // "Alice") for two genuinely different voices in the same
                // session. If we strengthen on every label-echo match, the
                // wrong voice's per-session identifiers get inserted into
                // Alice's `voice_profile_identifier` rows. Next session,
                // Speechmatics's matcher sees the wrong voice and now
                // matches it to Alice *via* the polluted identifiers — the
                // bug feeds itself across sessions.
                //
                // Gating on `matched_via_identifier` means the voice
                // library only grows when there's already biometric
                // overlap evidence (or via the explicit `assign_speaker_name`
                // path, which captures the per-session pending identifiers
                // after the user names a cluster). Label-echo still drives
                // the live UI attribution, but never expands the enrolled
                // identifier set.
                if matched_via_identifier {
                    for ident in &identifiers {
                        if let Err(e) =
                            db.insert_voice_profile_identifier(&vp_id, "speechmatics", ident)
                        {
                            log::warn!(
                                "[speechmatics] strengthen-enrollment insert for profile {} \
                                 (label '{}', ident '{}'): {}",
                                vp_id,
                                label,
                                ident,
                                e
                            );
                        }
                    }
                } else {
                    log::debug!(
                        "[speechmatics] label-echo match for '{}' → profile {} ('{}'): \
                         applied to live UI but NOT strengthening enrollment \
                         (no biometric identifier overlap; prevents cross-session \
                         pollution if Speechmatics mis-echoed the label).",
                        label,
                        vp_id,
                        vp_name,
                    );
                }
            }
            None => {}
        }
    }
    changed
}

fn persist_speakers_result_db(v: &Value, meeting_id: &str, db: &Arc<DbHandle>) -> bool {
    let Some(items) = v["speakers"].as_array() else {
        return false;
    };
    let mut changed = false;
    for item in items {
        let Some(label) = item["label"].as_str() else {
            continue;
        };
        let identifiers = speechmatics_item_identifiers(item);
        if identifiers.is_empty() {
            continue;
        }
        let Ok(Some(speaker)) = db.get_speaker_by_label(meeting_id, label) else {
            continue;
        };

        // Always stash the identifiers on the speaker row, even if the speaker is still
        // anonymous. Previously the function returned early for nameless speakers, which
        // is the common case for the live finalize path — diarization gives us "Speaker 1"
        // long before the user opens the UI to name them. Throwing the identifiers away at
        // this point silently broke next-session auto-recognition: by the time
        // `assign_speaker_name` runs, there is nothing left to enroll with Speechmatics.
        if let Err(e) =
            db.merge_pending_speechmatics_identifiers_for_speaker(&speaker.id, &identifiers)
        {
            log::warn!(
                "persist_speakers_result: stashing Speechmatics identifiers for speaker {} ({}): {}",
                speaker.id,
                label,
                e
            );
        }

        // If the speaker is already named or linked, take the immediate fast path —
        // create the `voice_profile_identifier` rows now so the very next session
        // benefits without waiting for another user action. Anonymous speakers fall
        // through with their identifiers safely stashed for `assign_speaker_name` to
        // consume later.
        let profile_id = if let Some(existing) = speaker.voice_profile_id.clone() {
            existing
        } else if let Some(name) = speaker.name.clone() {
            match db.upsert_voice_profile_by_name(&name) {
                Ok(id) if !id.is_empty() => id,
                _ => continue,
            }
        } else {
            continue;
        };
        let _ = db.link_speaker_to_voice_profile(&speaker.id, &profile_id);
        // Take the stash (now containing the identifiers we just merged plus any older
        // ones from earlier `SpeakersResult` deliveries this session) so we don't double-
        // process them if the user later calls `assign_speaker_name` on an already-named
        // speaker. `insert_voice_profile_identifier` is idempotent (INSERT OR IGNORE),
        // so this is belt-and-braces, not load-bearing.
        let to_emit = match db.take_pending_speechmatics_identifiers_for_speaker(&speaker.id) {
            Ok(v) if !v.is_empty() => v,
            _ => identifiers,
        };
        for identifier in to_emit {
            let _ = db.insert_voice_profile_identifier(&profile_id, "speechmatics", &identifier);
        }
        changed = true;
    }
    changed
}

/// After live transcript rows are persisted from RAM, applies queued
/// `SpeakersResult` payloads now that `speaker` rows exist in SQLite.
pub fn replay_pending_speaker_results(
    db: &Arc<DbHandle>,
    meeting_id: &str,
    buffer: &LiveTranscriptBuffer,
) -> bool {
    let mut changed = false;
    let queued = buffer.take_pending_speaker_results();
    for v in queued {
        if persist_speakers_result_db(&v, meeting_id, db) {
            changed = true;
        }
    }
    let promoted_idents = db
        .backfill_voice_identifiers_from_pending_speakers()
        .unwrap_or(0);
    if promoted_idents > 0 {
        changed = true;
    }
    let promoted_names = db.backfill_speaker_names_from_voice_profiles().unwrap_or(0);
    if promoted_names > 0 {
        changed = true;
    }
    changed
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn emit_segment(
    v: &Value,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    app: &tauri::AppHandle,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
) {
    let meta = &v["metadata"];
    let start_ms = (meta["start_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let end_ms = (meta["end_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let text = meta["transcript"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return;
    }

    // With language_identification_config enabled, each word alternative
    // carries its own "language" tag. Use the first word's tag as a proxy
    // for the whole segment; fall back to "en" when absent.
    let lang = v["results"]
        .as_array()
        .and_then(|r| r.iter().find(|w| w["type"] == "word"))
        .and_then(|w| w["alternatives"][0]["language"].as_str())
        .unwrap_or("en")
        .to_string();
    let speaker_label = v["results"]
        .as_array()
        .and_then(|r| r.iter().find(|w| w["type"] == "word"))
        .and_then(|w| w["alternatives"][0]["speaker"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(buf) = live_buffer {
        let (row, is_new_speaker) = buf.push_final_segment(
            start_ms,
            end_ms,
            text.clone(),
            Some(lang.clone()),
            None,
            speaker_label.as_deref(),
        );
        if is_new_speaker {
            // Immediate label-echo recognition: when Speechmatics returns a
            // word with `speaker = "Alice"` it's confirming that the voice
            // biometrically matches the enrollment we shipped for "Alice" in
            // StartRecognition. Without this lookup the buffer-side speaker
            // sits with `name = None` until the (often end-of-stream)
            // SpeakersResult lands — which is exactly the "S1 the whole
            // session, then suddenly Alice after stop" UX the user reported.
            //
            // Safety: `lookup_enrolled_voice_profile_by_label` requires a
            // matching profile to already have a `voice_profile_identifier`
            // row, and `is_valid_speechmatics_enrollment_label` refuses to
            // ever ENROLL labels that look like Speechmatics' generic
            // diarization tags ("S1", "S2", …). So generic labels can never
            // reach this branch through that table; only labels we deliberately
            // shipped in our enrollment payload can match.
            if let Some(ref label) = speaker_label {
                if let Ok(Some((vp_id, vp_name))) = db.lookup_enrolled_voice_profile_by_label(label)
                {
                    buf.apply_voice_profile_recognition_for_label(label, &vp_id, &vp_name);
                }
            }
            emit_nonblocking(app, "speaker-updated", meeting_id.to_string());
        }
        emit_nonblocking(
            app,
            "transcript-segment",
            TranscriptSegmentEvent {
                id: row.id,
                meeting_id: meeting_id.to_string(),
                start_ms,
                end_ms,
                text,
                language: lang,
                speaker_id: row.speaker_id,
                server_emitted_at_ms: wall_clock_ms(),
            },
        );
        return;
    }

    // Use the streaming insert variants so we don't run the O(N)
    // `refresh_meeting_search_row` per segment. The stop-finalize thread
    // rebuilds the FTS row exactly once after `finish_meeting`, which is
    // when search becomes useful for this meeting anyway.
    match db.insert_transcript_segment_streaming_no_sync(
        meeting_id,
        start_ms,
        end_ms,
        &text,
        Some(&lang),
        None,
    ) {
        Ok(mut row) => {
            if let Some(label) = speaker_label {
                if let Ok((speaker, is_new)) =
                    db.upsert_speaker_by_label_streaming(meeting_id, &label)
                {
                    let _ = db.assign_speaker_to_segment(&row.id, &speaker.id, "speechmatics_live");
                    row.speaker_id = Some(speaker.id);
                    // Only fan a `speaker-updated` UI event when a brand-new
                    // speaker row was created. The per-segment speaker
                    // assignment itself rides on the `transcript-segment`
                    // event below (its `speaker_id` is populated), so the
                    // frontend doesn't need a separate kick to refresh.
                    // Emitting on every existing-speaker hit was forcing
                    // `useSpeakers` to re-fetch ~once per Speechmatics
                    // `max_delay` (~0.7 s), which on Windows WebView2
                    // re-rasterised the glass-wrapped transcript section
                    // and the user saw it as a periodic gray blink.
                    if is_new {
                        emit_nonblocking(app, "speaker-updated", meeting_id.to_string());
                    }
                }
            }
            emit_nonblocking(
                app,
                "transcript-segment",
                TranscriptSegmentEvent {
                    id: row.id,
                    meeting_id: meeting_id.to_string(),
                    start_ms,
                    end_ms,
                    text,
                    language: lang,
                    speaker_id: row.speaker_id,
                    server_emitted_at_ms: wall_clock_ms(),
                },
            );
        }
        Err(e) => log::warn!(
            "[lumen] insert_transcript_segment: {}",
            crate::observability::redact::redact_pii(&e.to_string())
        ),
    }
}

fn emit_partial(
    v: &Value,
    meeting_id: &str,
    app: &tauri::AppHandle,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
) {
    let meta = &v["metadata"];
    let start_ms = (meta["start_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let end_ms = (meta["end_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let text = meta["transcript"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return;
    }

    let first_word = v["results"]
        .as_array()
        .and_then(|r| r.iter().find(|w| w["type"] == "word"));
    let lang = first_word
        .and_then(|w| w["alternatives"][0]["language"].as_str())
        .unwrap_or("en")
        .to_string();
    // Resolve the diarization label Speechmatics already assigns to partial words
    // (`alternatives[0].speaker`) to the in-memory speaker UUID created when the
    // matching final landed. Without this the frontend has to guess and just
    // inherits whatever speaker the previous final used, so a mid-utterance
    // speaker change ("Alice finishes. Bob starts.") renders Bob's in-flight
    // partial as Alice until Bob's first final commits ~700 ms later. With
    // diarization enabled in `StartRecognition` the partial stream is already
    // diarized — surfacing that label gives the speaker badge the right answer
    // immediately, keeps `mergePartialIntoSentences`'s same-speaker
    // continuation rule honest, and avoids a flicker when the final lands.
    let speaker_id = first_word
        .and_then(|w| w["alternatives"][0]["speaker"].as_str())
        .filter(|s| !s.is_empty())
        .and_then(|label| live_buffer.and_then(|buf| buf.speaker_id_by_label(label)));
    // Direct emit (no async-runtime hop). The Windows stop-time deadlock that
    // `emit_nonblocking` guards against only happens for events fired while
    // the speechmatics worker is being joined inside `stop_recording`. By the
    // time the user hits Stop the server stops sending `AddPartialTranscript`
    // (it switches to final-only after `EndOfStream`), so partials can use
    // synchronous emit and reach the WebView with no scheduling latency.
    let _ = app.emit(
        "transcript-partial",
        TranscriptPartialEvent {
            meeting_id: meeting_id.to_string(),
            start_ms,
            end_ms,
            text,
            language: lang,
            speaker_id,
            server_emitted_at_ms: wall_clock_ms(),
        },
    );
}

/// Convert resampled f32 PCM (16 kHz) to little-endian i16 bytes for the wire.
fn pcm_to_bytes(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|&s| {
            let i = (s * 32767.0).clamp(-32768.0, 32767.0) as i16;
            i.to_le_bytes()
        })
        .collect()
}

/// Encode native i16 frame to little-endian PCM bytes.
/// Fast path: mixer already emits 16 kHz mono i16, so no conversion needed.
fn encode_frame_bytes(samples: &[i16], native_rate: u32) -> Vec<u8> {
    if native_rate == 16_000 {
        return pcm_i16_to_bytes(samples);
    }
    pcm_to_bytes(&crate::audio::resample_to_16k(samples, native_rate))
}

fn pcm_i16_to_bytes(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_au_region_to_au_realtime_host() {
        assert_eq!(
            realtime_ws_host_for_batch_region("au1"),
            "au.rt.speechmatics.com"
        );
    }

    #[test]
    fn reconnect_backoff_is_bounded_exponential() {
        assert_eq!(reconnect_backoff_ms(1), 500);
        assert_eq!(reconnect_backoff_ms(2), 1_000);
        assert_eq!(reconnect_backoff_ms(3), 2_000);
        assert_eq!(reconnect_backoff_ms(4), 4_000);
        assert_eq!(reconnect_backoff_ms(5), 8_000);
        assert_eq!(reconnect_backoff_ms(8), 8_000);
    }

    fn default_uplink() -> LiveTranscriptUplinkSettings {
        LiveTranscriptUplinkSettings::from_settings(&crate::ipc::settings::Settings::default())
    }

    #[test]
    fn streamer_routes_live_caption_mode_to_operating_point() {
        // Both known values pass through verbatim regardless of case. Unknown
        // values fall back to `enhanced` (the long-standing Lumen default)
        // so we never send something the Speechmatics realtime API rejects
        // with HTTP 400 on the StartRecognition handshake.
        let s = SpeechmaticsStreamer::new(
            "k".into(),
            "eu1".into(),
            "standard".into(),
            0.7,
            default_uplink(),
        );
        assert_eq!(s.operating_point, "standard");
        let s = SpeechmaticsStreamer::new(
            "k".into(),
            "eu1".into(),
            "STANDARD".into(),
            0.7,
            default_uplink(),
        );
        assert_eq!(s.operating_point, "standard");
        let s = SpeechmaticsStreamer::new(
            "k".into(),
            "eu1".into(),
            "  Standard  ".into(),
            0.7,
            default_uplink(),
        );
        assert_eq!(s.operating_point, "standard");
        let s = SpeechmaticsStreamer::new(
            "k".into(),
            "eu1".into(),
            "enhanced".into(),
            0.7,
            default_uplink(),
        );
        assert_eq!(s.operating_point, "enhanced");
        let s = SpeechmaticsStreamer::new(
            "k".into(),
            "eu1".into(),
            "Enhanced".into(),
            0.7,
            default_uplink(),
        );
        assert_eq!(s.operating_point, "enhanced");
        let s = SpeechmaticsStreamer::new(
            "k".into(),
            "eu1".into(),
            "balanced".into(),
            0.7,
            default_uplink(),
        );
        assert_eq!(s.operating_point, "enhanced");
        let s =
            SpeechmaticsStreamer::new("k".into(), "eu1".into(), "".into(), 0.7, default_uplink());
        assert_eq!(s.operating_point, "enhanced");
    }

    #[test]
    fn persist_speakers_result_stashes_identifiers_for_anonymous_speakers() {
        // Regression: previously this function bailed before stashing identifiers
        // whenever the diarized speaker was still anonymous (no `name`,
        // no `voice_profile_id`). That meant naming "Speaker 1" → "Alice" *after*
        // the session finished produced a `voice_profile` with no Speechmatics
        // enrollment — and therefore no auto-recognition of Alice on subsequent
        // sessions. The new behaviour: always stash the identifiers on the
        // speaker row so `assign_speaker_name` can drain them later.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-anon").unwrap();
        let spk = db.insert_speaker_streaming("m-anon", "S1").unwrap();

        let payload = serde_json::json!({
            "speakers": [
                {
                    "label": "S1",
                    "speaker_identifiers": ["voice-print-1", "voice-print-2"],
                }
            ]
        });
        persist_speakers_result_db(&payload, "m-anon", &db);

        let stash = db
            .get_pending_speechmatics_identifiers_for_speaker(&spk.id)
            .unwrap();
        assert_eq!(stash, vec!["voice-print-1", "voice-print-2"]);

        // No voice_profile_identifier rows were created because the speaker is
        // still anonymous — those will be created later by assign_speaker_name.
        // We can't easily count rows here without a helper, but we *can* confirm
        // the speaker row's voice_profile_id is still NULL.
        let speaker = db
            .get_speaker_by_label("m-anon", "S1")
            .unwrap()
            .expect("speaker exists");
        assert!(
            speaker.voice_profile_id.is_none(),
            "anonymous speaker must not be auto-linked just because identifiers arrived"
        );
    }

    #[test]
    fn persist_speakers_result_creates_identifiers_for_named_speakers() {
        // Once the user names the speaker (or pre-links a profile), the fast path
        // kicks in: the function both stashes the identifiers *and* writes them
        // into `voice_profile_identifier`. This guarantees first-session
        // enrollments work for speakers named *during* a recording too.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-named").unwrap();
        let spk = db.insert_speaker_streaming("m-named", "S1").unwrap();
        db.update_speaker_name(&spk.id, "Alice").unwrap();

        let payload = serde_json::json!({
            "speakers": [
                {
                    "label": "S1",
                    "speaker_identifiers": ["voice-print-1"],
                }
            ]
        });
        persist_speakers_result_db(&payload, "m-named", &db);

        // Stash was drained by the fast-path branch.
        let stash = db
            .get_pending_speechmatics_identifiers_for_speaker(&spk.id)
            .unwrap();
        assert!(
            stash.is_empty(),
            "stash should be drained after the fast-path emits voice_profile_identifier rows"
        );

        // Speaker is now linked to a voice_profile.
        let speaker = db
            .get_speaker_by_label("m-named", "S1")
            .unwrap()
            .expect("speaker exists");
        assert!(
            speaker.voice_profile_id.is_some(),
            "named speaker must be linked to a voice_profile by the fast-path"
        );
    }

    #[test]
    fn post_stop_rename_drains_stashed_identifiers_into_voice_library() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-full-cycle").unwrap();
        let spk = db.insert_speaker_streaming("m-full-cycle", "S1").unwrap();
        persist_speakers_result_db(
            &serde_json::json!({
                "speakers": [{ "label": "S1", "speaker_identifiers": ["voice-print-xyz"] }]
            }),
            "m-full-cycle",
            &db,
        );
        db.update_speaker_name(&spk.id, "Alice").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.link_speaker_to_voice_profile(&spk.id, &profile_id)
            .unwrap();
        for identifier in db
            .take_pending_speechmatics_identifiers_for_speaker(&spk.id)
            .unwrap()
        {
            db.insert_voice_profile_identifier(&profile_id, "speechmatics", &identifier)
                .unwrap();
        }
        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        assert_eq!(enrollments.len(), 1);
        assert_eq!(enrollments[0].profile_name, "Alice");
        assert_eq!(enrollments[0].identifiers, vec!["voice-print-xyz"]);
    }

    #[test]
    fn named_speaker_speakers_result_writes_voice_profile_identifiers() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-mid-rename").unwrap();
        let spk = db.insert_speaker_streaming("m-mid-rename", "S1").unwrap();
        db.update_speaker_name(&spk.id, "Bob").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Bob").unwrap();
        db.link_speaker_to_voice_profile(&spk.id, &profile_id)
            .unwrap();
        persist_speakers_result_db(
            &serde_json::json!({
                "speakers": [{
                    "label": "S1",
                    "speaker_identifiers": ["bob-print-1", "bob-print-2"]
                }]
            }),
            "m-mid-rename",
            &db,
        );
        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        assert_eq!(enrollments.len(), 1);
        assert_eq!(enrollments[0].profile_name, "Bob");
        let mut ids = enrollments[0].identifiers.clone();
        ids.sort();
        assert_eq!(ids, vec!["bob-print-1", "bob-print-2"]);
        assert!(db
            .get_pending_speechmatics_identifiers_for_speaker(&spk.id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn speakers_result_without_identifiers_skips_enrollment() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-no-ids").unwrap();
        let spk = db.insert_speaker_streaming("m-no-ids", "S1").unwrap();
        db.update_speaker_name(&spk.id, "Alice").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.link_speaker_to_voice_profile(&spk.id, &profile_id)
            .unwrap();
        persist_speakers_result_db(
            &serde_json::json!({
                "speakers": [{ "label": "S1", "speaker_identifiers": [] }]
            }),
            "m-no-ids",
            &db,
        );
        assert!(db
            .get_enrollments_by_vendor("speechmatics")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn live_rename_then_replay_links_profile_and_enrolls() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-mid-live-rename").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        let spk = db
            .insert_speaker_streaming("m-mid-live-rename", "S1")
            .unwrap();
        db.update_speaker_name(&spk.id, "Alice").unwrap();
        persist_speakers_result_db(
            &serde_json::json!({
                "speakers": [{
                    "label": "S1",
                    "speaker_identifiers": ["alice-print-from-live-session"]
                }]
            }),
            "m-mid-live-rename",
            &db,
        );
        let linked = db
            .get_speaker_by_label("m-mid-live-rename", "S1")
            .unwrap()
            .expect("speaker");
        assert_eq!(
            linked.voice_profile_id.as_deref(),
            Some(profile_id.as_str())
        );
        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        assert_eq!(enrollments.len(), 1);
        assert_eq!(
            enrollments[0].identifiers,
            vec!["alice-print-from-live-session"]
        );
    }

    #[test]
    fn label_echo_with_new_session_identifiers_resolves_to_existing_voice_profile() {
        // Speechmatics's realtime API returns *new per-session* `speaker_identifiers` on
        // every `SpeakersResult`, not the originals we shipped in `StartRecognition`.
        // Cross-session match relies on the label echo (Speechmatics's biometric hit).
        // Live UI must still link to the matched profile so the user sees "Alice" not
        // "S1" — but the enrollment must NOT be strengthened with this session's
        // identifiers (see `label_echo_does_not_pollute_enrollment_with_new_session_ids`).
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-label-echo").unwrap();
        // Previous session enrolled "Alice" with one Speechmatics ID.
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.insert_voice_profile_identifier(&profile_id, "speechmatics", "alice-original-id")
            .unwrap();
        // This session: Speechmatics echoes label "Alice" with a completely new ID.
        let buffer = LiveTranscriptBuffer::new("m-label-echo".to_string());
        let payload = serde_json::json!({
            "speakers": [{
                "label": "Alice",
                "speaker_identifiers": ["alice-new-session-id-totally-different"]
            }]
        });
        let _ = buffer.push_final_segment(
            0,
            1000,
            "hello world".to_string(),
            None,
            None,
            Some("Alice"),
        );
        let changed = apply_speakers_result_to_live_buffer(&payload, "m-label-echo", &db, &buffer);
        assert!(
            changed,
            "label echo must produce a voice_profile recognition even when identifiers are new"
        );
        let buf_speakers = buffer.snapshot_speakers();
        let alice = buf_speakers
            .iter()
            .find(|s| s.label == "Alice")
            .expect("Alice speaker row");
        assert_eq!(
            alice.voice_profile_id.as_deref(),
            Some(profile_id.as_str()),
            "speaker should link to the enrolled Alice profile via label echo"
        );
    }

    #[test]
    fn label_echo_does_not_pollute_enrollment_with_new_session_ids() {
        // Regression for the user-reported "multiple speakers identified as same
        // speaker" bug. Strengthening on every label-echo match was the
        // feedback loop: Speechmatics mis-echoes Alice's name for Bob's voice,
        // Bob's per-session identifiers get inserted into Alice's
        // voice_profile_identifier rows, future sessions then biometric-match
        // Bob to Alice via the polluted IDs. Lock it down: when the match
        // came via LABEL ECHO ALONE (no biometric identifier overlap with
        // stored), do NOT strengthen the enrollment.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-pollution").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.insert_voice_profile_identifier(&profile_id, "speechmatics", "alice-original-id")
            .unwrap();
        let buffer = LiveTranscriptBuffer::new("m-pollution".to_string());
        let _ = buffer.push_final_segment(0, 1000, "hello".to_string(), None, None, Some("Alice"));
        // Label echoes "Alice" but the identifier set has zero overlap with the
        // enrolled identifier — pure label-echo match. New IDs must NOT enter
        // the voice library.
        let payload = serde_json::json!({
            "speakers": [{
                "label": "Alice",
                "speaker_identifiers": ["new-id-1", "new-id-2"]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-pollution", &db, &buffer);

        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        let alice_enr = enrollments
            .iter()
            .find(|e| e.profile_name == "Alice")
            .expect("Alice enrollment row");
        assert!(
            alice_enr
                .identifiers
                .iter()
                .any(|i| i == "alice-original-id"),
            "original identifier preserved"
        );
        assert!(
            !alice_enr.identifiers.iter().any(|i| i == "new-id-1"),
            "label-echo match must NOT pollute enrollment with new session ids"
        );
        assert!(
            !alice_enr.identifiers.iter().any(|i| i == "new-id-2"),
            "label-echo match must NOT pollute enrollment with new session ids"
        );
    }

    #[test]
    fn identifier_match_strengthens_enrollment_normally() {
        // Counterpart to the pollution guard: when the match came via a real
        // biometric identifier overlap (one of the current session's IDs is
        // already enrolled), strengthening IS allowed — that's how the voice
        // library legitimately grows across sessions.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-strengthen").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.insert_voice_profile_identifier(&profile_id, "speechmatics", "alice-existing-id")
            .unwrap();
        let buffer = LiveTranscriptBuffer::new("m-strengthen".to_string());
        let _ = buffer.push_final_segment(0, 1000, "hello".to_string(), None, None, Some("Alice"));
        // Identifier-direct match: `alice-existing-id` is already enrolled,
        // proving biometrically that this cluster IS Alice. The new IDs we
        // observe alongside that match are then safe to add to the library.
        let payload = serde_json::json!({
            "speakers": [{
                "label": "Alice",
                "speaker_identifiers": ["alice-existing-id", "alice-new-id"]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-strengthen", &db, &buffer);

        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        let alice_enr = enrollments
            .iter()
            .find(|e| e.profile_name == "Alice")
            .expect("Alice enrollment row");
        assert!(
            alice_enr.identifiers.iter().any(|i| i == "alice-new-id"),
            "identifier-overlap match should strengthen the enrollment"
        );
    }

    #[test]
    fn label_echo_for_unenrolled_profile_does_not_misattribute() {
        // A voice_profile named "Bob" with NO Speechmatics identifiers must not
        // match a SpeakersResult label "Bob" — that was the original misattribution
        // bug. `lookup_enrolled_voice_profile_by_label` requires an existing
        // identifier row, so this path is gated.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-no-enr").unwrap();
        let _profile_id = db.upsert_voice_profile_by_name("Bob").unwrap();
        let buffer = LiveTranscriptBuffer::new("m-no-enr".to_string());
        let payload = serde_json::json!({
            "speakers": [{
                "label": "Bob",
                "speaker_identifiers": ["some-new-id"]
            }]
        });
        let _ = buffer.push_final_segment(0, 1000, "hi".to_string(), None, None, Some("Bob"));
        apply_speakers_result_to_live_buffer(&payload, "m-no-enr", &db, &buffer);
        let buf_speakers = buffer.snapshot_speakers();
        let bob = buf_speakers
            .iter()
            .find(|s| s.label == "Bob")
            .expect("Bob row");
        assert!(
            bob.voice_profile_id.is_none(),
            "unenrolled name-collision profile must NOT be matched"
        );
    }

    #[test]
    fn classifies_non_retryable_auth_errors() {
        assert!(is_non_retryable_error(
            "Speechmatics connect: HTTP status 401 Unauthorized"
        ));
        assert!(is_non_retryable_error("Speechmatics: forbidden"));
        assert!(!is_non_retryable_error(
            "Speechmatics handshake timed out after 10s"
        ));
    }

    #[test]
    fn frame_pacing_matches_mixer_tick() {
        // The Speechmatics send-loop frame size must equal the mixer's tick
        // size — each mixer tick produces one frame, the send loop ships one
        // frame per ring push. A mismatch here would create phase jitter (the
        // mixer would produce partial frames or the send loop would always
        // see a fractional backlog) which is the exact lag the notify-driven
        // hand-off is designed to eliminate.
        assert_eq!(FRAME_MS, crate::audio::mixer::tick_ms_for_tests());
        // Safety wake must be slow enough to be negligible compared to
        // notify-driven activity but tight enough that backlog management
        // (skip-to-live, ring trim) still runs during long silences.
        assert!(SAFETY_WAKE_MS >= 100 && SAFETY_WAKE_MS <= 1000);
        let uplink = crate::ipc::settings::LiveTranscriptUplinkSettings::from_settings(
            &crate::ipc::settings::Settings::default(),
        );
        assert!((uplink.max_ring_seconds - 2.0).abs() < f64::EPSILON);
        assert!((uplink.skip_after_seconds - 1.0).abs() < f64::EPSILON);
        assert_eq!(uplink.skip_keep_ms, 300);
    }

    #[test]
    fn frame_size_is_in_streaming_stt_sweet_spot() {
        // Industry guidance (Speechmatics quickstart, Deepgram docs) puts the
        // streaming STT audio-frame sweet spot at 20-100 ms. Smaller frames
        // add WebSocket framing + tokio scheduling overhead with no server-side
        // latency win because the ASR backend re-buffers internally before
        // running inference. Larger frames add capture-to-wire alignment
        // latency. This guards future "let's make it more real-time" tweaks
        // from regressing into pure overhead.
        assert!(
            (20..=100).contains(&FRAME_MS),
            "FRAME_MS={FRAME_MS} ms is outside the recommended 20-100 ms range"
        );
    }
}
