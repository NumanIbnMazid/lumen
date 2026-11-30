//! Live streaming transcription — **Soniox** real-time WebSocket (`stt-rt-v6`).
//!
//! Second live STT backend behind the dashboard/settings `transcription_backend`
//! switch (LUM-0061 A2). Mirrors the Speechmatics streamer's integration
//! contract exactly — same `run(...)` signature, same audio ring drain, same
//! `LiveTranscriptBuffer::push_final_segment` + `transcript-segment` /
//! `transcript-partial` events — so the frontend needs zero changes to render a
//! Soniox session.
//!
//! Protocol (verified against soniox.com/docs, 2026): connect to
//! `wss://stt-rt.soniox.com/transcribe-websocket` with the key in the
//! `Authorization: Bearer` header of the opening request, send one JSON config
//! frame (model + audio_format `pcm_s16le` + sample_rate/num_channels +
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
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest,
        handshake::client::Request,
        http::header::{HeaderValue, AUTHORIZATION},
        protocol::WebSocketConfig,
        Message,
    },
    MaybeTlsStream, WebSocketStream,
};

use super::live_common::{
    acknowledge_pending_audio, backoff_for_class, classify_live_error, emit_nonblocking,
    emit_ordered_lossless, emit_ordered_partial, new_pending_audio, note_pending_audio,
    parse_bounded_provider_json, pcm16le_bytes, record_cancelled_pending_audio,
    report_hard_limit_drops, report_terminal_audio_loss, samples_to_ms, should_shed_uplink,
    starts_with_combining_mark, stream_was_productive, uplink_ring_cap_seconds,
    uplink_ring_ceiling_seconds, wall_clock_ms, BacklogWarningGate, LiveErrorClass, PartialEvent,
    ReconnectBudget, SegmentEvent, UplinkDrainMeter, RECONNECT_MAX_CONSECUTIVE, SAFETY_WAKE_MS,
    UPLINK_SHED_KEEP_FRACTION,
};
use crate::{
    audio::AudioRingBuffer,
    cloud::types::{LiveCredentialRenewal, SonioxEndpointing},
    db::DbHandle,
    ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::{BoundaryStability, LiveTranscriptBuffer, TurnEvidence, VendorEpoch},
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

const SONIOX_WS_URL: &str = "wss://stt-rt.soniox.com/transcribe-websocket";
const SONIOX_MODEL: &str = "stt-rt-v6";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const UPLINK_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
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
///
/// This budget is for the **acknowledgement only**. It used to be armed the
/// instant stop was pressed, concurrently with `flush_and_finalize` still
/// pushing the ring — so a 35 s backlog could not possibly drain inside a 15 s
/// deadline. That is arithmetic, not tuning, and it is why sessions committed
/// nothing at all. The deadline now starts when the finalize control has
/// actually been sent; see `FINALIZE_SENT`/`stop_flush_budget`.
const FINAL_DRAIN_MS: u64 = 15_000;
/// Ceiling on the stop-time ring flush, sized from the residual backlog rather
/// than fixed. The uplink can only shift audio at roughly realtime, so a flush
/// budget is `backlog / observed_rate` plus slack; this caps the pathological
/// case where the socket has stopped accepting entirely.
const MAX_STOP_FLUSH_MS: u64 = 10_000;
/// Slack added on top of `backlog / 1.0x` when sizing the flush budget.
const STOP_FLUSH_SLACK_MS: u64 = 1_500;

/// Worst-case wall time this backend can hold the exclusive streamer slot after
/// Stop, before `stop_and_join` clears `active_backend`.
///
/// The flush and the `<fin>` barrier are **sequential** (the barrier is armed by
/// `flush_and_finalize` on its way out), so the worst case is their sum — not
/// the max, and not `FINAL_DRAIN_MS` alone. Exported because
/// `ipc::transcription` must size its kick-off retry budget against this; when
/// the two were maintained independently they drifted 200 ms apart and
/// reintroduced the retry trap. Anything that changes the stop path must change
/// this constant.
pub(crate) const WORST_CASE_STOP_HOLD_MS: u64 =
    MAX_STOP_FLUSH_MS + FINAL_DRAIN_MS + DRAIN_RECV_MARGIN_MS;

/// Extra time the receiver waits past `FINAL_DRAIN_MS` before abandoning the
/// `<fin>` acknowledgement.
pub(crate) const DRAIN_RECV_MARGIN_MS: u64 = 250;
/// Emit the uplink throughput reading at most this often.
const DRAIN_REPORT_INTERVAL: Duration = Duration::from_secs(10);
/// Below this sustained drain rate the uplink cannot keep up with capture, so
/// any backlog is permanent rather than transient. Realtime is 1.0.
const STARVED_DRAIN_RATE: f64 = 0.95;
/// Audio frames sent per wake before the loop re-observes the ring. 10 × 100 ms
/// = 1 s of audio, so the ring bound is re-evaluated at least once per second of
/// delivered audio even when the socket is slow. Without this the loop drains
/// the whole backlog in one pass and cannot notice the ring growing behind it.
const MAX_FRAMES_PER_WAKE: usize = 10;
/// Soniox can stream many already-final tokens before it emits an endpoint
/// sentinel. Waiting for the endpoint means live captions and speaker jobs lag
/// for the whole utterance. Flush finalized runs once they are long enough to
/// carry an acoustic embedding; endpoint/finished still flushes any tail.
const MAX_FINAL_RUN_MS_BEFORE_FLUSH: i64 = 1_200;
/// When the send side ends first in the middle of a session, how long the receive side gets to
/// save what it holds before its socket goes (LUM-0336). Saving is usually a few milliseconds,
/// more when the ordered event emitter is saturated. A Stop that comes during the grace waits
/// for it, still inside `WORST_CASE_STOP_HOLD_MS`.
const RECEIVE_END_GRACE_MS: u64 = 500;
/// LUM-0244 (never cut mid-word): extra time `flush_segment` may keep
/// accumulating past `MAX_FINAL_RUN_MS_BEFORE_FLUSH` when the accumulation
/// has no internal word boundary at all — one long word still in flight,
/// the only case the boundary cut cannot settle (see
/// `SegmentAccum::last_word_boundary_index`).
///
/// 400 ms is roughly one more word at a typical speaking rate (150 wpm ⇒
/// ~400 ms/word): enough for the vendor's next final token to arrive and
/// open a new word, without the wait becoming perceptible against the 1.2 s
/// a viewer already waits between duration-cap flushes. A live Soniox
/// session measured first partial at 1.40 s and first final at 6.50 s
/// (LUM-0191), so 400 ms is small next to either number — the owner has
/// separately reported live transcription as slow, and this budget is sized
/// to not add to that complaint. Past this ceiling, `flush_segment` flushes
/// regardless, so a stream that happens to never yield whitespace cannot
/// stall the caption indefinitely; the resulting split is a rare cosmetic
/// artefact, never a rewrite of an already-committed row (see
/// `push_final_segment_with_turn_evidence`'s `continues_previous_word`,
/// which this file now always answers `false`).
const MAX_MID_WORD_DEFER_MS: i64 = 400;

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
    pub fn run<R: tauri::Runtime>(
        self,
        app: tauri::AppHandle<R>,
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
            .expect("soniox tokio rt");

        // LUM-0251: bias recognition toward this user's own names and jargon.
        // Read once per session, not per reconnect — the library does not change
        // mid-meeting, and a failure to read it must never stop a recording.
        let vocabulary_context = {
            let terms = db
                .load_vocabulary(crate::sync::supabase_auth::session_user_id().as_deref())
                .unwrap_or_default();
            let built = crate::vocabulary::soniox_context(&terms);
            if built.truncated() {
                // Counts only — never the terms themselves.
                log::warn!(
                    "[soniox] custom vocabulary too large for one request: sending {} terms, {} left out",
                    built.included,
                    built.dropped
                );
            }
            built.payload
        };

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
            vocabulary_context,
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
    vocabulary_context: Option<String>,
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

    // Consecutive failures, not a per-meeting allowance: a recovery returns the
    // whole budget, so a long call that survives several blips is not one blip
    // away from losing its transcript (LUM-0248).
    let mut budget = ReconnectBudget::new(RECONNECT_MAX_CONSECUTIVE);
    // What the last connection's ending says about the account. Every ending
    // sets it, a clean one included (LUM-0338).
    let mut last_error_class: LiveErrorClass;
    let result = 'stream: loop {
        if *stop_signal.borrow() {
            break Ok(());
        }
        let carried_data = Arc::new(AtomicBool::new(false));
        let attempt_started = std::time::Instant::now();
        let attempt_outcome = stream_once(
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
            carried_data.clone(),
            vocabulary_context.clone(),
        )
        .await;

        // Decide *before* branching on the outcome, so a reconnect and an error
        // are judged by the same rule: did this connection actually work?
        let productive = stream_was_productive(
            carried_data.load(Ordering::Acquire),
            attempt_started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        );
        budget.attempt_finished(productive);

        match attempt_outcome {
            Ok(StreamExit::Stopped) => break Ok(()),
            // A connection that ended without an error says nothing about the
            // account: the next one waits the ordinary time even after an
            // earlier capacity refusal (LUM-0338).
            Ok(StreamExit::Reconnect) => last_error_class = LiveErrorClass::Transient,
            Err(err) => {
                if *stop_signal.borrow() {
                    break Ok(());
                }
                if is_non_retryable_error(&err) {
                    break Err(err);
                }
                last_error_class = classify_live_error(&err);
                match last_error_class {
                    LiveErrorClass::Capacity => {
                        log::warn!("[soniox] the vendor asked us to wait; backing off: {err}");
                    }
                    LiveErrorClass::SessionEnded => {
                        log::info!(
                            "[soniox] the vendor ended the session at its allowed length; reconnecting with a new key: {err}"
                        );
                    }
                    _ => log::warn!("[soniox] live stream dropped: {err}"),
                }
            }
        }

        if *stop_signal.borrow() {
            break Ok(());
        }
        if budget.exhausted() {
            break Err(format!(
                "Soniox reconnect exhausted after {} consecutive attempts",
                budget.consecutive_failures()
            ));
        }

        // A capacity refusal waits far longer than a dropped socket: retrying
        // a full account every 500 ms is queue-jumping against the very limit
        // that is the problem (LUM-0257).
        let backoff = backoff_for_class(last_error_class, budget.next_backoff_ms());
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
                let mut mint_task = tokio::task::spawn_blocking(move || {
                    crate::cloud::types::fresh_direct_credential(
                        &renewal_for_mint,
                        "soniox",
                        &|meeting_id| {
                            crate::cloud::api_client::remint_session_token(meeting_id, "soniox")
                        },
                    )
                });
                let minted = tokio::select! {
                    result = &mut mint_task => {
                        result
                            .map_err(|e| format!("re-grant task: {e}"))
                            .and_then(|inner| inner)
                    }
                    changed = stop_signal.changed() => {
                        if changed.is_err() || *stop_signal.borrow() {
                            break 'stream Ok(());
                        }
                        continue;
                    }
                };
                match minted {
                    Ok(Some(fresh)) => {
                        api_key = fresh.token;
                        managed_wss_url = Some(fresh.wss_url);
                        break;
                    }
                    Ok(None) => break,
                    Err(e) => {
                        log::warn!(
                            "[soniox] managed re-grant failed (attempt {}): {e}",
                            budget.consecutive_failures()
                        );
                        // A re-grant failure is a failed reconnect like any
                        // other — during an outage the API is unreachable too
                        // (LUM-0121) — so it spends from the same budget.
                        budget.attempt_finished(false);
                        if budget.exhausted() {
                            break 'stream Err(format!(
                            "Soniox reconnect exhausted after {} consecutive attempts (managed re-grant failing: {e})",
                            budget.consecutive_failures()
                        ));
                        }
                        // A capacity refusal waits far longer than a dropped socket: retrying
                        // a full account every 500 ms is queue-jumping against the very limit
                        // that is the problem (LUM-0257).
                        let backoff = backoff_for_class(last_error_class, budget.next_backoff_ms());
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

    report_terminal_audio_loss(
        &ring,
        live_buffer.as_ref(),
        native_rate,
        "soniox_uplink_hard_limit_terminal",
        "soniox_terminal_undelivered_audio",
    );
    stop_thread_exit.store(true, Ordering::Relaxed);
    let _ = stop_thread.join();
    result
}

enum StreamExit {
    Stopped,
    Reconnect,
}

/// A 4xx auth/config error must not be retried — it will just fail identically.
/// Only a credential problem is terminal. A capacity refusal is retryable, but
/// on a much longer interval — see `backoff_for_class` (LUM-0257).
fn is_non_retryable_error(err: &str) -> bool {
    classify_live_error(err) == LiveErrorClass::Auth
}

/// The start request. It carries no key: the key goes with the connection
/// (`soniox_connect_request`), and from 15 January 2027 Soniox refuses a
/// connection that sends its key only here (LUM-0337).
fn soniox_meeting_config(endpointing: Option<&SonioxEndpointing>) -> Value {
    let enabled = endpointing.is_some_and(|settings| settings.enabled);
    let mut config = json!({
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

/// The opening request, with the key in its `Authorization` header: the one
/// way Soniox takes every key the app holds, a managed temporary key (of either
/// of its two forms) as well as a user's own (LUM-0337). Never both the header
/// and the protocols list: Soniox refuses that.
///
/// A key tungstenite cannot write as a header, a control character other than
/// tab or any character outside ASCII (a pasted non-breaking space), is refused
/// here as a bad key. `HeaderValue::from_str` takes bytes above 127, and tungstenite's
/// own refusal of them reads as a passing fault, retried for minutes.
fn soniox_connect_request(endpoint: &str, api_key: &str) -> Result<Request, String> {
    let mut request = endpoint
        .into_client_request()
        .map_err(|e| format!("soniox URL: {e}"))?;
    let mut value = HeaderValue::from_str(&format!("Bearer {api_key}"))
        .ok()
        .filter(|value| value.to_str().is_ok())
        .ok_or_else(|| "soniox: invalid api key format".to_string())?;
    // Hidden from debug printing of the request. Trace logging of the opening
    // request is off in every build (the logger runs at Info).
    value.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, value);
    Ok(request)
}

async fn connect_soniox_ws(
    endpoint: &str,
    api_key: &str,
) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>, String> {
    let request = soniox_connect_request(endpoint, api_key)?;
    #[cfg(test)]
    if let Some(authority_and_path) = endpoint.strip_prefix("ws://127.0.0.1:") {
        let authority = format!(
            "127.0.0.1:{}",
            authority_and_path.split('/').next().unwrap_or_default()
        );
        let stream = TcpStream::connect(&authority)
            .await
            .map_err(|e| format!("soniox test connect: {e}"))?;
        // Set the buffer before the WebSocket handshake; changing it after the
        // loopback connection is established lets some kernels retain their
        // auto-tuned window and makes dead-peer tests host-dependent.
        let _ = socket2::SockRef::from(&stream).set_send_buffer_size(4 * 1_024);
        let (ws, _) = tokio_tungstenite::client_async(request, MaybeTlsStream::Plain(stream))
            .await
            .map_err(|e| format!("soniox test websocket connect: {e}"))?;
        return Ok(ws);
    }

    let (ws, _) = connect_async_with_config(
        request,
        Some(WebSocketConfig {
            max_message_size: Some(super::live_common::MAX_INBOUND_EVENT_BYTES),
            max_frame_size: Some(super::live_common::MAX_INBOUND_EVENT_BYTES),
            ..WebSocketConfig::default()
        }),
        true,
    )
    .await
    .map_err(|e| format!("soniox connect: {e}"))?;
    Ok(ws)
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
    carried_data: Arc<AtomicBool>,
    vocabulary_context: Option<String>,
) -> Result<StreamExit, String> {
    let endpoint = managed_wss_url.as_deref().unwrap_or(SONIOX_WS_URL);
    let connect = tokio::time::timeout(CONNECT_TIMEOUT, connect_soniox_ws(endpoint, &api_key));
    tokio::pin!(connect);
    let ws = tokio::select! {
        connected = &mut connect => {
            connected
                .map_err(|_| format!("soniox connect timed out after {CONNECT_TIMEOUT:?}"))??
        }
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::Reconnect);
        }
    };
    let (mut ws_tx, ws_rx) = ws.split();
    let pending_audio = new_pending_audio();

    // First frame: the JSON config. Raw PCM needs sample_rate + num_channels.
    let mut config = soniox_meeting_config(endpointing.as_ref());
    // A configured language biases recognition; "auto"/none lets Soniox
    // auto-detect and code-switch across languages (multilingual-first).
    if let Some(lang) = language
        .as_deref()
        .filter(|l| !l.is_empty() && *l != "auto")
    {
        config["language_hints"] = json!([lang]);
    }
    // Absent rather than empty when there is no library, so a user without one
    // gets exactly the request they got before this existed.
    if let Some(context) = vocabulary_context.as_deref().filter(|c| !c.is_empty()) {
        config["context"] = json!(context);
    }
    let send_config = tokio::time::timeout(
        UPLINK_WRITE_TIMEOUT,
        ws_tx.send(Message::Text(config.to_string())),
    );
    tokio::pin!(send_config);
    tokio::select! {
        result = &mut send_config => {
            result
                .map_err(|_| "soniox config write timed out".to_string())?
                .map_err(|e| format!("soniox config send: {e}"))?;
        }
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::Reconnect);
        }
    }

    let vendor_epoch = live_buffer
        .as_ref()
        .map(|buffer| buffer.begin_vendor_epoch("soniox"));
    if let (Some(buffer), Some(epoch)) = (live_buffer.as_ref(), vendor_epoch.as_ref()) {
        let _ = buffer.activate_soniox_boundary_epoch(epoch);
    }

    // The `<fin>` barrier must start when the finalize control is actually on
    // the wire — NOT when Stop is pressed. Arming it at Stop ran the deadline
    // concurrently with the ring flush, so any backlog larger than the deadline
    // could never drain in time (LUM-0090: 35 s backlog vs 15 s deadline).
    let (finalize_sent_tx, finalize_sent_rx) = tokio::sync::watch::channel(false);
    // Tells the receive side to save what it holds and end, when the send side ends first in the
    // middle of a session (LUM-0336).
    let (end_receiving, end_receiving_rx) = tokio::sync::watch::channel(false);
    let mut recv = tokio::spawn(receive_loop(
        ws_rx,
        app.clone(),
        meeting_id.clone(),
        live_buffer.clone(),
        vendor_epoch.clone(),
        SonioxReceiveSignals {
            finalize_sent: finalize_sent_rx,
            end_receiving: end_receiving_rx,
        },
        carried_data,
    ));

    let send = send_audio_loop(
        ws_tx,
        ring,
        native_rate,
        SonioxSendContext {
            uplink,
            live_buffer: live_buffer.clone(),
            finalize_sent: finalize_sent_tx,
            stop_signal: stop_signal.clone(),
            pending_audio: Arc::clone(&pending_audio),
        },
    );
    tokio::pin!(send);

    // HARD, UNCONDITIONAL bound on the whole session — not just on the stop
    // flush. `flush_and_finalize` is wrapped in a timeout, but that only covers
    // a socket that wedges *after* Stop was observed. The identical wedge one
    // statement earlier is not covered and is not reachable from inside either
    // loop: if `send_audio_loop`'s `feed`/`flush` pends (peer stopped reading ⇒
    // zero TCP window ⇒ indefinite write), the loop never reaches its
    // `stop_signal` check, so `flush_and_finalize` — and its timeout — is never
    // entered, `finalize_sent` is never armed, and `receive_loop` stays in its
    // untimed `drain_deadline == None` arm awaiting a peer that says nothing.
    // NEITHER arm below can then complete: `stop_and_join` blocks on `h.join()`
    // for the life of the process, `active_backend` is never cleared, and every
    // later recording is refused. That is the exact user-visible signature of
    // the 2026-07-28 incident ("recording works, captions never come back").
    //
    // This arm also turns `WORST_CASE_STOP_HOLD_MS` from an arithmetic claim
    // into an enforced bound. `ipc::transcription::KICKOFF_RETRY_BUDGET_MS` is
    // derived from that constant, so before this existed the derivation rested
    // on nothing the runtime actually guaranteed.
    let mut hard_stop_watch = stop_signal.clone();
    let hard_stop = async move {
        loop {
            let stopped = *hard_stop_watch.borrow();
            if stopped {
                break;
            }
            if hard_stop_watch.changed().await.is_err() {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(WORST_CASE_STOP_HOLD_MS)).await;
    };
    tokio::pin!(hard_stop);

    let result = tokio::select! {
        send_res = &mut send => {
            // At Stop, retain the receiver until Soniox acknowledges the
            // explicit finalization barrier or the bounded drain expires.
            if send_res.is_ok()
                && *stop_signal.borrow()
                && tokio::time::timeout(Duration::from_millis(FINAL_DRAIN_MS + DRAIN_RECV_MARGIN_MS), &mut recv)
                    .await
                    .is_err()
            {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("soniox_finalize_timeout");
                }
            }
            end_receive_side(&mut recv, &end_receiving, *stop_signal.borrow()).await;
            // Only at a real stop: mid-session reconnects legitimately have no
            // committed lines yet, and must not raise a dead-session error.
            if *stop_signal.borrow() {
                report_terminal_state(&app, live_buffer.as_ref());
            }
            match send_res {
                Ok(()) if *stop_signal.borrow() => Ok(StreamExit::Stopped),
                Ok(()) => Ok(StreamExit::Reconnect),
                Err(e) => Err(e),
            }
        }
        recv_res = &mut recv => {
            record_cancelled_pending_audio(
                &pending_audio,
                live_buffer.as_ref(),
                native_rate,
                "soniox_receive_cancelled_pending_audio",
            );
            if *stop_signal.borrow() {
                report_terminal_state(&app, live_buffer.as_ref());
            }
            match recv_res {
                Ok(Ok(())) if *stop_signal.borrow() => Ok(StreamExit::Stopped),
                Ok(Ok(())) => Ok(StreamExit::Reconnect),
                Ok(Err(e)) => Err(e),
                Err(e) => Err(format!("soniox recv join: {e}")),
            }
        }
        _ = &mut hard_stop => {
            // Dropping this `select!` drops the pinned send future, cancelling
            // whatever write was pended, and the abort below stops the receiver
            // so the socket is actually released.
            if let Some(buffer) = live_buffer.as_ref() {
                buffer.mark_stream_incomplete("soniox_stop_hold_exceeded");
            }
            record_cancelled_pending_audio(
                &pending_audio,
                live_buffer.as_ref(),
                native_rate,
                "soniox_stop_hold_cancelled_pending_audio",
            );
            log::error!(
                "[soniox] session still had not closed {WORST_CASE_STOP_HOLD_MS} ms after Stop — \
                 abandoning the socket so the streamer slot is released. Without this the \
                 process refuses every later recording."
            );
            if !recv.is_finished() {
                recv.abort();
            }
            report_terminal_state(&app, live_buffer.as_ref());
            Ok(StreamExit::Stopped)
        }
    };
    if let (Some(buffer), Some(epoch)) = (live_buffer.as_ref(), vendor_epoch.as_ref()) {
        buffer.close_epoch_turns(epoch, "soniox_socket_terminal");
        buffer.retire_soniox_boundary_epoch(epoch);
    }
    result
}

/// A send-loop iteration gap this large is a stall, not jitter, and is logged
/// with its cause split (socket-blocked vs runtime-starved).
const STALL_GAP: Duration = Duration::from_secs(2);

/// Stop-time flush budget, sized from the audio still in the ring rather than
/// fixed. The uplink shifts audio at roughly realtime, so `backlog + slack` is
/// the honest expectation; `MAX_STOP_FLUSH_MS` caps a socket that has stopped
/// accepting entirely.
fn stop_flush_budget(backlog_ms: i64) -> Duration {
    let needed = backlog_ms.max(0) as u64 + STOP_FLUSH_SLACK_MS;
    Duration::from_millis(needed.min(MAX_STOP_FLUSH_MS))
}

/// Drains the audio ring into Soniox as raw `s16le` binary frames.
///
/// Three properties this loop must hold, each of which was violated before:
/// the ring is bounded (decision 0001), the backlog is *reported* so the commit
/// seam can attribute latency to it, and shed audio is typed rather than silent.
struct SonioxSendContext {
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    finalize_sent: tokio::sync::watch::Sender<bool>,
    stop_signal: tokio::sync::watch::Receiver<bool>,
    pending_audio: Arc<std::sync::atomic::AtomicUsize>,
}

async fn send_audio_loop(
    mut ws_tx: WsSink,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    context: SonioxSendContext,
) -> Result<(), String> {
    let SonioxSendContext {
        uplink,
        live_buffer,
        finalize_sent,
        mut stop_signal,
        pending_audio,
    } = context;
    let frame_samples = uplink_frame_samples(native_rate);
    let cap_samples = samples_for_duration_ms(
        uplink_ring_cap_seconds(uplink.max_ring_seconds) * 1_000.0,
        native_rate,
    );
    let ceiling_samples = samples_for_duration_ms(
        uplink_ring_ceiling_seconds(uplink.max_ring_seconds) * 1_000.0,
        native_rate,
    );
    // An explicit skip-to-live keeps its own (tighter, user-chosen) threshold;
    // the unconditional bound above is the safety floor underneath it.
    let skip_threshold_samples =
        samples_for_duration_ms(uplink.skip_after_seconds * 1_000.0, native_rate);
    let skip_keep_samples = samples_for_duration_ms(uplink.skip_keep_ms as f64, native_rate);
    let cap_keep_samples = (cap_samples as f64 * UPLINK_SHED_KEEP_FRACTION).round() as usize;
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);
    let mut shed_gate = BacklogWarningGate::default();
    let mut stall_gate = BacklogWarningGate::default();
    let mut meter = UplinkDrainMeter::new();

    loop {
        report_hard_limit_drops(
            &ring,
            live_buffer.as_ref(),
            native_rate,
            "soniox_uplink_hard_limit",
        );
        if *stop_signal.borrow() {
            flush_and_finalize(
                &mut ws_tx,
                &ring,
                native_rate,
                frame_samples,
                live_buffer.as_ref(),
                &finalize_sent,
                &pending_audio,
            )
            .await;
            return Ok(());
        }

        if frame_samples > 0 {
            let mut queued_samples = ring.len();

            // Explicit user-enabled skip-to-live: jump to near-live early.
            if uplink.skip_to_live_enabled && queued_samples >= skip_threshold_samples {
                let skipped = ring.skip_to_live(skip_keep_samples);
                if skipped > 0 {
                    report_shed(
                        live_buffer.as_ref(),
                        skipped,
                        native_rate,
                        "soniox_dropped_audio",
                        meter.recent_rate(),
                        &mut shed_gate,
                    );
                }
                queued_samples = ring.len();
            }

            // Bound the ring (decision 0001). Not a flat cap: above the soft cap
            // we shed only what the measured drain rate says cannot clear inside
            // the recovery budget, so a recoverable excursion still costs delay
            // rather than words. Above the ceiling we shed regardless.
            if should_shed_uplink(
                queued_samples,
                cap_samples,
                ceiling_samples,
                native_rate,
                meter.recent_rate(),
            ) {
                let skipped = ring.skip_to_live(cap_keep_samples.min(cap_samples));
                if skipped > 0 {
                    report_shed(
                        live_buffer.as_ref(),
                        skipped,
                        native_rate,
                        "soniox_uplink_ring_overflow",
                        meter.recent_rate(),
                        &mut shed_gate,
                    );
                }
                queued_samples = ring.len();
            } else if queued_samples <= cap_samples / 2 {
                shed_gate.mark_recovered();
            }

            if let Some(buffer) = live_buffer.as_ref() {
                buffer.record_uplink_backlog_ms(samples_to_ms(queued_samples, native_rate));
            }

            // Cap the audio sent per wake so the bound above is re-evaluated
            // often. Draining the *entire* backlog in one pass means the ring is
            // only observed between passes, and a pass blocked on a slow socket
            // can span tens of seconds — during which the ring grows unchecked.
            // The native replay measured a 15 s peak against a 10 s ceiling from
            // exactly this. Speechmatics has always capped its per-wake sends
            // (`UPLINK_FLUSH_BATCHES`); Soniox had no equivalent.
            let backlog_frames = queued_samples
                .checked_div(frame_samples)
                .unwrap_or(0)
                .min(MAX_FRAMES_PER_WAKE);
            let mut queued_for_flush = 0usize;
            let mut drained_for_flush = 0usize;
            let mut blocked_this_iteration = Duration::ZERO;
            for _ in 0..backlog_frames {
                // Enforce the ceiling mid-drain too: a single blocked send is
                // long enough for the producer to overrun it.
                if ceiling_samples > 0 && ring.len() > ceiling_samples {
                    break;
                }
                let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                    break;
                };
                note_pending_audio(&pending_audio, samples.len());
                let audio_ms = samples_to_ms(samples.len(), native_rate).max(0) as u64;
                let payload = pcm16le_bytes(&samples, native_rate);
                let payload_bytes = payload.len();
                drained_for_flush = drained_for_flush.saturating_add(samples.len());
                let started = tokio::time::Instant::now();
                // `feed` queues without flushing; one flush per burst instead of
                // per frame turns N socket writes into one.
                if let Err(error) =
                    tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.feed(Message::Binary(payload)))
                        .await
                        .map_err(|_| "soniox uplink write timed out".to_string())
                        .and_then(|result| result.map_err(|e| e.to_string()))
                {
                    record_cancelled_pending_audio(
                        &pending_audio,
                        live_buffer.as_ref(),
                        native_rate,
                        "soniox_uplink_write_dropped_audio",
                    );
                    return Err(error);
                }
                queued_for_flush += 1;
                let elapsed = started.elapsed();
                blocked_this_iteration += elapsed;
                meter.record_feed(payload_bytes, audio_ms, elapsed);
            }
            if queued_for_flush > 0 {
                let started = tokio::time::Instant::now();
                if let Err(error) = tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.flush())
                    .await
                    .map_err(|_| "soniox uplink flush timed out".to_string())
                    .and_then(|result| result.map_err(|e| e.to_string()))
                {
                    record_cancelled_pending_audio(
                        &pending_audio,
                        live_buffer.as_ref(),
                        native_rate,
                        "soniox_uplink_flush_dropped_audio",
                    );
                    return Err(error);
                }
                acknowledge_pending_audio(&pending_audio, drained_for_flush);
                let elapsed = started.elapsed();
                blocked_this_iteration += elapsed;
                // Wire clock advances ONLY here: the bytes are now in the kernel
                // socket buffer. Persist it beside the tap clock so the next
                // failure can be attributed without the rotated log.
                meter.record_flush(elapsed);
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.record_uplink_send_blocked_ms(meter.blocked_ms());
                    buffer.record_uplink_wire(
                        meter.audio_ms_sent() as i64,
                        meter.bytes_written() as i64,
                    );
                    buffer.record_uplink_backlog_ms(samples_to_ms(ring.len(), native_rate));
                }
            }

            // Attribute a stalled iteration. This is the measurement the
            // existing logs cannot make: `arrival lag` stayed flat at ~9 s while
            // the tap itself crawled at 0.11–0.19x realtime, so nothing in the
            // record said whether the socket refused audio or the send loop
            // simply never got to run.
            let gap = meter.close_iteration(blocked_this_iteration);
            // LUM-0166: persist the split, not just log it. The verdict below is
            // gated at 2 s behind a 5 s rate limiter and lands in a rotating
            // log, so it cannot settle anything after the fact — and a gated
            // sample is how this project's retracted "median 5.0 s, n=6" was
            // produced. Recorded only when the ring had a full frame waiting at
            // wake: with an empty ring the gap is an idle wait, and scoring that
            // as starvation would bury the signal under the session's idle time.
            if backlog_frames > 0 {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.record_uplink_iteration(
                        gap.total.as_millis().min(i64::MAX as u128) as i64,
                        gap.blocked.as_millis().min(i64::MAX as u128) as i64,
                    );
                }
            }
            if gap.total >= STALL_GAP && stall_gate.should_warn(tokio::time::Instant::now()) {
                let starved = gap.starved();
                let cause = if gap.blocked > starved {
                    "SOCKET (vendor is not accepting audio)"
                } else {
                    "RUNTIME (send loop was runnable but not scheduled — head-of-line \
                     blocking from the shared current-thread runtime, not backpressure)"
                };
                log::warn!(
                    "[soniox] uplink stalled {:.1}s ({:.1}s blocked in socket, {:.1}s starved); \
                     backlog {:.2}s; wire clock {:.2}s delivered, {:.2}s taken from the ring but \
                     not yet accepted by the socket — dominant cause: {cause}",
                    gap.total.as_secs_f64(),
                    gap.blocked.as_secs_f64(),
                    starved.as_secs_f64(),
                    ring.len() as f64 / native_rate.max(1) as f64,
                    meter.audio_ms_sent() as f64 / 1_000.0,
                    meter.audio_ms_pending() as f64 / 1_000.0,
                );
            }

            if let Some(reading) = meter.poll_report(DRAIN_REPORT_INTERVAL) {
                let backlog_s = ring.len() as f64 / native_rate.max(1) as f64;
                if reading.interval_rate < STARVED_DRAIN_RATE || backlog_s >= 1.0 {
                    log::warn!(
                        "[soniox] uplink drain {:.2}x realtime (session {:.2}x, \
                         {:.0}% of wall time blocked on the socket); backlog {backlog_s:.2}s. \
                         Below 1.00x the backlog can only grow.",
                        reading.interval_rate,
                        reading.session_rate,
                        reading.blocked_fraction * 100.0,
                    );
                }
            }
        }

        let sleep = tokio::time::sleep(safety_wake);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    flush_and_finalize(
                        &mut ws_tx,
                        &ring,
                        native_rate,
                        frame_samples,
                        live_buffer.as_ref(),
                        &finalize_sent,
                        &pending_audio,
                    )
                    .await;
                    return Ok(());
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

/// Record shed audio as typed, durable evidence and log it at most once every
/// five seconds. Dropping audio is a product decision (0001), so it has to be
/// observable — never a silent hole.
fn report_shed(
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    skipped_samples: usize,
    native_rate: u32,
    signal: &str,
    drain_rate: Option<f64>,
    gate: &mut BacklogWarningGate,
) {
    let dropped_ms = samples_to_ms(skipped_samples, native_rate);
    if let Some(buffer) = live_buffer {
        buffer.record_dropped_audio(dropped_ms, signal);
    }
    if gate.should_warn(tokio::time::Instant::now()) {
        let rate = match drain_rate {
            Some(rate) => format!("{rate:.2}x realtime"),
            None => "unmeasured".to_string(),
        };
        log::warn!(
            "[soniox] uplink shed {:.2}s of captured audio to keep captions live \
             (drain {rate}; signal {signal}). The recording WAV is unaffected — this \
             window can be recovered by batch re-transcription.",
            dropped_ms as f64 / 1_000.0,
        );
    }
}

/// Drain every captured sample, then request one terminal finalization. The
/// `<fin>` acknowledgement is consumed by `receive_loop`; no periodic
/// finalization is used because Soniox documents its diarization trade-off.
///
/// The flush is bounded by `stop_flush_budget`. Previously it was unbounded
/// while the receiver's 15 s barrier was *already running*, so a large backlog
/// guaranteed the barrier expired before the finalize control was even sent.
/// `finalize_sent` is what now arms that barrier, so the two are sequential.
async fn flush_and_finalize(
    ws_tx: &mut WsSink,
    ring: &Arc<AudioRingBuffer>,
    native_rate: u32,
    frame_samples: usize,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    finalize_sent: &tokio::sync::watch::Sender<bool>,
    pending_samples: &std::sync::atomic::AtomicUsize,
) {
    let backlog_ms = samples_to_ms(ring.len(), native_rate);
    let budget = stop_flush_budget(backlog_ms);

    // HARD, UNCONDITIONAL bound — do not remove without replacing it.
    //
    // Every await in `drain_then_finalize` writes to a socket that can block
    // forever once the peer stops reading and the TCP window closes. Sequencing
    // the `<fin>` barrier behind the flush (which is what fixed LUM-0090) also
    // deleted the escape hatch that used to cover that: at HEAD the barrier was
    // armed on `stop_signal`, so the receiver's own expiry fired and
    // `stream_once`'s `select!` cancelled the pinned send future. Now the
    // receiver waits on `finalize_sent`, which a wedged write never reaches — so
    // NEITHER select arm can complete, `stop_and_join` blocks on `h.join()`
    // forever, `active_backend` is never cleared, and every later recording is
    // refused for the life of the process. That is strictly worse than the
    // 15 s trap it replaced, and it presents to the user identically.
    let drain_result = tokio::time::timeout(
        budget,
        drain_then_finalize(ws_tx, ring, native_rate, frame_samples, pending_samples),
    )
    .await;
    let failed = !matches!(drain_result, Ok(Ok(())));

    if failed {
        if let Some(buffer) = live_buffer {
            buffer.mark_stream_incomplete("soniox_stop_flush_wedged");
        }
        log::error!(
            "[soniox] stop-time flush wedged after {:.2}s — the socket stopped accepting writes; \
             abandoning the flush so the session can still close",
            budget.as_secs_f64(),
        );
    }

    // Anything removed from the ring but not covered by a successful socket
    // flush, plus anything still queued, never reached the vendor. The pending
    // counter survives cancellation of `drain_then_finalize`, so the in-flight
    // frame and any previously fed-but-unflushed frames are not silently lost.
    let pending = pending_samples.swap(0, Ordering::Relaxed);
    let undrained = ring.len();
    let lost = pending.saturating_add(undrained);
    if lost > 0 {
        let dropped_ms = samples_to_ms(lost, native_rate);
        ring.clear();
        if let Some(buffer) = live_buffer {
            buffer.record_dropped_audio(
                dropped_ms,
                if failed {
                    "soniox_stop_flush_wedged"
                } else {
                    "soniox_stop_flush_timeout"
                },
            );
        }
        log::warn!(
            "[soniox] stop-time flush budget expired with {:.2}s of captured audio undelivered",
            dropped_ms as f64 / 1_000.0,
        );
    }

    // Arm the receiver's `<fin>` barrier on EVERY path, wedged included. Leaving
    // it unarmed is precisely what converts a slow socket into a permanent,
    // process-wide stall.
    let _ = finalize_sent.send(true);
}

/// Test seams for the stop-wedge injector. The bound under test lives inside
/// `flush_and_finalize`, so the injector has to call the real function against a
/// real wedged socket — re-implementing it in the test would prove nothing.
#[cfg(test)]
pub(crate) fn stop_flush_budget_for_test(backlog_ms: i64) -> Duration {
    stop_flush_budget(backlog_ms)
}

#[cfg(test)]
pub(crate) async fn flush_and_finalize_for_test(
    ws_tx: &mut WsSink,
    ring: &Arc<AudioRingBuffer>,
    native_rate: u32,
    frame_samples: usize,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    finalize_sent: &tokio::sync::watch::Sender<bool>,
) {
    let pending_samples = std::sync::atomic::AtomicUsize::new(0);
    flush_and_finalize(
        ws_tx,
        ring,
        native_rate,
        frame_samples,
        live_buffer,
        finalize_sent,
        &pending_samples,
    )
    .await
}

/// The drain and the terminal finalize control, split out so the whole sequence
/// sits under one timeout in `flush_and_finalize`. Deliberately holds no
/// deadline of its own: checking a deadline *after* `try_drain_chunk` had
/// already removed a chunk from the ring silently ate that chunk and desynced
/// the tap from the vendor clock.
async fn drain_then_finalize(
    ws_tx: &mut WsSink,
    ring: &Arc<AudioRingBuffer>,
    native_rate: u32,
    frame_samples: usize,
    pending_samples: &std::sync::atomic::AtomicUsize,
) -> Result<(), String> {
    if frame_samples > 0 {
        while let Some(samples) = ring.try_drain_chunk(frame_samples) {
            pending_samples.fetch_add(samples.len(), Ordering::Relaxed);
            ws_tx
                .feed(Message::Binary(pcm16le_bytes(&samples, native_rate)))
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    let tail = ring.drain_all();
    if !tail.is_empty() {
        pending_samples.fetch_add(tail.len(), Ordering::Relaxed);
        ws_tx
            .feed(Message::Binary(pcm16le_bytes(&tail, native_rate)))
            .await
            .map_err(|e| e.to_string())?;
    }
    ws_tx
        .send(Message::Text(finalize_control_text()))
        .await
        .map_err(|e| e.to_string())?;
    ws_tx.flush().await.map_err(|e| e.to_string())?;
    pending_samples.store(0, Ordering::Relaxed);
    Ok(())
}

/// Counts the *shape* of a vendor's token stream, never its content.
///
/// LUM-0227 is blocked on one fact nothing in this repository records: which
/// side of a word this vendor puts its separating whitespace on. The stored
/// corpus is trimmed, the committed captures are at row level, and the
/// synthetic fixtures disagree with each other. Guessing produced a rule that
/// welded three speakers into one row before a test caught it.
///
/// Answering it needs a live session — but it does not need a single word of
/// what anybody said. Whether a token *begins* or *ends* with whitespace is the
/// whole question, and that is four counters. This deliberately records nothing
/// else: no text, no lengths, no timings, no speaker labels. There is nothing
/// here to leak, which is why it can be left switched on.
///
/// Reading the result: `leading` far exceeding `trailing` means the space
/// belongs to the first token of a new word; the reverse means it trails the
/// last token of the old one. `neither` counts the tokens that continue a word
/// under whichever convention wins — the ones this ticket exists to rejoin.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct TokenShapeCounts {
    total: u64,
    leading: u64,
    trailing: u64,
    both: u64,
    neither: u64,
}

impl TokenShapeCounts {
    fn observe(&mut self, token: &str) {
        // Control tokens are the vendor's punctuation for the protocol, not
        // speech, and counting them would bias the answer.
        if token.is_empty() || token == ENDPOINT_TOKEN || token == FINALIZE_TOKEN {
            return;
        }
        let leads = token.starts_with(char::is_whitespace);
        let trails = token.ends_with(char::is_whitespace);
        self.total += 1;
        match (leads, trails) {
            (true, true) => self.both += 1,
            (true, false) => self.leading += 1,
            (false, true) => self.trailing += 1,
            (false, false) => self.neither += 1,
        }
    }

    /// Emitted once when a stream ends, so a session leaves one line behind
    /// instead of a per-token trickle.
    fn report(&self) {
        if self.total == 0 {
            return;
        }
        log::info!(
            "[soniox] token whitespace shape (LUM-0227): total={} leading={} trailing={} both={} neither={}",
            self.total,
            self.leading,
            self.trailing,
            self.both,
            self.neither
        );
    }
}

/// One final token's extent inside the accumulator's `text`, kept so a
/// duration-cap flush can cut at the last provable word boundary instead of
/// wherever the clock happens to land (LUM-0244).
#[derive(Clone)]
struct AccumToken {
    /// Byte offset where this token starts inside `text`.
    start_byte: usize,
    /// Provider-normalized timing, when the vendor carried any.
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    leading_ws: bool,
    trailing_ws: bool,
    confidence: Option<f64>,
}

/// What a boundary flush commits: everything before the cut, with the timing,
/// confidence and lexical evidence that belong to the prefix only. The
/// accumulator keeps the remainder and continues accumulating into it.
struct FlushedPrefix {
    text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    speaker: Option<String>,
    language: Option<String>,
    confidence: Option<f64>,
    lexical_evidence: Vec<crate::db::TranscriptLexicalEvidenceJson>,
}

/// In-flight segment accumulated from Soniox final tokens until an endpoint
/// (`<end>`), a speaker change, or a long-enough already-final run closes it.
#[derive(Default)]
struct SegmentAccum {
    text: String,
    /// Per-token extents inside `text`, in arrival order. This is the raw
    /// fact the flushed row used to lose: `text` is trimmed at flush, so
    /// without per-token whitespace shapes there is no way to tell a word
    /// boundary from a mid-word cut once the seam has passed.
    tokens: std::collections::VecDeque<AccumToken>,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    /// Strictly validated normalized end retained only for boundary control.
    /// Transcript timing keeps its existing defensive normalization behavior.
    boundary_end_ms: Option<i64>,
    speaker: Option<String>,
    language: Option<String>,
    confidence_sum: f64,
    confidence_count: usize,
    lexical_evidence: Vec<crate::db::TranscriptLexicalEvidenceJson>,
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
    fn confidence(&self) -> Option<f64> {
        super::live_common::mean_provider_confidence(self.confidence_sum, self.confidence_count)
    }
    /// Append one final token verbatim, recording its extent and whitespace
    /// shape. Control tokens never reach this: the receive loop handles
    /// `<end>`/`<fin>` before the final-token branch.
    fn push_token(
        &mut self,
        token: &str,
        start_ms: Option<i64>,
        end_ms: Option<i64>,
        confidence: Option<f64>,
    ) {
        if token.is_empty() {
            return;
        }
        let start_byte = self.text.len();
        self.text.push_str(token);
        self.tokens.push_back(AccumToken {
            start_byte,
            start_ms,
            end_ms,
            leading_ws: token.starts_with(char::is_whitespace),
            trailing_ws: token.ends_with(char::is_whitespace),
            confidence,
        });
    }
    /// Index of the first token *after* the last provable word boundary, if
    /// one exists inside the accumulation.
    ///
    /// A boundary before token `i` is provable under either vendor whitespace
    /// convention: token `i - 1` ended with whitespace (trailing convention),
    /// or token `i` begins with whitespace (leading convention). Production
    /// Soniox uses the leading one, measured on a live session (LUM-0244):
    /// `total=139 leading=78 trailing=0 both=0 neither=61`. A token with no
    /// whitespace on either side continues a word and is never a boundary.
    /// The newest index this accumulation can be cut at without splitting a
    /// word — or a grapheme.
    ///
    /// Whitespace alone proved insufficient. Soniox tokenises Bengali *below*
    /// the grapheme cluster, emitting a consonant and its vowel sign as
    /// separate tokens, so a cut that whitespace called safe could still land
    /// between `জ` and `া` and commit a row beginning with a bare vowel sign
    /// (LUM-0253). A cut is only offered here when the remainder can stand on
    /// its own.
    fn last_word_boundary_index(&self) -> Option<usize> {
        (1..self.tokens.len()).rev().find(|&i| {
            let whitespace_separated = self.tokens[i - 1].trailing_ws || self.tokens[i].leading_ws;
            whitespace_separated && !self.cut_would_orphan_a_mark(i)
        })
    }

    /// Whether cutting before token `i` would leave the remainder starting with
    /// a character that cannot begin text.
    fn cut_would_orphan_a_mark(&self, index: usize) -> bool {
        let cut_byte = self.tokens[index].start_byte;
        self.text
            .get(cut_byte..)
            .is_some_and(starts_with_combining_mark)
    }
    /// True when the accumulation ends on a provable word boundary all by
    /// itself: the newest token carried trailing whitespace, so nothing after
    /// it can still be mid-word. Under the leading convention this is always
    /// false, which is what the boundary *index* above is for.
    fn ends_at_word_boundary(&self) -> bool {
        self.tokens.back().is_some_and(|token| token.trailing_ws)
    }
    /// Split at `last_word_boundary_index`: the returned prefix is complete
    /// words only, ready to commit; `self` keeps the remainder — the last
    /// word still in flight — with its own timing, confidence and evidence.
    fn split_for_boundary_flush(&mut self, index: usize) -> FlushedPrefix {
        let cut_byte = self.tokens[index].start_byte;
        let flushed_text = self.text[..cut_byte].to_string();
        let remainder_text = self.text[cut_byte..].to_string();
        let flushed_tokens: Vec<AccumToken> = self.tokens.drain(..index).collect();
        // The prefix ends with its own last token, not the accumulation's.
        let prefix_end = flushed_tokens
            .iter()
            .rev()
            .find_map(|token| token.end_ms)
            .or(self.end_ms);
        let remainder_start = self
            .tokens
            .front()
            .and_then(|token| token.start_ms)
            .or(self.start_ms);
        let mut prefix_sum = 0.0f64;
        let mut prefix_count = 0usize;
        for token in &flushed_tokens {
            if let Some(confidence) = token.confidence {
                prefix_sum += confidence;
                prefix_count += 1;
            }
        }
        self.confidence_sum -= prefix_sum;
        self.confidence_count -= prefix_count;
        // Evidence is per-token and starts at the boundary token's start:
        // everything earlier belongs to the prefix.
        let boundary_start = self.tokens.front().and_then(|token| token.start_ms);
        let flushed_evidence = match boundary_start {
            Some(boundary) => {
                let (flushed, remainder): (Vec<_>, Vec<_>) =
                    std::mem::take(&mut self.lexical_evidence)
                        .into_iter()
                        .partition(|e| e.start_ms < boundary);
                self.lexical_evidence = remainder;
                flushed
            }
            None => std::mem::take(&mut self.lexical_evidence),
        };
        let prefix = FlushedPrefix {
            text: flushed_text,
            start_ms: self.start_ms,
            end_ms: prefix_end,
            speaker: self.speaker.clone(),
            language: self.language.clone(),
            confidence: super::live_common::mean_provider_confidence(prefix_sum, prefix_count),
            lexical_evidence: flushed_evidence,
        };
        self.text = remainder_text;
        self.start_ms = remainder_start;
        // `end_ms`/`boundary_end_ms` describe the newest token either way, so
        // they stay; `speaker`/`language` stay because a duration-cap split
        // happens inside one vendor-declared speaker run.
        prefix
    }
}

#[cfg(test)]
impl SegmentAccum {
    /// Build an accumulator the way the receive loop builds it — token by
    /// token — so tests exercise the same boundary bookkeeping production
    /// does. Timings are per token; the segment-level start/end come from
    /// the first and last token.
    fn for_test(tokens: &[(&str, i64, i64)]) -> SegmentAccum {
        let mut seg = SegmentAccum {
            speaker: Some("1".into()),
            language: Some("en".into()),
            ..Default::default()
        };
        for (text, start, end) in tokens {
            seg.push_token(text, Some(*start), Some(*end), None);
        }
        seg.start_ms = tokens.first().map(|(_, start, _)| *start);
        seg.end_ms = tokens.last().map(|(_, _, end)| *end);
        seg.boundary_end_ms = seg.end_ms;
        seg
    }
}

/// Why `flush_segment` is closing the in-flight run right now.
///
/// LUM-0244's mid-word handling hinges entirely on this: exactly one of these
/// reasons is a boundary Lumen invented rather than one the vendor or the
/// stream itself declared, and only an invented boundary can fall inside a
/// word. Soniox says a word ended at an `<end>` endpoint, at the `<fin>`
/// handshake, and at a speaker switch (a different mouth); the stream saying
/// it is ending is stronger evidence still. `DurationCap` — the
/// `MAX_FINAL_RUN_MS_BEFORE_FLUSH` storage-only flush — is the only one of
/// these Lumen chose, and it is chosen by a clock, not by anything the vendor
/// or the speaker said about the word underneath it. `flush_segment` cuts it
/// at the last provable word boundary inside the accumulation, deferring only
/// a boundary-free single word and only up to `MAX_MID_WORD_DEFER_MS` — see
/// that constant, `SegmentAccum::last_word_boundary_index`, and
/// `push_final_segment_with_turn_evidence`'s `continues_previous_word`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SonioxFlushReason {
    /// The `MAX_FINAL_RUN_MS_BEFORE_FLUSH` storage-only flush. The only
    /// boundary this file invents, and the only one eligible to have landed
    /// mid-word.
    DurationCap,
    /// Soniox's `<end>` endpoint token: the vendor said a sentence ended.
    Endpoint,
    /// Soniox's `<fin>` finalize token: the terminal handshake.
    Finalize,
    /// A different speaker token arrived inside a final.
    SpeakerSwitch,
    /// The stream itself is ending or being torn down: drain timeout, socket
    /// close, a receive or provider error, or the vendor's `finished` flag.
    StreamEnd,
}

impl SonioxFlushReason {
    /// True only for the one boundary Lumen invents. Every other reason is a
    /// vendor- or stream-signalled close, and a word certainly ended there.
    fn may_land_mid_word(self) -> bool {
        matches!(self, SonioxFlushReason::DurationCap)
    }
}

fn should_flush_final_run(seg: &SegmentAccum, saw_final_token: bool) -> bool {
    saw_final_token && seg.duration_ms() >= MAX_FINAL_RUN_MS_BEFORE_FLUSH
}

fn lexical_evidence_from_final_token(
    token: &Value,
) -> Option<crate::db::TranscriptLexicalEvidenceJson> {
    let text = token.get("text").and_then(Value::as_str)?;
    // LUM-0131: reject decoder control tokens defensively, so a future model
    // change cannot reintroduce the ElevenLabs leak on this adapter.
    if text.trim().is_empty() || super::live_common::is_provider_control_token(text) {
        return None;
    }
    let start_ms = token.get("start_ms").and_then(Value::as_i64)?;
    let end_ms = token.get("end_ms").and_then(Value::as_i64)?;
    Some(crate::db::TranscriptLexicalEvidenceJson {
        text: text.to_string(),
        start_ms,
        end_ms,
        score: super::live_common::provider_confidence(
            token.get("confidence").and_then(Value::as_f64),
        ),
    })
}

/// Surface a genuinely dead stream to the user instead of handing them an empty
/// transcript. "Delayed" and "stalled" are already visible as lag; "produced
/// nothing" was not visible anywhere until post-processing failed much later.
fn report_terminal_state<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
) {
    let Some(buffer) = live_buffer else {
        return;
    };
    if buffer.committed_line_count() > 0 {
        return;
    }
    let evidence = buffer.stream_evidence_snapshot();
    // No audio was ever sent ⇒ dead session, not a silent room. Distinguishing
    // these two is the whole point of the completion evidence.
    let sent_ms = evidence.sent_audio_ms.unwrap_or(0);
    if sent_ms <= 0 {
        return;
    }
    buffer.mark_stream_incomplete("soniox_no_committed_lines");
    let detail = if evidence.dropped_audio_ms > 0 {
        format!(
            "no transcript lines were produced for {:.0}s of audio ({:.0}s could not be \
             delivered to Soniox in time)",
            sent_ms as f64 / 1_000.0,
            evidence.dropped_audio_ms as f64 / 1_000.0,
        )
    } else {
        format!(
            "no transcript lines were produced for {:.0}s of audio (completion state: {})",
            sent_ms as f64 / 1_000.0,
            evidence.completion_state,
        )
    };
    log::error!("[soniox] {detail}");
    emit_nonblocking(app, "transcription-error", detail);
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SonioxBoundaryObservation {
    observation_sequence: u64,
    at_ms: i64,
    stability: BoundaryStability,
}

/// Adapter-local label comparison. Raw labels never leave this object; its
/// only output is a label-free change position for the local acoustic engine.
#[derive(Default)]
struct SonioxBoundaryComparison {
    response_sequence: u64,
    final_label: Option<String>,
    pending: Option<PendingSonioxBoundaryTransition>,
    last_clock_ms: Option<i64>,
    last_cut_ms: Option<i64>,
}

struct PendingSonioxBoundaryTransition {
    old_label: String,
    new_label: String,
    at_ms: i64,
    last_observation_sequence: u64,
}

#[derive(Clone, Copy)]
enum SonioxFinalEffect {
    Seed,
    Same,
    Change,
}

#[derive(Clone, Copy)]
enum SonioxProvisionalEffect {
    Same,
    Start,
    Confirm,
}

#[derive(Clone, Copy)]
struct ValidatedSonioxCandidate<Effect> {
    effect: Effect,
    effective_at_ms: Option<i64>,
}

impl SonioxBoundaryComparison {
    fn try_begin_response(&mut self) -> Option<u64> {
        let next = self.response_sequence.checked_add(1)?;
        self.response_sequence = next;
        Some(next)
    }

    #[cfg(test)]
    fn begin_response(&mut self) -> u64 {
        self.try_begin_response().unwrap_or(0)
    }

    fn clock_candidate_is_valid(&self, at_ms: Option<i64>, clock_ms: i64) -> bool {
        if clock_ms < 0 || self.last_clock_ms.is_some_and(|last| clock_ms < last) {
            return false;
        }
        if let Some(cut_ms) = at_ms {
            let Some(maximum) = clock_ms.checked_add(250) else {
                return false;
            };
            let minimum = clock_ms.saturating_sub(12_000);
            if cut_ms <= 0
                || cut_ms < minimum
                || cut_ms > maximum
                || self.last_cut_ms.is_some_and(|last| cut_ms < last)
            {
                return false;
            }
        }
        true
    }

    fn commit_clock_candidate(&mut self, at_ms: Option<i64>, clock_ms: i64) {
        if let Some(cut_ms) = at_ms {
            self.last_cut_ms = Some(cut_ms);
        }
        self.last_clock_ms = Some(clock_ms);
    }

    fn validate_final_candidate(
        &self,
        observation_sequence: u64,
        label: &str,
        raw_at_ms: Option<i64>,
    ) -> Option<ValidatedSonioxCandidate<SonioxFinalEffect>> {
        if observation_sequence == 0 || observation_sequence > self.response_sequence {
            return None;
        }
        let Some(previous) = self.final_label.as_deref() else {
            if raw_at_ms.is_some_and(|at_ms| at_ms < 0) {
                return None;
            }
            return Some(ValidatedSonioxCandidate {
                effect: SonioxFinalEffect::Seed,
                effective_at_ms: raw_at_ms,
            });
        };
        if previous == label {
            if raw_at_ms.is_some_and(|at_ms| at_ms < 0) {
                return None;
            }
            return Some(ValidatedSonioxCandidate {
                effect: SonioxFinalEffect::Same,
                effective_at_ms: raw_at_ms,
            });
        }
        let effective_at_ms = self
            .pending
            .as_ref()
            .filter(|pending| pending.old_label == previous && pending.new_label == label)
            .map(|pending| pending.at_ms)
            .or_else(|| raw_at_ms.filter(|at_ms| *at_ms >= 0))?;
        Some(ValidatedSonioxCandidate {
            effect: SonioxFinalEffect::Change,
            effective_at_ms: Some(effective_at_ms),
        })
    }

    fn validate_provisional_candidate(
        &self,
        observation_sequence: u64,
        label: &str,
        raw_at_ms: Option<i64>,
    ) -> Option<ValidatedSonioxCandidate<SonioxProvisionalEffect>> {
        if observation_sequence == 0 || observation_sequence > self.response_sequence {
            return None;
        }
        let previous = self.final_label.as_deref()?;
        if previous == label {
            if raw_at_ms.is_some_and(|at_ms| at_ms < 0) {
                return None;
            }
            return Some(ValidatedSonioxCandidate {
                effect: SonioxProvisionalEffect::Same,
                effective_at_ms: raw_at_ms,
            });
        }
        if let Some(pending) = self
            .pending
            .as_ref()
            .filter(|pending| pending.old_label == previous && pending.new_label == label)
        {
            return (observation_sequence > pending.last_observation_sequence).then_some(
                ValidatedSonioxCandidate {
                    effect: SonioxProvisionalEffect::Confirm,
                    effective_at_ms: Some(pending.at_ms),
                },
            );
        }
        Some(ValidatedSonioxCandidate {
            effect: SonioxProvisionalEffect::Start,
            effective_at_ms: Some(raw_at_ms.filter(|at_ms| *at_ms >= 0)?),
        })
    }

    fn apply_final_candidate(
        &mut self,
        candidate: ValidatedSonioxCandidate<SonioxFinalEffect>,
        observation_sequence: u64,
        label: &str,
    ) -> Vec<SonioxBoundaryObservation> {
        match candidate.effect {
            SonioxFinalEffect::Seed => {
                self.final_label = Some(label.to_string());
                self.pending = None;
                Vec::new()
            }
            SonioxFinalEffect::Same => {
                self.pending = None;
                Vec::new()
            }
            SonioxFinalEffect::Change => {
                self.final_label = Some(label.to_string());
                self.pending = None;
                vec![SonioxBoundaryObservation {
                    observation_sequence,
                    at_ms: candidate.effective_at_ms.unwrap_or_default(),
                    stability: BoundaryStability::Final,
                }]
            }
        }
    }

    fn apply_provisional_candidate(
        &mut self,
        candidate: ValidatedSonioxCandidate<SonioxProvisionalEffect>,
        observation_sequence: u64,
        label: &str,
    ) -> Vec<SonioxBoundaryObservation> {
        match candidate.effect {
            SonioxProvisionalEffect::Same => {
                self.pending = None;
                Vec::new()
            }
            SonioxProvisionalEffect::Confirm => {
                let at_ms = candidate.effective_at_ms.unwrap_or_default();
                let previous = self.final_label.clone().unwrap_or_default();
                self.pending = Some(PendingSonioxBoundaryTransition {
                    old_label: previous,
                    new_label: label.to_string(),
                    at_ms,
                    last_observation_sequence: observation_sequence,
                });
                vec![SonioxBoundaryObservation {
                    observation_sequence,
                    at_ms,
                    stability: BoundaryStability::Provisional,
                }]
            }
            SonioxProvisionalEffect::Start => {
                let previous = self.final_label.clone().unwrap_or_default();
                let at_ms = candidate.effective_at_ms.unwrap_or_default();
                self.pending = Some(PendingSonioxBoundaryTransition {
                    old_label: previous,
                    new_label: label.to_string(),
                    at_ms,
                    last_observation_sequence: observation_sequence,
                });
                vec![SonioxBoundaryObservation {
                    observation_sequence,
                    at_ms,
                    stability: BoundaryStability::Provisional,
                }]
            }
        }
    }

    fn observe_final_at_clock(
        &mut self,
        observation_sequence: u64,
        label: Option<&str>,
        at_ms: Option<i64>,
        clock_ms: i64,
    ) -> Vec<SonioxBoundaryObservation> {
        let Some(label) = Self::valid_label(label) else {
            return Vec::new();
        };
        let Some(candidate) = self.validate_final_candidate(observation_sequence, label, at_ms)
        else {
            return Vec::new();
        };
        if !self.clock_candidate_is_valid(candidate.effective_at_ms, clock_ms) {
            return Vec::new();
        }
        self.commit_clock_candidate(candidate.effective_at_ms, clock_ms);
        self.apply_final_candidate(candidate, observation_sequence, label)
    }

    fn observe_provisional_at_clock(
        &mut self,
        observation_sequence: u64,
        label: Option<&str>,
        at_ms: Option<i64>,
        clock_ms: i64,
    ) -> Vec<SonioxBoundaryObservation> {
        let Some(label) = Self::valid_label(label) else {
            return Vec::new();
        };
        let Some(candidate) =
            self.validate_provisional_candidate(observation_sequence, label, at_ms)
        else {
            return Vec::new();
        };
        if !self.clock_candidate_is_valid(candidate.effective_at_ms, clock_ms) {
            return Vec::new();
        }
        self.commit_clock_candidate(candidate.effective_at_ms, clock_ms);
        self.apply_provisional_candidate(candidate, observation_sequence, label)
    }

    #[cfg(test)]
    fn exhaust_response_sequence_for_test(&mut self) {
        self.response_sequence = u64::MAX;
    }

    fn valid_label(label: Option<&str>) -> Option<&str> {
        let label = label?.trim();
        (!label.is_empty() && label.len() <= 64 && label.is_ascii()).then_some(label)
    }

    fn observe_final(
        &mut self,
        observation_sequence: u64,
        label: Option<&str>,
        at_ms: Option<i64>,
    ) -> Vec<SonioxBoundaryObservation> {
        let Some(label) = Self::valid_label(label) else {
            return Vec::new();
        };
        let Some(candidate) = self.validate_final_candidate(observation_sequence, label, at_ms)
        else {
            return Vec::new();
        };
        self.apply_final_candidate(candidate, observation_sequence, label)
    }

    fn observe_provisional(
        &mut self,
        observation_sequence: u64,
        label: Option<&str>,
        at_ms: Option<i64>,
    ) -> Vec<SonioxBoundaryObservation> {
        let Some(label) = Self::valid_label(label) else {
            return Vec::new();
        };
        let Some(candidate) =
            self.validate_provisional_candidate(observation_sequence, label, at_ms)
        else {
            return Vec::new();
        };
        self.apply_provisional_candidate(candidate, observation_sequence, label)
    }

    #[cfg(test)]
    fn observe_control(&mut self, _control: &str) -> Vec<SonioxBoundaryObservation> {
        Vec::new()
    }
}

/// Compare one parsed Soniox response in the same causal order as the relay:
/// all finalized transitions first, then only the newest provisional run.
/// Historical provisional runs are caption material, not durable boundary
/// candidates, because a later run in the same revision supersedes them.
fn observe_direct_response_boundaries_with_clock(
    comparison: &mut SonioxBoundaryComparison,
    observation_sequence: u64,
    tokens: &[Value],
    initial_final_end_ms: Option<i64>,
    clock_ms: Option<i64>,
    mut normalize_time: impl FnMut(i64) -> Option<i64>,
) -> Vec<SonioxBoundaryObservation> {
    let mut observations = Vec::new();
    let mut finalized_end_ms = initial_final_end_ms;

    for token in tokens {
        if !token
            .get("is_final")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let text = token.get("text").and_then(Value::as_str).unwrap_or("");
        if text == ENDPOINT_TOKEN || text == FINALIZE_TOKEN {
            finalized_end_ms = None;
            continue;
        }
        let speaker = token
            .get("speaker")
            .map(|speaker| match speaker {
                Value::String(speaker) => speaker.clone(),
                other => other.to_string(),
            })
            .filter(|speaker| !speaker.is_empty() && speaker != "null");
        let boundary_at_ms = finalized_end_ms.or_else(|| {
            token
                .get("start_ms")
                .and_then(Value::as_i64)
                .and_then(&mut normalize_time)
        });
        observations.extend(if let Some(clock_ms) = clock_ms {
            comparison.observe_final_at_clock(
                observation_sequence,
                speaker.as_deref(),
                boundary_at_ms,
                clock_ms,
            )
        } else {
            comparison.observe_final(observation_sequence, speaker.as_deref(), boundary_at_ms)
        });
        if let Some(end_ms) = token
            .get("end_ms")
            .and_then(Value::as_i64)
            .and_then(&mut normalize_time)
        {
            finalized_end_ms = Some(end_ms);
        }
    }

    if let Some(latest) = provisional_speaker_spans(tokens).last() {
        observations.extend(if let Some(clock_ms) = clock_ms {
            comparison.observe_provisional_at_clock(
                observation_sequence,
                latest.speaker.as_deref(),
                finalized_end_ms,
                clock_ms,
            )
        } else {
            comparison.observe_provisional(
                observation_sequence,
                latest.speaker.as_deref(),
                finalized_end_ms,
            )
        });
    }
    observations
}

#[cfg(test)]
fn observe_direct_response_boundaries(
    comparison: &mut SonioxBoundaryComparison,
    observation_sequence: u64,
    tokens: &[Value],
    initial_final_end_ms: Option<i64>,
    normalize_time: impl FnMut(i64) -> Option<i64>,
) -> Vec<SonioxBoundaryObservation> {
    observe_direct_response_boundaries_with_clock(
        comparison,
        observation_sequence,
        tokens,
        initial_final_end_ms,
        None,
        normalize_time,
    )
}

fn submit_boundary_observations(
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
    observations: Vec<SonioxBoundaryObservation>,
) {
    let (Some(buffer), Some(epoch)) = (live_buffer, vendor_epoch) else {
        return;
    };
    for observation in observations {
        let _ = buffer.observe_soniox_boundary(
            epoch,
            observation.observation_sequence,
            observation.at_ms,
            observation.stability,
        );
    }
}

struct SonioxReceiveSignals {
    finalize_sent: tokio::sync::watch::Receiver<bool>,
    end_receiving: tokio::sync::watch::Receiver<bool>,
}

async fn receive_loop<R: tauri::Runtime>(
    mut ws_rx: WsSource,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<VendorEpoch>,
    signals: SonioxReceiveSignals,
    carried_data: Arc<AtomicBool>,
) -> Result<(), String> {
    let SonioxReceiveSignals {
        mut finalize_sent,
        mut end_receiving,
    } = signals;
    let mut seg = SegmentAccum::default();
    // False once the sender of `end_receiving` is gone, so its branch stops waking the loop.
    let mut end_open = true;
    // False once the sender of `finalize_sent` is gone with no finalize sent. Stop sends `true`
    // before its sender goes (`flush_and_finalize`), so a sender gone without it means the send
    // side ended first, and that end is not Stop's: arming Stop's drain there kept the loop from
    // ever hearing `end_receiving` (LUM-0336, its first review).
    let mut finalize_open = true;
    let mut active_provider_token: Option<String> = None;
    let mut drain_deadline = None;
    let mut boundary_comparison = SonioxBoundaryComparison::default();
    // Shape only, never content — see `TokenShapeCounts`. Reported once when
    // this stream ends.
    let mut token_shape = TokenShapeCounts::default();
    // The words Soniox had heard but not confirmed as of its last message (LUM-0336).
    let mut unconfirmed: Vec<Value> = Vec::new();

    loop {
        let msg = if let Some(deadline) = drain_deadline {
            tokio::select! {
                biased;
                m = ws_rx.next() => m,
                _ = tokio::time::sleep_until(deadline) => {
                    log::warn!("[soniox] stop-time finalization drain expired");
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.mark_stream_incomplete("soniox_finalize_timeout");
                    }
                    keep_unconfirmed_words(
                        &mut unconfirmed,
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        vendor_epoch.as_ref(),
                        &mut seg,
                        &mut active_provider_token,
                        &mut token_shape,
                    );
                    flush_segment(
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        &mut seg,
                        vendor_epoch.as_ref(),
                        active_provider_token.as_deref(),
                        SonioxFlushReason::StreamEnd,
                    );
                    token_shape.report();
                    return Ok(());
                }
            }
        } else {
            tokio::select! {
                biased;
                changed = finalize_sent.changed(), if finalize_open => {
                    // Armed by `flush_and_finalize` once the ring is drained and
                    // the finalize control is flushed — so this budget is spent
                    // entirely on waiting for `<fin>`, never on the drain.
                    match changed {
                        // A gone sender is read by its last value: a finalize sent before it went
                        // still arms the drain (LUM-0336, its second review).
                        Ok(()) | Err(_) if *finalize_sent.borrow() => {
                            drain_deadline = Some(
                                tokio::time::Instant::now() + Duration::from_millis(FINAL_DRAIN_MS),
                            );
                        }
                        Ok(()) => {}
                        Err(_) => finalize_open = false,
                    }
                    continue;
                }
                m = ws_rx.next() => m,
                // After any message already waiting: the send side ended first (LUM-0336).
                ended = end_receiving.changed(), if end_open => {
                    if ended.is_err() {
                        end_open = false;
                        continue;
                    }
                    if !*end_receiving.borrow() {
                        continue;
                    }
                    keep_unconfirmed_words(
                        &mut unconfirmed,
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        vendor_epoch.as_ref(),
                        &mut seg,
                        &mut active_provider_token,
                        &mut token_shape,
                    );
                    flush_segment(
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        &mut seg,
                        vendor_epoch.as_ref(),
                        active_provider_token.as_deref(),
                        SonioxFlushReason::StreamEnd,
                    );
                    token_shape.report();
                    return Ok(());
                }
            }
        };

        let Some(msg) = msg else {
            // Socket closed by server.
            if let Some(buffer) = live_buffer.as_ref() {
                if drain_deadline.is_some() {
                    buffer.mark_stream_incomplete("soniox_socket_closed_before_barrier");
                } else {
                    buffer.note_stream_degradation("soniox_socket_closed");
                }
            }
            keep_unconfirmed_words(
                &mut unconfirmed,
                &app,
                &meeting_id,
                live_buffer.as_ref(),
                vendor_epoch.as_ref(),
                &mut seg,
                &mut active_provider_token,
                &mut token_shape,
            );
            flush_segment(
                &app,
                &meeting_id,
                live_buffer.as_ref(),
                &mut seg,
                vendor_epoch.as_ref(),
                active_provider_token.as_deref(),
                SonioxFlushReason::StreamEnd,
            );
            token_shape.report();
            return Ok(());
        };
        let msg = match msg {
            Ok(message) => message,
            Err(error) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("soniox_receive_error");
                }
                keep_unconfirmed_words(
                    &mut unconfirmed,
                    &app,
                    &meeting_id,
                    live_buffer.as_ref(),
                    vendor_epoch.as_ref(),
                    &mut seg,
                    &mut active_provider_token,
                    &mut token_shape,
                );
                flush_segment(
                    &app,
                    &meeting_id,
                    live_buffer.as_ref(),
                    &mut seg,
                    vendor_epoch.as_ref(),
                    active_provider_token.as_deref(),
                    SonioxFlushReason::StreamEnd,
                );
                return Err(format!("soniox recv: {error}"));
            }
        };
        let text = match msg {
            Message::Text(t) => {
                // Evidence that this connection actually worked, which is what
                // decides whether a later drop is a fresh outage or the
                // continuation of one (LUM-0248).
                carried_data.store(true, Ordering::Release);
                t
            }
            Message::Close(_) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    if drain_deadline.is_some() {
                        buffer.mark_stream_incomplete("soniox_socket_closed_before_barrier");
                    } else {
                        buffer.note_stream_degradation("soniox_socket_closed");
                    }
                }
                keep_unconfirmed_words(
                    &mut unconfirmed,
                    &app,
                    &meeting_id,
                    live_buffer.as_ref(),
                    vendor_epoch.as_ref(),
                    &mut seg,
                    &mut active_provider_token,
                    &mut token_shape,
                );
                flush_segment(
                    &app,
                    &meeting_id,
                    live_buffer.as_ref(),
                    &mut seg,
                    vendor_epoch.as_ref(),
                    active_provider_token.as_deref(),
                    SonioxFlushReason::StreamEnd,
                );
                token_shape.report();
                return Ok(());
            }
            _ => continue,
        };

        let v: Value = match parse_bounded_provider_json(&text) {
            Ok(v) => v,
            Err(_) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("soniox_provider_event_rejected");
                }
                continue;
            }
        };
        let observation_sequence = boundary_comparison.try_begin_response();
        if observation_sequence.is_none() {
            if let (Some(buffer), Some(epoch)) = (live_buffer.as_ref(), vendor_epoch.as_ref()) {
                buffer.retire_soniox_boundary_epoch(epoch);
            }
        }

        if let Some(buffer) = live_buffer.as_ref() {
            let mut final_audio_ms = v
                .get("final_audio_proc_ms")
                .and_then(Value::as_i64)
                .unwrap_or(-1);
            let mut total_audio_ms = v
                .get("total_audio_proc_ms")
                .and_then(Value::as_i64)
                .unwrap_or(-1);
            if let Some(epoch) = vendor_epoch.as_ref() {
                if final_audio_ms >= 0 {
                    final_audio_ms = buffer.normalize_provider_ms(epoch, final_audio_ms);
                }
                if total_audio_ms >= 0 {
                    total_audio_ms = buffer.normalize_provider_ms(epoch, total_audio_ms);
                }
            }
            if final_audio_ms >= 0 || total_audio_ms >= 0 {
                buffer.record_provider_audio_progress(final_audio_ms, total_audio_ms);
            }
        }

        if v.get("error_code").is_some_and(|code| !code.is_null())
            || v.get("error_type").is_some_and(|kind| !kind.is_null())
        {
            let code = v
                .get("error_code")
                .and_then(Value::as_i64)
                .map(|code| code.to_string());
            let kind = v
                .get("error_type")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or(code)
                .unwrap_or_else(|| "error".to_string());
            let msg = v
                .get("error_message")
                .and_then(|m| m.as_str())
                .unwrap_or("unknown");
            if let Some(buffer) = live_buffer.as_ref() {
                buffer.mark_stream_incomplete(&super::live_common::stable_stream_signal(
                    "soniox",
                    Some(&kind),
                ));
            }
            keep_unconfirmed_words(
                &mut unconfirmed,
                &app,
                &meeting_id,
                live_buffer.as_ref(),
                vendor_epoch.as_ref(),
                &mut seg,
                &mut active_provider_token,
                &mut token_shape,
            );
            flush_segment(
                &app,
                &meeting_id,
                live_buffer.as_ref(),
                &mut seg,
                vendor_epoch.as_ref(),
                active_provider_token.as_deref(),
                SonioxFlushReason::StreamEnd,
            );
            return Err(super::live_common::vendor_error_text("soniox", &kind, msg));
        }

        let tokens = v.get("tokens").and_then(|t| t.as_array());
        let boundary_clock_ms = live_buffer
            .as_ref()
            .and_then(|buffer| buffer.turn_tap_stream_end_for_boundary_planner());
        if let (Some(tokens), Some(observation_sequence), Some(clock_ms)) =
            (tokens, observation_sequence, boundary_clock_ms)
        {
            let observations = observe_direct_response_boundaries_with_clock(
                &mut boundary_comparison,
                observation_sequence,
                tokens,
                seg.boundary_end_ms,
                Some(clock_ms),
                |time| {
                    if time < 0 {
                        return None;
                    }
                    Some(match (live_buffer.as_ref(), vendor_epoch.as_ref()) {
                        (Some(buffer), Some(epoch)) => buffer.normalize_provider_ms(epoch, time),
                        _ => time,
                    })
                },
            );
            submit_boundary_observations(live_buffer.as_ref(), vendor_epoch.as_ref(), observations);
        }
        // Provisional (non-final) text for the live partial caption, cut into
        // one run per speaker.
        let mut provisional_spans = match tokens {
            Some(tokens) => provisional_speaker_spans(tokens),
            None => Vec::new(),
        };
        if let (Some(buffer), Some(epoch)) = (live_buffer.as_ref(), vendor_epoch.as_ref()) {
            for span in &mut provisional_spans {
                span.start_ms = span
                    .start_ms
                    .filter(|time| *time >= 0)
                    .map(|time| buffer.normalize_provider_ms(epoch, time));
                span.end_ms = span
                    .end_ms
                    .filter(|time| *time >= 0)
                    .map(|time| buffer.normalize_provider_ms(epoch, time));
            }
        }
        let mut saw_final_token = false;

        if let Some(tokens) = tokens {
            for tok in tokens {
                let tok_text = tok.get("text").and_then(|t| t.as_str()).unwrap_or("");
                let is_final = tok
                    .get("is_final")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false);
                // Endpoint sentinel → close the current segment.
                if tok_text == ENDPOINT_TOKEN {
                    flush_segment(
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        &mut seg,
                        vendor_epoch.as_ref(),
                        active_provider_token.as_deref(),
                        SonioxFlushReason::Endpoint,
                    );
                    if let (Some(buffer), Some(epoch)) =
                        (live_buffer.as_ref(), vendor_epoch.as_ref())
                    {
                        buffer.close_epoch_turns(epoch, "soniox_endpoint");
                    }
                    active_provider_token = None;
                    continue;
                }
                if tok_text == FINALIZE_TOKEN {
                    flush_segment(
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        &mut seg,
                        vendor_epoch.as_ref(),
                        active_provider_token.as_deref(),
                        SonioxFlushReason::Finalize,
                    );
                    if let (Some(buffer), Some(epoch)) =
                        (live_buffer.as_ref(), vendor_epoch.as_ref())
                    {
                        buffer.close_epoch_turns(epoch, "soniox_finalize");
                    }
                    active_provider_token = None;
                    if drain_deadline.is_some() {
                        if let Some(buffer) = live_buffer.as_ref() {
                            buffer.mark_stream_complete("soniox_finalize_ack");
                        }
                        token_shape.report();
                        return Ok(());
                    }
                    continue;
                }

                if is_final {
                    saw_final_token = true;
                    take_word(
                        tok,
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        vendor_epoch.as_ref(),
                        &mut seg,
                        &mut active_provider_token,
                        &mut token_shape,
                    );
                }
            }
            // Soniox re-sends its whole window of unconfirmed words in every message that
            // carries words, so this message's are all of them now.
            unconfirmed = unconfirmed_words(tokens);
        }

        if should_flush_final_run(&seg, saw_final_token) {
            // Storage-only flush: keep the active provider token and ledger
            // reservation so the following same-speaker fragment keeps one
            // immutable logical turn. This is the one boundary Lumen invents
            // rather than the vendor or the stream declaring it — see
            // `SonioxFlushReason::DurationCap` — so `flush_segment` cuts it at
            // the last provable word boundary (LUM-0244) rather than wherever
            // the clock lands.
            flush_segment(
                &app,
                &meeting_id,
                live_buffer.as_ref(),
                &mut seg,
                vendor_epoch.as_ref(),
                active_provider_token.as_deref(),
                SonioxFlushReason::DurationCap,
            );
        }

        // Emit a live partial = confirmed-but-unflushed text + provisional
        // tail, narrowed to the voice still talking when the window straddles a
        // handoff.
        if let Some(caption) = partial_caption(&seg, &provisional_spans) {
            let provider_token = caption
                .speaker
                .as_deref()
                .or(active_provider_token.as_deref());
            let provider_token =
                LiveTranscriptBuffer::validated_provider_label_for_vendor("soniox", provider_token);
            let speaker_id = resolve_partial_speaker(
                live_buffer.as_ref(),
                provider_token,
                caption.start_ms,
                caption.end_ms,
                vendor_epoch.as_ref(),
            );
            let local_evidence = live_buffer
                .as_ref()
                .map(|buffer| buffer.local_range_evidence(caption.start_ms, caption.end_ms));
            let binding = match (
                live_buffer.as_ref(),
                vendor_epoch.as_ref(),
                local_evidence.as_ref(),
            ) {
                (Some(buffer), Some(epoch), Some(evidence)) => Some(buffer.observe_partial_turn(
                    epoch,
                    caption.start_ms,
                    caption.end_ms,
                    provider_token,
                    evidence.clone(),
                )),
                _ => None,
            };
            let owner_id = speaker_id.clone();
            let provider_turn_token = match (live_buffer.as_ref(), vendor_epoch.as_ref()) {
                (Some(buffer), Some(epoch)) => {
                    buffer.provider_turn_evidence_token(epoch, provider_token)
                }
                _ => None,
            };
            let local_candidate_id = live_buffer.as_ref().and_then(|buffer| {
                buffer.local_candidate_evidence_token(
                    local_evidence
                        .as_ref()
                        .and_then(|evidence| evidence.candidate_id()),
                )
            });
            let turn_key = binding
                .as_ref()
                .and_then(|binding| binding.turn_key.clone());
            let assignment_reason = binding
                .as_ref()
                .map(|binding| binding.assignment_reason.as_str().to_string());
            let payload = PartialEvent {
                meeting_id: meeting_id.clone(),
                start_ms: caption.start_ms,
                end_ms: caption.end_ms,
                text: caption.text,
                language: seg.language.clone().unwrap_or_else(|| "en".to_string()),
                speaker_id,
                turn_key: turn_key.clone(),
                owner_id: owner_id.clone(),
                owner_provenance: Some(super::live_common::bounded_owner_provenance(
                    owner_id.as_deref(),
                    None,
                )),
                assignment_reason,
                provider_turn_token,
                local_candidate_id,
                local_candidate_result: local_evidence
                    .map(|evidence| evidence.candidate_result().to_string()),
                server_emitted_at_ms: wall_clock_ms(),
            };
            let _ = emit_ordered_partial(
                &app,
                live_buffer.as_deref(),
                "transcript-partial",
                turn_key.as_deref(),
                payload,
            );
        }

        if v.get("finished").and_then(|f| f.as_bool()).unwrap_or(false) {
            keep_unconfirmed_words(
                &mut unconfirmed,
                &app,
                &meeting_id,
                live_buffer.as_ref(),
                vendor_epoch.as_ref(),
                &mut seg,
                &mut active_provider_token,
                &mut token_shape,
            );
            flush_segment(
                &app,
                &meeting_id,
                live_buffer.as_ref(),
                &mut seg,
                vendor_epoch.as_ref(),
                active_provider_token.as_deref(),
                SonioxFlushReason::StreamEnd,
            );
            if let Some(buffer) = live_buffer.as_ref() {
                buffer.mark_stream_complete("soniox_finished");
                if let Some(epoch) = vendor_epoch.as_ref() {
                    buffer.close_epoch_turns(epoch, "soniox_finished");
                }
            }
            token_shape.report();
            return Ok(());
        }
    }
}

/// Ends the receive side once the send side has ended. In the middle of a session (a write that
/// failed or timed out, or a sender that stopped) the receive side still holds words: the
/// confirmed ones not yet on a line, and those Soniox had not confirmed. It is told to save them
/// and end, and given a moment before it is aborted (LUM-0336); before, it was aborted at once
/// and they were lost. At Stop it is aborted at once, as before, so Stop's timing does not
/// change: after the finalize drain's bounded wait, or with no drain at all when the send side
/// failed before it could send the finalize, in which case the held words are lost, as on
/// `main`.
async fn end_receive_side(
    recv: &mut tokio::task::JoinHandle<Result<(), String>>,
    end_receiving: &tokio::sync::watch::Sender<bool>,
    stopping: bool,
) {
    if !recv.is_finished() && !stopping {
        let _ = end_receiving.send(true);
        let _ = tokio::time::timeout(Duration::from_millis(RECEIVE_END_GRACE_MS), &mut *recv).await;
    }
    if !recv.is_finished() {
        recv.abort();
    }
}

/// Puts one word into the line being built, as the vendor gave it: a change of speaker first
/// closes the line before it, so two voices never collapse into one row. The message loop calls
/// it for every confirmed word, and `keep_unconfirmed_words` for the words still unconfirmed when
/// a session ends.
#[allow(clippy::too_many_arguments)]
fn take_word<R: tauri::Runtime>(
    tok: &Value,
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
    seg: &mut SegmentAccum,
    active_provider_token: &mut Option<String>,
    token_shape: &mut TokenShapeCounts,
) {
    let tok_text = tok.get("text").and_then(|t| t.as_str()).unwrap_or("");
    let speaker = tok
        .get("speaker")
        .map(|s| match s {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .filter(|s| !s.is_empty() && s != "null");
    let on_meeting_clock = |time: i64| match (live_buffer, vendor_epoch) {
        (Some(buffer), Some(epoch)) => buffer.normalize_provider_ms(epoch, time),
        _ => time,
    };
    if let (Some(prev), Some(cur)) = (seg.speaker.as_ref(), speaker.as_ref()) {
        if prev != cur && !seg.is_empty() {
            let speaker_cut_ms = tok
                .get("start_ms")
                .and_then(Value::as_i64)
                .filter(|time| *time >= 0)
                .map(on_meeting_clock);
            flush_segment(
                app,
                meeting_id,
                live_buffer,
                seg,
                vendor_epoch,
                active_provider_token.as_deref(),
                SonioxFlushReason::SpeakerSwitch,
            );
            if let (Some(buffer), Some(epoch)) = (live_buffer, vendor_epoch) {
                if let Some(cut_ms) = speaker_cut_ms {
                    buffer.close_epoch_turns_before(epoch, cut_ms, "soniox_speaker_switch");
                } else {
                    buffer.close_epoch_turns(epoch, "soniox_speaker_switch");
                }
            }
        }
    }
    token_shape.observe(tok_text);
    let token_start_ms = tok
        .get("start_ms")
        .and_then(|m| m.as_i64())
        .map(on_meeting_clock);
    let token_end_raw = tok.get("end_ms").and_then(|m| m.as_i64());
    let token_end_ms = token_end_raw.map(on_meeting_clock);
    let token_confidence =
        super::live_common::provider_confidence(tok.get("confidence").and_then(Value::as_f64));
    seg.push_token(tok_text, token_start_ms, token_end_ms, token_confidence);
    if seg.start_ms.is_none() {
        seg.start_ms = token_start_ms;
    }
    if let (Some(end), Some(raw)) = (token_end_ms, token_end_raw) {
        seg.end_ms = Some(end);
        seg.boundary_end_ms = (raw >= 0).then_some(end);
    }
    if speaker.is_some() {
        active_provider_token.clone_from(&speaker);
        seg.speaker = speaker;
    }
    if let Some(lang) = tok.get("language").and_then(|l| l.as_str()) {
        seg.language = Some(lang.to_string());
    }
    // `push_token` drops empty tokens, so the seg-level sums
    // must skip them too — otherwise a later boundary split
    // subtracts a different set of confidences than it added
    // and the remainder's mean drifts.
    if !tok_text.is_empty() {
        if let Some(confidence) = token_confidence {
            seg.confidence_sum += confidence;
            seg.confidence_count += 1;
        }
    }
    if let Some(mut evidence) = lexical_evidence_from_final_token(tok) {
        if let (Some(buffer), Some(epoch)) = (live_buffer, vendor_epoch) {
            evidence.start_ms = buffer.normalize_provider_ms(epoch, evidence.start_ms);
            evidence.end_ms = buffer.normalize_provider_ms(epoch, evidence.end_ms);
        }
        seg.lexical_evidence.push(evidence);
    }
}

/// The words of a message Soniox has not confirmed yet, without control tokens: Soniox's own
/// sentinels and any other vendor's.
fn unconfirmed_words(tokens: &[Value]) -> Vec<Value> {
    tokens
        .iter()
        .filter(|tok| {
            let confirmed = tok.get("is_final").and_then(Value::as_bool);
            !confirmed.unwrap_or(false)
        })
        .filter(|tok| {
            let text = tok.get("text").and_then(Value::as_str).unwrap_or("");
            text != ENDPOINT_TOKEN
                && text != FINALIZE_TOKEN
                && !super::live_common::is_provider_control_token(text)
        })
        .cloned()
        .collect()
}

/// At every end the receive side sees itself (all but Stop's acknowledged finalize, which
/// confirms everything first), the words Soniox had heard but not yet confirmed are saved as
/// they stood, through the same path as confirmed ones (LUM-0336). When the receive side is
/// aborted instead (after the grace of `end_receive_side`, at Stop's outer bound, at the hard
/// stop, or at a Stop whose send side failed first), nothing is kept. Soniox confirms a word a
/// few seconds after hearing it and keeps nothing across sessions, and the next session starts
/// from audio not yet sent, so without this the last seconds before every end (the hour mark of
/// a managed key, a dropped connection) were heard and never written down. Nothing is written
/// twice: a confirmed word never comes back as unconfirmed, and the next session hears none of
/// this audio again. The cost is that these words are the vendor's guess before it confirmed
/// them.
#[allow(clippy::too_many_arguments)]
fn keep_unconfirmed_words<R: tauri::Runtime>(
    unconfirmed: &mut Vec<Value>,
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
    seg: &mut SegmentAccum,
    active_provider_token: &mut Option<String>,
    token_shape: &mut TokenShapeCounts,
) {
    if unconfirmed.is_empty() {
        return;
    }
    let tokens = unconfirmed.len();
    for tok in std::mem::take(unconfirmed) {
        take_word(
            &tok,
            app,
            meeting_id,
            live_buffer,
            vendor_epoch,
            seg,
            active_provider_token,
            token_shape,
        );
    }
    log::info!("[soniox] the session ended with {tokens} tokens not yet confirmed; kept as heard");
}

/// One contiguous same-speaker run inside Soniox's provisional token window.
#[derive(Debug, Default, PartialEq)]
struct ProvisionalSpan {
    speaker: Option<String>,
    text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
}

/// What the live caption line carries for one vendor message.
#[derive(Debug, PartialEq)]
struct PartialCaption {
    text: String,
    start_ms: i64,
    end_ms: i64,
    speaker: Option<String>,
}

/// Soniox re-sends its entire non-final window in every message — LUM-0191
/// measured first partial at 1.40 s against first final at 6.50 s on the direct
/// path, so roughly six seconds of speech is provisional at any instant — while
/// LUM-0206 measured 21 of 36 AMI turns under 2 s. One hypothesis therefore
/// routinely holds two or three people's words. Cut it on speaker change, the
/// same boundary the final branch of the message loop already uses. A token
/// without a label continues the run in flight: Soniox drops the label on some
/// tokens mid-revision, and splitting there would cut the caption at a word
/// where nobody changed.
fn provisional_speaker_spans(tokens: &[Value]) -> Vec<ProvisionalSpan> {
    let mut spans: Vec<ProvisionalSpan> = Vec::new();
    for tok in tokens {
        if tok
            .get("is_final")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let text = tok.get("text").and_then(Value::as_str).unwrap_or("");
        if text == ENDPOINT_TOKEN || text == FINALIZE_TOKEN {
            continue;
        }
        let speaker = tok
            .get("speaker")
            .map(|s| match s {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .filter(|s| !s.is_empty() && s != "null");
        let start_ms = tok.get("start_ms").and_then(Value::as_i64);
        let end_ms = tok.get("end_ms").and_then(Value::as_i64);

        let continues_run = spans.last().is_some_and(|span| {
            speaker.is_none() || span.speaker.is_none() || span.speaker == speaker
        });
        match spans.last_mut() {
            Some(span) if continues_run => {
                span.text.push_str(text);
                if span.speaker.is_none() {
                    span.speaker = speaker;
                }
                if span.start_ms.is_none() {
                    span.start_ms = start_ms;
                }
                if end_ms.is_some() {
                    span.end_ms = end_ms;
                }
            }
            _ => spans.push(ProvisionalSpan {
                speaker,
                text: text.to_string(),
                start_ms,
                end_ms,
            }),
        }
    }
    spans
}

/// The caption line shows one voice: the newest one. Confirmed-but-unflushed
/// final text rides along only while the provisional tail is still that same
/// voice — behind a handoff it is the previous speaker's sentence, and it
/// reaches the screen as its own row on the next final flush instead of sitting
/// under the incoming speaker's name now. Speechmatics splits the identical
/// case at `contiguous_speaker_text_spans`; Soniox had no equivalent, so its
/// caption resolved one name over the whole multi-speaker span.
fn partial_caption(
    seg: &SegmentAccum,
    provisional_spans: &[ProvisionalSpan],
) -> Option<PartialCaption> {
    let incoming = provisional_spans.last();
    let carries_final_run = provisional_spans.len() < 2
        && incoming.is_none_or(|span| {
            span.speaker.is_none() || seg.speaker.is_none() || span.speaker == seg.speaker
        });

    let (text, start_ms, end_ms, speaker) = if carries_final_run {
        let (start_ms, end_ms) = partial_timing(
            seg,
            incoming.and_then(|span| span.start_ms),
            incoming.and_then(|span| span.end_ms),
        );
        (
            format!(
                "{}{}",
                seg.text,
                incoming.map_or("", |span| span.text.as_str())
            ),
            start_ms,
            end_ms,
            seg.speaker
                .clone()
                .or_else(|| incoming.and_then(|span| span.speaker.clone())),
        )
    } else {
        // Unreachable with an empty tail: `carries_final_run` is true whenever
        // there is no incoming span.
        let span = incoming?;
        let start_ms = span.start_ms.unwrap_or(0);
        (
            span.text.clone(),
            start_ms,
            span.end_ms.unwrap_or(start_ms),
            span.speaker.clone(),
        )
    };

    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(PartialCaption {
        text: text.to_string(),
        start_ms,
        end_ms,
        speaker,
    })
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
    vendor_epoch: Option<&VendorEpoch>,
) -> Option<String> {
    let buf = live_buffer?;
    if buf.local_first() {
        return buf.partial_speaker_at(start_ms, end_ms);
    }
    LiveTranscriptBuffer::vendor_identity_label(vendor_epoch, label)
        .and_then(|label| buf.observe_partial_label(&label).map(|r| r.cluster_id))
}

/// Commit the accumulated segment to the live buffer + emit `transcript-segment`.
///
/// LUM-0244 (never cut mid-word, measured): the one boundary this file
/// invents — `SonioxFlushReason::DurationCap` — no longer cuts where the
/// clock lands. It cuts at the last provable word boundary *inside* the
/// accumulation (`SegmentAccum::last_word_boundary_index`), commits the
/// complete-words prefix, and leaves the final in-flight word in the
/// accumulator for the next flush. A boundary is provable under either
/// vendor whitespace convention (whitespace trailing the old token or
/// leading the new one); production Soniox uses the leading convention,
/// measured on a live session: `total=139 leading=78 trailing=0 both=0
/// neither=61` — which also means the deferral this replaces was true for
/// 100% of real tokens and could only ever buy 400 ms before cutting blind.
/// The only case still deferred is an accumulation with no internal boundary
/// at all (one long word), bounded by `MAX_MID_WORD_DEFER_MS` so a stream
/// that never yields whitespace still flushes. Every vendor- or
/// stream-signalled reason (`Endpoint`, `Finalize`, `SpeakerSwitch`,
/// `StreamEnd`) always proceeds, because a word certainly ended there.
///
/// This replaces the earlier rejoin: `continues_previous_word` used to be
/// computed here from whether the *previous* flush left this exact seam open,
/// and a `true` value made `push_final_segment_with_turn_evidence`
/// rewrite the previous row's text in place. A live Soniox session proved
/// that rewrite unsound — `assert_no_committed_row_was_rewritten` forbids
/// mutating a committed row's words, full stop, whatever produced the
/// rewrite. Not cutting the row in the first place is the fix; there is
/// nothing left to repair, so this always passes `continues_previous_word:
/// false`.
fn flush_segment<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    seg: &mut SegmentAccum,
    vendor_epoch: Option<&VendorEpoch>,
    active_provider_token: Option<&str>,
    flush_reason: SonioxFlushReason,
) {
    if flush_reason.may_land_mid_word() {
        if seg.ends_at_word_boundary() {
            // The newest token itself closed the word: flush whole, no split.
        } else if let Some(index) = seg.last_word_boundary_index() {
            let prefix = seg.split_for_boundary_flush(index);
            commit_segment_part(
                app,
                meeting_id,
                live_buffer,
                prefix,
                vendor_epoch,
                active_provider_token,
            );
            return;
        } else if seg.duration_ms() < MAX_FINAL_RUN_MS_BEFORE_FLUSH + MAX_MID_WORD_DEFER_MS {
            // No internal boundary at all: one long word still growing. Defer,
            // bounded, so a whitespace-free stream can never stall the caption.
            return;
        }
        // Past the deferral ceiling with no boundary in sight: flush whole
        // (the rare pathological case; the next fragment keeps its own row).
    }
    if seg.is_empty() {
        seg.reset();
        return;
    }
    let whole = FlushedPrefix {
        text: std::mem::take(&mut seg.text),
        start_ms: seg.start_ms,
        end_ms: seg.end_ms,
        speaker: seg.speaker.clone(),
        language: seg.language.clone(),
        confidence: seg.confidence(),
        lexical_evidence: std::mem::take(&mut seg.lexical_evidence),
    };
    commit_segment_part(
        app,
        meeting_id,
        live_buffer,
        whole,
        vendor_epoch,
        active_provider_token,
    );
    seg.reset();
}

/// Push one flushed fragment (whole segment or complete-words prefix) into
/// the live buffer and emit its `transcript-segment` event.
fn commit_segment_part<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    part: FlushedPrefix,
    vendor_epoch: Option<&VendorEpoch>,
    active_provider_token: Option<&str>,
) {
    let start_ms = part.start_ms.unwrap_or(0);
    let end_ms = part.end_ms.unwrap_or(start_ms);

    let text = part.text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let language = part.language.clone();
    let confidence = part.confidence;
    let lexical_evidence = part.lexical_evidence;
    let provider_token = LiveTranscriptBuffer::validated_provider_label_for_vendor(
        "soniox",
        part.speaker.as_deref().or(active_provider_token),
    );

    let Some(buf) = live_buffer else {
        return;
    };
    let local_evidence = buf.local_range_evidence(start_ms, end_ms);
    let turn_evidence = vendor_epoch.map(|epoch| TurnEvidence {
        epoch: epoch.clone(),
        provider_token: provider_token.map(str::to_string),
        local_evidence: local_evidence.clone(),
        // Always false: this file no longer ever cuts mid-word (see the
        // boundary cut in `flush_segment`), so there is never a split for
        // this to repair.
        continues_previous_word: false,
    });
    // Cloned before the move below: the event carries this exact fragment,
    // not a read-back from `row`. Kept separate from that field so a future
    // change to how `push_final_segment_with_turn_evidence` derives `row.text`
    // cannot silently change what the live caption receives.
    let event_text = text.clone();
    let (row, is_new_speaker) = buf.push_final_segment_with_turn_evidence(
        start_ms,
        end_ms,
        text,
        language.clone(),
        confidence,
        provider_token,
        lexical_evidence,
        turn_evidence.as_ref(),
    );
    if is_new_speaker {
        let _ = emit_ordered_lossless(
            app,
            Some(buf.as_ref()),
            "speaker-updated",
            meeting_id.to_string(),
        );
    }
    let owner_id = row.speaker_id.clone();
    let owner_provenance = Some(super::live_common::bounded_owner_provenance(
        owner_id.as_deref(),
        row.speaker_update_reason.as_deref(),
    ));
    let assignment_reason = row
        .turn_key
        .as_deref()
        .and_then(|key| buf.turn_assignment_reason_for_key(key))
        .map(str::to_string);
    let provider_turn_token =
        vendor_epoch.and_then(|epoch| buf.provider_turn_evidence_token(epoch, provider_token));
    let local_candidate_id = buf.local_candidate_evidence_token(local_evidence.candidate_id());
    let _ = emit_ordered_lossless(
        app,
        Some(buf.as_ref()),
        "transcript-segment",
        SegmentEvent {
            id: row.id,
            meeting_id: meeting_id.to_string(),
            start_ms,
            end_ms,
            // The fragment this call actually flushed. Before LUM-0227's
            // deferral this emitted `row.text` instead, specifically so a
            // merged mid-word rejoin (the previous row's text grown in place)
            // could still reach the live caption instead of only the eventual
            // DB read. There is no merge to carry anymore — this file never
            // cuts mid-word now — so `row.text` and this fragment are always
            // identical, and emitting the fragment directly, without reading
            // it back through `row`, is the simpler and more obviously
            // correct choice.
            text: event_text,
            language: language.unwrap_or_else(|| "en".to_string()),
            speaker_id: row.speaker_id,
            turn_key: row.turn_key,
            presentation: row.presentation,
            owner_id,
            owner_provenance,
            assignment_reason,
            provider_turn_token,
            local_candidate_id,
            local_candidate_result: Some(local_evidence.candidate_result().to_string()),
            server_emitted_at_ms: wall_clock_ms(),
        },
    );
}

/// Native uplink replay (LUM-0090). Not a unit test: it runs the real
/// `stream_with_reconnect` over a real loopback WebSocket, fed by a real
/// committed WAV fixture at real-time pace, against a mock vendor that consumes
/// audio at a controllable rate.
///
/// It exists because the defect is a *timing* defect. Every prior diagnosis on
/// this ticket was made from an instrument that could not see the uplink, and a
/// bound that is only unit-tested is not evidence that a real socket, a real
/// tokio runtime and a real producer keep the ring bounded.
#[cfg(test)]
mod uplink_replay {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    use crate::audio::AudioRingBuffer;
    use crate::cloud::types::LiveCredentialRenewal;
    use crate::ipc::settings::LiveTranscriptUplinkSettings;
    use crate::live_transcript_buffer::LiveTranscriptBuffer;

    const REPLAY_RATE: u32 = 16_000;
    /// Committed, CC BY 4.0, 8 s / 16 kHz mono PCM16 (fixtures/audio/ATTRIBUTION.md).
    const FIXTURE: &str = "../../../fixtures/audio/librispeech/1089.wav";

    fn fixture_samples() -> Vec<i16> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
        let mut reader = hound::WavReader::open(&path)
            .unwrap_or_else(|e| panic!("open replay fixture {}: {e}", path.display()));
        assert_eq!(reader.spec().sample_rate, REPLAY_RATE, "fixture rate");
        assert_eq!(reader.spec().channels, 1, "fixture must be mono");
        reader.samples::<i16>().map(|s| s.expect("pcm")).collect()
    }

    /// Mock Soniox that consumes audio at `consume_rate` × realtime, then
    /// acknowledges the manual-finalize barrier. Reading slowly is what creates
    /// genuine socket backpressure on the client — no fake sink involved.
    async fn run_mock_vendor(
        listener: tokio::net::TcpListener,
        consume_rate: f64,
        initial_pause: Duration,
        audio_ms_consumed: Arc<AtomicUsize>,
        saw_finalize: Arc<AtomicBool>,
    ) {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        // Keep loopback from hiding backpressure behind an OS-sized receive
        // window. Production peers are remote; this small test-only window
        // makes the slow-consumer condition deterministic with the shipped
        // 10-second uplink ceiling.
        //
        // Only for a vendor that is *deliberately* slow (LUM-0281). A greedy
        // vendor is the control: arms that pass `consume_rate == 0.0` are
        // asserting the socket cannot be the bottleneck, and a 4 KiB window
        // makes it one — the writer then blocks waiting for window updates no
        // matter how fast the peer reads. That defeat is platform-dependent,
        // which is worse than either outcome: macOS clamps this call away so
        // the arm passed for the wrong reason, while Linux honours it and the
        // head-of-line arm failed *deterministically* in CI at
        // blocked=8381ms against starved=4062ms, repeatable to the millisecond
        // across retries. Give a greedy peer the OS default so "the socket
        // cannot be the cause" is true by construction on every platform.
        if consume_rate > 0.0 {
            let _ = socket2::SockRef::from(&stream).set_recv_buffer_size(4 * 1_024);
        }
        let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
            return;
        };
        if !initial_pause.is_zero() {
            tokio::time::sleep(initial_pause).await;
        }
        let mut audio_ms = 0u64;
        let mut emitted_ms = 0i64;
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Binary(bytes) => {
                    let frame_ms = (bytes.len() as u64 / 2) * 1_000 / u64::from(REPLAY_RATE);
                    audio_ms += frame_ms;
                    audio_ms_consumed.store(audio_ms as usize, Ordering::Relaxed);
                    // Consume at the configured fraction of realtime.
                    if consume_rate > 0.0 {
                        tokio::time::sleep(Duration::from_secs_f64(
                            frame_ms as f64 / 1_000.0 / consume_rate,
                        ))
                        .await;
                    }
                    // Emit a final roughly once a second of consumed audio.
                    while emitted_ms + 1_000 <= audio_ms as i64 {
                        emitted_ms += 1_000;
                        let frame = serde_json::json!({
                            "final_audio_proc_ms": emitted_ms,
                            "total_audio_proc_ms": audio_ms as i64,
                            "tokens": [{
                                "text": "replay ",
                                "is_final": true,
                                "start_ms": emitted_ms - 1_000,
                                "end_ms": emitted_ms,
                                "speaker": "1"
                            }]
                        })
                        .to_string();
                        if ws.send(Message::Text(frame)).await.is_err() {
                            return;
                        }
                    }
                }
                Message::Text(text) if text.contains("finalize") => {
                    saw_finalize.store(true, Ordering::Relaxed);
                    let ack = serde_json::json!({
                        "tokens": [{ "text": "<fin>", "is_final": true }]
                    })
                    .to_string();
                    let _ = ws.send(Message::Text(ack)).await;
                    return;
                }
                Message::Close(_) => return,
                _ => {}
            }
        }
    }

    /// LUM-0335: the real reconnect loop against a vendor that ends the first
    /// session the way Soniox ends a managed key's hour. The second session
    /// must open well inside the capacity wait. Half of that wait is the bar, so
    /// a slow machine does not fail this and the ordinary first step (500 ms)
    /// passes it easily.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_session_the_vendor_ends_is_reopened_without_the_capacity_wait() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (reopened_tx, reopened_rx) = tokio::sync::oneshot::channel::<Duration>();
        let vendor = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("first connection");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("first handshake");
            // The app's opening configuration, then the vendor's own frame as
            // its reference gives it (status 403).
            let _ = ws.next().await;
            let ended = serde_json::json!({
                "error_code": 403,
                "error_type": "temp_api_key_session_expired",
                "error_message": "Temporary API key session duration limit exceeded. Create a new temporary API key to start a new session.",
            })
            .to_string();
            ws.send(Message::Text(ended))
                .await
                .expect("end the session");
            let ended_at = std::time::Instant::now();
            drop(ws);

            let (stream, _) = listener.accept().await.expect("second connection");
            let _ = reopened_tx.send(ended_at.elapsed());
            let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
                return;
            };
            while let Some(Ok(msg)) = ws.next().await {
                match msg {
                    Message::Text(text) if text.contains("finalize") => {
                        let ack = serde_json::json!({
                            "tokens": [{ "text": "<fin>", "is_final": true }]
                        })
                        .to_string();
                        let _ = ws.send(Message::Text(ack)).await;
                        return;
                    }
                    Message::Close(_) => return,
                    _ => {}
                }
            }
        });

        let ring = Arc::new(AudioRingBuffer::new());
        let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-session-end".into()));
        let app = tauri::test::mock_app();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        // Stop like a user, a moment after the second session opened.
        let stopper = tokio::spawn(async move {
            let waited = reopened_rx.await.ok();
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = stop_tx.send(());
            waited
        });

        let uplink = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: false,
            max_ring_seconds: 2.0,
            skip_after_seconds: 1.0,
            skip_keep_ms: 2_000,
        };
        let result = tokio::time::timeout(
            Duration::from_secs(40),
            super::stream_with_reconnect(
                "replay-key".to_string(),
                Some(format!("ws://127.0.0.1:{port}")),
                LiveCredentialRenewal::Reusable,
                app.handle().clone(),
                "m-session-end".into(),
                Arc::clone(&ring),
                REPLAY_RATE,
                None,
                uplink,
                None,
                Some(Arc::clone(&live_buffer)),
                stop_rx,
                None,
            ),
        )
        .await;
        vendor.abort();
        let waited = stopper.await.expect("stopper");

        assert!(
            matches!(result, Ok(Ok(()))),
            "the stream must end cleanly at Stop, got {result:?}"
        );
        let waited = waited.expect("the session was never opened again");
        let capacity_wait =
            Duration::from_millis(crate::transcription::live_common::CAPACITY_MIN_BACKOFF_MS);
        assert!(
            waited < capacity_wait / 2,
            "the session was opened again {waited:?} after the vendor ended it; a full account waits {capacity_wait:?}, an ended session must not"
        );
    }

    /// LUM-0338: the real reconnect loop against a vendor that refuses the
    /// first connection as a full account (its own 429 frame, word for word),
    /// then accepts a second and closes it cleanly. The clean close says nothing
    /// about the account, so the third connection must open well inside the
    /// capacity wait. The loop used to remember the refusal and wait it again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_clean_close_after_a_capacity_refusal_waits_the_ordinary_time() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (reopened_tx, reopened_rx) = tokio::sync::oneshot::channel::<Duration>();
        let vendor = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("first connection");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("first handshake");
            let _ = ws.next().await;
            let full = serde_json::json!({
                "error_code": 429,
                "error_type": "limit_exceeded",
                "error_message": "Concurrent requests limit for real-time transcription has been exceeded for your organization.",
            })
            .to_string();
            ws.send(Message::Text(full)).await.expect("refuse");
            drop(ws);

            let (stream, _) = listener.accept().await.expect("second connection");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("second handshake");
            let _ = ws.next().await;
            ws.close(None).await.expect("close cleanly");
            let closed_at = std::time::Instant::now();
            while let Some(Ok(_)) = ws.next().await {}
            drop(ws);

            let (stream, _) = listener.accept().await.expect("third connection");
            let _ = reopened_tx.send(closed_at.elapsed());
            let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
                return;
            };
            while let Some(Ok(msg)) = ws.next().await {
                match msg {
                    Message::Text(text) if text.contains("finalize") => {
                        let ack = serde_json::json!({
                            "tokens": [{ "text": "<fin>", "is_final": true }]
                        })
                        .to_string();
                        let _ = ws.send(Message::Text(ack)).await;
                        return;
                    }
                    Message::Close(_) => return,
                    _ => {}
                }
            }
        });

        let ring = Arc::new(AudioRingBuffer::new());
        let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-capacity-then-close".into()));
        let app = tauri::test::mock_app();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let stopper = tokio::spawn(async move {
            let waited = reopened_rx.await.ok();
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = stop_tx.send(());
            waited
        });

        let uplink = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: false,
            max_ring_seconds: 2.0,
            skip_after_seconds: 1.0,
            skip_keep_ms: 2_000,
        };
        let result = tokio::time::timeout(
            Duration::from_secs(60),
            super::stream_with_reconnect(
                "replay-key".to_string(),
                Some(format!("ws://127.0.0.1:{port}")),
                LiveCredentialRenewal::Reusable,
                app.handle().clone(),
                "m-capacity-then-close".into(),
                Arc::clone(&ring),
                REPLAY_RATE,
                None,
                uplink,
                None,
                Some(Arc::clone(&live_buffer)),
                stop_rx,
                None,
            ),
        )
        .await;
        vendor.abort();
        let waited = stopper.await.expect("stopper");

        assert!(
            matches!(result, Ok(Ok(()))),
            "the stream must end cleanly at Stop, got {result:?}"
        );
        let waited = waited.expect("the third connection was never opened");
        let capacity_wait =
            Duration::from_millis(crate::transcription::live_common::CAPACITY_MIN_BACKOFF_MS);
        assert!(
            waited < capacity_wait / 2,
            "the connection after a clean close was opened {waited:?} later; that is the capacity wait ({capacity_wait:?}), remembered from an earlier refusal"
        );
    }

    /// A vendor consuming below realtime must not be allowed to grow the local
    /// ring without limit. A synthetic slow-consumer replay asserts the bound
    /// holds with the loss typed rather than silent.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn slow_vendor_cannot_grow_the_uplink_ring_without_bound() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let consumed = Arc::new(AtomicUsize::new(0));
        let saw_finalize = Arc::new(AtomicBool::new(false));
        // 0.4x realtime exercises sustained producer/consumer imbalance.
        let vendor = tokio::spawn(run_mock_vendor(
            listener,
            0.4,
            Duration::ZERO,
            Arc::clone(&consumed),
            Arc::clone(&saw_finalize),
        ));

        let ring = Arc::new(AudioRingBuffer::new());
        let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-replay".into()));
        let app = tauri::test::mock_app();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();

        // Producer: the real fixture at real-time 20 ms cadence, exactly like
        // the mixer. Looped so the run outlasts the fixture.
        let samples = fixture_samples();

        // Preload a deep ring because loopback TCP buffers can absorb a short
        // test. The bound must clamp it regardless of how the queue grew.
        const PRELOAD_SECONDS: usize = 30;
        let mut preload = Vec::with_capacity(PRELOAD_SECONDS * REPLAY_RATE as usize);
        while preload.len() < PRELOAD_SECONDS * REPLAY_RATE as usize {
            preload.extend_from_slice(&samples);
        }
        preload.truncate(PRELOAD_SECONDS * REPLAY_RATE as usize);
        ring.push(&preload);
        // Sanity on the harness itself, read here before anything can drain the
        // ring: if the preload never landed, the test proves nothing and would
        // pass trivially. A sampler task cannot check this reliably: the send
        // loop's first wake finds the ring above the 10 s ceiling, sheds it to
        // 2 s (half the 4 s soft cap) and sends 1 s of that, so a sampler whose
        // first read comes after that wake sees about 1 s, and a busy machine
        // can schedule it that late (LUM-0222).
        let preloaded = ring.len();
        assert!(
            preloaded >= PRELOAD_SECONDS * REPLAY_RATE as usize,
            "harness defect: the {PRELOAD_SECONDS}s preload never reached the ring ({:.2}s)",
            preloaded as f64 / REPLAY_RATE as f64
        );
        let feed_ring = Arc::clone(&ring);
        let feeding = Arc::new(AtomicBool::new(true));
        let feeding_flag = Arc::clone(&feeding);
        let feeder = std::thread::spawn(move || {
            let tick = (REPLAY_RATE as usize) / 50; // 20 ms
            let mut cursor = 0usize;
            let mut next = std::time::Instant::now();
            while feeding_flag.load(Ordering::Relaxed) {
                let end = (cursor + tick).min(samples.len());
                feed_ring.push(&samples[cursor..end]);
                cursor = if end >= samples.len() { 0 } else { end };
                next += Duration::from_millis(20);
                let now = std::time::Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else {
                    next = now;
                }
            }
        });

        // Sample the ring depth twice over: the all-time peak (which necessarily
        // includes the seeded preload, so it is REPORTING ONLY) and the
        // steady-state peak measured after the bound has had a chance to act.
        //
        // Asserting on the all-time peak is unsatisfiable by construction: the
        // ring is deliberately seeded at `PRELOAD_SECONDS` *before* the stream is
        // polled, and the all-time peak starts from the depth read right after
        // that push, so no bound, however correct, could ever clamp it
        // retroactively. Reading that number as a measurement is the same
        // error as the retracted "20 clusters for 4 speakers": a harness
        // constant mistaken for a finding. The property the product actually
        // needs is that the ring *converges* and stays bounded, which is what
        // `peak_steady` measures.
        const SETTLE_MS: u64 = 1_500;
        let watch_ring = Arc::clone(&ring);
        let peak_backlog = Arc::new(AtomicUsize::new(preloaded));
        let peak_for_task = Arc::clone(&peak_backlog);
        let peak_steady = Arc::new(AtomicUsize::new(0));
        let steady_for_task = Arc::clone(&peak_steady);
        let steady_reads = Arc::new(AtomicUsize::new(0));
        let steady_reads_for_task = Arc::clone(&steady_reads);
        let sampling = Arc::new(AtomicBool::new(true));
        let sampling_flag = Arc::clone(&sampling);
        let sampler = tokio::spawn(async move {
            let started = tokio::time::Instant::now();
            while sampling_flag.load(Ordering::Relaxed) {
                let depth = watch_ring.len();
                peak_for_task.fetch_max(depth, Ordering::Relaxed);
                if started.elapsed() >= Duration::from_millis(SETTLE_MS) {
                    steady_for_task.fetch_max(depth, Ordering::Relaxed);
                    steady_reads_for_task.fetch_add(1, Ordering::Relaxed);
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });

        // Stop capture and sampling at the same instant as the stop signal —
        // the real mixer stops feeding the ring when recording stops, and
        // letting the producer run through the stop drain would measure the
        // harness rather than the bound.
        let stop_feeding = Arc::clone(&feeding);
        let stop_sampling = Arc::clone(&sampling);
        let stopper = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            stop_feeding.store(false, Ordering::Relaxed);
            stop_sampling.store(false, Ordering::Relaxed);
            let _ = stop_tx.send(());
        });

        let uplink = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: false, // the shipped default — the failing config
            max_ring_seconds: 2.0,       // the shipped default
            skip_after_seconds: 1.0,
            skip_keep_ms: 2_000,
        };
        let result = tokio::time::timeout(
            Duration::from_secs(45),
            super::stream_with_reconnect(
                "replay-key".to_string(),
                Some(format!("ws://127.0.0.1:{port}")),
                LiveCredentialRenewal::Reusable,
                app.handle().clone(),
                "m-replay".into(),
                Arc::clone(&ring),
                REPLAY_RATE,
                None,
                uplink,
                None,
                Some(Arc::clone(&live_buffer)),
                stop_rx,
                None,
            ),
        )
        .await;

        feeding.store(false, Ordering::Relaxed);
        sampling.store(false, Ordering::Relaxed);
        let _ = feeder.join();
        let _ = sampler.await;
        let _ = stopper.await;
        vendor.abort();

        assert!(result.is_ok(), "replay wedged (timeout)");
        let peak_ms = peak_backlog.load(Ordering::Relaxed) as f64 / REPLAY_RATE as f64;
        let steady_ms = peak_steady.load(Ordering::Relaxed) as f64 / REPLAY_RATE as f64;
        let evidence = live_buffer.stream_evidence_snapshot();
        println!(
            "[replay] all-time peak {peak_ms:.2}s (incl. {PRELOAD_SECONDS}s preload) | \
             steady-state peak {steady_ms:.2}s | dropped {:.2}s | vendor consumed {:.2}s \
             | lines {} | state {} | evidence peak {:?}ms",
            evidence.dropped_audio_ms as f64 / 1_000.0,
            consumed.load(Ordering::Relaxed) as f64 / 1_000.0,
            live_buffer.committed_line_count(),
            evidence.completion_state,
            evidence.uplink_backlog_peak_ms,
        );

        // Loss accounting FIRST. When the peak assertion ran first, a peak
        // regression masked whether the shed was even being recorded — the two
        // failures are independent and both matter.
        assert!(
            evidence.dropped_audio_ms > 0,
            "shed audio must be recorded as dropped_audio_ms, got {evidence:?}"
        );
        assert!(
            evidence
                .degradation_signals
                .iter()
                .any(|s| s == "soniox_uplink_ring_overflow"),
            "shed must carry its typed signal, got {:?}",
            evidence.degradation_signals
        );

        // The bound below is only as good as the sampler: it must have read the
        // ring after the settle time at least once.
        assert!(
            steady_reads.load(Ordering::Relaxed) > 0,
            "harness defect: the sampler took no steady-state reading, so the bound was not measured"
        );

        // THE BOUND. Steady state, not all-time — see the sampler comment.
        // Ceiling is 10 s; allow one 100 ms wire batch of overshoot plus
        // scheduler slack before the send loop next observes the depth.
        assert!(
            steady_ms < 13.0,
            "uplink ring must converge to a bounded steady state under a sub-realtime vendor; \
             steady-state peak {steady_ms:.2}s (all-time {peak_ms:.2}s incl. preload). \
             The pre-fix implementation grew monotonically under this synthetic load."
        );
        assert_eq!(
            evidence.completion_state, "incomplete",
            "a session that shed audio is not complete"
        );
        // And the backlog telemetry must be persisted, not just logged.
        assert!(
            evidence.uplink_backlog_peak_ms.unwrap_or(0) > 0,
            "uplink backlog peak must reach the durable stream evidence"
        );
        assert!(
            consumed.load(Ordering::Relaxed) > 0,
            "vendor received no audio at all — the replay did not exercise the uplink"
        );
    }

    /// Outcome of one arm of the discriminator replay.
    struct StallSplit {
        blocked_ms: i64,
        starved_ms: i64,
        /// The longest single backlogged iteration, wall ms.
        peak_ms: i64,
        wire_ms: i64,
        wall_ms: i64,
    }

    impl StallSplit {
        fn drain_rate(&self) -> f64 {
            if self.wall_ms <= 0 {
                return 0.0;
            }
            self.wire_ms as f64 / self.wall_ms as f64
        }
    }

    /// Run the real uplink against a real loopback vendor on a runtime with the
    /// **production topology**, and return the persisted blocked/starved split.
    ///
    /// `consume_rate` sets vendor greed (`0.0` = as fast as it can, i.e. no
    /// backpressure). `hog_busy` co-schedules a synchronous hog on the same
    /// runtime for that long in every cycle (a 200 ms yield, then the hog),
    /// standing in for `flush_segment`, a **non-async fn** that `receive_loop`
    /// calls and that therefore holds the single thread for the whole of
    /// `push_final_segment_with_turn_evidence`.
    async fn run_stall_arm(
        consume_rate: f64,
        vendor_initial_pause: Duration,
        hog_busy: Duration,
        preload_seconds: usize,
        max_ring_seconds: f64,
        run_secs: u64,
    ) -> StallSplit {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let consumed = Arc::new(AtomicUsize::new(0));
        let saw_finalize = Arc::new(AtomicBool::new(false));
        let stop_vendor = Arc::new(AtomicBool::new(false));

        // The vendor gets its OWN thread and its OWN runtime. In production it
        // is a remote machine; co-scheduling it here would let the harness's
        // own mock compete for the thread under test and manufacture the very
        // starvation the test is trying to attribute.
        let vendor_consumed = Arc::clone(&consumed);
        let vendor_finalize = Arc::clone(&saw_finalize);
        let vendor_stop = Arc::clone(&stop_vendor);
        let vendor = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
                .expect("vendor runtime");
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).expect("adopt listener");
                tokio::select! {
                    _ = run_mock_vendor(
                        listener,
                        consume_rate,
                        vendor_initial_pause,
                        vendor_consumed,
                        vendor_finalize,
                    ) => {}
                    _ = async {
                        while !vendor_stop.load(Ordering::Relaxed) {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                    } => {}
                }
            });
        });

        let ring = Arc::new(AudioRingBuffer::new());
        let live_buffer = Arc::new(LiveTranscriptBuffer::new("m-hol".into()));
        let app = tauri::test::mock_app();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();

        let samples = fixture_samples();
        // Loopback TCP socket buffers are large enough to absorb a whole short
        // test, so a merely slow peer never blocks the client. Preloading the
        // ring makes the send loop push far more than realtime at once, which
        // is what actually fills the kernel buffer and collapses the window.
        if preload_seconds > 0 {
            let want = preload_seconds * REPLAY_RATE as usize;
            let mut preload = Vec::with_capacity(want);
            while preload.len() < want {
                preload.extend_from_slice(&samples);
            }
            preload.truncate(want);
            ring.push(&preload);
        }
        let feed_ring = Arc::clone(&ring);
        let feeding = Arc::new(AtomicBool::new(true));
        let feeding_flag = Arc::clone(&feeding);
        let feeder = std::thread::spawn(move || {
            let tick = (REPLAY_RATE as usize) / 50; // 20 ms, the mixer cadence
            let mut cursor = 0usize;
            let mut next = std::time::Instant::now();
            while feeding_flag.load(Ordering::Relaxed) {
                let end = (cursor + tick).min(samples.len());
                feed_ring.push(&samples[cursor..end]);
                cursor = if end >= samples.len() { 0 } else { end };
                next += Duration::from_millis(20);
                let now = std::time::Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else {
                    next = now;
                }
            }
        });

        // The head-of-line blocker, co-scheduled on the SAME current-thread
        // runtime as the uplink — `std::thread::sleep`, not `tokio::time::sleep`,
        // because the point is to hold the executor, not to yield it.
        //
        // `hog_busy` must exceed `MAX_FRAMES_PER_WAKE` frames (1 s) to give
        // stalls longer than one wake can clear: the send loop sends up to a
        // second of audio per wake, so it clears a shorter hog's backlog in one
        // wake. The deterministic test asserts the resulting starvation
        // classification directly.
        let hogging = Arc::new(AtomicBool::new(true));
        let hog_flag = Arc::clone(&hogging);
        let hog = tokio::spawn(async move {
            if hog_busy.is_zero() {
                return;
            }
            while hog_flag.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(200)).await;
                std::thread::sleep(hog_busy);
            }
        });

        let stop_feeding = Arc::clone(&feeding);
        let stop_hog = Arc::clone(&hogging);
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(run_secs));
            stop_feeding.store(false, Ordering::Relaxed);
            stop_hog.store(false, Ordering::Relaxed);
            let _ = stop_tx.send(());
        });

        let uplink = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: false,
            max_ring_seconds,
            skip_after_seconds: 1.0,
            skip_keep_ms: 2_000,
        };
        let started = std::time::Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(run_secs + 40),
            super::stream_with_reconnect(
                "replay-key".to_string(),
                Some(format!("ws://127.0.0.1:{port}")),
                LiveCredentialRenewal::Reusable,
                app.handle().clone(),
                "m-hol".into(),
                Arc::clone(&ring),
                REPLAY_RATE,
                None,
                uplink,
                None,
                Some(Arc::clone(&live_buffer)),
                stop_rx,
                None,
            ),
        )
        .await;
        let wall_ms = started.elapsed().as_millis() as i64;

        feeding.store(false, Ordering::Relaxed);
        hogging.store(false, Ordering::Relaxed);
        stop_vendor.store(true, Ordering::Relaxed);
        let _ = feeder.join();
        let _ = stopper.join();
        hog.abort();
        let _ = vendor.join();

        assert!(result.is_ok(), "arm wedged (timeout)");
        let evidence = live_buffer.stream_evidence_snapshot();
        assert!(
            consumed.load(Ordering::Relaxed) > 0,
            "harness defect: the vendor received no audio, so the arm measured nothing"
        );
        StallSplit {
            blocked_ms: evidence.uplink_stall_blocked_ms.unwrap_or(0),
            starved_ms: evidence.uplink_stall_starved_ms.unwrap_or(0),
            peak_ms: evidence.uplink_stall_peak_ms.unwrap_or(0),
            wire_ms: evidence.uplink_wire_audio_ms.unwrap_or(0),
            wall_ms,
        }
    }

    /// **The runtime-starvation discriminator.**
    ///
    /// The two surviving candidate causes of the ~1/5-realtime tap — socket
    /// backpressure and head-of-line blocking on the shared current-thread
    /// runtime — can produce similar tap/wire evidence. This isolates the
    /// scheduler cause against the real `send_audio_loop`, a real loopback
    /// socket, and the production runtime topology. Zero-window socket failure
    /// has its own deadline-and-loss regression.
    ///
    /// Note `flavor = "current_thread"`. Every existing uplink harness in this
    /// file uses `multi_thread`, which is exactly why none of them could ever
    /// reproduce head-of-line blocking: with spare workers the send loop always
    /// gets a thread. Production has one (the runtime `SonioxStreamer::run`
    /// builds).
    ///
    /// **What this establishes and what it does not.** It establishes that
    /// runtime head-of-line blocking reads as STARVED in the persisted split and
    /// keeps the send loop off the thread for most of the run, with the socket
    /// willing throughout. It does not assign that cause to any historical
    /// session, and it does not pin a drain rate: whether the shed rule drops
    /// 2 s after the second stall turns on a 20 ms remainder against the 4 s
    /// soft cap (LUM-0323).
    #[tokio::test(flavor = "current_thread")]
    async fn persisted_timing_identifies_runtime_head_of_line_starvation() {
        // ARM 1 — RUNTIME. Vendor reads as fast as it can, so the socket cannot
        // be the cause by construction; a 4 s synchronous hog on a 4.2 s cycle
        // shares the uplink's thread, so the send loop runs only in the 200 ms
        // gaps.
        let runtime_arm = run_stall_arm(
            0.0,
            Duration::ZERO,
            Duration::from_millis(4_000),
            0,
            2.0,
            10,
        )
        .await;
        println!(
            "[hol] RUNTIME arm: blocked {}ms starved {}ms peak {}ms wire {:.2}s wall {:.2}s drain {:.2}x",
            runtime_arm.blocked_ms,
            runtime_arm.starved_ms,
            runtime_arm.peak_ms,
            runtime_arm.wire_ms as f64 / 1_000.0,
            runtime_arm.wall_ms as f64 / 1_000.0,
            runtime_arm.drain_rate(),
        );

        // Harness sanity: the arm must have produced backlogged iterations,
        // otherwise the assertions below are vacuous.
        assert!(
            runtime_arm.blocked_ms + runtime_arm.starved_ms > 0,
            "RUNTIME arm recorded no backlogged iteration at all"
        );

        // The persisted pair identifies the synchronous single-thread hog as
        // scheduler starvation. Zero-window behavior now has a stricter,
        // separate real-socket regression that asserts the write deadline and
        // typed drained-audio loss; a short pause cannot reliably dominate
        // macOS's auto-tuned socket buffers.
        assert!(
            runtime_arm.starved_ms > runtime_arm.blocked_ms * 2,
            "head-of-line blocking must read as STARVED, got blocked={}ms starved={}ms",
            runtime_arm.blocked_ms,
            runtime_arm.starved_ms
        );

        // And the hog really held the uplink: for at least half of the run the
        // send loop had a frame waiting and was not scheduled. This holds
        // whatever the machine is doing; the audio on the wire does not
        // (LUM-0323). After a 4 s stall the backlog is 4.00 s plus whatever 20 ms
        // pushes had not yet made a 100 ms frame, right at the 4 s soft cap, and
        // the shed rule (decision 0001) drops 2 s only when it is above. Where
        // the feeder's pushes fall against the stalls decides that, so the same
        // code puts 6.6 s or 8.6 s on the wire in 12.6 s. The share is about 65%
        // rather than nearly all: Stop arrives during the third stall, which is
        // never closed as an iteration, though the wall time counts it.
        assert!(
            runtime_arm.starved_ms * 2 >= runtime_arm.wall_ms,
            "the hog must keep the uplink unscheduled for at least half the run: starved {}ms of {}ms",
            runtime_arm.starved_ms,
            runtime_arm.wall_ms
        );

        // And the stalls are long ones: the longest single stall must be
        // longer than one wake can send. The starved share alone cannot tell
        // this hog from a short one: a 500 ms hog on a 700 ms cycle also starves
        // the loop for most of the run, but one wake clears each of its stalls.
        // A busy machine can only lengthen a stall.
        let one_wake_ms =
            (super::MAX_FRAMES_PER_WAKE as u64 * super::SONIOX_UPLINK_BATCH_MS) as i64;
        assert!(
            runtime_arm.peak_ms > one_wake_ms,
            "the longest stall ({}ms) must exceed what one wake can send ({one_wake_ms}ms)",
            runtime_arm.peak_ms
        );
    }

    /// A bounded backlog catches up faster than realtime through the real
    /// uplink on the production runtime topology.
    ///
    /// The `VecDeque` change was justified by microbenchmarks of
    /// `AudioRingBuffer` itself. That is the right tier for "is this call
    /// O(chunk)" (see `audio::buffer::tests::front_drain_does_not_relocate_the_ring_tail`,
    /// which is red against the `Vec` form) and the wrong tier for "does ring
    /// depth slow the uplink down". This runs the real `send_audio_loop` over a
    /// real loopback socket with `flavor = "current_thread"` — production's
    /// shape (the runtime `SonioxStreamer::run` builds), and the reason no
    /// `multi_thread` harness in this file could ever see a single-threaded
    /// stall.
    ///
    /// Both arms use a greedy vendor and no hog, so socket backpressure and
    /// head-of-line blocking — the two causes the sibling test separates — are
    /// excluded by construction. The only difference is ring depth at start.
    ///
    #[tokio::test(flavor = "current_thread")]
    async fn a_bounded_ring_is_drained_faster_than_realtime_through_the_real_uplink() {
        // No hog, greedy vendor. Seed exactly the hard ceiling: the harness
        // must exercise the supported production state, not bypass the safety
        // bound with a 300-second test-only queue.
        const DEEP_SECONDS: usize = 10;
        const RUN_SECS: u64 = 5;

        let shallow = run_stall_arm(0.0, Duration::ZERO, Duration::ZERO, 0, 600.0, RUN_SECS).await;
        let deep = run_stall_arm(
            0.0,
            Duration::ZERO,
            Duration::ZERO,
            DEEP_SECONDS,
            600.0,
            RUN_SECS,
        )
        .await;
        println!(
            "[ring] SHALLOW: wire {:.2}s wall {:.2}s drain {:.2}x | DEEP({DEEP_SECONDS}s): wire \
             {:.2}s wall {:.2}s drain {:.2}x",
            shallow.wire_ms as f64 / 1_000.0,
            shallow.wall_ms as f64 / 1_000.0,
            shallow.drain_rate(),
            deep.wire_ms as f64 / 1_000.0,
            deep.wall_ms as f64 / 1_000.0,
            deep.drain_rate(),
        );

        // The control: with nothing banked, the uplink can only send what the
        // feeder produces, so it tracks realtime. If this drifts far from 1.0x
        // the harness is measuring something other than the drain.
        assert!(
            shallow.drain_rate() > 0.8 && shallow.drain_rate() < 1.3,
            "control arm should track realtime, got {:.2}x",
            shallow.drain_rate()
        );

        // The result: the maximum supported backlog catches up materially
        // faster than realtime. The threshold leaves scheduler headroom while
        // still detecting a regression to realtime drain.
        assert!(
            deep.drain_rate() > 1.5,
            "a bounded ring must drain faster than realtime, got {:.2}x ({}ms of wire in {}ms)",
            deep.drain_rate(),
            deep.wire_ms,
            deep.wall_ms
        );
        assert!(
            deep.wire_ms > shallow.wire_ms * 3 / 2,
            "the bounded-backlog arm must deliver materially more audio in the same wall time; deep={}ms \
             shallow={}ms",
            deep.wire_ms,
            shallow.wire_ms
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as TestMutex;
    use tauri::Listener;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stalled_real_socket_is_bounded_and_records_drained_audio_loss() {
        let (websocket, vendor) = super::super::socket_test_support::stalling_websocket().await;
        let (ws_tx, _) = websocket.split();
        let rate = 16_000_u32;
        let ring = Arc::new(AudioRingBuffer::new());
        super::super::configure_ring_hard_limit(&ring, rate);
        ring.push(&super::super::socket_test_support::adverse_pcm(30, rate));
        assert_eq!(ring.len(), rate as usize * 10);
        let producer = super::super::socket_test_support::saturate_ring(Arc::clone(&ring), rate);

        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-stall-regression".into()));
        let (finalize_tx, _finalize_rx) = tokio::sync::watch::channel(false);
        let (_stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let result = tokio::time::timeout(
            UPLINK_WRITE_TIMEOUT + Duration::from_secs(12),
            send_audio_loop(
                ws_tx,
                Arc::clone(&ring),
                rate,
                SonioxSendContext {
                    uplink: LiveTranscriptUplinkSettings::from_settings(
                        &crate::ipc::settings::Settings::default(),
                    ),
                    live_buffer: Some(Arc::clone(&buffer)),
                    finalize_sent: finalize_tx,
                    stop_signal: stop_rx,
                    pending_audio: new_pending_audio(),
                },
            ),
        )
        .await
        .expect("Soniox sender exceeded its write bound");
        producer.abort();
        vendor.abort();

        assert!(result.is_err(), "the stalling peer must fail the sender");
        assert!(ring.len() <= rate as usize * 10);
        let evidence = buffer.stream_evidence_snapshot();
        assert!(evidence.dropped_audio_ms > 0, "{evidence:?}");
        assert!(
            evidence
                .degradation_signals
                .iter()
                .any(|signal| signal.starts_with("soniox_uplink_")),
            "{evidence:?}"
        );
    }

    /// The probe has to be able to tell the two conventions apart, or it is not
    /// worth running. These are the two shapes the same sentence takes.
    #[test]
    fn token_shape_separates_the_two_whitespace_conventions() {
        let mut leading = TokenShapeCounts::default();
        for token in [" the", " quick", " brown"] {
            leading.observe(token);
        }
        assert_eq!(leading.leading, 3);
        assert_eq!(leading.trailing, 0);

        let mut trailing = TokenShapeCounts::default();
        for token in ["the ", "quick ", "brown"] {
            trailing.observe(token);
        }
        assert_eq!(trailing.trailing, 2);
        assert_eq!(trailing.leading, 0);
        assert_eq!(
            trailing.neither, 1,
            "the last token before a boundary trails nothing, which is the \
             ambiguity that made the earlier heuristic unsound"
        );
    }

    /// A word split into two tokens is the thing being counted, under either
    /// convention: neither half carries whitespace at the seam.
    #[test]
    fn token_shape_counts_a_split_word_as_neither() {
        let mut counts = TokenShapeCounts::default();
        counts.observe(" inc");
        counts.observe("lined");
        assert_eq!(counts.leading, 1);
        assert_eq!(counts.neither, 1);
    }

    /// Protocol sentinels are not speech and would bias the answer.
    #[test]
    fn token_shape_ignores_control_tokens_and_empties() {
        let mut counts = TokenShapeCounts::default();
        counts.observe(ENDPOINT_TOKEN);
        counts.observe(FINALIZE_TOKEN);
        counts.observe("");
        assert_eq!(counts, TokenShapeCounts::default());
    }

    /// LUM-0336. Runs `script` through `receive_loop` as one session, with the finalize armed
    /// when `at_stop`, and returns its result and the lines it saved: text, start and end.
    async fn run_soniox_session(
        script: Vec<Value>,
        at_stop: bool,
    ) -> (Result<(), String>, Vec<(String, i64, i64)>) {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("unconfirmed-words".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let (websocket, vendor) =
            super::super::socket_test_support::scripted_provider_websocket(script).await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        if at_stop {
            finalize_tx.send(true).expect("arm the finalize drain");
        }
        let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
        let result = receive_loop(
            ws_rx,
            app.handle().clone(),
            "unconfirmed-words".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            SonioxReceiveSignals {
                finalize_sent: finalize_rx,
                end_receiving: end_rx,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await;
        let _ = vendor.await;
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
        let lines = buffer
            .snapshot_segments()
            .into_iter()
            .map(|row| (row.text, row.start_ms, row.end_ms))
            .collect();
        (result, lines)
    }

    fn texts(lines: &[(String, i64, i64)]) -> Vec<&str> {
        lines.iter().map(|(text, _, _)| text.as_str()).collect()
    }

    /// "opening words" confirmed by speaker 7, then "brief reply" heard from speaker 8 and not
    /// confirmed yet. The confirmed run is under a second, so it is not cut for its length
    /// (`MAX_FINAL_RUN_MS_BEFORE_FLUSH`).
    fn confirmed_then_unconfirmed() -> Value {
        json!({
            "tokens": [
                {"text": "opening ", "is_final": true, "speaker": "7", "start_ms": 0, "end_ms": 500},
                {"text": "words", "is_final": true, "speaker": "7", "start_ms": 500, "end_ms": 1_000},
                {"text": "brief ", "is_final": false, "speaker": "8", "start_ms": 1_000, "end_ms": 1_500},
                {"text": "reply", "is_final": false, "speaker": "8", "start_ms": 1_500, "end_ms": 2_200}
            ]
        })
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_session_the_vendor_ends_keeps_the_words_it_had_not_confirmed() {
        // LUM-0336. Soniox ends the session at its limit while still unsure of the last words.
        // They are saved as they stood, once, after the confirmed ones and on their own line
        // (another speaker said them); before, they were lost with the session.
        let (result, lines) = run_soniox_session(
            vec![
                confirmed_then_unconfirmed(),
                json!({
                    "error_code": 403,
                    "error_type": "temp_api_key_session_expired",
                    "error_message": "Temporary API key session duration limit exceeded. Create a new temporary API key to start a new session.",
                }),
            ],
            false,
        )
        .await;
        assert!(result.is_err(), "{result:?}");
        assert_eq!(texts(&lines), ["opening words", "brief reply"]);
        assert!(lines[1].1 >= lines[0].2, "{lines:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_session_that_closes_keeps_the_words_the_vendor_had_not_confirmed() {
        // LUM-0336. The same words, and the connection closes instead of an error frame.
        let (result, lines) = run_soniox_session(vec![confirmed_then_unconfirmed()], false).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(texts(&lines), ["opening words", "brief reply"]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn only_the_last_window_of_unconfirmed_words_is_kept() {
        // LUM-0336. Soniox re-sends its whole window of unconfirmed words in every message and
        // revises it as it hears more: only the last window stands, and a message without a
        // `tokens` array changes nothing (an empty array would empty the window).
        let (result, lines) = run_soniox_session(
            vec![
                json!({"tokens": [
                    {"text": "brief ", "is_final": false, "speaker": "8", "start_ms": 3_000, "end_ms": 3_500},
                    {"text": "replay", "is_final": false, "speaker": "8", "start_ms": 3_500, "end_ms": 4_200}
                ]}),
                json!({"tokens": [
                    {"text": "brief ", "is_final": false, "speaker": "8", "start_ms": 3_000, "end_ms": 3_500},
                    {"text": "reply ", "is_final": false, "speaker": "8", "start_ms": 3_500, "end_ms": 4_200},
                    {"text": "now", "is_final": false, "speaker": "8", "start_ms": 4_200, "end_ms": 4_600}
                ]}),
                json!({"final_audio_proc_ms": 3_000, "total_audio_proc_ms": 4_600}),
            ],
            false,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(texts(&lines), ["brief reply now"]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_control_token_is_never_kept_as_a_word() {
        // LUM-0336. Soniox's control tokens are always confirmed today; one that came unconfirmed
        // would still not be written into a line when the session ends.
        let (result, lines) = run_soniox_session(
            vec![json!({"tokens": [
                {"text": "brief ", "is_final": false, "speaker": "8", "start_ms": 0, "end_ms": 500},
                {"text": "reply", "is_final": false, "speaker": "8", "start_ms": 500, "end_ms": 1_200},
                {"text": "<end>", "is_final": false, "speaker": "8"}
            ]})],
            false,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(texts(&lines), ["brief reply"]);
    }

    /// LUM-0336. A receive side reading a vendor that sent `message` and then went quiet with
    /// the socket open, once the words have arrived: its task, the finalize sender (which the
    /// send side owns in the app), the sender that tells it to end, and the buffer it writes to.
    async fn receive_side_holding(
        message: Value,
    ) -> (
        tokio::task::JoinHandle<Result<(), String>>,
        tokio::sync::watch::Sender<bool>,
        tokio::sync::watch::Sender<bool>,
        Arc<LiveTranscriptBuffer>,
    ) {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("end-receiving".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let (sent_tx, sent_rx) = tokio::sync::oneshot::channel();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the vendor");
        let address = listener.local_addr().expect("the vendor's address");
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept the app");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("the handshake");
            ws.send(Message::Text(message.to_string()))
                .await
                .expect("send the words");
            let _ = sent_tx.send(());
            std::future::pending::<()>().await;
        });
        let stream = tokio::net::TcpStream::connect(address)
            .await
            .expect("connect to the vendor");
        let (websocket, _) = tokio_tungstenite::client_async(
            format!("ws://{address}"),
            MaybeTlsStream::Plain(stream),
        )
        .await
        .expect("the handshake");
        let (_ws_tx, ws_rx) = websocket.split();
        let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        let (end_tx, end_rx) = tokio::sync::watch::channel(false);
        let writing_to = Arc::clone(&buffer);
        let receiving = tokio::spawn(async move {
            receive_loop(
                ws_rx,
                app.handle().clone(),
                "end-receiving".to_string(),
                Some(writing_to),
                Some(epoch),
                SonioxReceiveSignals {
                    finalize_sent: finalize_rx,
                    end_receiving: end_rx,
                },
                Arc::new(AtomicBool::new(false)),
            )
            .await
        });
        sent_rx.await.expect("the vendor sent its words");
        tokio::time::sleep(Duration::from_millis(100)).await;
        (receiving, finalize_tx, end_tx, buffer)
    }

    fn saved_texts(buffer: &LiveTranscriptBuffer) -> Vec<String> {
        assert!(super::super::live_common::drain_ordered_events(
            buffer,
            Duration::from_secs(2)
        ));
        buffer
            .snapshot_segments()
            .into_iter()
            .map(|row| row.text)
            .collect()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_send_side_that_ends_first_lets_the_receive_side_save_its_words() {
        // LUM-0336. The send side ended in the middle of a session while the vendor had sent
        // words and gone quiet. The receive side is told to end: it saves the confirmed words
        // not yet on a line and the unconfirmed ones, and ends cleanly. Before, it was aborted
        // at once and both were lost.
        let (mut receiving, finalize_tx, end_tx, buffer) =
            receive_side_holding(confirmed_then_unconfirmed()).await;
        // The send side has ended, and its finalize sender with it, as in the app.
        drop(finalize_tx);
        end_receive_side(&mut receiving, &end_tx, false).await;
        assert!(*end_tx.borrow(), "the receive side was told to end");
        assert!(receiving.is_finished(), "it ended within the grace");
        assert_eq!(saved_texts(&buffer), ["opening words", "brief reply"]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn at_stop_the_receive_side_is_aborted_as_before() {
        // LUM-0336. At Stop the finalize drain has had its bounded wait already, so the receive
        // side is aborted at once, as before: Stop's timing does not change.
        let (mut receiving, finalize_tx, end_tx, buffer) =
            receive_side_holding(confirmed_then_unconfirmed()).await;
        // At Stop the finalize is sent before the send side ends.
        finalize_tx.send(true).expect("the finalize");
        drop(finalize_tx);
        end_receive_side(&mut receiving, &end_tx, true).await;
        assert!(!*end_tx.borrow(), "nothing was asked of the receive side");
        assert!(receiving.await.expect_err("aborted").is_cancelled());
        assert!(saved_texts(&buffer).is_empty());
    }

    /// Review F1, fast form. In production `send_audio_loop` owns the only finalize sender, so it
    /// is gone before `end_receive_side` runs. Predicted at commit d60ebf89: FAILS (nothing saved).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review_a_finalize_sender_gone_with_the_send_side_does_not_hide_the_end_signal() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("review-finalize-gone".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let (sent_tx, sent_rx) = tokio::sync::oneshot::channel();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the vendor");
        let address = listener.local_addr().expect("the vendor's address");
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept the app");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("the handshake");
            ws.send(Message::Text(confirmed_then_unconfirmed().to_string()))
                .await
                .expect("send the words");
            let _ = sent_tx.send(());
            std::future::pending::<()>().await;
        });
        let stream = tokio::net::TcpStream::connect(address)
            .await
            .expect("connect to the vendor");
        let (websocket, _) = tokio_tungstenite::client_async(
            format!("ws://{address}"),
            MaybeTlsStream::Plain(stream),
        )
        .await
        .expect("the handshake");
        let (_ws_tx, ws_rx) = websocket.split();
        let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        let (end_tx, end_rx) = tokio::sync::watch::channel(false);
        let mut receiving = tokio::spawn(receive_loop(
            ws_rx,
            app.handle().clone(),
            "review-finalize-gone".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            SonioxReceiveSignals {
                finalize_sent: finalize_rx,
                end_receiving: end_rx,
            },
            Arc::new(AtomicBool::new(false)),
        ));
        sent_rx.await.expect("the vendor sent its words");
        tokio::time::sleep(Duration::from_millis(100)).await;
        drop(finalize_tx);
        end_receive_side(&mut receiving, &end_tx, false).await;
        assert_eq!(saved_texts(&buffer), ["opening words", "brief reply"]);
    }

    /// Review F1, production path: the real `stream_once` and send loop, and a vendor that sends
    /// words and then stops reading, so the send side fails first on its 3 s bound. About 4 s.
    /// Predicted at commit d60ebf89: FAILS (nothing saved).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review_stream_once_saves_the_held_words_when_its_send_side_fails_first() {
        let rate = 16_000_u32;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the vendor");
        let port = listener.local_addr().expect("the vendor's address").port();
        let vendor = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept the app");
            let _ = socket2::SockRef::from(&stream).set_recv_buffer_size(4 * 1_024);
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("the handshake");
            ws.send(Message::Text(confirmed_then_unconfirmed().to_string()))
                .await
                .expect("send the words");
            std::future::pending::<()>().await;
        });
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("review-stream-once".into()));
        let ring = Arc::new(AudioRingBuffer::new());
        super::super::configure_ring_hard_limit(&ring, rate);
        ring.push(&super::super::socket_test_support::adverse_pcm(30, rate));
        let producer = super::super::socket_test_support::saturate_ring(Arc::clone(&ring), rate);
        let (_stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
        let outcome = tokio::time::timeout(
            UPLINK_WRITE_TIMEOUT + Duration::from_secs(15),
            stream_once(
                "review-key".to_string(),
                Some(format!("ws://127.0.0.1:{port}")),
                app.handle().clone(),
                "review-stream-once".to_string(),
                Arc::clone(&ring),
                rate,
                None,
                LiveTranscriptUplinkSettings::from_settings(
                    &crate::ipc::settings::Settings::default(),
                ),
                None,
                Some(Arc::clone(&buffer)),
                &mut stop_rx,
                Arc::new(AtomicBool::new(false)),
                None,
            ),
        )
        .await
        .expect("stream_once stays inside its bounds");
        producer.abort();
        vendor.abort();
        assert!(
            outcome.is_err(),
            "the stalled vendor fails the send side first"
        );
        assert_eq!(saved_texts(&buffer), ["opening words", "brief reply"]);
    }

    /// Review F2: the `finished` exit. Predicted at commit d60ebf89: passes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review_a_finished_message_keeps_its_own_unconfirmed_words_once() {
        let mut last = confirmed_then_unconfirmed();
        last["finished"] = json!(true);
        let (result, lines) = run_soniox_session(vec![last], false).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(texts(&lines), ["opening words", "brief reply"]);
    }

    /// Review F2: the receive-error exit. A socket dropped without a close frame is a receive
    /// error in tokio-tungstenite 0.21. Predicted at commit d60ebf89: passes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review_a_socket_dropped_without_a_close_keeps_the_words_not_yet_confirmed() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("review-socket-dropped".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the vendor");
        let address = listener.local_addr().expect("the vendor's address");
        let vendor = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept the app");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("the handshake");
            ws.send(Message::Text(confirmed_then_unconfirmed().to_string()))
                .await
                .expect("send the words");
            drop(ws);
        });
        let stream = tokio::net::TcpStream::connect(address)
            .await
            .expect("connect to the vendor");
        let (websocket, _) = tokio_tungstenite::client_async(
            format!("ws://{address}"),
            MaybeTlsStream::Plain(stream),
        )
        .await
        .expect("the handshake");
        let (_ws_tx, ws_rx) = websocket.split();
        let (_finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            receive_loop(
                ws_rx,
                app.handle().clone(),
                "review-socket-dropped".to_string(),
                Some(Arc::clone(&buffer)),
                Some(epoch),
                SonioxReceiveSignals {
                    finalize_sent: finalize_rx,
                    end_receiving: end_rx,
                },
                Arc::new(AtomicBool::new(false)),
            ),
        )
        .await
        .expect("the receive side ends with the socket");
        let _ = vendor.await;
        assert!(result.is_err(), "{result:?}");
        assert_eq!(saved_texts(&buffer), ["opening words", "brief reply"]);
    }

    /// Review F2: Stop's drain runs out with words unconfirmed (claim C3). About 15 s.
    /// Predicted at commit d60ebf89: passes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review_at_stop_a_drain_that_runs_out_keeps_the_words_not_yet_confirmed() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("review-drain-ran-out".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the vendor");
        let address = listener.local_addr().expect("the vendor's address");
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept the app");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("the handshake");
            ws.send(Message::Text(confirmed_then_unconfirmed().to_string()))
                .await
                .expect("send the words");
            std::future::pending::<()>().await;
        });
        let stream = tokio::net::TcpStream::connect(address)
            .await
            .expect("connect to the vendor");
        let (websocket, _) = tokio_tungstenite::client_async(
            format!("ws://{address}"),
            MaybeTlsStream::Plain(stream),
        )
        .await
        .expect("the handshake");
        let (_ws_tx, ws_rx) = websocket.split();
        let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        finalize_tx.send(true).expect("arm the finalize drain");
        let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
        let result = tokio::time::timeout(
            Duration::from_millis(FINAL_DRAIN_MS + 5_000),
            receive_loop(
                ws_rx,
                app.handle().clone(),
                "review-drain-ran-out".to_string(),
                Some(Arc::clone(&buffer)),
                Some(epoch),
                SonioxReceiveSignals {
                    finalize_sent: finalize_rx,
                    end_receiving: end_rx,
                },
                Arc::new(AtomicBool::new(false)),
            ),
        )
        .await
        .expect("the drain is bounded");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(saved_texts(&buffer), ["opening words", "brief reply"]);
        drop(finalize_tx);
    }

    /// Review, C2 pin: an error frame that also confirms the window. The error is read before
    /// the frame's words, so the earlier window is written once. Predicted at commit d60ebf89:
    /// passes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review_an_error_frame_that_also_confirms_the_window_writes_it_once() {
        let (result, lines) = run_soniox_session(
            vec![
                confirmed_then_unconfirmed(),
                json!({
                    "tokens": [
                        {"text": "brief ", "is_final": true, "speaker": "8", "start_ms": 1_000, "end_ms": 1_500},
                        {"text": "reply", "is_final": true, "speaker": "8", "start_ms": 1_500, "end_ms": 2_200}
                    ],
                    "error_code": 503,
                    "error_type": "service_unavailable",
                    "error_message": "Cannot continue request.",
                }),
            ],
            false,
        )
        .await;
        assert!(result.is_err(), "{result:?}");
        assert_eq!(texts(&lines), ["opening words", "brief reply"]);
    }

    /// Review 2, R2-1: a gone finalize sender is read by whether a finalize was sent, not by
    /// whether this receiver saw it change. A receiver that already holds the finalize as seen
    /// (here one subscribed after it) must still arm Stop's drain, so `<fin>` ends the stream as
    /// Stop's acknowledgement. Not reachable in the app today. Predicted at commit 253a0399:
    /// FAILS (no completion barrier: the drain never armed).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review2_a_finalize_already_seen_still_arms_the_drain_when_its_sender_goes() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("review2-finalize-seen".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let (websocket, vendor) = super::super::socket_test_support::scripted_provider_websocket(
            vec![
                confirmed_then_unconfirmed(),
                json!({"tokens": [
                    {"text": "brief ", "is_final": true, "speaker": "8", "start_ms": 1_000, "end_ms": 1_500},
                    {"text": "reply", "is_final": true, "speaker": "8", "start_ms": 1_500, "end_ms": 2_200},
                    {"text": "<fin>", "is_final": true}
                ]}),
            ],
        )
        .await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (finalize_tx, _first_rx) = tokio::sync::watch::channel(false);
        finalize_tx.send(true).expect("the finalize");
        let finalize_rx = finalize_tx.subscribe();
        drop(finalize_tx);
        let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            receive_loop(
                ws_rx,
                app.handle().clone(),
                "review2-finalize-seen".to_string(),
                Some(Arc::clone(&buffer)),
                Some(epoch),
                SonioxReceiveSignals {
                    finalize_sent: finalize_rx,
                    end_receiving: end_rx,
                },
                Arc::new(AtomicBool::new(false)),
            ),
        )
        .await
        .expect("the stream ends");
        let _ = vendor.await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(saved_texts(&buffer), ["opening words", "brief reply"]);
        assert_eq!(
            buffer
                .stream_evidence_snapshot()
                .completion_barrier
                .as_deref(),
            Some("soniox_finalize_ack"),
            "the finalize was sent, so `<fin>` is Stop's acknowledgement"
        );
    }

    /// Review 2, R2-2 pin: at Stop, a send side that failed before it could send the finalize
    /// leaves no drain at all, and the receive side is aborted at once with what it holds, as on
    /// main. `end_receive_side`'s doc says the drain "has already had its bounded wait"; on this
    /// path it never ran. Predicted at commit 253a0399: passes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review2_at_stop_a_send_side_that_failed_first_gets_no_drain_and_no_grace() {
        let (mut receiving, finalize_tx, end_tx, buffer) =
            receive_side_holding(confirmed_then_unconfirmed()).await;
        // The send side failed while Stop was pending: its sender went without a finalize.
        drop(finalize_tx);
        let started = tokio::time::Instant::now();
        end_receive_side(&mut receiving, &end_tx, true).await;
        assert!(
            started.elapsed() < Duration::from_millis(100),
            "no grace at Stop"
        );
        assert!(!*end_tx.borrow(), "nothing was asked of the receive side");
        assert!(receiving.await.expect_err("aborted").is_cancelled());
        assert!(
            saved_texts(&buffer).is_empty(),
            "the held words are lost at this Stop, as on main"
        );
    }

    /// Review 2, R2-3a: after the send side (and its finalize sender) has gone, a close the
    /// vendor sends is recorded as a closed socket, not as Stop's barrier failing.
    /// Predicted at commit 253a0399: passes (fails with the old reading of a gone sender).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn review2_a_close_after_the_send_side_went_is_not_recorded_as_stops() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("review2-close-label".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let (sent_tx, sent_rx) = tokio::sync::oneshot::channel();
        let (close_tx, close_rx) = tokio::sync::oneshot::channel::<()>();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the vendor");
        let address = listener.local_addr().expect("the vendor's address");
        let vendor = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept the app");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("the handshake");
            ws.send(Message::Text(confirmed_then_unconfirmed().to_string()))
                .await
                .expect("send the words");
            let _ = sent_tx.send(());
            let _ = close_rx.await;
            let _ = ws.close(None).await;
        });
        let stream = tokio::net::TcpStream::connect(address)
            .await
            .expect("connect to the vendor");
        let (websocket, _) = tokio_tungstenite::client_async(
            format!("ws://{address}"),
            MaybeTlsStream::Plain(stream),
        )
        .await
        .expect("the handshake");
        let (_ws_tx, ws_rx) = websocket.split();
        let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
        let receiving = tokio::spawn(receive_loop(
            ws_rx,
            app.handle().clone(),
            "review2-close-label".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            SonioxReceiveSignals {
                finalize_sent: finalize_rx,
                end_receiving: end_rx,
            },
            Arc::new(AtomicBool::new(false)),
        ));
        sent_rx.await.expect("the vendor sent its words");
        tokio::time::sleep(Duration::from_millis(100)).await;
        // The send side has ended, its finalize sender with it; then the vendor closes.
        drop(finalize_tx);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let _ = close_tx.send(());
        let result = tokio::time::timeout(Duration::from_secs(3), receiving)
            .await
            .expect("the close ends the receive side")
            .expect("the receive side did not panic");
        let _ = vendor.await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(saved_texts(&buffer), ["opening words", "brief reply"]);
        let signals = buffer.stream_evidence_snapshot().degradation_signals;
        assert!(
            signals
                .iter()
                .any(|signal| signal == "soniox_socket_closed"),
            "{signals:?}"
        );
        assert!(
            !signals
                .iter()
                .any(|signal| signal == "soniox_socket_closed_before_barrier"),
            "{signals:?}"
        );
    }

    /// Review 2, R2-3b: plan step 3 through the real reconnect loop. The vendor ends the first
    /// session at its limit while unsure of the last words; the loop opens the next session,
    /// which says one line; the user stops. The held words are saved once, after the confirmed
    /// ones and before the next session's line. About 2 s. Predicted at commit 253a0399: passes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn review2_words_held_at_the_hour_mark_are_saved_once_before_the_next_session() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the vendor");
        let port = listener.local_addr().expect("the vendor's address").port();
        let (spoke_tx, spoke_rx) = tokio::sync::oneshot::channel::<()>();
        let vendor = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("first connection");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("first handshake");
            let _ = ws.next().await; // the app's configuration
            ws.send(Message::Text(confirmed_then_unconfirmed().to_string()))
                .await
                .expect("send the words");
            let ended = json!({
                "error_code": 403,
                "error_type": "temp_api_key_session_expired",
                "error_message": "Temporary API key session duration limit exceeded. Create a new temporary API key to start a new session.",
            });
            ws.send(Message::Text(ended.to_string()))
                .await
                .expect("end the session");
            drop(ws);

            let (stream, _) = listener.accept().await.expect("second connection");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("second handshake");
            let _ = ws.next().await; // the app's configuration
            let line = json!({"tokens": [
                {"text": "next ", "is_final": true, "speaker": "7", "start_ms": 3_000, "end_ms": 3_400},
                {"text": "session", "is_final": true, "speaker": "7", "start_ms": 3_400, "end_ms": 3_900}
            ]});
            ws.send(Message::Text(line.to_string()))
                .await
                .expect("send the next line");
            let _ = spoke_tx.send(());
            while let Some(Ok(message)) = ws.next().await {
                match message {
                    Message::Text(text) if text.contains("finalize") => {
                        let ack = json!({"tokens": [{"text": "<fin>", "is_final": true}]});
                        let _ = ws.send(Message::Text(ack.to_string())).await;
                        return;
                    }
                    Message::Close(_) => return,
                    _ => {}
                }
            }
        });
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("review2-hour-mark".into()));
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let stopper = tokio::spawn(async move {
            let _ = spoke_rx.await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = stop_tx.send(());
        });
        let result = tokio::time::timeout(
            Duration::from_secs(20),
            stream_with_reconnect(
                "review-key".to_string(),
                Some(format!("ws://127.0.0.1:{port}")),
                LiveCredentialRenewal::Reusable,
                app.handle().clone(),
                "review2-hour-mark".to_string(),
                Arc::new(AudioRingBuffer::new()),
                16_000,
                None,
                LiveTranscriptUplinkSettings::from_settings(
                    &crate::ipc::settings::Settings::default(),
                ),
                None,
                Some(Arc::clone(&buffer)),
                stop_rx,
                None,
            ),
        )
        .await;
        let _ = stopper.await;
        vendor.abort();
        assert!(matches!(result, Ok(Ok(()))), "{result:?}");
        assert_eq!(
            saved_texts(&buffer),
            ["opening words", "brief reply", "next session"]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn words_the_finalize_confirms_are_written_once() {
        // LUM-0336. At Stop the vendor confirms what it was unsure of in the message that
        // acknowledges the finalize. The window held from the message before is the same words,
        // so it is not kept again.
        let (result, lines) = run_soniox_session(
            vec![
                json!({"tokens": [
                    {"text": "closing ", "is_final": false, "speaker": "7", "start_ms": 0, "end_ms": 800},
                    {"text": "words", "is_final": false, "speaker": "7", "start_ms": 800, "end_ms": 1_600}
                ]}),
                json!({"tokens": [
                    {"text": "closing ", "is_final": true, "speaker": "7", "start_ms": 0, "end_ms": 800},
                    {"text": "words", "is_final": true, "speaker": "7", "start_ms": 800, "end_ms": 1_600},
                    {"text": "<fin>", "is_final": true}
                ]}),
            ],
            true,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(texts(&lines), ["closing words"]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cross_vendor_acceptance_soniox_raw_tokens_keep_aba_and_reconnect_truth() {
        let app = tauri::test::mock_app();
        let emitted = Arc::new(TestMutex::new(Vec::<Value>::new()));
        for event_name in ["transcript-partial", "transcript-segment"] {
            let sink = Arc::clone(&emitted);
            app.handle().listen(event_name, move |event| {
                if let Ok(payload) = serde_json::from_str::<Value>(event.payload()) {
                    sink.lock().unwrap().push(payload);
                }
            });
        }
        let buffer = Arc::new(LiveTranscriptBuffer::new("cross-vendor-soniox".into()));
        buffer.set_local_first(true);
        buffer.record_local_speaker_segment(0, 3_000, "owner-a".into());
        buffer.record_local_speaker_segment(3_000, 4_200, "owner-b".into());
        buffer.record_local_speaker_segment(4_200, 7_200, "owner-a".into());
        let epoch = buffer.begin_vendor_epoch("soniox");
        let script = vec![
            json!({
                "tokens": [
                    {"text": "old tail ", "is_final": false, "speaker": "7", "start_ms": 2_800, "end_ms": 3_000},
                    {"text": "brief reply", "is_final": false, "speaker": "8", "start_ms": 3_000}
                ]
            }),
            json!({
                "tokens": [
                    {"text": "opening ", "is_final": true, "speaker": "7", "start_ms": 0, "end_ms": 1_500, "confidence": 0.9},
                    {"text": "words", "is_final": true, "speaker": "7", "start_ms": 1_500, "end_ms": 3_000, "confidence": 0.9},
                    {"text": "brief ", "is_final": true, "speaker": "8", "start_ms": 3_000, "end_ms": 3_500, "confidence": 0.9},
                    {"text": "reply", "is_final": true, "speaker": "8", "start_ms": 3_500, "end_ms": 4_200, "confidence": 0.9},
                    {"text": "<end>", "is_final": true, "speaker": "../../hostile-raw-owner"}
                ]
            }),
            json!({
                "tokens": [
                    {"text": "opening ", "is_final": true, "speaker": "7", "start_ms": 4_200, "end_ms": 5_700, "confidence": 0.9},
                    {"text": "returns", "is_final": true, "speaker": "7", "start_ms": 5_700, "end_ms": 7_200, "confidence": 0.9},
                    {"text": "<fin>", "is_final": true}
                ]
            }),
        ];
        let (websocket, vendor) =
            super::super::socket_test_support::scripted_provider_websocket(script).await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        finalize_tx.send(true).expect("arm Soniox terminal drain");
        let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
        receive_loop(
            ws_rx,
            app.handle().clone(),
            "cross-vendor-soniox".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            SonioxReceiveSignals {
                finalize_sent: finalize_rx,
                end_receiving: end_rx,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .expect("Soniox raw replay");
        let _ = vendor.await;
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
        let first_session = buffer.snapshot_segments();
        super::super::socket_test_support::assert_cross_vendor_aba_rows(
            &first_session,
            &["opening words", "brief reply", "opening returns"],
            ["owner-a", "owner-b", "owner-a"],
        );
        let partial_key = emitted
            .lock()
            .unwrap()
            .iter()
            .find(|payload| payload.get("id").is_none() && payload["text"] == "brief reply")
            .and_then(|payload| payload["turn_key"].as_str().map(str::to_string))
            .expect("incoming Soniox partial membership");
        assert_eq!(
            first_session[1].turn_key.as_deref(),
            Some(partial_key.as_str()),
            "the Soniox partial and matching final changed rows"
        );
        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            "complete"
        );

        let previous_key = first_session[2].turn_key.clone();
        let reconnect_epoch = buffer.begin_vendor_epoch("soniox");
        let (websocket, vendor) = super::super::socket_test_support::scripted_provider_websocket(
            vec![json!({
                "tokens": [
                    {"text": "reconnected voice", "is_final": true, "speaker": "7", "start_ms": 0, "end_ms": 3_000}
                ],
                "finished": true
            })],
        )
        .await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (_finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
        receive_loop(
            ws_rx,
            app.handle().clone(),
            "cross-vendor-soniox".to_string(),
            Some(Arc::clone(&buffer)),
            Some(reconnect_epoch),
            SonioxReceiveSignals {
                finalize_sent: finalize_rx,
                end_receiving: end_rx,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .expect("Soniox reconnect replay");
        let _ = vendor.await;
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 4, "reconnect must add exactly one final");
        assert_ne!(
            rows[3].turn_key, previous_key,
            "a recycled raw label in a new epoch cannot reuse membership"
        );
        let serialized = serde_json::to_string(&*emitted.lock().unwrap()).unwrap();
        super::super::socket_test_support::assert_no_raw_provider_label(
            &serialized,
            &[
                "\"speaker\":\"7\"",
                "\"speaker\":\"8\"",
                "../../hostile-raw-owner",
            ],
        );

        for (case, invalid_start) in [("missing", None), ("negative", Some(-1))] {
            let meeting_id = format!("cross-vendor-soniox-{case}-cut");
            let fallback = Arc::new(LiveTranscriptBuffer::new(meeting_id.clone()));
            let fallback_epoch = fallback.begin_vendor_epoch("soniox");
            let mut incoming = json!({
                "text": "future reply", "is_final": true, "speaker": "8", "end_ms": 4_200
            });
            if let Some(start_ms) = invalid_start {
                incoming["start_ms"] = json!(start_ms);
            }
            let script = vec![
                json!({
                    "tokens": [
                        {"text": "future reply", "is_final": false, "speaker": "8", "start_ms": 3_000}
                    ]
                }),
                json!({
                    "tokens": [
                        {"text": "opening words", "is_final": true, "speaker": "7", "start_ms": 0, "end_ms": 3_000},
                        incoming,
                        {"text": "<fin>", "is_final": true}
                    ]
                }),
            ];
            let (websocket, vendor) =
                super::super::socket_test_support::scripted_provider_websocket(script).await;
            let (_ws_tx, ws_rx) = websocket.split();
            let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
            finalize_tx
                .send(true)
                .expect("arm invalid-cut Soniox drain");
            let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
            receive_loop(
                ws_rx,
                app.handle().clone(),
                meeting_id.clone(),
                Some(Arc::clone(&fallback)),
                Some(fallback_epoch),
                SonioxReceiveSignals {
                    finalize_sent: finalize_rx,
                    end_receiving: end_rx,
                },
                Arc::new(AtomicBool::new(false)),
            )
            .await
            .expect("Soniox invalid-cut replay");
            let _ = vendor.await;
            assert!(super::super::live_common::drain_ordered_events(
                &fallback,
                Duration::from_secs(2)
            ));
            let rows = fallback.snapshot_segments();
            assert_eq!(
                rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>(),
                ["opening words", "future reply"],
                "{case} cut changed or duplicated accepted words"
            );
            let events = emitted.lock().unwrap();
            let partial_key = events
                .iter()
                .find(|payload| {
                    payload.get("id").is_none()
                        && payload["meeting_id"] == meeting_id
                        && payload["text"] == "future reply"
                })
                .and_then(|payload| payload["turn_key"].as_str())
                .expect("invalid-cut Soniox partial membership");
            assert_ne!(
                rows[1].turn_key.as_deref(),
                Some(partial_key),
                "{case} cut bypassed the coarse close fallback"
            );
        }
    }

    #[test]
    fn meeting_config_preserves_context_for_diarization() {
        let config = soniox_meeting_config(None);
        assert_eq!(config["model"], "stt-rt-v6");
        assert_eq!(config["enable_endpoint_detection"], false);
        assert!(config.get("endpoint_latency_adjustment_level").is_none());
        assert!(config.get("endpoint_sensitivity").is_none());
        assert!(config.get("max_endpoint_delay_ms").is_none());
    }

    /// LUM-0337. Soniox's guide "Migrate WebSocket authentication", read on
    /// 2026-10-14: the key goes with the connection; a start request may leave it
    /// out or repeat it, and a different key there is refused.
    #[test]
    fn the_start_request_carries_no_key() {
        let endpointing = crate::cloud::types::SonioxEndpointing {
            enabled: true,
            latency_adjustment_level: 2,
            sensitivity: 0.3,
            max_delay_ms: 1_500,
        };
        for config in [
            soniox_meeting_config(None),
            soniox_meeting_config(Some(&endpointing)),
        ] {
            assert!(config.get("api_key").is_none(), "{config}");
        }
    }

    /// LUM-0337. The key is in the `Authorization` header of the opening
    /// request, for both forms of temporary key and for a user's own, and the
    /// protocols list stays empty: Soniox refuses a connection that sends both.
    #[test]
    fn the_key_goes_in_the_authorization_header_of_the_opening_request() {
        for key in ["snx_temp_0123abcd", "temp:0123abcd", "0123456789abcdef"] {
            let request = soniox_connect_request(SONIOX_WS_URL, key).expect("request");
            let header = request.headers().get(AUTHORIZATION).expect("header");
            assert_eq!(header.to_str().unwrap(), format!("Bearer {key}"));
            assert!(header.is_sensitive());
            assert!(request.headers().get("sec-websocket-protocol").is_none());
            assert_eq!(request.uri(), SONIOX_WS_URL);
        }
    }

    /// LUM-0337. A key that cannot be a header value never connects, so it is a
    /// bad key: the stream ends at once instead of retrying.
    #[test]
    fn a_key_that_cannot_be_a_header_is_a_bad_key() {
        let err = soniox_connect_request(SONIOX_WS_URL, "line\nbreak").expect_err("refused");
        assert!(
            !err.contains("line"),
            "the key must not reach the error: {err}"
        );
        assert!(is_non_retryable_error(&err), "{err}");
    }

    /// LUM-0337 review. `HeaderValue::from_str` takes bytes of 128 and up, but
    /// tungstenite writes each header through `to_str`, which refuses them, and
    /// its "UTF-8 encoding error" reads as a passing fault. A key pasted with a
    /// non-breaking or zero-width space must end the stream as a bad key.
    #[tokio::test]
    async fn a_key_with_a_character_outside_ascii_is_a_bad_key() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let vendor = tokio::spawn(async move {
            let _connection = listener.accept().await;
            std::future::pending::<()>().await;
        });
        for key in ["zq7own\u{a0}", "snx_temp_zq7\u{200b}", "temp:zq7\u{e9}"] {
            let outcome = connect_soniox_ws(&format!("ws://127.0.0.1:{port}"), key).await;
            let Err(err) = outcome else {
                panic!("a key tungstenite cannot write was accepted");
            };
            assert!(
                !err.contains("zq7"),
                "the key must not reach the error: {err}"
            );
            assert!(is_non_retryable_error(&err), "{err}");
        }
        vendor.abort();
    }

    /// LUM-0337 review. `ws://localhost:` skips the loopback branch kept for
    /// tests, so this goes through `connect_async_with_config`, the call every
    /// real meeting makes. Hand that call `endpoint` instead of `request` and
    /// every other test still passes; this one fails.
    #[tokio::test]
    async fn the_real_connection_call_sends_the_key_in_the_authorization_header() {
        use tokio::io::AsyncReadExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("ws://localhost:{port}/transcribe-websocket");
        // A made-up key, kept apart from "bearer" in the source so that a secret scanner does
        // not read the expected header below as a real token.
        let key = "snx_temp_0123abcd";
        let client = connect_soniox_ws(&url, key);
        tokio::pin!(client);
        let opening_request = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            let mut chunk = [0_u8; 1_024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                let read = stream.read(&mut chunk).await.unwrap();
                assert!(read > 0, "the client closed early");
                head.extend_from_slice(&chunk[..read]);
            }
            String::from_utf8(head).unwrap().to_ascii_lowercase()
        };
        let head = tokio::select! {
            head = opening_request => head,
            outcome = &mut client => panic!("the client finished first: {:?}", outcome.err()),
        };
        assert!(
            head.contains(&format!("\r\nauthorization: bearer {key}\r\n")),
            "{head}"
        );
        assert!(!head.contains("sec-websocket-protocol"), "{head}");
    }

    #[test]
    fn meeting_config_applies_the_managed_endpoint_latency_policy() {
        let config = soniox_meeting_config(Some(&crate::cloud::types::SonioxEndpointing {
            enabled: true,
            latency_adjustment_level: 2,
            sensitivity: 0.3,
            max_delay_ms: 1_500,
        }));
        assert_eq!(config["enable_endpoint_detection"], true);
        assert_eq!(config["endpoint_latency_adjustment_level"], 2);
        assert_eq!(config["endpoint_sensitivity"], 0.3);
        assert_eq!(config["max_endpoint_delay_ms"], 1_500);
    }

    /// LUM-0253 red-proof. Soniox tokenises Bengali below the grapheme
    /// cluster, so whitespace can call a cut safe that still lands between a
    /// consonant and its vowel sign. The owner's report was a row that began
    /// with U+09BE and left its `জ` on the row above.
    #[test]
    fn a_cut_that_would_orphan_a_vowel_sign_is_refused() {
        let mut seg = SegmentAccum::default();
        // "জ" then "ানেন" — the split Soniox actually emits. The second token
        // is marked as whitespace-separated, which is what used to make this
        // cut look safe.
        seg.push_token("আমি ", Some(0), Some(400), None);
        seg.push_token("জ", Some(400), Some(600), None);
        seg.push_token("ানেন", Some(600), Some(900), None);
        // Force the whitespace claim that the old rule trusted.
        seg.tokens[2].leading_ws = true;

        let index = seg.last_word_boundary_index();
        assert_ne!(
            index,
            Some(2),
            "cutting before the vowel sign would commit a row starting with U+09BE"
        );

        // Whatever index it does offer must leave a remainder that can stand
        // on its own — that is the whole invariant.
        if let Some(index) = index {
            let cut = seg.tokens[index].start_byte;
            assert!(
                !starts_with_combining_mark(&seg.text[cut..]),
                "offered cut leaves {:?}, which cannot start a row",
                &seg.text[cut..]
            );
        }
    }

    /// The guard must not make ordinary text uncuttable, or captions stall.
    #[test]
    fn an_ordinary_word_boundary_is_still_offered() {
        let mut seg = SegmentAccum::default();
        seg.push_token("we ", Some(0), Some(200), None);
        seg.push_token("shipped ", Some(200), Some(400), None);
        seg.push_token("it", Some(400), Some(600), None);
        seg.tokens[1].leading_ws = true;
        seg.tokens[2].leading_ws = true;
        assert_eq!(seg.last_word_boundary_index(), Some(2));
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
    fn stop_flush_budget_scales_with_the_backlog_it_must_actually_drain() {
        // The defect this replaces: a fixed 15 s deadline armed at Stop while an
        // unbounded ring was still flushing. A 35 s backlog cannot drain inside
        // 15 s at any achievable rate, so the barrier always expired first and
        // the session committed nothing. Arithmetic, not tuning.
        assert_eq!(stop_flush_budget(0), Duration::from_millis(1_500));
        assert_eq!(stop_flush_budget(4_000), Duration::from_millis(5_500));
        // Capped: a socket that has stopped accepting must not hang Stop.
        assert_eq!(
            stop_flush_budget(120_000),
            Duration::from_millis(MAX_STOP_FLUSH_MS)
        );
        // The bounded ring keeps the whole stop path inside the `<fin>` budget:
        // flushing the ceiling costs at most MAX_STOP_FLUSH_MS, leaving the rest
        // of FINAL_DRAIN_MS for the acknowledgement itself.
        const {
            assert!(MAX_STOP_FLUSH_MS < FINAL_DRAIN_MS);
        }
    }

    #[test]
    fn ring_is_bounded_even_though_skip_to_live_defaults_off() {
        use crate::transcription::live_common::should_shed_uplink;
        let rate = 16_000u32;
        let secs = |s: f64| (s * rate as f64) as usize;
        // Shipped default: skip_to_live off, ring 4.0 s. Pre-fix this capped
        // nothing at all — it was a log threshold inside a disabled branch — so
        // retention could grow without a hard bound. That is what this guards,
        // and it still holds.
        //
        // The value moved on 2026-08-19. This asserted that a 2.0 setting came
        // back as 4.0, which was the transport overriding the reader; a reader
        // who asks to fall less far behind is now heard. The default is 4.0 and
        // is unchanged in behaviour — it is the *stated* default that moved, to
        // where sessions were already running.
        let cap = secs(super::uplink_ring_cap_seconds(4.0));
        let ceiling = secs(super::uplink_ring_ceiling_seconds(4.0));
        assert_eq!(cap, secs(4.0));
        assert_eq!(ceiling, secs(10.0));
        assert_eq!(
            secs(super::uplink_ring_cap_seconds(2.0)),
            secs(4.0),
            "a smaller request is raised to the transport floor: below it the \
             uplink cannot recover inside a meeting, and the vendor's own ~4.1 s \
             context dominates the lag anyway"
        );

        // Under the cap: never shed, whatever the rate.
        assert!(!should_shed_uplink(
            secs(3.0),
            cap,
            ceiling,
            rate,
            Some(0.4)
        ));
        // Over the cap while the uplink cannot keep up: shed.
        assert!(should_shed_uplink(secs(6.0), cap, ceiling, rate, Some(0.4)));
        // Over the cap but recovering fast enough to clear inside the budget:
        // keep it. A recoverable excursion must cost delay, not words.
        assert!(!should_shed_uplink(
            secs(6.0),
            cap,
            ceiling,
            rate,
            Some(1.2)
        ));
        // Recovering, but not fast enough to clear 30 s inside 60 s at 1.09x.
        assert!(should_shed_uplink(
            secs(30.0),
            cap,
            ceiling,
            rate,
            Some(1.09)
        ));
        // Past the ceiling: shed regardless of rate, because beyond this depth
        // the stop path cannot deliver the audio anyway.
        assert!(should_shed_uplink(
            secs(30.0),
            cap,
            ceiling,
            rate,
            Some(9.0)
        ));
        // Unmeasured drain rate is never assumed starved.
        assert!(!should_shed_uplink(secs(6.0), cap, ceiling, rate, None));
        assert!(should_shed_uplink(secs(30.0), cap, ceiling, rate, None));
    }

    #[test]
    fn final_runs_flush_before_endpoint_once_embed_length() {
        let mut seg = SegmentAccum {
            text: "hello world".into(),
            start_ms: Some(1_000),
            end_ms: Some(2_199),
            speaker: Some("1".into()),
            language: Some("en".into()),
            ..Default::default()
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
    fn duration_storage_flush_keeps_the_active_logical_turn_key() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-duration-turn".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let segment = |texts: [&str; 3], start_ms: i64| {
            let tokens: Vec<(&str, i64, i64)> = texts
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    (
                        *text,
                        start_ms + i as i64 * 400,
                        start_ms + (i as i64 + 1) * 400,
                    )
                })
                .collect();
            SegmentAccum::for_test(&tokens)
        };

        let mut first = segment([" first", " storage", " chunk "], 0);
        assert!(should_flush_final_run(&first, true));
        flush_segment(
            app.handle(),
            "soniox-duration-turn",
            Some(&buffer),
            &mut first,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );
        let mut second = segment([" second", " storage", " chunk "], 1_200);
        flush_segment(
            app.handle(),
            "soniox-duration-turn",
            Some(&buffer),
            &mut second,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 2);
        let active_key = rows[0].turn_key.as_deref().expect("first turn key");
        assert_eq!(rows[1].turn_key.as_deref(), Some(active_key));

        buffer.close_epoch_turns(&epoch, "soniox_endpoint");
        let mut after_endpoint = segment([" new", " logical", " turn "], 2_400);
        flush_segment(
            app.handle(),
            "soniox-duration-turn",
            Some(&buffer),
            &mut after_endpoint,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::Endpoint,
        );
        let rows = buffer.snapshot_segments();
        assert_ne!(rows[2].turn_key.as_deref(), Some(active_key));
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// LUM-0244 (never cut mid-word, measured): a duration-cap flush with no
    /// provable word boundary inside the accumulation must defer — leave `seg`
    /// untouched rather than cutting a row — and once a later token opens a
    /// new word, the flush cuts *there*: the completed word lands whole in one
    /// row and the next word stays in the accumulator. The convention here is
    /// the one production Soniox was measured to use — whitespace leads the
    /// new word (`total=139 leading=78 trailing=0 both=0 neither=61`) — so
    /// "lik" + "e" carry no whitespace on either side: word continuations.
    /// There is no repair path to prove here: that was the defect a live
    /// Soniox session caught (`assert_no_committed_row_was_rewritten` forbids
    /// mutating a committed row's words), and the fix is that the split never
    /// happens, so the eventual row holds the whole word from a single flush.
    #[test]
    fn a_duration_cap_reached_mid_word_defers_until_the_word_closes() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-midword-defer".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");

        let mut seg =
            SegmentAccum::for_test(&[("lik", 0, 600), ("e", 600, MAX_FINAL_RUN_MS_BEFORE_FLUSH)]);
        flush_segment(
            app.handle(),
            "soniox-midword-defer",
            Some(&buffer),
            &mut seg,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );
        assert!(
            buffer.snapshot_segments().is_empty(),
            "no internal boundary: a one-word accumulation must defer, not cut"
        );
        assert_eq!(
            seg.text, "like",
            "the accumulator must survive the deferred flush untouched"
        );

        // The next final token opens a *new* word (leading whitespace, the
        // measured Soniox convention): the word "like" is now provably
        // complete, so the flush commits it and keeps the new word in flight.
        seg.push_token(
            " and",
            Some(MAX_FINAL_RUN_MS_BEFORE_FLUSH),
            Some(MAX_FINAL_RUN_MS_BEFORE_FLUSH + 200),
            None,
        );
        seg.end_ms = Some(MAX_FINAL_RUN_MS_BEFORE_FLUSH + 200);
        seg.boundary_end_ms = seg.end_ms;
        flush_segment(
            app.handle(),
            "soniox-midword-defer",
            Some(&buffer),
            &mut seg,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 1, "the whole word must land in exactly one row");
        assert_eq!(rows[0].text, "like");
        assert_eq!(
            seg.text, " and",
            "the word still in flight stays in the accumulator for the next flush"
        );
        assert_eq!(seg.start_ms, Some(MAX_FINAL_RUN_MS_BEFORE_FLUSH));
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// Two consecutive duration-cap flushes must each cut at their own last
    /// provable boundary — the remainder of the first cut is the input of the
    /// second — and multi-byte UTF-8 must never be sliced mid-codepoint (the
    /// measured leading-whitespace convention: " thé" leads a new word, "é"
    /// continues one).
    #[test]
    fn consecutive_boundary_flushes_cut_cleanly_across_remainders_and_utf8() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-consec-split".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");

        let mut seg =
            SegmentAccum::for_test(&[(" thé", 0, 300), (" quick", 300, 600), (" brown", 600, 900)]);
        seg.end_ms = Some(900);
        flush_segment(
            app.handle(),
            "soniox-consec-split",
            Some(&buffer),
            &mut seg,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );
        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.len(),
            1,
            "the first cut commits the complete-words prefix"
        );
        assert_eq!(rows[0].text, "thé quick");
        assert_eq!(
            rows[0].end_ms, 600,
            "the prefix ends with its own last token"
        );
        assert_eq!(seg.text, " brown", "the remainder keeps the in-flight word");
        assert_eq!(seg.start_ms, Some(600));

        // The remainder keeps accumulating; the next cap cuts at the *new*
        // last boundary, never re-slicing the first cut's input.
        seg.push_token(" fox", Some(900), Some(1200), None);
        seg.push_token(" jumps", Some(1200), Some(1500), None);
        seg.end_ms = Some(1500);
        flush_segment(
            app.handle(),
            "soniox-consec-split",
            Some(&buffer),
            &mut seg,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );
        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].text, "brown fox");
        assert_eq!(
            rows[1].start_ms, 600,
            "the second row starts at its own first token"
        );
        assert_eq!(rows[1].end_ms, 1200);

        flush_segment(
            app.handle(),
            "soniox-consec-split",
            Some(&buffer),
            &mut seg,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::Endpoint,
        );
        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].text, "jumps");
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// A speaker switch is a vendor-observed boundary, not one Lumen invented
    /// — a word certainly ended there, so it must never defer, even when the
    /// segment's last token carries no trailing whitespace
    /// (`SonioxFlushReason::may_land_mid_word` is false for every reason but
    /// `DurationCap`).
    #[test]
    fn a_speaker_switch_boundary_never_defers() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "soniox-speaker-switch-seam".into(),
        ));
        let epoch = buffer.begin_vendor_epoch("soniox");

        let mut first = SegmentAccum::for_test(&[("lik", 0, 600)]);
        flush_segment(
            app.handle(),
            "soniox-speaker-switch-seam",
            Some(&buffer),
            &mut first,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::SpeakerSwitch,
        );

        let mut second = SegmentAccum::for_test(&[("e", 600, 800)]);
        second.speaker = Some("2".into());
        flush_segment(
            app.handle(),
            "soniox-speaker-switch-seam",
            Some(&buffer),
            &mut second,
            Some(&epoch),
            Some("2"),
            SonioxFlushReason::Endpoint,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.len(),
            2,
            "a speaker switch flushes immediately; the fragments must stay two rows"
        );
        assert_eq!(rows[0].text, "lik");
        assert_eq!(rows[1].text, "e");
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// An `<end>` endpoint is Soniox itself declaring a sentence over — a
    /// vendor-signalled boundary, never Lumen's invented one — so it must
    /// never defer either, the same as a speaker switch.
    #[test]
    fn an_endpoint_boundary_never_defers() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-endpoint-seam".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");

        let mut first = SegmentAccum::for_test(&[("lik", 0, 600)]);
        flush_segment(
            app.handle(),
            "soniox-endpoint-seam",
            Some(&buffer),
            &mut first,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::Endpoint,
        );

        let mut second = SegmentAccum::for_test(&[("e", 600, 800)]);
        flush_segment(
            app.handle(),
            "soniox-endpoint-seam",
            Some(&buffer),
            &mut second,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::Endpoint,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.len(),
            2,
            "an endpoint flushes immediately; the fragments must stay two rows"
        );
        assert_eq!(rows[0].text, "lik");
        assert_eq!(rows[1].text, "e");
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// A duration-cap flush whose last token genuinely trails whitespace is an
    /// ordinary word boundary that merely happened to also hit the cap — it
    /// must flush right away, with no deferral and so no added latency, and
    /// the space must survive rather than be swallowed because the reason
    /// matched.
    #[test]
    fn a_normal_word_boundary_still_gets_its_space() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-ordinary-boundary".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");

        let mut first = SegmentAccum::for_test(&[("quick ", 0, MAX_FINAL_RUN_MS_BEFORE_FLUSH)]);
        flush_segment(
            app.handle(),
            "soniox-ordinary-boundary",
            Some(&buffer),
            &mut first,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );
        assert_eq!(
            buffer.snapshot_segments().len(),
            1,
            "a true word boundary must flush on this call, not defer to the next"
        );

        let mut second = SegmentAccum::for_test(&[(
            "brown",
            MAX_FINAL_RUN_MS_BEFORE_FLUSH,
            MAX_FINAL_RUN_MS_BEFORE_FLUSH + 400,
        )]);
        flush_segment(
            app.handle(),
            "soniox-ordinary-boundary",
            Some(&buffer),
            &mut second,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::Endpoint,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.len(),
            2,
            "a real trailing space at the seam means two whole words, not a split one"
        );
        assert_eq!(rows[0].text, "quick");
        assert_eq!(rows[1].text, "brown");
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// End-to-end through `receive_loop` (LUM-0227, never cut mid-word): a
    /// duration cap that would have landed mid-word — "lik" reaching the cap,
    /// "e" arriving in the next vendor message — must defer instead of
    /// cutting a row for "lik". The row and the live `transcript-segment`
    /// event both carry the whole word "like" from a single flush: there is
    /// no premature "lik" event and nothing downstream to rewrite it later.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_duration_cap_reached_mid_word_never_cuts_the_row() {
        let app = tauri::test::mock_app();
        let emitted = Arc::new(TestMutex::new(Vec::<Value>::new()));
        let sink = Arc::clone(&emitted);
        app.handle().listen("transcript-segment", move |event| {
            if let Ok(payload) = serde_json::from_str::<Value>(event.payload()) {
                sink.lock().unwrap().push(payload);
            }
        });
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-live-midword".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");
        let script = vec![
            json!({
                "tokens": [
                    {"text": "lik", "is_final": true, "speaker": "1", "start_ms": 0, "end_ms": MAX_FINAL_RUN_MS_BEFORE_FLUSH, "confidence": 0.9}
                ]
            }),
            json!({
                "tokens": [
                    {"text": "e", "is_final": true, "speaker": "1", "start_ms": MAX_FINAL_RUN_MS_BEFORE_FLUSH, "end_ms": MAX_FINAL_RUN_MS_BEFORE_FLUSH + 200, "confidence": 0.9},
                    {"text": "<fin>", "is_final": true}
                ]
            }),
        ];
        let (websocket, vendor) =
            super::super::socket_test_support::scripted_provider_websocket(script).await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (finalize_tx, finalize_rx) = tokio::sync::watch::channel(false);
        finalize_tx.send(true).expect("arm Soniox terminal drain");
        let (_end_tx, end_rx) = tokio::sync::watch::channel(false);
        receive_loop(
            ws_rx,
            app.handle().clone(),
            "soniox-live-midword".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            SonioxReceiveSignals {
                finalize_sent: finalize_rx,
                end_receiving: end_rx,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .expect("Soniox mid-word replay");
        let _ = vendor.await;
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));

        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 1, "the whole word must land in exactly one row");
        assert_eq!(rows[0].text, "like");

        let events = emitted.lock().unwrap();
        let texts: Vec<String> = events
            .iter()
            .map(|payload| payload["text"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            texts,
            vec!["like".to_string()],
            "exactly one transcript-segment event, for the whole word — never \
             a premature \"lik\" fragment for anything downstream to rewrite \
             later — got {texts:?}"
        );
    }

    /// The single-word deferral is bounded by `MAX_MID_WORD_DEFER_MS`: a
    /// stream that keeps extending the same word — never once yielding a
    /// provable word boundary under either whitespace convention — must still
    /// flush once the segment's own duration passes the ceiling, so a live
    /// caption can never stall indefinitely behind a word that never seems
    /// to end.
    #[test]
    fn the_mid_word_deferral_ceiling_forces_a_flush_even_without_whitespace() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-defer-ceiling".into()));
        let epoch = buffer.begin_vendor_epoch("soniox");

        let mut seg = SegmentAccum::for_test(&[("neverend", 0, MAX_FINAL_RUN_MS_BEFORE_FLUSH)]);
        flush_segment(
            app.handle(),
            "soniox-defer-ceiling",
            Some(&buffer),
            &mut seg,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );
        assert!(
            buffer.snapshot_segments().is_empty(),
            "still inside the deferral ceiling"
        );

        // The stream keeps extending the same word — still no whitespace on
        // either side of any token — until the segment's own duration reaches
        // the ceiling.
        seg.push_token(
            "ingtoken",
            Some(MAX_FINAL_RUN_MS_BEFORE_FLUSH),
            Some(MAX_FINAL_RUN_MS_BEFORE_FLUSH + MAX_MID_WORD_DEFER_MS),
            None,
        );
        seg.end_ms = Some(MAX_FINAL_RUN_MS_BEFORE_FLUSH + MAX_MID_WORD_DEFER_MS);
        seg.boundary_end_ms = seg.end_ms;
        flush_segment(
            app.handle(),
            "soniox-defer-ceiling",
            Some(&buffer),
            &mut seg,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.len(),
            1,
            "the ceiling must force a flush even though the seam never closed"
        );
        assert_eq!(rows[0].text, "neverendingtoken");
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// LUM-0244: even in the one edge case where a mid-word landing can still
    /// happen — the deferral ceiling forcing a flush with no provable word
    /// boundary — Soniox must never claim the next fragment continues this
    /// one's word. That claim is what used to make
    /// `push_final_segment_with_turn_evidence`
    /// rewrite an already-committed row's text in place, which a live Soniox
    /// session proved `assert_no_committed_row_was_rewritten` forbids. Soniox
    /// answers `continues_previous_word: false` unconditionally now (see
    /// `flush_segment`), so this proves the ceiling-forced split stays two
    /// separate rows, never a rewrite of the first.
    #[test]
    fn the_deferral_ceiling_never_lets_soniox_signal_a_word_continuation() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "soniox-ceiling-no-continuation".into(),
        ));
        let epoch = buffer.begin_vendor_epoch("soniox");

        let mut first = SegmentAccum::for_test(&[(
            "rub",
            0,
            MAX_FINAL_RUN_MS_BEFORE_FLUSH + MAX_MID_WORD_DEFER_MS,
        )]);
        flush_segment(
            app.handle(),
            "soniox-ceiling-no-continuation",
            Some(&buffer),
            &mut first,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::DurationCap,
        );

        let mut second = SegmentAccum::for_test(&[(
            "y",
            MAX_FINAL_RUN_MS_BEFORE_FLUSH + MAX_MID_WORD_DEFER_MS,
            MAX_FINAL_RUN_MS_BEFORE_FLUSH + MAX_MID_WORD_DEFER_MS + 200,
        )]);
        flush_segment(
            app.handle(),
            "soniox-ceiling-no-continuation",
            Some(&buffer),
            &mut second,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::Endpoint,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.len(),
            2,
            "a ceiling-forced split must never be repaired by rewriting the first row"
        );
        assert_eq!(rows[0].text, "rub");
        assert_eq!(rows[1].text, "y");
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// A handoff Soniox did not label must still open a new row.
    ///
    /// `receive_loop` flushes and cuts the turn whenever the token changes, so
    /// the dangerous handoff is the one where it does NOT change — Soniox keeps
    /// `"1"` across a short interruption often enough that it produced 19.2 s
    /// and 25.4 s rows on a slice with 23 real speaker changes.
    ///
    /// The incoming voice's first final is exactly the one whose embedding
    /// coverage is thinnest: 2 500 ms of the 6 000 ms the final spans, which is
    /// under the half-coverage bar `local_range_evidence` needs to name a span.
    /// The ledger therefore saw `(None, Some(host))` and, with a token matching
    /// on both sides, filed the guest's words under the host's name. Hearing a
    /// different person outranks a label that did not move.
    #[test]
    fn an_unlabelled_handoff_still_opens_a_row() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "soniox-unlabelled-handoff".into(),
        ));
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("soniox");
        let segment = |text: &str, start_ms: i64, end_ms: i64| SegmentAccum {
            text: text.to_string(),
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
            speaker: Some("1".to_string()),
            language: Some("en".to_string()),
            ..Default::default()
        };

        buffer.record_local_speaker_segment(0, 4_000, "host".into());
        let mut held_floor = segment("so that is where we landed.", 0, 4_000);
        flush_segment(
            app.handle(),
            "soniox-unlabelled-handoff",
            Some(&buffer),
            &mut held_floor,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::SpeakerSwitch,
        );

        buffer.record_local_speaker_segment(4_000, 6_500, "guest".into());
        let mut took_over = segment("Actually, can I jump in there?", 4_000, 10_000);
        flush_segment(
            app.handle(),
            "soniox-unlabelled-handoff",
            Some(&buffer),
            &mut took_over,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::SpeakerSwitch,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 2);
        assert_ne!(
            rows[1].turn_key, rows[0].turn_key,
            "the only voice heard inside the second final was somebody else, \
             and an unchanged vendor token buried them in the first speaker's row"
        );
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// The same handoff, but with the embedding still in flight (LUM-0265).
    ///
    /// `an_unlabelled_handoff_still_opens_a_row` above records the guest's
    /// acoustic segment *before* the guest's final arrives, so the timeline can
    /// already say "somebody else". That is the kind half of the problem. The
    /// live edge is the unkind half: a final is committed the moment the vendor
    /// sends it, and the embedding covering those same milliseconds has not run
    /// yet. The timeline is silent — not because nobody spoke, but because
    /// nobody has listened yet.
    ///
    /// The reuse rule used to spend that silence as permission: no acoustic
    /// contradiction, an unchanged Soniox token, therefore the same speaker.
    /// Both premises are about the absence of information. This is the owner's
    /// report — "when John X is talking and suddenly John Y starts, the first
    /// line of John Y falls under John X" — and it fires on every handoff
    /// Soniox declines to relabel, which is most of the short ones.
    #[test]
    fn a_handoff_opens_a_row_even_before_the_embedding_lands() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("soniox-handoff-race".into()));
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("soniox");
        let segment = |text: &str, start_ms: i64, end_ms: i64| SegmentAccum {
            text: text.to_string(),
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
            speaker: Some("1".to_string()),
            language: Some("en".to_string()),
            ..Default::default()
        };

        // The host is heard, named, and holds the row.
        buffer.record_local_speaker_segment(0, 4_000, "host".into());
        let mut held_floor = segment("so that is where we landed.", 0, 4_000);
        flush_segment(
            app.handle(),
            "soniox-handoff-race",
            Some(&buffer),
            &mut held_floor,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::SpeakerSwitch,
        );

        // The guest takes the floor. Soniox keeps the token at "1", and no
        // acoustic segment has been recorded past 4 000 ms — the embedding
        // worker has not caught up. Nothing here says "somebody else"; the
        // point is that nothing says "the same person" either.
        let mut took_over = segment("Actually, can I jump in there?", 4_000, 10_000);
        flush_segment(
            app.handle(),
            "soniox-handoff-race",
            Some(&buffer),
            &mut took_over,
            Some(&epoch),
            Some("1"),
            SonioxFlushReason::SpeakerSwitch,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.len(),
            2,
            "the guest's opening words must not be swallowed by the host's row \
             just because the embedding covering them had not run yet"
        );
        assert_ne!(
            rows[1].turn_key, rows[0].turn_key,
            "an unchanged vendor token is not evidence of continuity across a \
             span the acoustic timeline has never examined"
        );
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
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
            ..Default::default()
        };
        assert_eq!(
            partial_timing(&seg, Some(45_120), Some(46_040)),
            (40_000, 46_040)
        );
    }

    /// LUM-0191 measured Soniox's provisional window at ~6.4 s on the direct
    /// path and LUM-0206 measured 21 of 36 AMI turns under 2 s, so one message
    /// routinely straddles a handoff. This is that shape: speaker 1 part
    /// finalized and still in flight, with speaker 2's opening words already
    /// inside the same non-final window.
    fn handoff_message() -> Vec<Value> {
        vec![
            serde_json::json!({ "text": "we shipped it ", "is_final": true, "speaker": "1", "start_ms": 40_000, "end_ms": 41_200 }),
            serde_json::json!({ "text": "on Tuesday ", "is_final": false, "speaker": "1", "start_ms": 41_200, "end_ms": 42_100 }),
            serde_json::json!({ "text": "did it ", "is_final": false, "speaker": "2", "start_ms": 42_400, "end_ms": 43_000 }),
            serde_json::json!({ "text": "break anything", "is_final": false, "start_ms": 43_000, "end_ms": 43_800 }),
        ]
    }

    #[test]
    fn provisional_tokens_are_cut_into_one_run_per_speaker() {
        let spans = provisional_speaker_spans(&handoff_message());
        assert_eq!(
            spans,
            vec![
                ProvisionalSpan {
                    speaker: Some("1".into()),
                    text: "on Tuesday ".into(),
                    start_ms: Some(41_200),
                    end_ms: Some(42_100),
                },
                ProvisionalSpan {
                    speaker: Some("2".into()),
                    // The unlabelled token stays with the run in flight rather
                    // than opening a third span.
                    text: "did it break anything".into(),
                    start_ms: Some(42_400),
                    end_ms: Some(43_800),
                },
            ],
            "finalized text never enters a provisional span, and a speaker change starts a new one"
        );
    }

    #[test]
    fn live_caption_carries_only_the_speaker_still_talking() {
        let seg = SegmentAccum {
            text: "we shipped it ".into(),
            start_ms: Some(40_000),
            end_ms: Some(41_200),
            speaker: Some("1".into()),
            language: Some("en".into()),
            ..Default::default()
        };
        let caption = partial_caption(&seg, &provisional_speaker_spans(&handoff_message()))
            .expect("a hypothesis with text always produces a caption");
        assert_eq!(
            caption,
            PartialCaption {
                text: "did it break anything".into(),
                start_ms: 42_400,
                end_ms: 43_800,
                speaker: Some("2".into()),
            },
            "speaker 1's words must not ride into speaker 2's caption, and the span handed to \
             local_speaker_at must cover only the words in flight"
        );
    }

    #[test]
    fn live_caption_still_leads_with_confirmed_text_while_one_person_talks() {
        let seg = SegmentAccum {
            text: "we shipped it ".into(),
            start_ms: Some(40_000),
            end_ms: Some(41_200),
            speaker: Some("1".into()),
            language: Some("en".into()),
            ..Default::default()
        };
        let single_speaker = vec![
            serde_json::json!({ "text": "on Tuesday ", "is_final": false, "speaker": "1", "start_ms": 41_200, "end_ms": 42_100 }),
            serde_json::json!({ "text": "after lunch", "is_final": false, "start_ms": 42_100, "end_ms": 42_900 }),
        ];
        assert_eq!(
            partial_caption(&seg, &provisional_speaker_spans(&single_speaker)),
            Some(PartialCaption {
                text: "we shipped it on Tuesday after lunch".into(),
                start_ms: 40_000,
                end_ms: 42_900,
                speaker: Some("1".into()),
            }),
            "splitting on a handoff must not shorten the ordinary single-speaker caption"
        );
        assert_eq!(
            partial_caption(&SegmentAccum::default(), &[]),
            None,
            "an empty hypothesis emits nothing"
        );
    }

    #[test]
    fn final_token_confidence_is_aggregated_without_inventing_missing_evidence() {
        let mut segment = SegmentAccum::default();
        for value in [Some(0.9), None, Some(0.7)] {
            if let Some(confidence) = crate::transcription::live_common::provider_confidence(value)
            {
                segment.confidence_sum += confidence;
                segment.confidence_count += 1;
            }
        }
        assert_eq!(segment.confidence(), Some(0.8));
        assert_eq!(SegmentAccum::default().confidence(), None);
    }

    #[test]
    fn final_token_becomes_timestamped_lexical_evidence_with_optional_score() {
        let scored = serde_json::json!({
            "text": " Alice",
            "start_ms": 120,
            "end_ms": 360,
            "confidence": 0.92
        });
        let unavailable = serde_json::json!({
            "text": "ships",
            "start_ms": 360,
            "end_ms": 700
        });

        assert_eq!(
            lexical_evidence_from_final_token(&scored),
            Some(crate::db::TranscriptLexicalEvidenceJson {
                text: " Alice".into(),
                start_ms: 120,
                end_ms: 360,
                score: Some(0.92),
            })
        );
        assert_eq!(
            lexical_evidence_from_final_token(&unavailable)
                .expect("missing score remains evidence")
                .score,
            None
        );
    }

    /// Adapter comparison tests stay pure: only label-free positions may leave
    /// the direct Soniox response-local state machine.
    #[test]
    fn speaker_boundary_direct_change_captures_old_normalized_end_before_flush() {
        let mut comparison = SonioxBoundaryComparison::default();
        let first_response = comparison.begin_response();
        assert!(comparison
            .observe_final(first_response, Some("1"), Some(1_200))
            .is_empty());

        let changed_response = comparison.begin_response();
        let observed = comparison.observe_final(changed_response, Some("2"), Some(4_800));
        assert_eq!(
            observed,
            vec![SonioxBoundaryObservation {
                observation_sequence: changed_response,
                at_ms: 4_800,
                stability: BoundaryStability::Final,
            }]
        );
    }

    #[test]
    fn speaker_boundary_direct_provisional_before_seed_and_future_no_clock_do_not_poison() {
        let mut comparison = SonioxBoundaryComparison::default();
        let provisional = comparison.begin_response();
        assert!(comparison
            .observe_provisional_at_clock(provisional, Some("B"), Some(5_000), 9_000)
            .is_empty());
        assert!(comparison
            .observe_final(99, Some("B"), Some(5_000))
            .is_empty());
        assert!(comparison
            .observe_provisional(99, Some("B"), Some(5_000))
            .is_empty());

        let seed = comparison.begin_response();
        assert!(comparison
            .observe_final_at_clock(seed, Some("A"), Some(4_500), 8_500)
            .is_empty());
        let valid = comparison.begin_response();
        assert_eq!(
            comparison.observe_final_at_clock(valid, Some("B"), Some(4_700), 8_700),
            vec![SonioxBoundaryObservation {
                observation_sequence: valid,
                at_ms: 4_700,
                stability: BoundaryStability::Final,
            }]
        );
    }

    #[test]
    fn speaker_boundary_direct_malformed_labels_and_invalid_sequence_do_not_poison_frontiers() {
        for invalid_label in ["", "é", &"x".repeat(65)] {
            let mut final_comparison = SonioxBoundaryComparison::default();
            let seed = final_comparison.begin_response();
            assert!(final_comparison
                .observe_final_at_clock(seed, Some("A"), Some(4_000), 8_000)
                .is_empty());
            let malformed = final_comparison.begin_response();
            assert!(final_comparison
                .observe_final_at_clock(malformed, Some(invalid_label), Some(5_000), 9_000)
                .is_empty());
            let valid = final_comparison.begin_response();
            assert_eq!(
                final_comparison.observe_final_at_clock(valid, Some("B"), Some(4_500), 8_500),
                vec![SonioxBoundaryObservation {
                    observation_sequence: valid,
                    at_ms: 4_500,
                    stability: BoundaryStability::Final,
                }]
            );

            let mut provisional_comparison = SonioxBoundaryComparison::default();
            let seed = provisional_comparison.begin_response();
            provisional_comparison.observe_final_at_clock(seed, Some("A"), Some(4_000), 8_000);
            let malformed = provisional_comparison.begin_response();
            assert!(provisional_comparison
                .observe_provisional_at_clock(malformed, Some(invalid_label), Some(5_000), 9_000,)
                .is_empty());
            let valid = provisional_comparison.begin_response();
            assert_eq!(
                provisional_comparison.observe_provisional_at_clock(
                    valid,
                    Some("B"),
                    Some(4_500),
                    8_500,
                ),
                vec![SonioxBoundaryObservation {
                    observation_sequence: valid,
                    at_ms: 4_500,
                    stability: BoundaryStability::Provisional,
                }]
            );
        }

        let mut invalid_sequence = SonioxBoundaryComparison::default();
        let seed = invalid_sequence.begin_response();
        invalid_sequence.observe_final_at_clock(seed, Some("A"), Some(4_000), 8_000);
        assert!(invalid_sequence
            .observe_final_at_clock(0, Some("B"), Some(5_000), 9_000)
            .is_empty());
        let valid = invalid_sequence.begin_response();
        assert_eq!(
            invalid_sequence.observe_final_at_clock(valid, Some("B"), Some(4_500), 8_500),
            vec![SonioxBoundaryObservation {
                observation_sequence: valid,
                at_ms: 4_500,
                stability: BoundaryStability::Final,
            }]
        );
    }

    #[test]
    fn speaker_boundary_direct_invalid_sequence_does_not_poison_final_frontier() {
        let mut comparison = SonioxBoundaryComparison::default();
        let seed = comparison.begin_response();
        comparison.observe_final_at_clock(seed, Some("A"), Some(4_000), 8_000);
        assert!(comparison
            .observe_final_at_clock(0, Some("B"), Some(5_000), 9_000)
            .is_empty());
        let valid = comparison.begin_response();
        assert_eq!(
            comparison.observe_final_at_clock(valid, Some("B"), Some(4_500), 8_500),
            vec![SonioxBoundaryObservation {
                observation_sequence: valid,
                at_ms: 4_500,
                stability: BoundaryStability::Final,
            }]
        );
    }

    #[test]
    fn speaker_boundary_direct_future_sequence_and_missing_cut_do_not_poison_frontiers() {
        for stability in [BoundaryStability::Final, BoundaryStability::Provisional] {
            let mut future = SonioxBoundaryComparison::default();
            let seed = future.begin_response();
            future.observe_final_at_clock(seed, Some("A"), Some(4_000), 8_000);
            let poisoned = match stability {
                BoundaryStability::Final => {
                    future.observe_final_at_clock(99, Some("B"), Some(5_000), 9_000)
                }
                BoundaryStability::Provisional => {
                    future.observe_provisional_at_clock(99, Some("B"), Some(5_000), 9_000)
                }
            };
            assert!(poisoned.is_empty());
            let current = future.begin_response();
            let observed = match stability {
                BoundaryStability::Final => {
                    future.observe_final_at_clock(current, Some("B"), Some(4_500), 8_500)
                }
                BoundaryStability::Provisional => {
                    future.observe_provisional_at_clock(current, Some("B"), Some(4_500), 8_500)
                }
            };
            assert_eq!(
                observed,
                vec![SonioxBoundaryObservation {
                    observation_sequence: current,
                    at_ms: 4_500,
                    stability,
                }]
            );

            let mut missing_cut = SonioxBoundaryComparison::default();
            let seed = missing_cut.begin_response();
            missing_cut.observe_final_at_clock(seed, Some("A"), Some(4_000), 8_000);
            let invalid = missing_cut.begin_response();
            let poisoned = match stability {
                BoundaryStability::Final => {
                    missing_cut.observe_final_at_clock(invalid, Some("B"), None, 9_000)
                }
                BoundaryStability::Provisional => {
                    missing_cut.observe_provisional_at_clock(invalid, Some("B"), None, 9_000)
                }
            };
            assert!(poisoned.is_empty());
            let valid = missing_cut.begin_response();
            let observed = match stability {
                BoundaryStability::Final => {
                    missing_cut.observe_final_at_clock(valid, Some("B"), Some(4_500), 8_500)
                }
                BoundaryStability::Provisional => {
                    missing_cut.observe_provisional_at_clock(valid, Some("B"), Some(4_500), 8_500)
                }
            };
            assert_eq!(
                observed,
                vec![SonioxBoundaryObservation {
                    observation_sequence: valid,
                    at_ms: 4_500,
                    stability,
                }]
            );
        }
    }

    #[test]
    fn speaker_boundary_direct_stale_pending_effective_cut_precedes_new_raw_cut_validation() {
        for final_raw_cut in [None, Some(19_900)] {
            let mut comparison = SonioxBoundaryComparison::default();
            let seed = comparison.begin_response();
            comparison.observe_final_at_clock(seed, Some("A"), Some(1_000), 1_000);
            let pending = comparison.begin_response();
            assert_eq!(
                comparison.observe_provisional_at_clock(pending, Some("B"), Some(1_100), 1_100,),
                vec![SonioxBoundaryObservation {
                    observation_sequence: pending,
                    at_ms: 1_100,
                    stability: BoundaryStability::Provisional,
                }]
            );

            let stale = comparison.begin_response();
            assert!(comparison
                .observe_final_at_clock(stale, Some("B"), final_raw_cut, 20_000)
                .is_empty());

            let clear = comparison.begin_response();
            assert!(comparison
                .observe_provisional_at_clock(clear, Some("A"), None, 12_000)
                .is_empty());
            let valid = comparison.begin_response();
            assert_eq!(
                comparison.observe_final_at_clock(valid, Some("B"), Some(12_000), 12_000),
                vec![SonioxBoundaryObservation {
                    observation_sequence: valid,
                    at_ms: 12_000,
                    stability: BoundaryStability::Final,
                }]
            );
        }
    }

    #[test]
    fn speaker_boundary_direct_pending_precedes_invalid_raw_and_negative_seed_is_atomic() {
        let mut comparison = SonioxBoundaryComparison::default();
        let seed = comparison.begin_response();
        comparison.observe_final_at_clock(seed, Some("A"), Some(1_000), 1_000);
        let pending = comparison.begin_response();
        assert_eq!(
            comparison.observe_provisional_at_clock(pending, Some("B"), Some(1_100), 1_100),
            vec![SonioxBoundaryObservation {
                observation_sequence: pending,
                at_ms: 1_100,
                stability: BoundaryStability::Provisional,
            }]
        );
        let confirmed = comparison.begin_response();
        assert_eq!(
            comparison.observe_final_at_clock(confirmed, Some("B"), Some(-1), 1_200),
            vec![SonioxBoundaryObservation {
                observation_sequence: confirmed,
                at_ms: 1_100,
                stability: BoundaryStability::Final,
            }]
        );

        let mut direct = SonioxBoundaryComparison::default();
        let invalid = direct.begin_response();
        assert!(direct
            .observe_final(invalid, Some("A"), Some(-1))
            .is_empty());
        let valid_seed = direct.begin_response();
        assert!(direct
            .observe_final(valid_seed, Some("B"), Some(1_000))
            .is_empty());
        let valid_change = direct.begin_response();
        assert_eq!(
            direct.observe_final(valid_change, Some("C"), Some(1_200)),
            vec![SonioxBoundaryObservation {
                observation_sequence: valid_change,
                at_ms: 1_200,
                stability: BoundaryStability::Final,
            }]
        );
    }

    #[test]
    fn speaker_boundary_direct_malformed_label_does_not_poison_provisional_frontier() {
        let mut comparison = SonioxBoundaryComparison::default();
        let seed = comparison.begin_response();
        comparison.observe_final_at_clock(seed, Some("A"), Some(4_000), 8_000);
        let malformed = comparison.begin_response();
        assert!(comparison
            .observe_provisional_at_clock(malformed, Some("é"), Some(5_000), 9_000)
            .is_empty());
        let valid = comparison.begin_response();
        assert_eq!(
            comparison.observe_provisional_at_clock(valid, Some("B"), Some(4_500), 8_500),
            vec![SonioxBoundaryObservation {
                observation_sequence: valid,
                at_ms: 4_500,
                stability: BoundaryStability::Provisional,
            }]
        );
    }

    #[test]
    fn speaker_boundary_direct_two_sided_time_poison_does_not_advance_comparison_state() {
        let mut comparison = SonioxBoundaryComparison::default();
        let seed = comparison.try_begin_response().expect("seed response");
        assert!(comparison
            .observe_final_at_clock(seed, Some("A"), Some(4_000), 4_000)
            .is_empty());
        for cut in [i64::MAX, 4_251, -8_001] {
            let sequence = comparison.try_begin_response().expect("poison response");
            assert!(comparison
                .observe_final_at_clock(sequence, Some("B"), Some(cut), 4_000)
                .is_empty());
        }
        let valid = comparison.try_begin_response().expect("valid response");
        assert_eq!(
            comparison.observe_final_at_clock(valid, Some("B"), Some(4_100), 4_100),
            vec![SonioxBoundaryObservation {
                observation_sequence: valid,
                at_ms: 4_100,
                stability: BoundaryStability::Final,
            }]
        );
    }

    #[test]
    fn speaker_boundary_direct_sequence_and_route_frontiers_refuse_overflow_or_regression() {
        let mut comparison = SonioxBoundaryComparison::default();
        let first = comparison.try_begin_response().expect("first response");
        comparison.observe_final_at_clock(first, Some("A"), Some(8_000), 8_000);
        let regressing = comparison.try_begin_response().expect("clock regression");
        assert!(comparison
            .observe_provisional_at_clock(regressing, Some("B"), Some(8_100), 7_999,)
            .is_empty());
        comparison.exhaust_response_sequence_for_test();
        assert_eq!(comparison.try_begin_response(), None);
    }

    #[test]
    fn speaker_boundary_direct_endpoint_finalize_and_duration_flush_emit_no_boundary() {
        let mut comparison = SonioxBoundaryComparison::default();
        let response = comparison.begin_response();
        comparison.observe_final(response, Some("1"), Some(1_000));
        for control in [ENDPOINT_TOKEN, FINALIZE_TOKEN, "duration_cap"] {
            assert!(comparison.observe_control(control).is_empty());
        }
    }

    #[test]
    fn speaker_boundary_direct_provisional_confirmation_keeps_original_cut_and_drops_return() {
        let mut comparison = SonioxBoundaryComparison::default();
        let first = comparison.begin_response();
        comparison.observe_final(first, Some("1"), Some(800));
        let provisional = comparison.begin_response();
        assert_eq!(
            comparison.observe_provisional(provisional, Some("2"), Some(900))[0].at_ms,
            900
        );
        let confirmed = comparison.begin_response();
        assert_eq!(
            comparison.observe_final(confirmed, Some("2"), Some(1_300))[0].at_ms,
            900
        );

        let provisional_return = comparison.begin_response();
        comparison.observe_provisional(provisional_return, Some("1"), Some(1_500));
        let returned = comparison.begin_response();
        assert!(comparison
            .observe_final(returned, Some("2"), Some(1_600))
            .is_empty());
        let later_change = comparison.begin_response();
        assert_eq!(
            comparison.observe_final(later_change, Some("1"), Some(1_700))[0].at_ms,
            1_700,
            "a return to the finalized speaker must clear the stale provisional cut"
        );
    }

    #[test]
    fn speaker_boundary_direct_response_sequence_increments_once_per_parsed_upstream_message() {
        let mut comparison = SonioxBoundaryComparison::default();
        let response = comparison.begin_response();
        comparison.observe_final(response, Some("1"), Some(1_000));
        let batched_response = comparison.begin_response();
        let mut observations = comparison.observe_final(batched_response, Some("2"), Some(4_000));
        observations.extend(comparison.observe_final(batched_response, Some("3"), Some(8_000)));
        assert_eq!(observations.len(), 2);
        assert!(observations
            .iter()
            .all(|observation| observation.observation_sequence == batched_response));
        assert_eq!(comparison.begin_response(), batched_response + 1);
    }

    #[test]
    fn speaker_boundary_direct_final_precedes_same_response_provisional_and_matches_relay_plan() {
        let mut comparison = SonioxBoundaryComparison::default();
        let seed = comparison.begin_response();
        comparison.observe_final(seed, Some("A"), Some(4_000));
        let response = comparison.begin_response();
        let tokens = vec![
            json!({"text":"confirmed B ","is_final":true,"speaker":"B","start_ms":4_000,"end_ms":5_000}),
            json!({"text":"continues", "is_final":false,"speaker":"B","start_ms":5_000,"end_ms":5_800}),
        ];
        let observations = observe_direct_response_boundaries(
            &mut comparison,
            response,
            &tokens,
            Some(4_000),
            |time| (time >= 0).then_some(time),
        );
        assert_eq!(
            observations,
            vec![SonioxBoundaryObservation {
                observation_sequence: response,
                at_ms: 4_000,
                stability: BoundaryStability::Final,
            }],
            "the finalized transition must establish B before its provisional continuation"
        );

        let build = |meeting: &str| {
            let buffer = Arc::new(LiveTranscriptBuffer::new(meeting.into()));
            buffer.set_local_first(true);
            let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
                1_000, 30,
            ));
            buffer.attach_turn_tap(Arc::clone(&tap));
            let (sender, jobs) = crate::speaker_engine::embedding_worker::test_job_channel();
            buffer.attach_embedding_pipeline(sender);
            let epoch = buffer.begin_vendor_epoch("soniox");
            buffer.activate_soniox_boundary_epoch(&epoch);
            tap.push(&vec![0; 10_000]);
            (buffer, epoch, jobs)
        };
        let (direct, direct_epoch, direct_jobs) = build("m-direct-causal-plan");
        for observation in observations {
            assert!(direct.observe_soniox_boundary(
                &direct_epoch,
                observation.observation_sequence,
                observation.at_ms,
                observation.stability,
            ));
        }
        let (relay, relay_epoch, relay_jobs) = build("m-relay-causal-plan");
        crate::transcription::relay::handle_speaker_boundary(
            Some(&relay),
            Some(&relay_epoch),
            &json!({
                "t":"speaker_boundary",
                "boundaryReason":"speaker_change",
                "boundaryStability":"final",
                "observationSequence":response,
                "atMs":4_000,
            }),
        );
        assert_eq!(
            direct_jobs.drain_boundaries(),
            relay_jobs.drain_boundaries()
        );
        assert_eq!(direct_jobs.drain_boundaries().len(), 0);
    }

    #[test]
    fn speaker_boundary_endpoint_reset_final_change_matches_relay_safe_start_plan() {
        let mut comparison = SonioxBoundaryComparison::default();
        let seed = comparison.begin_response();
        comparison.observe_final(seed, Some("A"), Some(4_000));
        let response = comparison.begin_response();
        let tokens = vec![
            json!({"text":ENDPOINT_TOKEN,"is_final":true}),
            json!({"text":"B begins ","is_final":true,"speaker":"B","start_ms":5_000,"end_ms":5_600}),
            json!({"text":"continues", "is_final":false,"speaker":"B","start_ms":5_600,"end_ms":6_000}),
        ];
        let observations = observe_direct_response_boundaries(
            &mut comparison,
            response,
            &tokens,
            Some(4_000),
            |time| (time >= 0).then_some(time),
        );
        assert_eq!(
            observations,
            vec![SonioxBoundaryObservation {
                observation_sequence: response,
                at_ms: 5_000,
                stability: BoundaryStability::Final,
            }]
        );

        let build = |meeting: &str| {
            let buffer = Arc::new(LiveTranscriptBuffer::new(meeting.into()));
            buffer.set_local_first(true);
            let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
                1_000, 30,
            ));
            buffer.attach_turn_tap(Arc::clone(&tap));
            let (sender, jobs) = crate::speaker_engine::embedding_worker::test_job_channel();
            buffer.attach_embedding_pipeline(sender);
            let epoch = buffer.begin_vendor_epoch("soniox");
            buffer.activate_soniox_boundary_epoch(&epoch);
            tap.push(&vec![0; 10_000]);
            (buffer, epoch, jobs)
        };
        let (direct, direct_epoch, direct_jobs) = build("m-direct-endpoint-reset");
        assert!(direct.observe_soniox_boundary(
            &direct_epoch,
            response,
            5_000,
            BoundaryStability::Final,
        ));
        let (relay, relay_epoch, relay_jobs) = build("m-relay-endpoint-reset");
        crate::transcription::relay::handle_speaker_boundary(
            Some(&relay),
            Some(&relay_epoch),
            &json!({
                "t":"speaker_boundary",
                "boundaryReason":"speaker_change",
                "boundaryStability":"final",
                "observationSequence":response,
                "atMs":5_000,
            }),
        );
        assert_eq!(
            direct_jobs.drain_boundaries(),
            relay_jobs.drain_boundaries()
        );

        let mut invalid = SonioxBoundaryComparison::default();
        let seed = invalid.begin_response();
        invalid.observe_final(seed, Some("A"), Some(4_000));
        let missing = invalid.begin_response();
        assert!(invalid.observe_final(missing, Some("B"), None).is_empty());
        let valid = invalid.begin_response();
        let recovered = invalid.observe_final(valid, Some("B"), Some(5_000));
        assert_eq!(
            recovered.len(),
            1,
            "an unsafe missing cut must not poison A→B state"
        );
        assert_eq!(recovered[0].at_ms, 5_000);
    }

    #[test]
    fn speaker_boundary_direct_uses_only_latest_provisional_run_after_finals() {
        let mut comparison = SonioxBoundaryComparison::default();
        let seed = comparison.begin_response();
        comparison.observe_final(seed, Some("A"), Some(4_000));
        let response = comparison.begin_response();
        let tokens = vec![
            json!({"text":"historical A ","is_final":false,"speaker":"A","start_ms":4_000,"end_ms":4_400}),
            json!({"text":"current B", "is_final":false,"speaker":"B","start_ms":4_400,"end_ms":5_000}),
        ];
        assert_eq!(
            observe_direct_response_boundaries(
                &mut comparison,
                response,
                &tokens,
                Some(4_000),
                |time| (time >= 0).then_some(time),
            ),
            vec![SonioxBoundaryObservation {
                observation_sequence: response,
                at_ms: 4_000,
                stability: BoundaryStability::Provisional,
            }],
        );
    }

    #[test]
    fn speaker_boundary_direct_and_relay_repeated_provisional_without_new_end_have_same_plan() {
        let mut comparison = SonioxBoundaryComparison::default();
        let seed = comparison.begin_response();
        comparison.observe_final(seed, Some("A"), Some(4_000));
        let provisional_tokens = vec![json!({"text":"brief B", "is_final":false,"speaker":"B"})];
        let first = comparison.begin_response();
        let first_observation = observe_direct_response_boundaries(
            &mut comparison,
            first,
            &provisional_tokens,
            Some(4_000),
            |time| (time >= 0).then_some(time),
        );
        let repeated = comparison.begin_response();
        let repeated_observation = observe_direct_response_boundaries(
            &mut comparison,
            repeated,
            &provisional_tokens,
            None,
            |time| (time >= 0).then_some(time),
        );
        assert_eq!(first_observation[0].at_ms, 4_000);
        assert_eq!(repeated_observation[0].at_ms, 4_000);

        let build = |meeting: &str| {
            let buffer = Arc::new(LiveTranscriptBuffer::new(meeting.into()));
            buffer.set_local_first(true);
            let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
                1_000, 30,
            ));
            buffer.attach_turn_tap(Arc::clone(&tap));
            let (sender, jobs) = crate::speaker_engine::embedding_worker::test_job_channel();
            buffer.attach_embedding_pipeline(sender);
            let epoch = buffer.begin_vendor_epoch("soniox");
            buffer.activate_soniox_boundary_epoch(&epoch);
            tap.push(&vec![0; 10_000]);
            (buffer, epoch, jobs)
        };
        let (direct, direct_epoch, direct_jobs) = build("m-direct-repeat-plan");
        for observation in first_observation.into_iter().chain(repeated_observation) {
            assert!(direct.observe_soniox_boundary(
                &direct_epoch,
                observation.observation_sequence,
                observation.at_ms,
                observation.stability,
            ));
        }

        let (relay, relay_epoch, relay_jobs) = build("m-relay-repeat-plan");
        for observation_sequence in [first, repeated] {
            crate::transcription::relay::handle_speaker_boundary(
                Some(&relay),
                Some(&relay_epoch),
                &json!({
                    "t":"speaker_boundary",
                    "boundaryReason":"speaker_change",
                    "boundaryStability":"provisional",
                    "observationSequence":observation_sequence,
                    "atMs":4_000,
                }),
            );
        }
        assert_eq!(
            direct_jobs.drain_boundaries(),
            relay_jobs.drain_boundaries()
        );
    }

    #[test]
    fn speaker_boundary_direct_lifecycle_activates_after_config_and_retires_only_at_socket_terminal(
    ) {
        let buffer = LiveTranscriptBuffer::new("m-soniox-boundary-lifecycle".into());
        let epoch = buffer.begin_vendor_epoch("soniox");
        assert!(!buffer.is_soniox_boundary_epoch_active(&epoch));
        assert!(buffer.activate_soniox_boundary_epoch(&epoch));
        buffer.close_epoch_turns(&epoch, "soniox_endpoint");
        buffer.close_epoch_turns(&epoch, "soniox_finalize");
        buffer.close_epoch_turns(&epoch, "soniox_speaker_switch");
        assert!(buffer.is_soniox_boundary_epoch_active(&epoch));
        buffer.retire_soniox_boundary_epoch(&epoch);
        assert!(!buffer.is_soniox_boundary_epoch_active(&epoch));
    }
}

/// Real-vendor latency probe (LUM-0191 criterion 5).
///
/// The owner reports live captions lagging, worst on Soniox, and the repository
/// had no number for it — only the observation. This measures the one thing a
/// user actually feels: how long after speech is sent do words appear.
///
/// It is `#[ignore]`d and needs `LUMEN_SONIOX_API_KEY`, because it makes a real
/// paid call. It streams committed CC BY 4.0 fixture audio at true realtime
/// pace, since a burst would measure the vendor's batch throughput rather than
/// its streaming latency, and those are not the same number.
#[cfg(test)]
mod latency_probe {
    use std::time::{Duration, Instant};

    use futures_util::{SinkExt, StreamExt};
    use serde_json::Value;
    use tokio_tungstenite::tungstenite::Message;

    use super::{connect_soniox_ws, soniox_meeting_config, SONIOX_WS_URL};
    use crate::transcription::live_common::pcm16le_bytes;

    const RATE: u32 = 16_000;
    /// Short on purpose: this spends the owner's money every run.
    const PROBE_SECONDS: usize = 30;
    const FRAME_MS: usize = 100;

    fn fixture_pcm() -> Vec<i16> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/audio/librispeech");
        let mut pcm: Vec<i16> = Vec::new();
        for name in ["1089.wav", "1188.wav", "121.wav", "1221.wav"] {
            let mut reader = hound::WavReader::open(root.join(name)).expect("open fixture");
            assert_eq!(reader.spec().sample_rate, RATE);
            pcm.extend(reader.samples::<i16>().map(|s| s.expect("pcm")));
        }
        pcm.truncate(PROBE_SECONDS * RATE as usize);
        pcm
    }

    #[tokio::test]
    #[ignore = "real Soniox call — set LUMEN_SONIOX_API_KEY and run with --ignored"]
    async fn soniox_first_word_latency() {
        let Ok(api_key) = std::env::var("LUMEN_SONIOX_API_KEY") else {
            eprintln!("skip: LUMEN_SONIOX_API_KEY not set");
            return;
        };
        let pcm = fixture_pcm();
        let socket = connect_soniox_ws(SONIOX_WS_URL, &api_key)
            .await
            .expect("connect soniox");
        let (mut tx, mut rx) = socket.split();
        tx.send(Message::Text(soniox_meeting_config(None).to_string()))
            .await
            .expect("send config");

        let frame = FRAME_MS * RATE as usize / 1_000;
        let started = Instant::now();
        let mut first_partial: Option<Duration> = None;
        let mut first_final: Option<Duration> = None;
        // Lag of each partial against the audio position already sent — the
        // steady-state number, and the one that grows when a vendor falls behind.
        let mut lags_ms: Vec<i64> = Vec::new();
        let mut sent_ms: i64 = 0;

        for (index, chunk) in pcm.chunks(frame).enumerate() {
            tx.send(Message::Binary(pcm16le_bytes(chunk, RATE)))
                .await
                .expect("send audio");
            sent_ms += FRAME_MS as i64;
            // Realtime pacing, measured from the start so per-frame work cannot drift.
            let target = Duration::from_millis(((index + 1) * FRAME_MS) as u64);
            if let Some(wait) = target.checked_sub(started.elapsed()) {
                tokio::time::sleep(wait).await;
            }
            while let Ok(Some(Ok(message))) =
                tokio::time::timeout(Duration::from_millis(1), rx.next()).await
            {
                let Message::Text(text) = message else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let Some(tokens) = value.get("tokens").and_then(Value::as_array) else {
                    continue;
                };
                let mut saw_text = false;
                let mut saw_final = false;
                for token in tokens {
                    let body = token.get("text").and_then(Value::as_str).unwrap_or("");
                    if body.trim().is_empty()
                        || super::super::live_common::is_provider_control_token(body)
                    {
                        continue;
                    }
                    saw_text = true;
                    if token
                        .get("is_final")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        saw_final = true;
                    }
                }
                if !saw_text {
                    continue;
                }
                let elapsed = started.elapsed();
                first_partial.get_or_insert(elapsed);
                if saw_final {
                    first_final.get_or_insert(elapsed);
                }
                if let Some(processed) = value.get("total_audio_proc_ms").and_then(Value::as_i64) {
                    lags_ms.push(sent_ms - processed);
                }
            }
        }

        lags_ms.sort_unstable();
        let median = lags_ms.get(lags_ms.len() / 2).copied().unwrap_or(-1);
        println!(
            "[latency soniox] first partial {:?} | first final {:?} | median behind-audio {median} ms over {} samples",
            first_partial,
            first_final,
            lags_ms.len()
        );
        assert!(
            first_partial.is_some(),
            "Soniox produced no words for {PROBE_SECONDS}s of speech"
        );
    }
}
