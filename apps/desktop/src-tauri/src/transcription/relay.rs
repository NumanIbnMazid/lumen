//! Live streaming transcription — **Lumen audio relay** client (LUM-0062).
//!
//! Vendor-AGNOSTIC. For managed `server-proxy` vendors (Soniox, and any future
//! one), the desktop never talks to the vendor or holds its key: it connects to
//! Lumen's own `/live-relay` WSS with a single-use `relayTicket`, streams the
//! same 16 kHz PCM binary frames, and receives NORMALIZED transcript frames the
//! server produced from the vendor:
//!   {"t":"partial","text",...} | {"t":"final","text","startMs","endMs",...} | {"t":"error","message"}
//! It feeds LiveTranscriptBuffer + emits transcript-segment/partial exactly like
//! the direct streamers, so the transcript UI is unchanged. One relay client
//! serves every proxied vendor — the vendor specifics live server-side.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicI64, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

use futures_util::{
    stream::{SplitSink, SplitStream},
    SinkExt, StreamExt,
};
use serde_json::Value;
use tauri::Emitter;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{client::IntoClientRequest, Message},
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

const RECONNECT_MAX_ATTEMPTS: u32 = 6;
/// A connection that survived this long proves the grant/path is healthy, so
/// the retry budget re-arms: a two-hour meeting must not exhaust six attempts
/// across independent network hiccups hours apart.
const HEALTHY_CONNECTION_SECS: u64 = 60;

/// Mints a fresh `(relay_wss_url, relay_ticket)` pair for a mid-session
/// reconnect. Relay tickets are single-use, so every reconnect attempt after
/// the first connect needs a new grant; the API treats a re-mint for the same
/// meeting as a reconnect and refreshes the live-session slot (LUM-0065).
pub type RelayGrantRefresh = Arc<dyn Fn() -> Result<(String, String), String> + Send + Sync>;

pub struct RelayStreamer {
    relay_wss_url: String,
    relay_ticket: String,
    vendor: String,
    uplink: LiveTranscriptUplinkSettings,
    refresh_grant: Option<RelayGrantRefresh>,
}

impl RelayStreamer {
    pub fn new(
        relay_wss_url: String,
        relay_ticket: String,
        vendor: String,
        uplink: LiveTranscriptUplinkSettings,
        refresh_grant: Option<RelayGrantRefresh>,
    ) -> Self {
        Self {
            relay_wss_url,
            relay_ticket,
            vendor,
            uplink,
            refresh_grant,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run(
        self,
        app: tauri::AppHandle,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        _db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
        stop_rx: mpsc::Receiver<()>,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("relay tokio rt");
        let tag = self.vendor.clone();
        if let Err(e) = rt.block_on(stream_with_reconnect(
            self,
            app.clone(),
            meeting_id,
            ring,
            native_rate,
            live_buffer,
            stop_rx,
        )) {
            log::error!("[relay:{tag}] stream failed: {e}");
            emit_nonblocking(&app, "transcription-error", e);
        }
    }
}

/// Relay tickets are single-use, so a reconnect can never reuse the original
/// ticket (the server burns its jti — retrying it 401s deterministically).
/// Historically that meant ANY mid-session drop silently ended live captions
/// for the rest of the recording (LUM-0101 live repro: vendor stall → relay
/// close → 5+ minutes of a meeting never transcribed). Now every reconnect
/// attempt mints a FRESH grant via `refresh_grant`, and the vendor's restarted
/// audio clock is re-anchored onto the meeting timeline with the audio
/// position already uplinked (`sent_ms`).
async fn stream_with_reconnect(
    streamer: RelayStreamer,
    app: tauri::AppHandle,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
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

    let vendor = streamer.vendor.clone();
    let mut relay_wss_url = streamer.relay_wss_url.clone();
    let mut relay_ticket = streamer.relay_ticket.clone();
    // Meeting-relative audio position already uplinked, in ms. A reconnected
    // vendor session restarts its clock at zero; adding this base keeps every
    // frame on the meeting timeline (otherwise post-reconnect finals would
    // land at the START of the transcript and be mis-attributed wholesale).
    let sent_ms = Arc::new(AtomicI64::new(0));

    let mut reconnect_attempt = 0u32;
    let mut ticket_used = false;
    let result = loop {
        if *stop_signal.borrow() {
            break Ok(());
        }
        if ticket_used {
            // The original ticket is burned — mint a fresh grant or stop.
            let Some(refresh) = streamer.refresh_grant.clone() else {
                break Err("relay ticket already used and no grant refresh available".to_string());
            };
            match tokio::task::spawn_blocking(move || refresh()).await {
                Ok(Ok((url, ticket))) => {
                    log::info!("[relay:{vendor}] minted fresh relay grant for reconnect");
                    relay_wss_url = url;
                    relay_ticket = ticket;
                }
                Ok(Err(e)) => {
                    if *stop_signal.borrow() {
                        break Ok(());
                    }
                    if reconnect_attempt >= RECONNECT_MAX_ATTEMPTS {
                        break Err(format!("relay grant refresh failed: {e}"));
                    }
                    reconnect_attempt += 1;
                    log::warn!(
                        "[relay:{vendor}] grant refresh failed (attempt {reconnect_attempt}): {e}"
                    );
                    let backoff = reconnect_backoff_ms(reconnect_attempt);
                    let sleep = tokio::time::sleep(Duration::from_millis(backoff));
                    tokio::pin!(sleep);
                    tokio::select! {
                        _ = &mut sleep => {}
                        changed = stop_signal.changed() => {
                            if changed.is_err() || *stop_signal.borrow() { break Ok(()); }
                        }
                    }
                    continue;
                }
                Err(e) => break Err(format!("relay grant refresh join: {e}")),
            }
        }
        ticket_used = true;
        let connect_started = std::time::Instant::now();
        match stream_once(
            &relay_wss_url,
            &relay_ticket,
            streamer.uplink,
            Arc::clone(&sent_ms),
            app.clone(),
            meeting_id.clone(),
            ring.clone(),
            native_rate,
            live_buffer.clone(),
            &mut stop_signal,
        )
        .await
        {
            Ok(StreamExit::Stopped) => break Ok(()),
            Ok(StreamExit::ConnectedThenClosed) => {
                if *stop_signal.borrow() {
                    break Ok(());
                }
                // The server closed mid-session (vendor upstream died). This
                // used to silently END live captions; now it reconnects.
                log::warn!(
                    "[relay:{vendor}] server closed mid-session; reconnecting with a fresh grant"
                );
            }
            Err(err) => {
                if *stop_signal.borrow() {
                    break Ok(());
                }
                // An auth error is fatal only when no refresh is possible —
                // with a refresh hook it just means "mint a new ticket".
                if is_auth_error(&err) && streamer.refresh_grant.is_none() {
                    break Err(err);
                }
                log::warn!("[relay:{vendor}] stream dropped: {err}");
            }
        }
        if connect_started.elapsed() >= Duration::from_secs(HEALTHY_CONNECTION_SECS) {
            reconnect_attempt = 0;
        }
        if reconnect_attempt >= RECONNECT_MAX_ATTEMPTS {
            break Err("relay reconnect exhausted".to_string());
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
    ConnectedThenClosed,
}

#[allow(clippy::too_many_arguments)]
async fn stream_once(
    relay_wss_url: &str,
    relay_ticket: &str,
    uplink: LiveTranscriptUplinkSettings,
    sent_ms: Arc<AtomicI64>,
    app: tauri::AppHandle,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<StreamExit, String> {
    let sep = if relay_wss_url.contains('?') {
        '&'
    } else {
        '?'
    };
    let url = format!("{relay_wss_url}{sep}ticket={relay_ticket}");
    let request = url
        .into_client_request()
        .map_err(|e| format!("relay url: {e}"))?;
    let (ws, _resp) = connect_async_with_config(request, None, true)
        .await
        .map_err(|e| format!("relay connect: {e}"))?;
    let (ws_tx, ws_rx) = ws.split();

    // The vendor session behind THIS connection starts its audio clock at 0;
    // everything already uplinked before it anchors its frames on the meeting
    // timeline. Zero for the first connection (original behavior).
    let base_ms = sent_ms.load(Ordering::Relaxed);
    if base_ms > 0 {
        log::info!("[relay] reconnected vendor session re-anchored at +{base_ms}ms");
    }

    let mut recv = tokio::spawn(receive_loop(
        ws_rx,
        app.clone(),
        meeting_id.clone(),
        live_buffer.clone(),
        base_ms,
        stop_signal.clone(),
    ));
    let send = send_audio_loop(
        ws_tx,
        ring,
        native_rate,
        uplink,
        Arc::clone(&sent_ms),
        stop_signal.clone(),
    );
    tokio::pin!(send);

    tokio::select! {
        _ = &mut send => {
            // The zero-length PCM frame asks the API relay to drain its bounded
            // upstream queue and wait for Soniox `finished`. A 1.5s cutoff lost
            // valid tail finals whenever the vendor was a few seconds behind.
            let _ = tokio::time::timeout(Duration::from_millis(8_000), &mut recv).await;
            if *stop_signal.borrow() { Ok(StreamExit::Stopped) } else { Ok(StreamExit::ConnectedThenClosed) }
        }
        recv_res = &mut recv => {
            match recv_res {
                Ok(Ok(())) if *stop_signal.borrow() => Ok(StreamExit::Stopped),
                Ok(Ok(())) => Ok(StreamExit::ConnectedThenClosed),
                Ok(Err(e)) => Err(e),
                Err(e) => Err(format!("relay recv join: {e}")),
            }
        }
    }
}

/// Same notify-driven ring drain as the direct streamers; frames go to the relay
/// as raw 16 kHz PCM binary (the relay forwards them to the vendor).
async fn send_audio_loop(
    mut ws_tx: WsSink,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    uplink: LiveTranscriptUplinkSettings,
    sent_ms: Arc<AtomicI64>,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    let frame_samples = (FRAME_MS as f64 / 1000.0 * native_rate as f64) as usize;
    let max_ring_frames = seconds_to_frames(uplink.max_ring_seconds);
    let skip_threshold_frames = seconds_to_frames(uplink.skip_after_seconds);
    let skip_keep_frames = duration_ms_to_frames(uplink.skip_keep_ms as f64);
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);
    let mut last_trim_log = std::time::Instant::now() - Duration::from_secs(60);

    loop {
        if *stop_signal.borrow() {
            let _ = ws_tx.send(Message::Binary(Vec::new())).await;
            let _ = ws_tx.flush().await;
            return Ok(());
        }
        if frame_samples > 0 {
            let max_ring_samples = frame_samples.saturating_mul(max_ring_frames);
            let trimmed = ring.trim_to_max_samples(max_ring_samples);
            if trimmed > 0 {
                // Dropped audio still advanced the meeting clock: count it so a
                // reconnected vendor session re-anchors at the right position.
                sent_ms.fetch_add(
                    (trimmed as f64 * 1000.0 / native_rate as f64).round() as i64,
                    Ordering::Relaxed,
                );
                if last_trim_log.elapsed() >= Duration::from_secs(1) {
                    // Dropped audio is unrecoverable (the vendor clocks by audio
                    // position) — losing it silently hid real uplink stalls.
                    log::warn!(
                        "[relay] uplink ring dropped {:.2}s of audio (cap {:.1}s) — uplink cannot keep up",
                        trimmed as f64 / native_rate as f64,
                        uplink.max_ring_seconds
                    );
                    last_trim_log = std::time::Instant::now();
                }
            }
            let mut backlog_frames = ring.len() / frame_samples;
            if uplink.skip_to_live_enabled && backlog_frames >= skip_threshold_frames {
                let keep_samples = frame_samples.saturating_mul(skip_keep_frames);
                let skipped = ring.skip_to_live(keep_samples);
                if skipped > 0 {
                    sent_ms.fetch_add(
                        (skipped as f64 * 1000.0 / native_rate as f64).round() as i64,
                        Ordering::Relaxed,
                    );
                    log::warn!(
                        "[relay] skip-to-live: dropped {:.2}s backlog",
                        skipped as f64 / native_rate as f64
                    );
                }
                backlog_frames = ring.len() / frame_samples;
            }
            for _ in 0..backlog_frames {
                let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                    break;
                };
                let frame_ms = (samples.len() as f64 * 1000.0 / native_rate as f64).round() as i64;
                ws_tx
                    .send(Message::Binary(pcm16le_bytes(&samples, native_rate)))
                    .await
                    .map_err(|e| e.to_string())?;
                sent_ms.fetch_add(frame_ms, Ordering::Relaxed);
            }
        }
        let sleep = tokio::time::sleep(safety_wake);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    let _ = ws_tx.send(Message::Binary(Vec::new())).await;
                    let _ = ws_tx.flush().await;
                    return Ok(());
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

async fn receive_loop(
    mut ws_rx: WsSource,
    app: tauri::AppHandle,
    meeting_id: String,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    base_ms: i64,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    loop {
        let msg = tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() { return Ok(()); }
                continue;
            }
            m = ws_rx.next() => m,
        };
        let Some(msg) = msg else { return Ok(()) };
        let msg = msg.map_err(|e| format!("relay recv: {e}"))?;
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => return Ok(()),
            _ => continue,
        };
        let v: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => continue,
        };
        match v.get("t").and_then(|t| t.as_str()).unwrap_or("") {
            "partial" => emit_partial(&app, &meeting_id, live_buffer.as_ref(), &v, base_ms),
            "final" => commit_final(&app, &meeting_id, live_buffer.as_ref(), &v, base_ms),
            "error" => {
                let m = v
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("relay error");
                return Err(format!("relay: {m}"));
            }
            _ => {}
        }
    }
}

fn emit_partial(
    app: &tauri::AppHandle,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    v: &Value,
    base_ms: i64,
) {
    let txt = v.get("text").and_then(|t| t.as_str()).unwrap_or("").trim();
    if txt.is_empty() {
        return;
    }
    let start_ms = v.get("startMs").and_then(|m| m.as_i64()).unwrap_or(0) + base_ms;
    let end_ms = v
        .get("endMs")
        .and_then(|m| m.as_i64())
        .map(|e| e + base_ms)
        .unwrap_or(start_ms);
    let vendor_speaker = v.get("speaker").and_then(|s| s.as_str());
    let speaker_id = live_buffer.and_then(|buf| {
        if buf.local_first() {
            buf.local_speaker_at(start_ms, end_ms)
        } else {
            vendor_speaker.and_then(|label| buf.observe_partial_label(label).map(|r| r.cluster_id))
        }
    });
    let _ = app.emit(
        "transcript-partial",
        PartialEvent {
            meeting_id: meeting_id.to_string(),
            start_ms,
            end_ms,
            text: txt.to_string(),
            language: v
                .get("language")
                .and_then(|l| l.as_str())
                .unwrap_or("en")
                .to_string(),
            speaker_id,
            server_emitted_at_ms: wall_clock_ms(),
        },
    );
}

fn commit_final(
    app: &tauri::AppHandle,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    v: &Value,
    base_ms: i64,
) {
    let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("").trim();
    if text.is_empty() {
        return;
    }
    let start_ms = v.get("startMs").and_then(|m| m.as_i64()).unwrap_or(0) + base_ms;
    let end_ms = v
        .get("endMs")
        .and_then(|m| m.as_i64())
        .map(|e| e + base_ms)
        .unwrap_or(start_ms);
    let language = v
        .get("language")
        .and_then(|l| l.as_str())
        .map(str::to_string);
    let speaker = v.get("speaker").and_then(|s| s.as_str());

    if let Some(progress) = v.get("progress") {
        let relay_audio_ms = progress
            .get("relayAudioReceivedMs")
            .and_then(|n| n.as_i64())
            .unwrap_or(0);
        let upstream_audio_ms = progress
            .get("upstreamAudioSentMs")
            .and_then(|n| n.as_i64())
            .unwrap_or(relay_audio_ms);
        let upstream_queue_ms = progress
            .get("upstreamQueueMs")
            .and_then(|n| n.as_i64())
            .unwrap_or(0);
        let dropped_audio_ms = progress
            .get("droppedAudioMs")
            .and_then(|n| n.as_i64())
            .unwrap_or(0);
        let final_audio_ms = progress
            .get("finalAudioProcMs")
            .and_then(|n| n.as_i64())
            .unwrap_or(0);
        let total_audio_ms = progress
            .get("totalAudioProcMs")
            .and_then(|n| n.as_i64())
            .unwrap_or(0);
        let ingress_lag_ms = relay_audio_ms.saturating_sub(upstream_audio_ms);
        let processing_lag_ms = upstream_audio_ms.saturating_sub(total_audio_ms);
        let finalization_lag_ms = total_audio_ms.saturating_sub(final_audio_ms);
        if ingress_lag_ms >= 500
            || processing_lag_ms >= 2_000
            || finalization_lag_ms >= 2_000
            || dropped_audio_ms > 0
        {
            log::warn!(
                "[relay-progress] queue {:.1}s · vendor {:.1}s · finality {:.1}s · dropped {:.1}s (relay {}ms, sent {}ms, total {}ms, final {}ms, buffered {}ms)",
                ingress_lag_ms as f64 / 1_000.0,
                processing_lag_ms as f64 / 1_000.0,
                finalization_lag_ms as f64 / 1_000.0,
                dropped_audio_ms as f64 / 1_000.0,
                relay_audio_ms,
                upstream_audio_ms,
                total_audio_ms,
                final_audio_ms,
                upstream_queue_ms
            );
        }
    }

    let Some(buf) = live_buffer else {
        return;
    };
    let (row, is_new) = buf.push_final_segment(
        start_ms,
        end_ms,
        text.to_string(),
        language.clone(),
        None,
        speaker,
    );
    if is_new {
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
            text: text.to_string(),
            language: language.unwrap_or_else(|| "en".to_string()),
            speaker_id: row.speaker_id,
            server_emitted_at_ms: wall_clock_ms(),
        },
    );
}
