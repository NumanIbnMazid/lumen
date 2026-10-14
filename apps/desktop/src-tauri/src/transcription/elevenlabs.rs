//! Live streaming transcription — **ElevenLabs** Scribe v2 Realtime.
//!
//! Third live STT backend behind the `live_transcription_backend` switch. Same
//! `run(...)` contract and `LiveTranscriptBuffer` + `transcript-segment` /
//! `transcript-partial` events as the others, so the frontend is unchanged.
//!
//! Protocol (verified against elevenlabs.io/docs, 2026): connect to
//! `wss://api.elevenlabs.io/v1/speech-to-text/realtime` with query params
//! (`model_id=scribe_v2_realtime`, `audio_format=pcm_16000`, `commit_strategy=vad`
//! for hands-off endpointing with a 0.8 s pause — [`ELEVENLABS_VAD_SILENCE_SECS`] —,
//! language/timestamp flags) and an `xi-api-key`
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
        protocol::WebSocketConfig,
        Message,
    },
    MaybeTlsStream, WebSocketStream,
};

use super::live_common::{
    acknowledge_pending_audio, backoff_for_class, classify_live_error, emit_nonblocking,
    emit_ordered_lossless, emit_ordered_partial, new_pending_audio, note_pending_audio,
    parse_bounded_provider_json, pcm16le_bytes, record_cancelled_pending_audio,
    report_hard_limit_drops, report_terminal_audio_loss, should_shed_uplink, stream_was_productive,
    uplink_ring_cap_seconds, uplink_ring_ceiling_seconds, vendor_error_text, wall_clock_ms,
    LiveErrorClass, PartialEvent, ReconnectBudget, SegmentEvent, RECONNECT_MAX_CONSECUTIVE,
    SAFETY_WAKE_MS, UPLINK_SHED_KEEP_FRACTION,
};
use crate::{
    audio::AudioRingBuffer,
    db::DbHandle,
    ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::{LiveTranscriptBuffer, LocalRangeEvidence, TurnEvidence, VendorEpoch},
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

const ELEVENLABS_WS_BASE: &str = "wss://api.elevenlabs.io/v1/speech-to-text/realtime";
const ELEVENLABS_MODEL: &str = "scribe_v2_realtime";
const UPLINK_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Budget for the vendor's terminal `committed_transcript` **only**.
///
/// It used to be armed the instant Stop was pressed, concurrently with
/// `flush_and_commit` still pushing the ring — so the whole 2 s was spent on
/// the drain, the receiver expired mid-flush, and `stream_once`'s select
/// dropped the send future before `commit: true` was ever written. A 4 s
/// backlog is the state `live_common` treats as healthy and recoverable, and
/// shifting it over a roughly-realtime uplink costs about 4 s: that is
/// arithmetic, not tuning, and it is why a congested link ended meetings
/// mid-sentence. The deadline now starts when the commit is actually on the
/// wire; see `commit_sent` and `stop_flush_budget`.
const FINAL_DRAIN_MS: u64 = 2_000;
/// Extra time `stream_once` gives the receiver past `FINAL_DRAIN_MS` before it
/// calls the session's completion unverifiable.
const DRAIN_RECV_MARGIN_MS: u64 = 250;
/// Ceiling on the stop-time flush. Sized from the residual backlog rather than
/// fixed, because the uplink shifts audio at roughly realtime; this caps the
/// pathological socket that has stopped accepting entirely. 10 s is the most
/// the ring can be holding at Stop (`LIVE_UPLINK_RING_CEILING_SECONDS`).
const MAX_STOP_FLUSH_MS: u64 = 10_000;
/// Slack on top of `backlog / 1.0x`, covering the tail write, the commit and
/// the terminal socket flush that share the same budget.
const STOP_FLUSH_SLACK_MS: u64 = 1_500;
/// Worst-case wall time this backend can hold the exclusive streamer slot after
/// Stop. The flush and the terminal drain are **sequential** now — the drain is
/// armed by `flush_and_commit` on its way out — so the worst case is their sum,
/// not the larger of the two.
pub(crate) const WORST_CASE_STOP_HOLD_MS: u64 =
    MAX_STOP_FLUSH_MS + FINAL_DRAIN_MS + DRAIN_RECV_MARGIN_MS;
/// `ipc::transcription::KICKOFF_RETRY_BUDGET_MS` is derived from Soniox's hold,
/// because that backend has always had the longest stop path. Sequencing this
/// one lengthens it too, so assert here that it still fits inside the budget
/// the kickoff retry already allows — otherwise a stop that now legitimately
/// takes longer would reintroduce the retry trap on a different backend.
const _: () = assert!(WORST_CASE_STOP_HOLD_MS <= super::soniox::WORST_CASE_STOP_HOLD_MS);
/// ElevenLabs recommends 100–1,000 ms input chunks. The mixer still captures
/// at 20 ms; this is only the wire-batching interval.
const ELEVENLABS_UPLINK_BATCH_MS: u64 = 100;

fn samples_for_duration_ms(ms: f64, native_rate: u32) -> usize {
    ((ms.max(0.0) / 1_000.0) * native_rate as f64).ceil() as usize
}

fn uplink_frame_samples(native_rate: u32) -> usize {
    samples_for_duration_ms(ELEVENLABS_UPLINK_BATCH_MS as f64, native_rate)
}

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
    managed_wss_url: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    renewal: crate::cloud::types::LiveCredentialRenewal,
}

impl ElevenLabsStreamer {
    /// BYO uses `ElevenLabsAuth::ApiKey`; managed uses `ElevenLabsAuth::Token`.
    pub fn from_auth(
        auth: ElevenLabsAuth,
        managed_wss_url: Option<String>,
        uplink: LiveTranscriptUplinkSettings,
        renewal: crate::cloud::types::LiveCredentialRenewal,
    ) -> Self {
        Self {
            auth,
            managed_wss_url,
            uplink,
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
            self.managed_wss_url,
            self.renewal,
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

/// Seconds of silence after which the service's own pause detector finishes a line
/// (`vad_silence_threshold_secs`; the service allows 0.3–3.0 and defaults to 1.5).
///
/// A line gets its speaker only once it is finished, so this is most of how long a name
/// takes on ElevenLabs. Measured on the public AMI meeting through the live harness
/// (LUM-0309): at the default 1.5 s a name appeared a median 16 s after the words (p90
/// 31 s); at 0.8 s, 8–9 s (p90 25 s) with the same final speaker accuracy (84%) and no more
/// word errors, though the first name shown was right slightly less often (84.0% against
/// 85.9%); at 0.5 s, barely faster and one extra speaker group. The managed session's URL
/// is built by the API with the same value (`apps/api/src/providers/live-provisioning.ts`).
const ELEVENLABS_VAD_SILENCE_SECS: f64 = 0.8;

/// Test-only (LUM-0309): a different pause length for the live harness to measure.
#[cfg(test)]
pub(crate) static VAD_SILENCE_SECS_FOR_TEST: std::sync::OnceLock<f64> = std::sync::OnceLock::new();

fn vad_silence_secs() -> f64 {
    #[cfg(test)]
    if let Some(secs) = VAD_SILENCE_SECS_FOR_TEST.get() {
        return *secs;
    }
    ELEVENLABS_VAD_SILENCE_SECS
}

fn build_url(managed_wss_url: Option<&str>, language: Option<&str>) -> String {
    let mut url = managed_wss_url.map(ToString::to_string).unwrap_or_else(|| {
        format!(
            "{ELEVENLABS_WS_BASE}?model_id={ELEVENLABS_MODEL}&audio_format=pcm_16000&commit_strategy=vad&vad_silence_threshold_secs={}&include_language_detection=true&include_timestamps=true",
            vad_silence_secs()
        )
    });
    if let Some(lang) = language.filter(|l| !l.is_empty() && *l != "auto") {
        let separator = if url.contains('?') { '&' } else { '?' };
        url.push_str(&format!("{separator}language_code={lang}"));
    }
    url
}

#[allow(clippy::too_many_arguments)]
async fn stream_with_reconnect<R: tauri::Runtime>(
    mut auth: ElevenLabsAuth,
    mut managed_wss_url: Option<String>,
    renewal: crate::cloud::types::LiveCredentialRenewal,
    app: tauri::AppHandle<R>,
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

    // Consecutive failures, not a per-meeting allowance (LUM-0248).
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
            auth.clone(),
            managed_wss_url.clone(),
            app.clone(),
            meeting_id.clone(),
            ring.clone(),
            native_rate,
            language.clone(),
            uplink,
            live_buffer.clone(),
            &mut stop_signal,
            carried_data.clone(),
        )
        .await;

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
                // The same reading as every other vendor, ended sessions first,
                // so a word in the vendor's text cannot end captions (LUM-0338).
                last_error_class = classify_live_error(&err);
                if last_error_class == LiveErrorClass::Auth {
                    break Err(err);
                }
                match last_error_class {
                    LiveErrorClass::Capacity => {
                        log::warn!("[elevenlabs] the vendor asked us to wait; backing off: {err}");
                    }
                    LiveErrorClass::SessionEnded => {
                        log::info!(
                            "[elevenlabs] the vendor ended the session at its allowed length; reconnecting: {err}"
                        );
                    }
                    _ => log::warn!("[elevenlabs] live stream dropped: {err}"),
                }
            }
        }

        if *stop_signal.borrow() {
            break Ok(());
        }
        if budget.exhausted() {
            break Err(format!(
                "ElevenLabs reconnect exhausted after {} consecutive attempts",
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
                if changed.is_err() || *stop_signal.borrow() { break Ok(()); }
            }
        }

        // LUM-0121: the managed single-use realtime token is spent — a
        // reconnect must carry a fresh grant. Re-grant failures consume
        // reconnect attempts and back off like connection failures.
        if matches!(
            renewal,
            crate::cloud::types::LiveCredentialRenewal::Managed { .. }
        ) {
            loop {
                if *stop_signal.borrow() {
                    break 'stream Ok(());
                }
                let renewal_for_mint = renewal.clone();
                let mut mint_task = tokio::task::spawn_blocking(move || {
                    crate::cloud::types::fresh_direct_credential(
                        &renewal_for_mint,
                        "elevenlabs",
                        &|meeting_id| {
                            crate::cloud::api_client::remint_session_token(meeting_id, "elevenlabs")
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
                        auth = ElevenLabsAuth::Token(fresh.token);
                        managed_wss_url = Some(fresh.wss_url);
                        break;
                    }
                    Ok(None) => break,
                    Err(e) => {
                        log::warn!(
                            "[elevenlabs] managed re-grant failed (attempt {}): {e}",
                            budget.consecutive_failures()
                        );
                        // A re-grant failure is a failed reconnect: during an
                        // outage the credential API is unreachable too.
                        budget.attempt_finished(false);
                        if budget.exhausted() {
                            break 'stream Err(format!(
                            "ElevenLabs reconnect exhausted after {} consecutive attempts (managed re-grant failing: {e})",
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
                                if changed.is_err() || *stop_signal.borrow() { break 'stream Ok(()); }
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
        "elevenlabs_uplink_hard_limit_terminal",
        "elevenlabs_terminal_undelivered_audio",
    );
    stop_thread_exit.store(true, Ordering::Relaxed);
    let _ = stop_thread.join();
    result
}

enum StreamExit {
    Stopped,
    Reconnect,
}

#[allow(clippy::too_many_arguments)]
async fn stream_once<R: tauri::Runtime>(
    auth: ElevenLabsAuth,
    managed_wss_url: Option<String>,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
    carried_data: Arc<AtomicBool>,
) -> Result<StreamExit, String> {
    // BYO key → xi-api-key header. Managed token → `?token=` query param (the
    // account key never reaches the client).
    let mut url = build_url(managed_wss_url.as_deref(), language.as_deref());
    if let ElevenLabsAuth::Token(token) = &auth {
        let separator = if url.contains('?') { '&' } else { '?' };
        url.push_str(&format!("{separator}token={token}"));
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

    let connect = tokio::time::timeout(
        CONNECT_TIMEOUT,
        connect_async_with_config(
            request,
            Some(WebSocketConfig {
                max_message_size: Some(super::live_common::MAX_INBOUND_EVENT_BYTES),
                max_frame_size: Some(super::live_common::MAX_INBOUND_EVENT_BYTES),
                ..WebSocketConfig::default()
            }),
            true,
        ),
    );
    tokio::pin!(connect);
    let (ws, _resp) = tokio::select! {
        connected = &mut connect => {
            connected
                .map_err(|_| format!("elevenlabs connect timed out after {CONNECT_TIMEOUT:?}"))?
                .map_err(|e| format!("elevenlabs connect: {e}"))?
        }
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::Reconnect);
        }
    };
    let (ws_tx, ws_rx) = ws.split();
    let pending_audio = new_pending_audio();
    let vendor_epoch = live_buffer
        .as_ref()
        .map(|buffer| buffer.begin_vendor_epoch("elevenlabs"));

    // The terminal drain is armed from here, not from `stop_signal`. Arming it
    // at Stop ran the deadline concurrently with the ring flush, so on a
    // congested uplink this select's `recv` arm won at Stop + FINAL_DRAIN_MS,
    // dropped the pinned `send` future mid-flush, and the `commit: true` that
    // finalizes the last utterance never went out.
    //
    // Sequencing the two this way is what deadlocked Soniox when it landed
    // there, because a wedged write meant `commit_sent` was never armed and
    // neither arm below could complete. It cannot deadlock here: every await in
    // `send_audio_loop` and `flush_and_commit` is bounded — each write by
    // `UPLINK_WRITE_TIMEOUT`, the whole stop flush by `stop_flush_budget` — so
    // `send` always resolves and always arms this signal on its way out.
    let (commit_sent_tx, commit_sent_rx) = tokio::sync::watch::channel(false);

    let mut recv = tokio::spawn(receive_loop(
        ws_rx,
        app.clone(),
        meeting_id.clone(),
        live_buffer.clone(),
        vendor_epoch.clone(),
        commit_sent_rx,
        carried_data.clone(),
    ));

    let send = send_audio_loop(
        ws_tx,
        ring,
        native_rate,
        uplink,
        live_buffer.clone(),
        stop_signal.clone(),
        Arc::clone(&pending_audio),
        commit_sent_tx,
    );
    tokio::pin!(send);

    let result = tokio::select! {
        send_res = &mut send => {
            if send_res.is_err() && *stop_signal.borrow() {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("elevenlabs_stop_completion_failed");
                }
            }
            if send_res.is_ok()
                && *stop_signal.borrow()
                && tokio::time::timeout(
                    Duration::from_millis(FINAL_DRAIN_MS + DRAIN_RECV_MARGIN_MS),
                    &mut recv,
                )
                .await
                .is_err()
            {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.note_stream_degradation("elevenlabs_completion_unverifiable");
                }
            }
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
            record_cancelled_pending_audio(
                &pending_audio,
                live_buffer.as_ref(),
                native_rate,
                "elevenlabs_receive_cancelled_pending_audio",
            );
            match recv_res {
                Ok(Ok(())) if *stop_signal.borrow() => Ok(StreamExit::Stopped),
                Ok(Ok(())) => Ok(StreamExit::Reconnect),
                Ok(Err(e)) => Err(e),
                Err(e) => Err(format!("elevenlabs recv join: {e}")),
            }
        }
    };
    if let (Some(buffer), Some(epoch)) = (live_buffer.as_ref(), vendor_epoch.as_ref()) {
        buffer.close_epoch_turns(epoch, "elevenlabs_socket_terminal");
    }
    result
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
#[allow(clippy::too_many_arguments)]
async fn send_audio_loop(
    mut ws_tx: WsSink,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
    pending_audio: Arc<std::sync::atomic::AtomicUsize>,
    commit_sent: tokio::sync::watch::Sender<bool>,
) -> Result<(), String> {
    let frame_samples = uplink_frame_samples(native_rate);
    let max_ring_samples = samples_for_duration_ms(
        uplink_ring_cap_seconds(uplink.max_ring_seconds) * 1_000.0,
        native_rate,
    );
    let ceiling_samples = samples_for_duration_ms(
        uplink_ring_ceiling_seconds(uplink.max_ring_seconds) * 1_000.0,
        native_rate,
    );
    let skip_threshold_samples =
        samples_for_duration_ms(uplink.skip_after_seconds * 1_000.0, native_rate);
    let skip_keep_samples = samples_for_duration_ms(uplink.skip_keep_ms as f64, native_rate);
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);

    loop {
        let dropped = report_hard_limit_drops(
            &ring,
            live_buffer.as_ref(),
            native_rate,
            "elevenlabs_uplink_hard_limit",
        );
        if dropped > 0 {
            log::error!(
                "[elevenlabs] producer-side hard limit discarded {:.2}s while the socket was blocked",
                dropped as f64 / native_rate.max(1) as f64
            );
        }
        if *stop_signal.borrow() {
            return flush_and_commit(
                &mut ws_tx,
                &ring,
                native_rate,
                frame_samples,
                live_buffer.as_ref(),
                &pending_audio,
                &commit_sent,
            )
            .await;
        }

        if frame_samples > 0 {
            let mut queued_samples = ring.len();
            if uplink.skip_to_live_enabled
                && queued_samples >= skip_threshold_samples.min(max_ring_samples)
            {
                let skipped = ring.skip_to_live(skip_keep_samples);
                if skipped > 0 {
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.record_dropped_audio(
                            skipped.saturating_mul(1_000) as i64 / native_rate.max(1) as i64,
                            "elevenlabs_dropped_audio",
                        );
                    }
                    log::warn!(
                        "[elevenlabs] explicit skip-to-live: dropped {:.2}s backlog",
                        skipped as f64 / native_rate as f64
                    );
                }
                queued_samples = ring.len();
            }
            if should_shed_uplink(
                queued_samples,
                max_ring_samples,
                ceiling_samples,
                native_rate,
                Some(0.0),
            ) {
                let keep = ((max_ring_samples as f64) * UPLINK_SHED_KEEP_FRACTION) as usize;
                let skipped = ring.skip_to_live(keep.max(skip_keep_samples));
                if skipped > 0 {
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.record_dropped_audio(
                            skipped.saturating_mul(1_000) as i64 / native_rate.max(1) as i64,
                            "elevenlabs_uplink_shed",
                        );
                    }
                    log::warn!(
                        "[elevenlabs] uplink shed {:.2}s to preserve liveness",
                        skipped as f64 / native_rate as f64
                    );
                }
                queued_samples = ring.len();
            }

            let backlog_frames = queued_samples.checked_div(frame_samples).unwrap_or(0);
            for _ in 0..backlog_frames {
                let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                    break;
                };
                note_pending_audio(&pending_audio, samples.len());
                let pcm = pcm16le_bytes(&samples, native_rate);
                if let Err(error) =
                    tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.send(audio_chunk_msg(&pcm)))
                        .await
                        .map_err(|_| "elevenlabs uplink write timed out".to_string())
                        .and_then(|result| result.map_err(|e| e.to_string()))
                {
                    record_cancelled_pending_audio(
                        &pending_audio,
                        live_buffer.as_ref(),
                        native_rate,
                        "elevenlabs_uplink_write_dropped_audio",
                    );
                    return Err(error);
                }
                acknowledge_pending_audio(&pending_audio, samples.len());
            }
        }

        let sleep = tokio::time::sleep(safety_wake);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    return flush_and_commit(
                        &mut ws_tx,
                        &ring,
                        native_rate,
                        frame_samples,
                        live_buffer.as_ref(),
                        &pending_audio,
                        &commit_sent,
                    )
                    .await;
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

/// Stop-time flush budget, sized from the audio still in the ring rather than
/// fixed. The uplink shifts audio at roughly realtime, so `backlog + slack` is
/// the honest expectation; `MAX_STOP_FLUSH_MS` caps a socket that has stopped
/// accepting entirely.
fn stop_flush_budget(backlog_ms: i64) -> Duration {
    let needed = backlog_ms.max(0) as u64 + STOP_FLUSH_SLACK_MS;
    Duration::from_millis(needed.min(MAX_STOP_FLUSH_MS))
}

/// Drain remaining audio, then send a final chunk with `commit: true` so the
/// server flushes its last committed transcript before we close.
///
/// `commit_sent` arms `receive_loop`'s terminal drain and is flipped on the way
/// out of *every* path, expired flush included. The two are deliberately
/// sequential: the receiver used to start its 2 s budget at Stop, which spent
/// it on this drain and cancelled the flush before the commit went out.
async fn flush_and_commit<S>(
    ws_tx: &mut S,
    ring: &Arc<AudioRingBuffer>,
    native_rate: u32,
    frame_samples: usize,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    pending_audio: &std::sync::atomic::AtomicUsize,
    commit_sent: &tokio::sync::watch::Sender<bool>,
) -> Result<(), String>
where
    S: futures_util::Sink<Message> + Unpin,
    S::Error: std::fmt::Display,
{
    // HARD bound on the whole stop path. Each write is capped by
    // `UPLINK_WRITE_TIMEOUT`, but the loop around them is not: capture keeps
    // feeding the ring, so a socket accepting audio slower than realtime never
    // runs it dry and the drain never ends.
    let budget = stop_flush_budget(super::live_common::samples_to_ms(ring.len(), native_rate));
    let outcome = tokio::time::timeout(
        budget,
        drain_then_commit(
            ws_tx,
            ring,
            native_rate,
            frame_samples,
            live_buffer,
            pending_audio,
        ),
    )
    .await;
    let result = match outcome {
        Ok(result) => result,
        Err(_) => {
            record_stop_flush_loss(
                ring,
                native_rate,
                live_buffer,
                pending_audio,
                "elevenlabs_stop_flush_budget_expired",
            );
            log::error!(
                "[elevenlabs] stop-time flush did not finish inside {:.2}s — the uplink is \
                 shifting audio slower than it was captured; abandoning it so the session closes",
                budget.as_secs_f64(),
            );
            Err("elevenlabs stop flush budget expired".to_string())
        }
    };
    // Leaving this unarmed on a failure path would leave the receiver waiting
    // on a signal that never comes, which is worse than the race it replaced.
    let _ = commit_sent.send(true);
    result
}

/// The drain, the capture tail and the terminal `commit: true`, split out so
/// the whole sequence sits under one budget in `flush_and_commit`.
async fn drain_then_commit<S>(
    ws_tx: &mut S,
    ring: &Arc<AudioRingBuffer>,
    native_rate: u32,
    frame_samples: usize,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    pending_audio: &std::sync::atomic::AtomicUsize,
) -> Result<(), String>
where
    S: futures_util::Sink<Message> + Unpin,
    S::Error: std::fmt::Display,
{
    if frame_samples > 0 {
        while let Some(samples) = ring.try_drain_chunk(frame_samples) {
            note_pending_audio(pending_audio, samples.len());
            let pcm = pcm16le_bytes(&samples, native_rate);
            if let Err(error) =
                tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.send(audio_chunk_msg(&pcm)))
                    .await
                    .map_err(|_| "elevenlabs stop audio write timed out".to_string())
                    .and_then(|result| result.map_err(|e| e.to_string()))
            {
                record_stop_flush_loss(
                    ring,
                    native_rate,
                    live_buffer,
                    pending_audio,
                    "elevenlabs_stop_flush_dropped_audio",
                );
                return Err(error);
            }
            acknowledge_pending_audio(pending_audio, samples.len());
        }
    }
    // Preserve the final 20–80 ms capture tail instead of requiring a complete
    // 100 ms uplink batch at the exact moment Stop is pressed.
    let tail = ring.drain_all();
    if !tail.is_empty() {
        note_pending_audio(pending_audio, tail.len());
        let pcm = pcm16le_bytes(&tail, native_rate);
        if let Err(error) =
            tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.send(audio_chunk_msg(&pcm)))
                .await
                .map_err(|_| "elevenlabs stop tail write timed out".to_string())
                .and_then(|result| result.map_err(|e| e.to_string()))
        {
            record_cancelled_pending_audio(
                pending_audio,
                live_buffer,
                native_rate,
                "elevenlabs_stop_tail_dropped_audio",
            );
            return Err(error);
        }
        acknowledge_pending_audio(pending_audio, tail.len());
    }
    let commit = json!({
        "message_type": "input_audio_chunk",
        "audio_base_64": "",
        "commit": true,
    })
    .to_string();
    let commit_result =
        tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.send(Message::Text(commit)))
            .await
            .map_err(|_| "elevenlabs final commit write timed out".to_string())
            .and_then(|result| result.map_err(|e| e.to_string()));
    if let Err(error) = commit_result {
        if let Some(buffer) = live_buffer {
            buffer.mark_stream_incomplete("elevenlabs_final_commit_failed");
        }
        return Err(error);
    }

    let flush_result = tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.flush())
        .await
        .map_err(|_| "elevenlabs final flush timed out".to_string())
        .and_then(|result| result.map_err(|e| e.to_string()));
    if let Err(error) = flush_result {
        if let Some(buffer) = live_buffer {
            buffer.mark_stream_incomplete("elevenlabs_final_flush_failed");
        }
        return Err(error);
    }
    Ok(())
}

fn record_stop_flush_loss(
    ring: &AudioRingBuffer,
    native_rate: u32,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    pending_audio: &std::sync::atomic::AtomicUsize,
    signal: &str,
) {
    let remaining = ring.drain_all().len();
    note_pending_audio(pending_audio, remaining);
    record_cancelled_pending_audio(pending_audio, live_buffer, native_rate, signal);
}

#[derive(Default)]
struct ConsecutivePartialStabilizer {
    previous_raw: Option<String>,
    last_emitted: Option<String>,
}

impl ConsecutivePartialStabilizer {
    /// ElevenLabs can radically rewrite the uncommitted tail. Expose only
    /// complete whitespace-delimited tokens repeated in two consecutive
    /// hypotheses. The raw vendor stream remains available in the protocol
    /// probe; this guard only controls product-facing provisional text.
    fn observe(&mut self, raw: &str) -> Option<String> {
        let current = raw.trim();
        if current.is_empty() {
            return None;
        }
        let previous = self.previous_raw.replace(current.to_string())?;

        let previous_tokens = token_spans(&previous);
        let current_tokens = token_spans(current);
        let common_tokens = previous_tokens
            .iter()
            .zip(&current_tokens)
            .take_while(|(left, right)| left.0 == right.0)
            .count();
        let stable = if common_tokens == 0 {
            String::new()
        } else {
            current[..current_tokens[common_tokens - 1].1]
                .trim()
                .to_string()
        };
        if self.last_emitted.as_deref() == Some(stable.as_str()) {
            return None;
        }
        // An empty update retracts a formerly corroborated prefix when the
        // vendor later rewrites it. Leaving stale text visible would be worse.
        if stable.is_empty() && self.last_emitted.is_none() {
            return None;
        }
        self.last_emitted = Some(stable.clone());
        Some(stable)
    }

    fn reset(&mut self) {
        self.previous_raw = None;
        self.last_emitted = None;
    }
}

fn token_spans(text: &str) -> Vec<(&str, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(token_start) = start.take() {
                spans.push((&text[token_start..index], index));
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(token_start) = start {
        spans.push((&text[token_start..], text.len()));
    }
    spans
}

async fn receive_loop<R: tauri::Runtime>(
    mut ws_rx: WsSource,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<VendorEpoch>,
    mut commit_sent: tokio::sync::watch::Receiver<bool>,
    carried_data: Arc<AtomicBool>,
) -> Result<(), String> {
    // With timestamps enabled ElevenLabs sends a bare committed event followed
    // by the timestamped representation of the same utterance. Hold the bare
    // event briefly so the transcript gets one row with useful audio bounds.
    let mut commits = CommitAccumulator::default();
    let mut partials = ConsecutivePartialStabilizer::default();
    let mut last_committed_end_ms = vendor_epoch
        .as_ref()
        .map(|epoch| epoch.audio_origin_ms)
        .unwrap_or(0);
    let mut drain_deadline = None;
    loop {
        let msg = if let Some(deadline) = drain_deadline {
            tokio::select! {
                biased;
                m = ws_rx.next() => m,
                _ = tokio::time::sleep_until(deadline) => {
                    for segment in commits.finish() {
                        commit_segment(
                            &app,
                            &meeting_id,
                            live_buffer.as_ref(),
                            vendor_epoch.as_ref(),
                            segment,
                        );
                    }
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.note_stream_degradation("elevenlabs_completion_unverifiable");
                    }
                    return Ok(());
                }
            }
        } else {
            tokio::select! {
                biased;
                changed = commit_sent.changed() => {
                    // Armed by `flush_and_commit` once the ring is drained and
                    // `commit: true` is on the wire, so this budget is spent
                    // entirely on the vendor's terminal transcript and never on
                    // the drain that produces it.
                    if changed.is_err() || *commit_sent.borrow() {
                        drain_deadline =
                            Some(tokio::time::Instant::now() + Duration::from_millis(FINAL_DRAIN_MS));
                    }
                    continue;
                }
                m = ws_rx.next() => m,
            }
        };

        let Some(msg) = msg else {
            for segment in commits.finish() {
                commit_segment(
                    &app,
                    &meeting_id,
                    live_buffer.as_ref(),
                    vendor_epoch.as_ref(),
                    segment,
                );
            }
            if let Some(buffer) = live_buffer.as_ref() {
                if drain_deadline.is_some() {
                    buffer.note_stream_degradation("elevenlabs_completion_unverifiable");
                } else {
                    buffer.note_stream_degradation("elevenlabs_socket_closed");
                }
            }
            return Ok(());
        };
        let msg = match msg {
            Ok(message) => message,
            Err(error) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("elevenlabs_receive_error");
                }
                for segment in commits.finish() {
                    commit_segment(
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        vendor_epoch.as_ref(),
                        segment,
                    );
                }
                return Err(format!("elevenlabs recv: {error}"));
            }
        };
        let text = match msg {
            Message::Text(t) => {
                // Evidence this connection worked, which decides whether a later
                // drop starts a fresh outage or continues one (LUM-0248).
                carried_data.store(true, Ordering::Release);
                t
            }
            Message::Close(_) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    if drain_deadline.is_some() {
                        buffer.note_stream_degradation("elevenlabs_completion_unverifiable");
                    } else {
                        buffer.note_stream_degradation("elevenlabs_socket_closed");
                    }
                }
                for segment in commits.finish() {
                    commit_segment(
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        vendor_epoch.as_ref(),
                        segment,
                    );
                }
                return Ok(());
            }
            _ => continue,
        };
        let v: Value = match parse_bounded_provider_json(&text) {
            Ok(v) => v,
            Err(_) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("elevenlabs_provider_event_rejected");
                }
                continue;
            }
        };

        let kind = v.get("message_type").and_then(|m| m.as_str()).unwrap_or("");
        match kind {
            "partial_transcript" => {
                // Same LUM-0131 rule as the committed path: a control token must
                // never render as a live caption either.
                let sanitized = super::live_common::sanitize_provider_transcript_text(
                    v.get("text").and_then(|t| t.as_str()).unwrap_or(""),
                );
                let txt = sanitized.trim();
                if let Some(stable_text) = partials.observe(txt) {
                    let lang = v
                        .get("language_code")
                        .and_then(|l| l.as_str())
                        .unwrap_or("en")
                        .to_string();
                    let (start_ms, end_ms, speaker_id, local_evidence) =
                        partial_bounds_and_speaker(live_buffer.as_ref(), last_committed_end_ms);
                    let binding = match (live_buffer.as_ref(), vendor_epoch.as_ref()) {
                        (Some(buffer), Some(epoch)) => Some(buffer.observe_partial_turn(
                            epoch,
                            start_ms,
                            end_ms,
                            None,
                            local_evidence.clone(),
                        )),
                        _ => None,
                    };
                    let owner_id = speaker_id.clone();
                    let local_candidate_id = live_buffer.as_ref().and_then(|buffer| {
                        buffer.local_candidate_evidence_token(local_evidence.candidate_id())
                    });
                    let turn_key = binding
                        .as_ref()
                        .and_then(|binding| binding.turn_key.clone());
                    let assignment_reason = binding
                        .as_ref()
                        .map(|binding| binding.assignment_reason.as_str().to_string());
                    let payload = PartialEvent {
                        meeting_id: meeting_id.clone(),
                        start_ms,
                        end_ms,
                        text: stable_text,
                        language: lang,
                        speaker_id,
                        turn_key: turn_key.clone(),
                        owner_id: owner_id.clone(),
                        owner_provenance: Some(super::live_common::bounded_owner_provenance(
                            owner_id.as_deref(),
                            None,
                        )),
                        assignment_reason,
                        provider_turn_token: None,
                        local_candidate_id,
                        local_candidate_result: Some(local_evidence.candidate_result().to_string()),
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
            }
            "committed_transcript" | "committed_transcript_with_timestamps" => {
                partials.reset();
                for segment in commits.accept(&v) {
                    let normalized_end_ms = match (live_buffer.as_ref(), vendor_epoch.as_ref()) {
                        (Some(buffer), Some(epoch)) => {
                            buffer.normalize_provider_ms(epoch, segment.end_ms)
                        }
                        _ => segment.end_ms,
                    };
                    last_committed_end_ms = last_committed_end_ms.max(normalized_end_ms);
                    commit_segment(
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        vendor_epoch.as_ref(),
                        segment,
                    );
                }
            }
            "error"
            | "auth_error"
            | "quota_exceeded"
            | "commit_throttled"
            | "unaccepted_terms"
            | "rate_limited"
            | "queue_overflow"
            | "resource_exhausted"
            | "session_time_limit_exceeded"
            | "input_error"
            | "chunk_size_exceeded"
            | "insufficient_audio_activity"
            | "invalid_request"
            | "transcriber_error" => {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete(&super::live_common::stable_stream_signal(
                        "elevenlabs",
                        Some(kind),
                    ));
                }
                for segment in commits.finish() {
                    commit_segment(
                        &app,
                        &meeting_id,
                        live_buffer.as_ref(),
                        vendor_epoch.as_ref(),
                        segment,
                    );
                }
                // ElevenLabs' reference puts the text of an error in `error`
                // (LUM-0338); `message` is kept for frames that still use it.
                let text = v
                    .get("error")
                    .and_then(Value::as_str)
                    .or_else(|| v.get("message").and_then(Value::as_str))
                    .unwrap_or(kind);
                return Err(vendor_error_text("elevenlabs", kind, text));
            }
            _ => {}
        }
    }
}

/// Audio bounds and speaker for the words still in flight.
///
/// ElevenLabs commits only on a pause it detects, and LUM-0203 measured one
/// commit at 20704 ms over a 20 s fixture. Emitting every partial with zeroed
/// bounds and no speaker therefore drew a second person's live words inside the
/// previous person's row, under their name and colour, for the whole commit gap
/// — not the second or two LUM-0205 priced in when it decided an unattributed
/// segment continues the open turn. The committed path already knows better
/// (`commit_segment` splits by `local_speaker_at`), which is why the passage
/// visibly jumps out into its own row the moment the commit lands.
///
/// The vendor cannot supply the missing evidence: `partial_transcript` carries
/// only `message_type` and `text` (protocol record, 2026-07-26), and
/// `include_timestamps` affects the finals alone. So the bounds come from our
/// own clocks — the previous commit's end, and the uplink tap's sent-audio
/// clock for the tail. With no tap there is no audio clock to speak from, and
/// the partial stays untimed rather than guessing.
fn partial_bounds_and_speaker(
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    last_committed_end_ms: i64,
) -> (i64, i64, Option<String>, LocalRangeEvidence) {
    const UNTIMED: (i64, i64, Option<String>, LocalRangeEvidence) =
        (0, 0, None, LocalRangeEvidence::None);
    let Some(buf) = live_buffer else {
        return UNTIMED;
    };
    let start_ms = last_committed_end_ms.max(0);
    let Some(end_ms) = buf
        .stream_evidence_snapshot()
        .sent_audio_ms
        .filter(|sent_ms| *sent_ms > start_ms)
    else {
        return UNTIMED;
    };
    // A text-only partial has one hypothesis over this *whole* interval. If A
    // and B both spoke inside it, attaching the latest cadence owner to all the
    // text merely moves the contamination. Only one uncontradicted owner may
    // name/reserve it; ambiguity stays neutral and keyless until timestamped
    // finals can be split truthfully.
    let evidence = buf.local_range_evidence(start_ms, end_ms);
    // While the live row attributor owns rows, a caption carries no speaker of
    // its own (as `partial_speaker_at` does for the other vendors): the grid's
    // instant guess would show one name on the tail and the attributor's on
    // the committed row. The evidence still binds the caption to its turn, so
    // a continuing turn keeps showing its speaker.
    let speaker_id = if buf.grid_row_writers_retired() {
        None
    } else {
        evidence.candidate_id().map(str::to_string)
    };
    (start_ms, end_ms, speaker_id, evidence)
}

#[derive(Clone, Debug, PartialEq)]
struct TimedWord {
    text: String,
    start_ms: i64,
    end_ms: i64,
    lexical: bool,
    logprob: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
struct CommittedSegment {
    text: String,
    language: Option<String>,
    start_ms: i64,
    end_ms: i64,
    words: Vec<TimedWord>,
}

impl CommittedSegment {
    fn confidence(&self) -> Option<f64> {
        let values = self.words.iter().filter_map(|word| word.logprob);
        let (sum, count) = values.fold((0.0, 0usize), |(sum, count), value| {
            (sum + value, count + 1)
        });
        (count > 0).then(|| sum / count as f64)
    }

    fn lexical_evidence(&self) -> Vec<crate::db::TranscriptLexicalEvidenceJson> {
        self.words
            .iter()
            .filter(|word| word.lexical)
            .map(|word| crate::db::TranscriptLexicalEvidenceJson {
                text: word.text.clone(),
                start_ms: word.start_ms,
                end_ms: word.end_ms,
                score: word.logprob,
            })
            .collect()
    }
}

fn parse_committed_segment(v: &Value) -> Option<CommittedSegment> {
    // LUM-0131: decoder control tokens (`<|en|>`, `<|nospeech|>`) arrive typed as
    // ordinary words. Strip them before anything downstream — text, lexical
    // evidence, the segment mean, and the per-word speaker split all read from
    // here, and a token that survives becomes a durable, unattributed row.
    let text = super::live_common::sanitize_provider_transcript_text(
        v.get("text").and_then(|t| t.as_str()).unwrap_or(""),
    );
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let language = v
        .get("language_code")
        .and_then(|l| l.as_str())
        .map(|s| s.to_string());
    // Derive segment bounds from the words array when timestamps are present
    // (seconds → ms), else leave zeroed.
    let words = v
        .get("words")
        .and_then(|w| w.as_array())
        .into_iter()
        .flatten()
        .filter_map(|word| {
            let raw = word.get("text").and_then(Value::as_str)?;
            if super::live_common::is_provider_control_token(raw) {
                return None;
            }
            let text = raw.to_string();
            let start_ms = (word.get("start").and_then(Value::as_f64)? * 1_000.0) as i64;
            let end_ms = (word.get("end").and_then(Value::as_f64)? * 1_000.0) as i64;
            let lexical = word
                .get("type")
                .and_then(Value::as_str)
                .is_none_or(|kind| kind == "word");
            let logprob = lexical
                .then(|| word.get("logprob").and_then(Value::as_f64))
                .flatten()
                .filter(|value| value.is_finite() && *value <= 0.0);
            Some(TimedWord {
                text,
                start_ms,
                end_ms: end_ms.max(start_ms),
                lexical,
                logprob,
            })
        })
        .collect::<Vec<_>>();
    let start_ms = words.first().map(|word| word.start_ms).unwrap_or(0);
    let end_ms = words.last().map(|word| word.end_ms).unwrap_or(start_ms);
    Some(CommittedSegment {
        text: text.to_string(),
        language,
        start_ms,
        end_ms,
        words,
    })
}

#[derive(Default)]
struct CommitAccumulator {
    pending_bare: Option<CommittedSegment>,
}

impl CommitAccumulator {
    fn accept(&mut self, v: &Value) -> Vec<CommittedSegment> {
        let kind = v.get("message_type").and_then(Value::as_str).unwrap_or("");
        let Some(segment) = parse_committed_segment(v) else {
            return Vec::new();
        };
        match kind {
            "committed_transcript" => {
                // A new bare event means the prior timestamped counterpart did
                // not arrive. Preserve the prior text instead of losing it.
                let prior = self.pending_bare.replace(segment);
                prior.into_iter().collect()
            }
            "committed_transcript_with_timestamps" => {
                // This is the authoritative second half of the event pair. Its
                // text can contain punctuation/casing revisions, so pairing by
                // adjacency is safer than fuzzy text or timestamp heuristics.
                self.pending_bare = None;
                vec![segment]
            }
            _ => Vec::new(),
        }
    }

    fn finish(&mut self) -> Vec<CommittedSegment> {
        self.pending_bare.take().into_iter().collect()
    }
}

struct AttributedCommittedSegment {
    segment: CommittedSegment,
    speaker_id: Option<String>,
}

/// ElevenLabs Realtime has no diarization and can commit a long uninterrupted
/// block containing several people. Split its timestamped words at the local
/// acoustic timeline's speaker changes before creating durable transcript
/// rows; otherwise one max-overlap lookup could assign the entire block to one
/// person.
fn split_committed_segment_by_speaker(
    segment: CommittedSegment,
    mut speaker_at: impl FnMut(i64, i64) -> Option<String>,
) -> Vec<AttributedCommittedSegment> {
    if segment.words.is_empty() {
        return vec![AttributedCommittedSegment {
            segment,
            speaker_id: None,
        }];
    }

    let authoritative_text = segment.text.clone();
    let language = segment.language.clone();
    let mut turns = Vec::new();
    let mut current_words = Vec::<TimedWord>::new();
    let mut current_speaker: Option<String> = None;

    let flush = |words: &mut Vec<TimedWord>,
                 speaker_id: &mut Option<String>,
                 turns: &mut Vec<AttributedCommittedSegment>| {
        if words.is_empty() {
            return;
        }
        let text = words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<String>();
        let start_ms = words.first().map(|word| word.start_ms).unwrap_or(0);
        let end_ms = words.last().map(|word| word.end_ms).unwrap_or(start_ms);
        turns.push(AttributedCommittedSegment {
            segment: CommittedSegment {
                text: text.trim().to_string(),
                language: language.clone(),
                start_ms,
                end_ms,
                words: std::mem::take(words),
            },
            speaker_id: speaker_id.take(),
        });
    };

    for word in segment.words {
        let observed = speaker_at(word.start_ms, word.end_ms);
        let is_boundary_neutral = word.end_ms <= word.start_ms
            || !word
                .text
                .chars()
                .any(|character| character.is_alphanumeric());
        let speaker = if is_boundary_neutral {
            observed.or_else(|| current_speaker.clone())
        } else {
            observed
        };
        if !current_words.is_empty() && speaker != current_speaker {
            flush(&mut current_words, &mut current_speaker, &mut turns);
        }
        current_speaker = speaker;
        current_words.push(word);
    }
    flush(&mut current_words, &mut current_speaker, &mut turns);

    if turns.len() == 1 {
        turns[0].segment.text = authoritative_text;
    }
    turns
}

/// Push a committed ElevenLabs transcript as a final segment. Scribe realtime
/// has no diarization, so there is no vendor speaker label.
fn commit_segment<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
    mut segment: CommittedSegment,
) {
    let Some(buf) = live_buffer else {
        return;
    };
    if let Some(epoch) = vendor_epoch {
        segment.start_ms = buf.normalize_provider_ms(epoch, segment.start_ms);
        segment.end_ms = buf.normalize_provider_ms(epoch, segment.end_ms);
        for word in &mut segment.words {
            word.start_ms = buf.normalize_provider_ms(epoch, word.start_ms);
            word.end_ms = buf.normalize_provider_ms(epoch, word.end_ms);
        }
    }
    buf.record_provider_audio_progress(segment.end_ms, -1);
    // The local timeline may have arrived since this exact final first
    // committed. Deduplicate the original before newly available boundaries
    // transform it into different (trimmed) pieces.
    if vendor_epoch.is_some_and(|epoch| {
        buf.replayed_final_partition(segment.start_ms, segment.end_ms, &segment.text, epoch, None)
            .is_some()
    }) {
        return;
    }

    let turns = split_committed_segment_by_speaker(segment, |start_ms, end_ms| {
        buf.local_speaker_at(start_ms, end_ms)
    });
    for turn in turns {
        let segment = turn.segment;
        let confidence = segment.confidence();
        let lexical_evidence = segment.lexical_evidence();
        let local_evidence = turn
            .speaker_id
            .as_ref()
            .map(|speaker| LocalRangeEvidence::Unique(speaker.clone()))
            .unwrap_or_else(|| buf.local_range_evidence(segment.start_ms, segment.end_ms));
        let turn_evidence = vendor_epoch.map(|epoch| TurnEvidence {
            epoch: epoch.clone(),
            provider_token: None,
            local_evidence: local_evidence.clone(),
            // ElevenLabs commits whole words; a final never ends mid-word, so
            // there is no word for the next one to resume.
            continues_previous_word: false,
        });
        let (row, _is_new) = buf.push_final_segment_with_turn_evidence(
            segment.start_ms,
            segment.end_ms,
            segment.text.clone(),
            segment.language.clone(),
            confidence,
            None,
            lexical_evidence,
            turn_evidence.as_ref(),
        );
        let mut speaker_id = row.speaker_id.clone();
        // The grid still cuts ElevenLabs finals at local speaker changes, but
        // while the live row attributor owns speakers it names the pieces.
        if speaker_id.is_none() && !buf.grid_row_writers_retired() {
            if let Some(local_speaker_id) = turn.speaker_id {
                if buf.assign_segment_speaker(
                    &row.id,
                    &local_speaker_id,
                    "elevenlabs_local_timeline",
                ) {
                    speaker_id = Some(local_speaker_id);
                }
            }
        }
        let owner_id = speaker_id.clone();
        let owner_provenance = Some(super::live_common::bounded_owner_provenance(
            owner_id.as_deref(),
            row.speaker_update_reason.as_deref().or(Some("local")),
        ));
        let assignment_reason = row
            .turn_key
            .as_deref()
            .and_then(|key| buf.turn_assignment_reason_for_key(key))
            .map(str::to_string);
        let local_candidate_id = buf.local_candidate_evidence_token(local_evidence.candidate_id());
        let _ = emit_ordered_lossless(
            app,
            Some(buf.as_ref()),
            "transcript-segment",
            SegmentEvent {
                id: row.id,
                meeting_id: meeting_id.to_string(),
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                text: segment.text,
                language: segment.language.unwrap_or_else(|| "en".to_string()),
                speaker_id,
                turn_key: row.turn_key,
                presentation: row.presentation,
                owner_id,
                owner_provenance,
                assignment_reason,
                provider_turn_token: None,
                local_candidate_id,
                local_candidate_result: Some(local_evidence.candidate_result().to_string()),
                server_emitted_at_ms: wall_clock_ms(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize as TestAtomicUsize;
    use std::sync::Mutex as TestMutex;
    use tauri::Listener;

    /// A real loopback WebSocket that plays a fixed vendor script at the client
    /// and then closes, so `receive_loop` can be driven over the real protocol.
    async fn scripted_websocket(
        script: Vec<String>,
    ) -> (
        super::super::socket_test_support::TestWebSocket,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind scripted vendor");
        let address = listener.local_addr().expect("scripted vendor address");
        let vendor = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept scripted client");
            let mut websocket = tokio_tungstenite::accept_async(stream)
                .await
                .expect("accept websocket handshake");
            for message in script {
                websocket
                    .send(Message::Text(message))
                    .await
                    .expect("send scripted message");
            }
            let _ = websocket.close(None).await;
        });

        let stream = tokio::net::TcpStream::connect(address)
            .await
            .expect("connect scripted vendor");
        let (websocket, _) = tokio::time::timeout(
            Duration::from_secs(3),
            tokio_tungstenite::client_async(
                format!("ws://{address}"),
                MaybeTlsStream::Plain(stream),
            ),
        )
        .await
        .expect("websocket handshake timeout")
        .expect("websocket handshake");
        (websocket, vendor)
    }

    #[tokio::test]
    async fn successful_tail_audio_then_failed_final_commit_marks_stream_incomplete() {
        let accepted_audio = Arc::new(TestAtomicUsize::new(0));
        let accepted_for_sink = Arc::clone(&accepted_audio);
        let sink = futures_util::sink::unfold((), move |(), message: Message| {
            let accepted = Arc::clone(&accepted_for_sink);
            async move {
                let is_final_commit = match &message {
                    Message::Text(text) => serde_json::from_str::<Value>(text.as_str())
                        .ok()
                        .and_then(|payload| payload.get("commit").and_then(Value::as_bool))
                        .unwrap_or(false),
                    _ => false,
                };
                if is_final_commit {
                    return Err("synthetic final commit rejection".to_string());
                }
                accepted.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        });
        futures_util::pin_mut!(sink);

        let rate = 16_000_u32;
        let ring = Arc::new(AudioRingBuffer::new());
        ring.push(&vec![1_i16; 800]);
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "elevenlabs-final-commit-regression".into(),
        ));
        let pending = new_pending_audio();

        let (commit_sent, mut armed) = tokio::sync::watch::channel(false);
        let result = flush_and_commit(
            &mut sink,
            &ring,
            rate,
            1_600,
            Some(&buffer),
            pending.as_ref(),
            &commit_sent,
        )
        .await;

        assert!(result.is_err(), "the synthetic final commit must fail");
        assert!(
            armed.has_changed().is_ok_and(|changed| changed) && *armed.borrow_and_update(),
            "a failed commit must still release the receiver's terminal drain"
        );
        assert_eq!(
            accepted_audio.load(Ordering::Relaxed),
            1,
            "tail audio must reach the sink before the final commit fails"
        );
        assert_eq!(ring.len(), 0);
        assert_eq!(pending.load(Ordering::Relaxed), 0);
        let evidence = buffer.stream_evidence_snapshot();
        assert_eq!(evidence.completion_state, "incomplete", "{evidence:?}");
        assert!(
            evidence
                .degradation_signals
                .iter()
                .any(|signal| signal == "elevenlabs_final_commit_failed"),
            "{evidence:?}"
        );
    }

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

        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "elevenlabs-stall-regression".into(),
        ));
        let (_stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let result = tokio::time::timeout(
            UPLINK_WRITE_TIMEOUT + Duration::from_secs(12),
            send_audio_loop(
                ws_tx,
                Arc::clone(&ring),
                rate,
                LiveTranscriptUplinkSettings::from_settings(
                    &crate::ipc::settings::Settings::default(),
                ),
                Some(Arc::clone(&buffer)),
                stop_rx,
                new_pending_audio(),
                tokio::sync::watch::channel(false).0,
            ),
        )
        .await
        .expect("ElevenLabs sender exceeded its write bound");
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
                .any(|signal| signal == "elevenlabs_uplink_write_dropped_audio"),
            "{evidence:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stopping_with_a_backlog_finishes_the_flush_before_the_terminal_drain_starts() {
        // A silent peer, so the only thing that can end `receive_loop` is its
        // own terminal drain — the deadline under test. A loopback socket
        // cannot pace the *sender*: the kernel buffered 4 s of base64 audio in
        // 416 ms when this test tried, which is not a congested uplink at all.
        // The sink below does the pacing instead, one 100 ms frame per 100 ms.
        let (websocket, vendor) = super::super::socket_test_support::stalling_websocket().await;
        let (_ws_tx, ws_rx) = websocket.split();

        let saw_final_commit = Arc::new(AtomicBool::new(false));
        let saw_for_sink = Arc::clone(&saw_final_commit);
        let sink = futures_util::sink::unfold((), move |(), message: Message| {
            let saw = Arc::clone(&saw_for_sink);
            async move {
                tokio::time::sleep(Duration::from_millis(ELEVENLABS_UPLINK_BATCH_MS)).await;
                if let Message::Text(text) = &message {
                    let is_final_commit = serde_json::from_str::<Value>(text.as_str())
                        .ok()
                        .and_then(|payload| payload.get("commit").and_then(Value::as_bool))
                        .unwrap_or(false);
                    if is_final_commit {
                        saw.store(true, Ordering::Relaxed);
                    }
                }
                Ok::<(), String>(())
            }
        });
        futures_util::pin_mut!(sink);

        let rate = 16_000_u32;
        let ring = Arc::new(AudioRingBuffer::new());
        // 4 s queued at Stop. `live_common` treats that as healthy and
        // recoverable (LIVE_UPLINK_RING_CAP_SECONDS), and it needs about 4 s of
        // uplink — twice the 2 s the receiver used to allow for the whole stop.
        ring.push(&super::super::socket_test_support::adverse_pcm(4, rate));

        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "elevenlabs-stop-drain-order".into(),
        ));
        let pending = new_pending_audio();
        let (commit_sent_tx, commit_sent_rx) = tokio::sync::watch::channel(false);

        let mut recv = tokio::spawn(receive_loop(
            ws_rx,
            app.handle().clone(),
            "elevenlabs-stop-drain-order".to_string(),
            Some(Arc::clone(&buffer)),
            None,
            commit_sent_rx,
            Arc::new(AtomicBool::new(false)),
        ));
        let flush = flush_and_commit(
            &mut sink,
            &ring,
            rate,
            uplink_frame_samples(rate),
            Some(&buffer),
            pending.as_ref(),
            &commit_sent_tx,
        );
        tokio::pin!(flush);

        // The same select `stream_once` runs, where at Stop the send half is
        // exactly this flush. Whichever side finishes first cancels the other,
        // and the receiver winning is the loss itself.
        let flushed = tokio::select! {
            result = &mut flush => result,
            _ = &mut recv => panic!(
                "the receiver abandoned the flush — its terminal drain expired while the \
                 sender was still pushing the backlog, so `commit: true` never went out \
                 and the end of the meeting was lost"
            ),
        };
        recv.abort();
        vendor.abort();

        assert!(
            flushed.is_ok(),
            "the stop-time flush must succeed: {flushed:?}"
        );
        assert!(
            saw_final_commit.load(Ordering::Relaxed),
            "the vendor must receive `commit: true` so the last utterance finalizes"
        );
        assert_eq!(ring.len(), 0, "the whole backlog must reach the vendor");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn multi_owner_live_partial_is_neutral_and_keyless_until_split_final() {
        let rate = 16_000_u32;
        let app = tauri::test::mock_app();
        let seen = Arc::new(TestMutex::new(Vec::<Value>::new()));
        let sink = Arc::clone(&seen);
        app.handle().listen("transcript-partial", move |event| {
            if let Ok(payload) = serde_json::from_str::<Value>(event.payload()) {
                sink.lock().unwrap().push(payload);
            }
        });

        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "elevenlabs-partial-speaker".into(),
        ));
        let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
            rate, 30,
        ));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        // 12 s of audio has reached the uplink. The inferred partial spans the
        // preceding commit at 4 s through the live drain clock at 12 s, and A
        // then B both own part of that interval. ElevenLabs has no word timing
        // or diarization on partials, so assigning all text to the latest owner
        // would contaminate immutable membership. It must stay neutral/keyless
        // until the timestamped final can split the two voices.
        tap.push(&super::super::socket_test_support::adverse_pcm(12, rate));
        buffer.record_local_speaker_segment(0, 9_000, "spk_a".into());
        buffer.record_local_speaker_segment(9_000, 12_000, "spk_b".into());

        // The stabilizer only exposes a prefix corroborated by two consecutive
        // hypotheses, so the script needs both.
        let (websocket, vendor) = scripted_websocket(vec![
            json!({
                "message_type": "committed_transcript_with_timestamps",
                "text": "so that is settled",
                "language_code": "en",
                "words": [
                    {"text": "so", "start": 3.0, "end": 3.3, "type": "word"},
                    {"text": "that is settled", "start": 3.3, "end": 4.0, "type": "word"},
                ],
            })
            .to_string(),
            json!({"message_type": "partial_transcript", "text": "actually wait"}).to_string(),
            json!({"message_type": "partial_transcript", "text": "actually wait I"}).to_string(),
        ])
        .await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (_commit_sent_tx, commit_sent_rx) = tokio::sync::watch::channel(false);
        receive_loop(
            ws_rx,
            app.handle().clone(),
            "elevenlabs-partial-speaker".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            commit_sent_rx,
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .expect("scripted vendor must close cleanly");
        vendor.abort();
        assert!(
            super::super::live_common::drain_ordered_events(&buffer, Duration::from_secs(2)),
            "partial emission should drain through the shared FIFO"
        );

        let partials = seen.lock().unwrap().clone();
        assert_eq!(partials.len(), 1, "{partials:?}");
        let partial = &partials[0];
        assert_eq!(partial["text"], "actually wait", "{partial}");
        assert_eq!(partial["speaker_id"], Value::Null, "{partial}");
        assert_eq!(partial["turn_key"], Value::Null, "{partial}");
        assert_eq!(partial["local_candidate_result"], "ambiguous", "{partial}");
        assert_eq!(
            (partial["start_ms"].as_i64(), partial["end_ms"].as_i64()),
            (Some(4_000), Some(12_000)),
            "the hypothesis spans the last commit's end to the uplink's sent clock: {partial}"
        );
    }

    #[test]
    fn a_caption_names_nobody_while_the_live_attributor_owns_rows() {
        let rate = 16_000_u32;
        let buffer = Arc::new(LiveTranscriptBuffer::new("elevenlabs-attributor".into()));
        buffer.set_local_first(true);
        let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
            rate, 30,
        ));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        tap.push(&super::super::socket_test_support::adverse_pcm(4, rate));
        buffer.record_local_speaker_segment(0, 4_000, "speaker-a".into());
        let (_, _, before, _) = partial_bounds_and_speaker(Some(&buffer), epoch.audio_origin_ms);
        assert_eq!(
            before.as_deref(),
            Some("speaker-a"),
            "control: the grid names it"
        );

        buffer.enable_row_attribution();
        let (start_ms, end_ms, speaker_id, evidence) =
            partial_bounds_and_speaker(Some(&buffer), epoch.audio_origin_ms);
        assert_eq!(speaker_id, None);
        assert_eq!(
            evidence.candidate_id(),
            Some("speaker-a"),
            "the caption is still bound to its turn by the grid's evidence"
        );
        assert!(buffer
            .observe_partial_turn(&epoch, start_ms, end_ms, None, evidence)
            .turn_key
            .is_some());
    }

    #[test]
    fn single_owner_partial_and_final_reuse_one_turn_key() {
        let rate = 16_000_u32;
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "elevenlabs-single-owner-key".into(),
        ));
        let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
            rate, 30,
        ));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        tap.push(&super::super::socket_test_support::adverse_pcm(4, rate));
        buffer.record_local_speaker_segment(0, 4_000, "speaker-a".into());

        let (start_ms, end_ms, speaker_id, evidence) =
            partial_bounds_and_speaker(Some(&buffer), epoch.audio_origin_ms);
        assert_eq!((start_ms, end_ms), (0, 4_000));
        assert_eq!(speaker_id.as_deref(), Some("speaker-a"));
        let partial = buffer.observe_partial_turn(&epoch, start_ms, end_ms, None, evidence.clone());
        let partial_key = partial.turn_key.expect("single-owner partial key");

        let segment = parse_committed_segment(&json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "one speaker keeps talking",
            "language_code": "en",
            "words": [
                { "text": "one speaker ", "start": 0.0, "end": 2.0 },
                { "text": "keeps talking", "start": 2.0, "end": 4.0 }
            ]
        }))
        .expect("timestamped final");
        commit_segment(
            app.handle(),
            "elevenlabs-single-owner-key",
            Some(&buffer),
            Some(&epoch),
            segment,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].turn_key.as_deref(), Some(partial_key.as_str()));
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    #[test]
    fn late_acoustic_boundary_repairs_finalize_before_timeline() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("late-boundary-order".into()));
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        let input = json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "first speaker second speaker",
            "words": [
                { "text": "first speaker ", "start": 0.0, "end": 2.0 },
                { "text": "second speaker", "start": 2.0, "end": 4.0 }
            ]
        });
        commit_segment(
            app.handle(),
            "late-boundary-order",
            Some(&buffer),
            Some(&epoch),
            parse_committed_segment(&input).unwrap(),
        );
        let original = buffer.snapshot_segments();
        assert_eq!(original.len(), 1);
        let mut first_voice = vec![0.0; 256];
        first_voice[0] = 1.0;
        let mut second_voice = vec![0.0; 256];
        second_voice[1] = 1.0;
        let a = buffer.assign_turn_acoustically(&first_voice).unwrap();
        let b = buffer.originate_pending_voice(&second_voice).unwrap();
        buffer.record_local_speaker_segment(0, 2_000, a.clone());
        buffer.record_local_speaker_segment(2_000, 4_000, b.clone());
        crate::speaker_engine::embedding_worker::finish_local_acoustic_context(
            &buffer,
            0,
            4_000,
            [a.clone(), b.clone()],
        );
        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.len(),
            2,
            "a final already emitted before acoustic evidence must be partitioned"
        );
        assert_eq!(rows[0].id, original[0].id);
        assert_eq!(
            rows.iter().map(|row| row.text.as_str()).collect::<String>(),
            original[0].text
        );
        assert_eq!(rows[0].speaker_id.as_deref(), Some(a.as_str()));
        assert_eq!(rows[1].speaker_id.as_deref(), Some(b.as_str()));
        assert_ne!(rows[0].turn_key, rows[1].turn_key);
        assert!(buffer.has_lossless_boundary_receipt(&original[0]));
        assert_eq!(
            buffer
                .repair_late_acoustic_boundaries()
                .repaired_memberships,
            0
        );
        commit_segment(
            app.handle(),
            "late-boundary-order",
            Some(&buffer),
            Some(&epoch),
            parse_committed_segment(&input).unwrap(),
        );
        assert_eq!(
            serde_json::to_value(buffer.snapshot_segments()).unwrap(),
            serde_json::to_value(&rows).unwrap(),
            "replayed original final must not append trimmed duplicate pieces"
        );
        let mut repeated_later = parse_committed_segment(&input).unwrap();
        repeated_later.start_ms += 10_000;
        repeated_later.end_ms += 10_000;
        for word in &mut repeated_later.words {
            word.start_ms += 10_000;
            word.end_ms += 10_000;
        }
        commit_segment(
            app.handle(),
            "late-boundary-order",
            Some(&buffer),
            Some(&epoch),
            repeated_later,
        );
        let later_rows = buffer.snapshot_segments();
        assert_eq!(
            later_rows.len(),
            3,
            "a distinct later repetition is real speech"
        );
        assert_eq!(later_rows[2].text, original[0].text);
        assert_ne!(later_rows[2].id, original[0].id);
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    #[test]
    fn acoustically_split_final_receives_distinct_immutable_turn_keys() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("elevenlabs-split-keys".into()));
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        buffer.record_local_speaker_segment(0, 2_000, "speaker-a".into());
        buffer.record_local_speaker_segment(2_000, 4_000, "speaker-b".into());
        let segment = parse_committed_segment(&json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "first speaker second speaker",
            "language_code": "en",
            "words": [
                { "text": "first speaker ", "start": 0.0, "end": 2.0 },
                { "text": "second speaker", "start": 2.0, "end": 4.0 }
            ]
        }))
        .expect("timestamped split final");

        commit_segment(
            app.handle(),
            "elevenlabs-split-keys",
            Some(&buffer),
            Some(&epoch),
            segment,
        );

        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].speaker_id.as_deref(), Some("speaker-a"));
        assert_eq!(rows[1].speaker_id.as_deref(), Some("speaker-b"));
        assert!(rows.iter().all(|row| row.turn_key.is_some()));
        assert_ne!(rows[0].turn_key, rows[1].turn_key);
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    /// The live caption must not jump to a new turn while the same person is
    /// still talking — on the one vendor that has no diarization token to hold
    /// the turn together.
    ///
    /// This is the reachable half of the parity gap on ElevenLabs. Committed
    /// finals here are split word by word through `local_speaker_at`, whose
    /// max-overlap lookup has no coverage bar and so usually still names a thin
    /// stretch. A partial has no words to split: `partial_bounds_and_speaker`
    /// asks `local_range_evidence` about the whole interval from the last commit
    /// to the sent clock, and that DOES apply the coverage bar. One person
    /// talking into a stretch the embedding windows have only half covered
    /// therefore produces `LocalRangeEvidence::None` on a live partial while the
    /// membership still holds their name.
    ///
    /// With no provider token on either side, the `(None, Some(_))` ledger arm
    /// used to be unreachable here and the partial was pushed into a fresh
    /// membership — the caption re-keying itself mid-sentence, under a speaker
    /// nobody had heard leave.
    #[test]
    fn a_partial_inside_a_half_covered_stretch_keeps_the_speakers_turn() {
        let rate = 16_000_u32;
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("elevenlabs-partial-lapse".into()));
        buffer.set_local_first(true);
        let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
            rate, 30,
        ));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        tap.push(&super::super::socket_test_support::adverse_pcm(10, rate));

        buffer.record_local_speaker_segment(0, 4_000, "host".into());
        let segment = parse_committed_segment(&json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "So the first half of a sentence that keeps going",
            "language_code": "en",
            "words": [{ "text": "So the first half of a sentence that keeps going", "type": "word",
                        "start": 0.0, "end": 4.0 }],
        }))
        .expect("timestamped final");
        commit_segment(
            app.handle(),
            "elevenlabs-partial-lapse",
            Some(&buffer),
            Some(&epoch),
            segment,
        );
        let committed_key = buffer.snapshot_segments()[0]
            .turn_key
            .clone()
            .expect("committed final holds a membership");

        // The windows keep landing behind the words: 2 500 ms of the 6 000 ms
        // the partial covers. Nobody but the host is heard anywhere in it.
        buffer.record_local_speaker_segment(4_000, 6_500, "host".into());
        let (start_ms, end_ms, speaker_id, evidence) =
            partial_bounds_and_speaker(Some(&buffer), 4_000);
        assert_eq!(
            (start_ms, end_ms, speaker_id.as_deref(), evidence.clone()),
            (4_000, 10_000, None, LocalRangeEvidence::None),
            "the fixture must reproduce the real lapse: thin coverage, no name"
        );

        let partial = buffer.observe_partial_turn(&epoch, start_ms, end_ms, None, evidence);
        assert_eq!(
            partial.turn_key.as_deref(),
            Some(committed_key.as_str()),
            "the caption re-keyed itself mid-sentence: the only voice heard \
             anywhere inside this stretch was the one already holding the turn, \
             and this vendor sends no token to say so"
        );
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cross_vendor_acceptance_elevenlabs_raw_pair_splits_aba_without_partial_guess() {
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
        let rate = 16_000_u32;
        let buffer = Arc::new(LiveTranscriptBuffer::new("cross-vendor-elevenlabs".into()));
        buffer.set_local_first(true);
        let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
            rate, 30,
        ));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        tap.push(&super::super::socket_test_support::adverse_pcm(8, rate));
        buffer.record_local_speaker_segment(0, 3_000, "owner-a".into());
        buffer.record_local_speaker_segment(3_000, 4_200, "owner-b".into());
        buffer.record_local_speaker_segment(4_200, 7_200, "owner-a".into());

        let script = vec![
            json!({"message_type": "partial_transcript", "text": "opening words brief reply"}),
            json!({"message_type": "partial_transcript", "text": "opening words brief reply"}),
            json!({
                "message_type": "committed_transcript",
                "text": "opening words brief reply opening returns",
                "language_code": "en"
            }),
            json!({
                "message_type": "committed_transcript_with_timestamps",
                "text": "opening words brief reply opening returns",
                "language_code": "en",
                "words": [
                    {"text": "opening ", "type": "word", "start": 0.0, "end": 1.5},
                    {"text": "words", "type": "word", "start": 1.5, "end": 3.0},
                    {"text": "brief ", "type": "word", "start": 3.0, "end": 3.5},
                    {"text": "reply", "type": "word", "start": 3.5, "end": 4.2},
                    {"text": "opening ", "type": "word", "start": 4.2, "end": 5.7},
                    {"text": "returns", "type": "word", "start": 5.7, "end": 7.2}
                ]
            }),
        ];
        let (websocket, vendor) =
            super::super::socket_test_support::scripted_provider_websocket(script).await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (commit_tx, commit_rx) = tokio::sync::watch::channel(false);
        commit_tx.send(true).expect("arm ElevenLabs terminal drain");
        receive_loop(
            ws_rx,
            app.handle().clone(),
            "cross-vendor-elevenlabs".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            commit_rx,
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .expect("ElevenLabs raw replay");
        let _ = vendor.await;
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
        super::super::socket_test_support::assert_cross_vendor_aba_rows(
            &buffer.snapshot_segments(),
            &["opening words", "brief reply", "opening returns"],
            ["owner-a", "owner-b", "owner-a"],
        );
        let emitted = emitted.lock().unwrap();
        let partial = emitted
            .iter()
            .find(|payload| payload.get("id").is_none())
            .expect("stable repeated partial");
        assert!(
            partial["speaker_id"].is_null(),
            "ambiguous partial guessed an owner: {partial}"
        );
        assert!(
            partial["turn_key"].is_null(),
            "ambiguous partial guessed membership: {partial}"
        );
        assert_eq!(
            emitted
                .iter()
                .filter(|payload| payload.get("id").is_some())
                .count(),
            3,
            "the bare/timestamped pair must commit once"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pending_bare_final_is_drained_on_close_and_provider_error() {
        for provider_error in [false, true] {
            let meeting_id = if provider_error {
                "elevenlabs-error-drain"
            } else {
                "elevenlabs-close-drain"
            };
            let app = tauri::test::mock_app();
            let buffer = Arc::new(LiveTranscriptBuffer::new(meeting_id.into()));
            let epoch = buffer.begin_vendor_epoch("elevenlabs");
            let mut script = vec![json!({
                "message_type": "committed_transcript",
                "text": "pending final survives",
                "language_code": "en"
            })
            .to_string()];
            if provider_error {
                script.push(
                    json!({
                        "message_type": "transcriber_error",
                        "message": "synthetic provider failure"
                    })
                    .to_string(),
                );
            }
            let (websocket, vendor) = scripted_websocket(script).await;
            let (_ws_tx, ws_rx) = websocket.split();
            let (_commit_sent_tx, commit_sent_rx) = tokio::sync::watch::channel(false);
            let result = receive_loop(
                ws_rx,
                app.handle().clone(),
                meeting_id.to_string(),
                Some(Arc::clone(&buffer)),
                Some(epoch),
                commit_sent_rx,
                Arc::new(AtomicBool::new(false)),
            )
            .await;
            let _ = vendor.await;

            assert_eq!(result.is_err(), provider_error, "{result:?}");
            let rows = buffer.snapshot_segments();
            assert_eq!(rows.len(), 1, "{provider_error}: {rows:?}");
            assert_eq!(rows[0].text, "pending final survives");
            assert!(rows[0].turn_key.is_some());
            assert!(super::super::live_common::drain_ordered_events(
                &buffer,
                Duration::from_secs(2)
            ));
        }
    }

    /// LUM-0338: the real reconnect loop against a vendor that refuses the
    /// first connection as rate limited (its reference's own text), accepts a
    /// second and closes it cleanly, then serves a third. The clean close says
    /// nothing about the account, so the third connection must open well inside
    /// the capacity wait. The loop used to remember the refusal and wait again.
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
            let limited = json!({
                "message_type": "rate_limited",
                "error": "You have reached your rate limit. Please try again later.",
            })
            .to_string();
            ws.send(Message::Text(limited)).await.expect("refuse");
            drop(ws);

            let (stream, _) = listener.accept().await.expect("second connection");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("second handshake");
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
                    Message::Text(text) if text.contains("\"commit\"") => {
                        let _ = ws.close(None).await;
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
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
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
            stream_with_reconnect(
                ElevenLabsAuth::ApiKey("synthetic-key".into()),
                Some(format!("ws://127.0.0.1:{port}")),
                crate::cloud::types::LiveCredentialRenewal::Reusable,
                app.handle().clone(),
                "m-capacity-then-close".into(),
                Arc::clone(&ring),
                16_000,
                None,
                uplink,
                Some(Arc::clone(&live_buffer)),
                stop_rx,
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
            Duration::from_millis(super::super::live_common::CAPACITY_MIN_BACKOFF_MS);
        assert!(
            waited < capacity_wait / 2,
            "the connection after a clean close was opened {waited:?} later; that is the capacity wait ({capacity_wait:?}), remembered from an earlier refusal"
        );
    }

    /// LUM-0338: a passing fault whose text talks of a key is retried. The loop
    /// used its own looser check first, which ended captions for the meeting on
    /// any text holding "auth" or "api key", whatever the vendor's type said.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_passing_fault_whose_text_talks_of_a_key_is_retried() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (second_tx, second_rx) = tokio::sync::oneshot::channel::<()>();
        let vendor = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("first connection");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("first handshake");
            let fault = json!({
                "message_type": "transcriber_error",
                "error": "auth service timed out, check the api key later",
            })
            .to_string();
            ws.send(Message::Text(fault)).await.expect("fault");
            drop(ws);

            let (stream, _) = listener.accept().await.expect("second connection");
            let _ = second_tx.send(());
            let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
                return;
            };
            while let Some(Ok(msg)) = ws.next().await {
                match msg {
                    Message::Text(text) if text.contains("\"commit\"") => {
                        let _ = ws.close(None).await;
                        return;
                    }
                    Message::Close(_) => return,
                    _ => {}
                }
            }
        });

        let ring = Arc::new(AudioRingBuffer::new());
        let app = tauri::test::mock_app();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let stopper = tokio::spawn(async move {
            let reconnected = second_rx.await.is_ok();
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = stop_tx.send(());
            reconnected
        });
        let uplink = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: false,
            max_ring_seconds: 2.0,
            skip_after_seconds: 1.0,
            skip_keep_ms: 2_000,
        };
        let result = tokio::time::timeout(
            Duration::from_secs(30),
            stream_with_reconnect(
                ElevenLabsAuth::ApiKey("synthetic-key".into()),
                Some(format!("ws://127.0.0.1:{port}")),
                crate::cloud::types::LiveCredentialRenewal::Reusable,
                app.handle().clone(),
                "m-fault-names-a-key".into(),
                ring,
                16_000,
                None,
                uplink,
                None,
                stop_rx,
            ),
        )
        .await;
        vendor.abort();
        let reconnected = stopper.await.expect("stopper");

        assert!(
            matches!(result, Ok(Ok(()))),
            "a passing fault must not end the stream, got {result:?}"
        );
        assert!(reconnected, "the stream never connected again");
    }

    /// LUM-0338. ElevenLabs' reference puts an error's text in `error`, and the
    /// app reported the type twice instead. The text reaches the error now, with
    /// the type, and a text that talks of a key does not make a passing fault a
    /// bad key: the type decides.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_error_frame_reports_the_vendors_own_text() {
        for (frame, expected, class) in [
            (
                json!({ "message_type": "rate_limited", "error": "You have reached your rate limit. Please try again later." }),
                "elevenlabs error rate_limited: You have reached your rate limit. Please try again later.",
                LiveErrorClass::Capacity,
            ),
            (
                json!({ "message_type": "transcriber_error", "error": "auth service timed out, check the api key later" }),
                "elevenlabs error transcriber_error: auth service timed out, check the api key later",
                LiveErrorClass::Transient,
            ),
            (
                json!({ "message_type": "transcriber_error" }),
                "elevenlabs error transcriber_error: transcriber_error",
                LiveErrorClass::Transient,
            ),
        ] {
            let app = tauri::test::mock_app();
            let buffer = Arc::new(LiveTranscriptBuffer::new("elevenlabs-error-text".into()));
            let epoch = buffer.begin_vendor_epoch("elevenlabs");
            let (websocket, vendor) = scripted_websocket(vec![frame.to_string()]).await;
            let (_ws_tx, ws_rx) = websocket.split();
            let (_commit_sent_tx, commit_sent_rx) = tokio::sync::watch::channel(false);
            let result = receive_loop(
                ws_rx,
                app.handle().clone(),
                "elevenlabs-error-text".to_string(),
                Some(Arc::clone(&buffer)),
                Some(epoch),
                commit_sent_rx,
                Arc::new(AtomicBool::new(false)),
            )
            .await;
            let _ = vendor.await;
            let err = result.expect_err("an error frame ends the stream");
            assert_eq!(err, expected);
            assert_eq!(classify_live_error(&err), class, "{err}");
        }
    }

    /// ElevenLabs' realtime reference (saved 2026-10-14) lists
    /// `ScribeInvalidRequestError`: "The connection parameters were rejected; the
    /// session is closed afterwards." It gives no example text; this one is made up.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_invalid_request_frame_ends_the_stream_with_the_vendors_text() {
        let frame = json!({ "message_type": "invalid_request", "error": "Invalid audio_format." });
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "elevenlabs-invalid-request".into(),
        ));
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        let (websocket, vendor) = scripted_websocket(vec![frame.to_string()]).await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (_commit_sent_tx, commit_sent_rx) = tokio::sync::watch::channel(false);
        let result = receive_loop(
            ws_rx,
            app.handle().clone(),
            "elevenlabs-invalid-request".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            commit_sent_rx,
            Arc::new(AtomicBool::new(false)),
        )
        .await;
        let _ = vendor.await;
        let err = result.expect_err("a documented error frame must end the stream");
        assert_eq!(
            err,
            "elevenlabs error invalid_request: Invalid audio_format."
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_error_frame_whose_error_is_not_text_falls_back_to_its_message() {
        let frame = json!({
            "message_type": "transcriber_error",
            "error": null,
            "message": "upstream timed out"
        });
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("elevenlabs-error-null".into()));
        let epoch = buffer.begin_vendor_epoch("elevenlabs");
        let (websocket, vendor) = scripted_websocket(vec![frame.to_string()]).await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (_commit_sent_tx, commit_sent_rx) = tokio::sync::watch::channel(false);
        let result = receive_loop(
            ws_rx,
            app.handle().clone(),
            "elevenlabs-error-null".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            commit_sent_rx,
            Arc::new(AtomicBool::new(false)),
        )
        .await;
        let _ = vendor.await;
        let err = result.expect_err("an error frame ends the stream");
        assert_eq!(
            err,
            "elevenlabs error transcriber_error: upstream timed out"
        );
    }

    #[test]
    fn the_stop_flush_budget_scales_with_the_backlog_it_must_actually_shift() {
        // A backlog only clears at roughly realtime, so a fixed budget is a bet
        // on how congested the link was. Slack covers the tail write, the
        // commit and the socket flush that share the budget.
        assert_eq!(stop_flush_budget(0), Duration::from_millis(1_500));
        assert_eq!(stop_flush_budget(4_000), Duration::from_millis(5_500));
        assert_eq!(
            stop_flush_budget(120_000),
            Duration::from_millis(MAX_STOP_FLUSH_MS)
        );
    }

    #[test]
    fn backlog_is_hard_bounded_when_explicit_skip_is_disabled() {
        let defaults = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: false,
            max_ring_seconds: 2.0,
            skip_after_seconds: 1.0,
            skip_keep_ms: 300,
        };
        let rate = 16_000_u32;
        assert!(should_shed_uplink(
            rate as usize * 30,
            (uplink_ring_cap_seconds(defaults.max_ring_seconds) * rate as f64) as usize,
            (uplink_ring_ceiling_seconds(defaults.max_ring_seconds) * rate as f64) as usize,
            rate,
            None,
        ));
    }

    #[test]
    fn url_includes_model_and_vad_and_optional_language() {
        let u = build_url(None, None);
        assert!(u.contains("model_id=scribe_v2_realtime"));
        assert!(u.contains("commit_strategy=vad"));
        assert!(u.contains("vad_silence_threshold_secs=0.8"));
        assert!(u.contains("audio_format=pcm_16000"));
        assert!(!u.contains("language_code="));
        assert!(build_url(None, Some("bn")).contains("language_code=bn"));
        assert!(!build_url(None, Some("auto")).contains("language_code="));
        let managed = build_url(
            Some("wss://api.elevenlabs.io/v1/speech-to-text/realtime?include_timestamps=true"),
            Some("en"),
        );
        assert!(managed.contains("include_timestamps=true&language_code=en"));
        // A managed URL arrives complete from the API, which sets the pause itself.
        assert!(!managed.contains("vad_silence_threshold_secs"));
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

    #[test]
    fn uplink_uses_the_vendor_recommended_minimum_chunk_duration() {
        assert_eq!(ELEVENLABS_UPLINK_BATCH_MS, 100);
        assert_eq!(uplink_frame_samples(16_000), 1_600);
        assert_eq!(uplink_frame_samples(48_000), 4_800);
    }

    #[test]
    fn partials_withhold_uncorroborated_hallucinated_tails() {
        let mut partials = ConsecutivePartialStabilizer::default();
        assert_eq!(partials.observe("এটিকে মঙ্গলবার দুপুর ১২:০০ টায়।"), None);
        assert_eq!(
            partials.observe("এটিকে মঙ্গলবার কেটে ফেলার কথা ছিল। আপনি কি এটিকে"),
            Some("এটিকে মঙ্গলবার".to_string())
        );
        assert_eq!(
            partials.observe("এটিকে মঙ্গলবার কেটে ফেলার কথা ছিল, তবে আদালতের"),
            Some("এটিকে মঙ্গলবার কেটে ফেলার কথা".to_string())
        );
    }

    #[test]
    fn partials_dedupe_repeat_and_retract_a_rewritten_prefix() {
        let mut partials = ConsecutivePartialStabilizer::default();
        assert_eq!(partials.observe("one two wrong"), None);
        assert_eq!(
            partials.observe("one two wrong"),
            Some("one two wrong".to_string())
        );
        assert_eq!(partials.observe("one two wrong"), None);
        assert_eq!(partials.observe("corrected opening"), Some(String::new()));
        assert_eq!(
            partials.observe("corrected opening now"),
            Some("corrected opening".to_string())
        );
        assert_eq!(
            partials.observe("corrected opening now please"),
            Some("corrected opening now".to_string())
        );
    }

    #[test]
    fn partial_stability_resets_after_a_commit() {
        let mut partials = ConsecutivePartialStabilizer::default();
        assert_eq!(partials.observe("first utterance"), None);
        assert_eq!(
            partials.observe("first utterance"),
            Some("first utterance".to_string())
        );
        partials.reset();
        assert_eq!(partials.observe("next utterance"), None);
        assert_eq!(
            partials.observe("next utterance continues"),
            Some("next utterance".to_string())
        );
    }

    #[test]
    fn committed_pair_emits_once_with_the_timestamped_bounds() {
        let mut commits = CommitAccumulator::default();
        let bare = json!({
            "message_type": "committed_transcript",
            "text": "The first move.",
            "language_code": "en"
        });
        let timestamped = json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "The first move.",
            "language_code": "en",
            "words": [
                { "text": "The", "start": 10.25, "end": 10.41 },
                { "text": " ", "start": 10.41, "end": 10.43 },
                { "text": "first", "start": 10.43, "end": 10.82 },
                { "text": "move", "start": 10.82, "end": 11.14 }
            ]
        });

        assert!(commits.accept(&bare).is_empty());
        let ready = commits.accept(&timestamped);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].text, "The first move.");
        assert_eq!(ready[0].language.as_deref(), Some("en"));
        assert_eq!((ready[0].start_ms, ready[0].end_ms), (10_250, 11_140));
        assert_eq!(ready[0].words.len(), 4);
        assert!(commits.finish().is_empty());
    }

    #[test]
    fn timestamped_commit_preserves_native_word_logprob_only_for_lexical_words() {
        let payload = serde_json::json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "Hello world",
            "language_code": "en",
            "words": [
                {"text": "Hello", "type": "word", "start": 0.0, "end": 0.4, "logprob": -0.2},
                {"text": " ", "type": "spacing", "start": 0.4, "end": 0.4, "logprob": -9.0},
                {"text": "world", "type": "word", "start": 0.4, "end": 0.9, "logprob": -0.6}
            ]
        });
        let segment = parse_committed_segment(&payload).expect("committed segment");
        assert_eq!(segment.confidence(), Some(-0.4));
        assert_eq!(segment.words[1].logprob, None);

        let bare = serde_json::json!({
            "message_type": "committed_transcript",
            "text": "No timestamp evidence"
        });
        assert_eq!(
            parse_committed_segment(&bare)
                .expect("bare committed segment")
                .confidence(),
            None
        );
    }

    #[test]
    fn timestamped_commit_exposes_only_lexical_units_and_keeps_missing_logprob() {
        let payload = serde_json::json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "Alice ships",
            "words": [
                {"text": "Alice", "type": "word", "start": 0.1, "end": 0.4, "logprob": -0.2},
                {"text": " ", "type": "spacing", "start": 0.4, "end": 0.4, "logprob": -9.0},
                {"text": "ships", "type": "word", "start": 0.4, "end": 0.8}
            ]
        });
        let segment = parse_committed_segment(&payload).expect("committed segment");

        assert_eq!(
            segment.lexical_evidence(),
            vec![
                crate::db::TranscriptLexicalEvidenceJson {
                    text: "Alice".into(),
                    start_ms: 100,
                    end_ms: 400,
                    score: Some(-0.2),
                },
                crate::db::TranscriptLexicalEvidenceJson {
                    text: "ships".into(),
                    start_ms: 400,
                    end_ms: 800,
                    score: None,
                },
            ]
        );
    }

    #[test]
    fn committed_final_drops_model_control_tokens_from_text_and_lexical_evidence() {
        // LUM-0131: a native ElevenLabs replay persisted a durable segment whose
        // text was literally `<|en|>`. Decoder control tokens are not speech and
        // must never reach transcript text, lexical evidence, or the segment mean.
        let payload = serde_json::json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "<|en|> Alice ships",
            "words": [
                {"text": "<|en|>", "type": "word", "start": 0.0, "end": 0.02, "logprob": -6.0},
                {"text": "Alice", "type": "word", "start": 0.1, "end": 0.4, "logprob": -0.2},
                {"text": " ", "type": "spacing", "start": 0.4, "end": 0.4},
                {"text": "ships", "type": "word", "start": 0.4, "end": 0.8, "logprob": -0.4}
            ]
        });
        let segment = parse_committed_segment(&payload).expect("committed segment");

        assert_eq!(segment.text, "Alice ships");
        assert!(
            segment.words.iter().all(|word| word.text != "<|en|>"),
            "control token survived as a timed word: {:?}",
            segment.words
        );
        assert_eq!(
            segment
                .lexical_evidence()
                .into_iter()
                .map(|unit| unit.text)
                .collect::<Vec<_>>(),
            vec!["Alice".to_string(), "ships".to_string()]
        );
        // The dropped token must not drag the segment mean down either.
        let mean = segment.confidence().expect("segment mean");
        assert!((mean - -0.3).abs() < 1e-9, "segment mean was {mean}");
        // Bounds follow the surviving speech, not the control token.
        assert_eq!(segment.start_ms, 100);
        assert_eq!(segment.end_ms, 800);
    }

    #[test]
    fn committed_final_containing_only_a_control_token_produces_no_segment() {
        let payload = serde_json::json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "<|en|>",
            "words": [
                {"text": "<|en|>", "type": "word", "start": 218.919, "end": 218.94}
            ]
        });
        assert_eq!(parse_committed_segment(&payload), None);
    }

    #[test]
    fn ordinary_speech_containing_angle_or_pipe_characters_is_preserved() {
        let payload = serde_json::json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "Use a < b and the pipe | operator",
            "words": [
                {"text": "Use", "type": "word", "start": 0.0, "end": 0.2},
                {"text": "a", "type": "word", "start": 0.2, "end": 0.3},
                {"text": "<", "type": "word", "start": 0.3, "end": 0.4},
                {"text": "b", "type": "word", "start": 0.4, "end": 0.5}
            ]
        });
        let segment = parse_committed_segment(&payload).expect("committed segment");
        assert_eq!(segment.text, "Use a < b and the pipe | operator");
        assert_eq!(segment.words.len(), 4);
    }

    #[test]
    fn timestamped_commit_splits_at_local_acoustic_speaker_changes() {
        let segment = parse_committed_segment(&json!({
            "message_type": "committed_transcript_with_timestamps",
            "text": "First speaker. Second speaker.",
            "language_code": "en",
            "words": [
                { "text": "First", "start": 1.0, "end": 1.4 },
                { "text": " speaker", "start": 1.4, "end": 1.9 },
                { "text": ".", "start": 1.9, "end": 1.9 },
                { "text": " Second", "start": 2.0, "end": 2.4 },
                { "text": " speaker.", "start": 2.4, "end": 2.9 }
            ]
        }))
        .expect("timestamped commit");

        let turns = split_committed_segment_by_speaker(segment, |start_ms, _| {
            Some(if start_ms < 2_000 { "A" } else { "B" }.to_string())
        });
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].segment.text, "First speaker.");
        assert_eq!(turns[0].speaker_id.as_deref(), Some("A"));
        assert_eq!(
            (turns[0].segment.start_ms, turns[0].segment.end_ms),
            (1_000, 1_900)
        );
        assert_eq!(turns[1].segment.text, "Second speaker.");
        assert_eq!(turns[1].speaker_id.as_deref(), Some("B"));
        assert_eq!(
            (turns[1].segment.start_ms, turns[1].segment.end_ms),
            (2_000, 2_900)
        );
    }

    #[test]
    fn committed_bare_event_is_retained_as_a_stop_time_fallback() {
        let mut commits = CommitAccumulator::default();
        let bare = json!({
            "message_type": "committed_transcript",
            "text": "Fallback final",
            "language_code": "bn"
        });

        assert!(commits.accept(&bare).is_empty());
        let ready = commits.finish();
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].text, "Fallback final");
        assert_eq!(ready[0].language.as_deref(), Some("bn"));
    }

    #[test]
    fn repeated_phrase_in_later_committed_pairs_is_not_deduplicated() {
        let mut commits = CommitAccumulator::default();
        let pair = |start: f64| {
            (
                json!({
                    "message_type": "committed_transcript",
                    "text": "Yes."
                }),
                json!({
                    "message_type": "committed_transcript_with_timestamps",
                    "text": "Yes.",
                    "words": [{ "text": "Yes", "start": start, "end": start + 0.3 }]
                }),
            )
        };
        let (bare_a, timed_a) = pair(1.0);
        let (bare_b, timed_b) = pair(12.0);

        assert!(commits.accept(&bare_a).is_empty());
        assert_eq!(commits.accept(&timed_a).len(), 1);
        assert!(commits.accept(&bare_b).is_empty());
        let second = commits.accept(&timed_b);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].start_ms, 12_000);
    }
}

/// Real-vendor latency probe (LUM-0191 criterion 5). Third sibling of the
/// Soniox and Speechmatics probes; the whole point is that all three are
/// measured the same way, so "this one feels laggier" becomes a number.
#[cfg(test)]
mod latency_probe {
    use std::time::{Duration, Instant};

    use futures_util::{SinkExt, StreamExt};
    use serde_json::Value;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::HeaderName;
    use tokio_tungstenite::tungstenite::Message;

    use super::{audio_chunk_msg, build_url};

    const RATE: u32 = 16_000;
    const PROBE_SECONDS: usize = 30;
    const FRAME_MS: usize = 100;

    fn fixture_pcm() -> Vec<i16> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/audio/librispeech");
        let mut pcm: Vec<i16> = Vec::new();
        for name in ["1089.wav", "1188.wav", "121.wav", "1221.wav"] {
            let mut reader = hound::WavReader::open(root.join(name)).expect("open fixture");
            pcm.extend(reader.samples::<i16>().map(|s| s.expect("pcm")));
        }
        pcm.truncate(PROBE_SECONDS * RATE as usize);
        pcm
    }

    #[tokio::test]
    #[ignore = "real ElevenLabs call — set LUMEN_ELEVENLABS_API_KEY and run with --ignored"]
    async fn elevenlabs_first_word_latency() {
        let Ok(api_key) = std::env::var("LUMEN_ELEVENLABS_API_KEY") else {
            eprintln!("skip: LUMEN_ELEVENLABS_API_KEY not set");
            return;
        };
        let mut request = build_url(None, Some("en"))
            .into_client_request()
            .expect("request");
        request.headers_mut().insert(
            HeaderName::from_static("xi-api-key"),
            api_key.parse().expect("api key header"),
        );
        let (socket, _) = tokio_tungstenite::connect_async(request)
            .await
            .expect("connect elevenlabs");
        let (mut tx, mut rx) = socket.split();

        let pcm = fixture_pcm();
        let frame = FRAME_MS * RATE as usize / 1_000;
        let started = Instant::now();
        let mut first_partial: Option<Duration> = None;
        let mut first_final: Option<Duration> = None;

        for (index, chunk) in pcm.chunks(frame).enumerate() {
            let mut bytes = Vec::with_capacity(chunk.len() * 2);
            for sample in chunk {
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            tx.send(audio_chunk_msg(&bytes)).await.expect("send audio");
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
                let kind = value
                    .get("message_type")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let has_text = value
                    .get("text")
                    .and_then(Value::as_str)
                    .is_some_and(|body| !body.trim().is_empty());
                match kind {
                    "partial_transcript" if has_text => {
                        first_partial.get_or_insert(started.elapsed());
                    }
                    "committed_transcript" | "committed_transcript_with_timestamps" if has_text => {
                        let elapsed = started.elapsed();
                        first_partial.get_or_insert(elapsed);
                        first_final.get_or_insert(elapsed);
                    }
                    // A refused key or a transcriber fault is the owner's to fix
                    // and must not read as a latency result.
                    "error" | "transcriber_error" | "invalid_api_key" => {
                        eprintln!("skip: ElevenLabs refused the session - {text}");
                        return;
                    }
                    _ => {}
                }
            }
        }

        println!(
            "[latency elevenlabs] first partial {first_partial:?} | first final {first_final:?}"
        );
        assert!(
            first_partial.is_some(),
            "ElevenLabs produced no words for {PROBE_SECONDS}s of speech"
        );
    }
}
