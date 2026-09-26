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
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

use futures_util::{
    stream::{SplitSink, SplitStream},
    SinkExt, StreamExt,
};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig, Message},
    MaybeTlsStream, WebSocketStream,
};

use super::live_common::{
    acknowledge_pending_audio, duration_ms_to_frames, emit_nonblocking, emit_ordered_lossless,
    emit_ordered_partial, is_auth_error, new_pending_audio, note_pending_audio,
    parse_bounded_provider_json, pcm16le_bytes, reconnect_backoff_ms,
    record_cancelled_pending_audio, report_hard_limit_drops, report_terminal_audio_loss,
    samples_to_ms, seconds_to_frames, should_shed_uplink, uplink_ring_cap_seconds,
    uplink_ring_ceiling_seconds, wall_clock_ms, BacklogWarningGate, PartialEvent, SegmentEvent,
    UplinkDrainMeter, FRAME_MS, SAFETY_WAKE_MS, UPLINK_SHED_KEEP_FRACTION,
};
use crate::{
    audio::AudioRingBuffer,
    db::DbHandle,
    ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::{
        BoundaryStability, LiveTranscriptBuffer, ProviderSpeakerSpan, TurnEvidence, VendorEpoch,
    },
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

const RECONNECT_MAX_ATTEMPTS: u32 = 6;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const UPLINK_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
/// The relay socket being open only means Lumen's API accepted the ticket; the
/// Soniox configuration still has to complete. Keep enough capture history for
/// that normal upstream handshake, then release it with the paced sender below.
/// The user-facing uplink cap remains configurable; this is a transport safety
/// floor that eliminates the measured 0.6–0.8 s cold-start loss.
const RELAY_READY_MIN_RING_SECONDS: f64 = 4.0;
const RELAY_READY_TIMEOUT: Duration = Duration::from_secs(12);
/// 20 ms PCM frames at 1.2× drain a bounded startup buffer without the relay
/// receiving the multi-second burst that Soniox rejects or turns into stale
/// captions. At normal live cadence (one frame every 20 ms) this adds no delay.
const RELAY_RECOVERY_SPEED: f64 = 1.2;
const RELAY_COMPLETION_TIMEOUT: Duration = Duration::from_secs(16);

fn relay_recovery_speed(vendor: &str) -> f64 {
    if vendor == "meta" {
        1.0
    } else {
        RELAY_RECOVERY_SPEED
    }
}
/// Coalesce the wire into ~100 ms batches, matching Soniox's own first-party
/// examples and the direct adapter. One 20 ms frame per `Sink::send` meant one
/// flush — and therefore one socket write — every 20 ms, which is five times
/// the syscall and TLS-record overhead for the same audio.
const RELAY_WIRE_BATCH_MS: u64 = 100;
/// Bound on how much pacing credit the sender may accumulate. The pacer must be
/// allowed to catch up after an event-loop stall, or its effective throughput
/// collapses to "20 ms of audio per iteration of wall time"; but it must not be
/// allowed to bank minutes of credit and then burst, which Soniox rejects.
const RELAY_MAX_CATCHUP: Duration = Duration::from_secs(2);
/// Emit the uplink throughput reading at most this often.
const DRAIN_REPORT_INTERVAL: Duration = Duration::from_secs(10);
const STARVED_DRAIN_RATE: f64 = 0.95;

fn relay_recovery_ring_frames(uplink: LiveTranscriptUplinkSettings) -> usize {
    seconds_to_frames(uplink.max_ring_seconds.max(RELAY_READY_MIN_RING_SECONDS))
}

/// Advance a deadline-anchored pacer by `frames` sent, preserving accumulated
/// credit instead of resetting to now.
///
/// This is the LUM-0090 uplink-starvation defect. The old line was
/// `next_send_at = max(next_send_at + frame_interval, now)`, which discards all
/// credit whenever an iteration overruns its slot — and an iteration that does
/// a TLS flush and awaits a tokio wake routinely overruns a 16.7 ms slot. The
/// sender then delivers exactly one 20 ms frame per iteration of *wall* time,
/// so a 100 ms iteration yields 0.2× realtime and the ring grows forever. The
/// identical bug was found and fixed server-side on 2026-07-14 ("reset its
/// schedule from wall time after every send"); this client copy was missed.
///
/// Re-anchoring is still needed after a genuinely long stall (app suspend), or
/// the pacer would bank unbounded credit and burst. `RELAY_MAX_CATCHUP` bounds
/// that window.
fn advance_pacer(
    next_send_at: tokio::time::Instant,
    now: tokio::time::Instant,
    frame_interval: Duration,
    frames: u32,
) -> tokio::time::Instant {
    let advanced = next_send_at + frame_interval.saturating_mul(frames.max(1));
    let floor = now.checked_sub(RELAY_MAX_CATCHUP).unwrap_or(now);
    if advanced < floor {
        floor
    } else {
        advanced
    }
}

pub struct RelayStreamer {
    relay_wss_url: String,
    relay_ticket: String,
    vendor: String,
    uplink: LiveTranscriptUplinkSettings,
}

impl RelayStreamer {
    pub fn new(
        relay_wss_url: String,
        relay_ticket: String,
        vendor: String,
        uplink: LiveTranscriptUplinkSettings,
    ) -> Self {
        Self {
            relay_wss_url,
            relay_ticket,
            vendor,
            uplink,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run<R: tauri::Runtime>(
        self,
        app: tauri::AppHandle<R>,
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

/// A relay ticket is single-use: if the socket drops we must NOT reconnect with
/// the same ticket (the server burns its jti). Only reconnect on a pre-connect
/// transient; once connected, a drop ends the session.
async fn stream_with_reconnect<R: tauri::Runtime>(
    streamer: RelayStreamer,
    app: tauri::AppHandle<R>,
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

    let mut reconnect_attempt = 0u32;
    let result = loop {
        if *stop_signal.borrow() {
            break Ok(());
        }
        match stream_once(
            &streamer,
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
            Ok(StreamExit::ConnectedThenClosed) => break Ok(()),
            Ok(StreamExit::ConnectedError(err)) => break Err(err),
            Err(err) => {
                if *stop_signal.borrow() {
                    break Ok(());
                }
                // Auth errors mean the ticket was rejected — never retry (it is
                // single-use and short-lived; a fresh session mints a new one).
                if is_auth_error(&err) {
                    break Err(err);
                }
                log::warn!("[relay] connect dropped pre-stream: {err}");
            }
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

    report_terminal_audio_loss(
        &ring,
        live_buffer.as_ref(),
        native_rate,
        "relay_uplink_hard_limit_terminal",
        "relay_terminal_undelivered_audio",
    );
    stop_thread_exit.store(true, Ordering::Relaxed);
    let _ = stop_thread.join();
    result
}

enum StreamExit {
    Stopped,
    ConnectedThenClosed,
    ConnectedError(String),
}

async fn stream_once<R: tauri::Runtime>(
    streamer: &RelayStreamer,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<StreamExit, String> {
    let sep = if streamer.relay_wss_url.contains('?') {
        '&'
    } else {
        '?'
    };
    let url = format!(
        "{}{}ticket={}",
        streamer.relay_wss_url, sep, streamer.relay_ticket
    );
    let request = url
        .into_client_request()
        .map_err(|e| format!("relay url: {e}"))?;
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
                .map_err(|_| format!("relay connect timed out after {CONNECT_TIMEOUT:?}"))?
                .map_err(|e| format!("relay connect: {e}"))?
        }
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::ConnectedThenClosed);
        }
    };
    let (ws_tx, ws_rx) = ws.split();
    let pending_audio = new_pending_audio();
    let vendor_epoch = live_buffer
        .as_ref()
        .map(|buffer| buffer.begin_vendor_epoch(&streamer.vendor));

    let (relay_ready_tx, relay_ready_rx) = tokio::sync::watch::channel(false);
    let mut recv = tokio::spawn(receive_loop(
        ws_rx,
        app.clone(),
        meeting_id.clone(),
        live_buffer.clone(),
        vendor_epoch.clone(),
        relay_ready_tx,
    ));
    let send = send_audio_loop(
        ws_tx,
        ring,
        native_rate,
        RelaySendContext {
            uplink: streamer.uplink,
            live_buffer: live_buffer.clone(),
            relay_ready: relay_ready_rx,
            stop_signal: stop_signal.clone(),
            pending_audio: Arc::clone(&pending_audio),
            recovery_speed: relay_recovery_speed(&streamer.vendor),
        },
    );
    tokio::pin!(send);

    let result = tokio::select! {
        send_result = &mut send => {
            // The zero-length PCM frame asks the API relay to drain its bounded
            // upstream queue and wait for Soniox `finished`. A 1.5s cutoff lost
            // valid tail finals whenever the vendor was a few seconds behind.
            if matches!(send_result, Ok(true))
                && *stop_signal.borrow()
                && tokio::time::timeout(RELAY_COMPLETION_TIMEOUT, &mut recv)
                    .await
                    .is_err()
            {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("relay_completion_timeout");
                }
            }
            if !recv.is_finished() {
                recv.abort();
            }
            match send_result {
                Ok(_) if *stop_signal.borrow() => Ok(StreamExit::Stopped),
                Ok(_) => Ok(StreamExit::ConnectedThenClosed),
                Err(error) => {
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.mark_stream_incomplete("relay_uplink_write_failed");
                    }
                    Ok(StreamExit::ConnectedError(error))
                }
            }
        }
        recv_res = &mut recv => {
            record_cancelled_pending_audio(
                &pending_audio,
                live_buffer.as_ref(),
                native_rate,
                "relay_receive_cancelled_pending_audio",
            );
            match recv_res {
                Ok(Ok(())) if *stop_signal.borrow() => Ok(StreamExit::Stopped),
                Ok(Ok(())) => Ok(StreamExit::ConnectedThenClosed),
                Ok(Err(e)) => Ok(StreamExit::ConnectedError(e)),
                Err(e) => Ok(StreamExit::ConnectedError(format!("relay recv join: {e}"))),
            }
        }
    };
    if let (Some(buffer), Some(epoch)) = (live_buffer.as_ref(), vendor_epoch.as_ref()) {
        buffer.close_epoch_turns(epoch, "relay_socket_terminal");
        buffer.retire_soniox_boundary_epoch(epoch);
    }
    result
}

/// Same notify-driven ring drain as the direct streamers; frames go to the relay
/// as raw 16 kHz PCM binary (the relay forwards them to the vendor).
struct RelaySendContext {
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    relay_ready: tokio::sync::watch::Receiver<bool>,
    stop_signal: tokio::sync::watch::Receiver<bool>,
    pending_audio: Arc<std::sync::atomic::AtomicUsize>,
    recovery_speed: f64,
}

async fn send_audio_loop(
    mut ws_tx: WsSink,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    context: RelaySendContext,
) -> Result<bool, String> {
    let RelaySendContext {
        uplink,
        live_buffer,
        mut relay_ready,
        mut stop_signal,
        pending_audio,
        recovery_speed,
    } = context;
    let frame_samples = (FRAME_MS as f64 / 1000.0 * native_rate as f64) as usize;
    let max_ring_frames = relay_recovery_ring_frames(uplink);
    let skip_threshold_frames = seconds_to_frames(uplink.skip_after_seconds);
    let skip_keep_frames = duration_ms_to_frames(uplink.skip_keep_ms as f64);
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);
    let frame_interval =
        Duration::from_secs_f64((FRAME_MS as f64 / 1_000.0) / recovery_speed.max(1.0));
    let ready_deadline = tokio::time::Instant::now() + RELAY_READY_TIMEOUT;
    let mut stopping = *stop_signal.borrow();
    let mut backlog_warning_gate = BacklogWarningGate::default();

    // A relay WebSocket is accepted before its vendor upstream is ready. Sending
    // PCM during that gap was the direct cause of the reproducible Soniox startup
    // drop: the API's bounded connecting queue discarded the first 0.6–0.8 s.
    // Retain audio locally until the explicit config-flushed `ready` frame.
    // Do not trim it unless the user explicitly enabled skip-to-live: a slow
    // upstream must make latency visible, not silently erase the meeting.
    while !*relay_ready.borrow() {
        report_hard_limit_drops(
            &ring,
            live_buffer.as_ref(),
            native_rate,
            "relay_uplink_hard_limit",
        );
        if stopping || *stop_signal.borrow() {
            let abandoned = ring.drain_all().len();
            if abandoned > 0 {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.record_dropped_audio(
                        samples_to_ms(abandoned, native_rate),
                        "relay_stop_before_ready_dropped_audio",
                    );
                }
            }
            return Ok(false);
        }
        if uplink.skip_to_live_enabled {
            let cap = frame_samples.saturating_mul(max_ring_frames);
            if ring.len() > cap {
                let keep = frame_samples.saturating_mul(skip_keep_frames);
                let skipped = ring.skip_to_live(keep);
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.record_dropped_audio(
                        skipped.saturating_mul(1_000) as i64 / native_rate.max(1) as i64,
                        "relay_client_dropped_audio",
                    );
                }
            }
        }
        if tokio::time::Instant::now() >= ready_deadline {
            if let Some(buffer) = live_buffer.as_ref() {
                buffer.mark_stream_incomplete("relay_readiness_timeout");
            }
            return Err("relay upstream readiness timed out".to_string());
        }
        let wake = tokio::time::sleep_until(std::cmp::min(
            ready_deadline,
            tokio::time::Instant::now() + safety_wake,
        ));
        tokio::pin!(wake);
        tokio::select! {
            changed = relay_ready.changed() => {
                if changed.is_err() {
                    return Err("relay readiness channel closed".to_string());
                }
            }
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    stopping = true;
                }
            }
            _ = &mut wake => {}
        }
    }

    let mut next_send_at = tokio::time::Instant::now();
    let mut meter = UplinkDrainMeter::new();
    // Unconditional transport bound (decision 0001), independent of the
    // skip-to-live setting. `max_ring_frames` remains the *readiness* buffer.
    let cap_samples =
        ((uplink_ring_cap_seconds(uplink.max_ring_seconds)) * native_rate as f64).round() as usize;
    let ceiling_samples = ((uplink_ring_ceiling_seconds(uplink.max_ring_seconds))
        * native_rate as f64)
        .round() as usize;
    let cap_keep_samples = (cap_samples as f64 * UPLINK_SHED_KEEP_FRACTION).round() as usize;
    let wire_batch_frames = (RELAY_WIRE_BATCH_MS / FRAME_MS).max(1) as usize;

    loop {
        report_hard_limit_drops(
            &ring,
            live_buffer.as_ref(),
            native_rate,
            "relay_uplink_hard_limit",
        );
        if *stop_signal.borrow() {
            stopping = true;
        }
        if stopping && ring.len() < frame_samples {
            tokio::time::timeout(
                UPLINK_WRITE_TIMEOUT,
                ws_tx.send(Message::Binary(Vec::new())),
            )
            .await
            .map_err(|_| "relay stop-frame write timed out".to_string())?
            .map_err(|e| e.to_string())?;
            tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.flush())
                .await
                .map_err(|_| "relay stop flush timed out".to_string())?
                .map_err(|e| e.to_string())?;
            return Ok(true);
        }
        if frame_samples > 0 {
            let max_ring_samples = frame_samples.saturating_mul(max_ring_frames);
            // One read of the ring's synchronous mutex per iteration, refreshed
            // only where this loop itself changed the ring. Every use below is
            // an advisory threshold, and the producer only ever grows the ring,
            // so a cached value is stale-low: we send one frame fewer and catch
            // up next iteration. The authoritative stop-tail check above still
            // reads the ring directly, because there a stale-low answer could
            // end the stream while a final frame was arriving (LUM-0239).
            let mut ring_samples = ring.len();
            let mut backlog_frames = ring_samples / frame_samples;
            if !stopping
                && uplink.skip_to_live_enabled
                && backlog_frames >= skip_threshold_frames.min(max_ring_frames)
            {
                let keep_samples = frame_samples.saturating_mul(skip_keep_frames);
                let skipped = ring.skip_to_live(keep_samples);
                if skipped > 0 {
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.record_dropped_audio(
                            samples_to_ms(skipped, native_rate),
                            "relay_client_dropped_audio",
                        );
                    }
                    log::warn!(
                        "[relay] explicit skip-to-live: dropped {:.2}s backlog",
                        skipped as f64 / native_rate as f64
                    );
                }
                ring_samples = ring.len();
                backlog_frames = ring_samples / frame_samples;
            }
            // Bound the ring even with skip-to-live off. Strict losslessness on
            // this path ends in a stop-time barrier that expires before the
            // backlog drains, i.e. total loss rather than partial loss.
            if !stopping
                && should_shed_uplink(
                    ring_samples,
                    cap_samples,
                    ceiling_samples,
                    native_rate,
                    meter.recent_rate(),
                )
            {
                let skipped = ring.skip_to_live(cap_keep_samples.min(cap_samples));
                if skipped > 0 {
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.record_dropped_audio(
                            samples_to_ms(skipped, native_rate),
                            "relay_uplink_ring_overflow",
                        );
                    }
                    if backlog_warning_gate.should_warn(tokio::time::Instant::now()) {
                        log::warn!(
                            "[relay] uplink ring over cap: shed {:.2}s of captured audio to keep \
                             captions live (decision 0001; recorded as dropped_audio_ms)",
                            skipped as f64 / native_rate as f64
                        );
                    }
                }
                ring_samples = ring.len();
                backlog_frames = ring_samples / frame_samples;
            } else if ring_samples <= max_ring_samples {
                backlog_warning_gate.mark_recovered();
            } else if !stopping
                && !uplink.skip_to_live_enabled
                && backlog_warning_gate.should_warn(tokio::time::Instant::now())
            {
                log::warn!(
                    "[relay] uplink backlog: {:.2}s retained (cap {:.2}s)",
                    ring_samples as f64 / native_rate as f64,
                    cap_samples as f64 / native_rate as f64,
                );
            }
            if let Some(buffer) = live_buffer.as_ref() {
                buffer.record_uplink_backlog_ms(samples_to_ms(ring_samples, native_rate));
            }
            if backlog_frames > 0 {
                let now = tokio::time::Instant::now();
                if next_send_at > now {
                    let wait = tokio::time::sleep_until(next_send_at);
                    tokio::pin!(wait);
                    tokio::select! {
                        changed = stop_signal.changed() => {
                            if changed.is_err() || *stop_signal.borrow() {
                                stopping = true;
                            }
                            continue;
                        }
                        _ = &mut wait => {}
                    }
                }
                // Coalesce into one ~100 ms wire batch: one flush per batch
                // instead of one per 20 ms frame.
                let batch = backlog_frames.min(wire_batch_frames);
                let mut sent_frames = 0u32;
                let mut wire_bytes = 0usize;
                let mut drained_samples = 0usize;
                let started = tokio::time::Instant::now();
                for _ in 0..batch {
                    let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                        break;
                    };
                    note_pending_audio(&pending_audio, samples.len());
                    let payload = pcm16le_bytes(&samples, native_rate);
                    wire_bytes += payload.len();
                    drained_samples = drained_samples.saturating_add(samples.len());
                    if let Err(error) = tokio::time::timeout(
                        UPLINK_WRITE_TIMEOUT,
                        ws_tx.feed(Message::Binary(payload)),
                    )
                    .await
                    .map_err(|_| "relay uplink write timed out".to_string())
                    .and_then(|result| result.map_err(|e| e.to_string()))
                    {
                        record_cancelled_pending_audio(
                            &pending_audio,
                            live_buffer.as_ref(),
                            native_rate,
                            "relay_uplink_write_dropped_audio",
                        );
                        return Err(error);
                    }
                    sent_frames += 1;
                }
                if sent_frames == 0 {
                    continue;
                }
                meter.record_feed(
                    wire_bytes,
                    FRAME_MS.saturating_mul(u64::from(sent_frames)),
                    Duration::ZERO,
                );
                if let Err(error) = tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.flush())
                    .await
                    .map_err(|_| "relay uplink flush timed out".to_string())
                    .and_then(|result| result.map_err(|e| e.to_string()))
                {
                    record_cancelled_pending_audio(
                        &pending_audio,
                        live_buffer.as_ref(),
                        native_rate,
                        "relay_uplink_flush_dropped_audio",
                    );
                    return Err(error);
                }
                acknowledge_pending_audio(&pending_audio, drained_samples);
                // Wire clock advances only here — after the socket accepted it.
                meter.record_flush(started.elapsed());
                next_send_at = advance_pacer(
                    next_send_at,
                    tokio::time::Instant::now(),
                    frame_interval,
                    sent_frames,
                );
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.record_uplink_send_blocked_ms(meter.blocked_ms());
                    // LUM-0166: the relay path had a meter but never persisted
                    // its wire clock, so `sent_audio_ms − uplink_wire_audio_ms`
                    // — the pair that separates "never read from the ring" from
                    // "read but not transmitted" — was blank for every managed
                    // session. Soniox-direct has had it since LUM-0090 B3; this
                    // is the same two lines on the path most users are on.
                    buffer.record_uplink_wire(
                        meter.audio_ms_sent() as i64,
                        meter.bytes_written() as i64,
                    );
                    buffer.record_uplink_backlog_ms(samples_to_ms(ring.len(), native_rate));
                }
                if let Some(reading) = meter.poll_report(DRAIN_REPORT_INTERVAL) {
                    let backlog_s = ring.len() as f64 / native_rate.max(1) as f64;
                    if reading.interval_rate < STARVED_DRAIN_RATE || backlog_s >= 1.0 {
                        log::warn!(
                            "[relay] uplink drain {:.2}x realtime (session {:.2}x, {:.0}% of wall \
                             time blocked on the socket); backlog {backlog_s:.2}s",
                            reading.interval_rate,
                            reading.session_rate,
                            reading.blocked_fraction * 100.0,
                        );
                    }
                }
                continue;
            }
        }
        let sleep = tokio::time::sleep(safety_wake);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    stopping = true;
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

async fn receive_loop<R: tauri::Runtime>(
    mut ws_rx: WsSource,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<VendorEpoch>,
    relay_ready: tokio::sync::watch::Sender<bool>,
) -> Result<(), String> {
    loop {
        // Stop must NOT terminate this loop: after the sender emits the zero-
        // length close frame, Soniox may still return final tokens for several
        // seconds. `stream_once` owns the bounded post-stop wait.
        let msg = ws_rx.next().await;
        let Some(msg) = msg else {
            if let Some(buffer) = live_buffer.as_ref() {
                buffer.mark_stream_incomplete("relay_closed_without_completion");
            }
            return Ok(());
        };
        let msg = match msg {
            Ok(message) => message,
            Err(error) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("relay_receive_error");
                }
                return Err(format!("relay recv: {error}"));
            }
        };
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("relay_closed_without_completion");
                }
                return Ok(());
            }
            _ => continue,
        };
        let v: Value = match parse_bounded_provider_json(&text) {
            Ok(v) => v,
            Err(_) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete("relay_provider_event_rejected");
                }
                continue;
            }
        };
        match v.get("t").and_then(|t| t.as_str()).unwrap_or("") {
            "ready" => {
                let _ =
                    activate_ready_boundary_epoch(live_buffer.as_deref(), vendor_epoch.as_ref());
                let _ = relay_ready.send(true);
            }
            "speaker_boundary" => {
                handle_speaker_boundary(live_buffer.as_deref(), vendor_epoch.as_ref(), &v)
            }
            "speaker_revision" => {
                if let (Some(buffer), Some(epoch), Some(source)) = (
                    live_buffer.as_ref(),
                    vendor_epoch.as_ref(),
                    v.get("sourceTurnId").and_then(Value::as_str),
                ) {
                    if let Some(spans) = provider_speaker_spans(epoch, v.get("segments")) {
                        if buffer.apply_provider_speaker_revision(epoch, source, spans) > 0 {
                            for event in ["speaker-updated", "speaker-heal"] {
                                let _ = emit_ordered_lossless(
                                    &app,
                                    Some(buffer.as_ref()),
                                    event,
                                    meeting_id.clone(),
                                );
                            }
                        }
                    }
                }
            }
            "partial" => emit_partial(
                &app,
                &meeting_id,
                live_buffer.as_ref(),
                vendor_epoch.as_ref(),
                &v,
            ),
            "final" => {
                let boundary_cut_ms = v
                    .get("endMs")
                    .and_then(Value::as_i64)
                    .filter(|time| *time >= 0)
                    .map(|time| match (live_buffer.as_ref(), vendor_epoch.as_ref()) {
                        (Some(buffer), Some(epoch)) => buffer.normalize_provider_ms(epoch, time),
                        _ => time,
                    });
                if let Some(reason) = commit_final(
                    &app,
                    &meeting_id,
                    live_buffer.as_ref(),
                    vendor_epoch.as_ref(),
                    &v,
                ) {
                    if reason.closes_turn() {
                        if let (Some(buffer), Some(epoch)) =
                            (live_buffer.as_ref(), vendor_epoch.as_ref())
                        {
                            if let Some(cut_ms) = boundary_cut_ms {
                                buffer.close_epoch_turns_before(epoch, cut_ms, reason.as_str());
                            } else {
                                buffer.close_epoch_turns(epoch, reason.as_str());
                            }
                        }
                    }
                }
            }
            "complete" => {
                record_relay_progress(
                    live_buffer.as_ref(),
                    vendor_epoch.as_ref(),
                    v.get("progress"),
                );
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.complete_relay_stream();
                }
                return Ok(());
            }
            "error" => {
                let code = v
                    .get("code")
                    .and_then(Value::as_str)
                    .map(|kind| {
                        let discriminator =
                            kind.rsplit_once(':').map_or(kind, |(_, suffix)| suffix);
                        super::live_common::stable_stream_signal(
                            vendor_epoch
                                .as_ref()
                                .map(|epoch| epoch.vendor.as_str())
                                .unwrap_or("relay"),
                            Some(discriminator),
                        )
                    })
                    .unwrap_or_else(|| "relay:error".to_string());
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.mark_stream_incomplete(&code);
                }
                return Err(format!("relay: {code}"));
            }
            _ => {}
        }
    }
}

fn provider_speaker_spans(
    epoch: &VendorEpoch,
    value: Option<&Value>,
) -> Option<Vec<ProviderSpeakerSpan>> {
    let raw = value?.as_array()?;
    if raw.is_empty() || raw.len() > 512 {
        return None;
    }
    let mut spans = Vec::with_capacity(raw.len());
    let mut previous_end = None;
    for span in raw {
        let start = span.get("startMs")?.as_i64()?;
        let end = span.get("endMs")?.as_i64()?;
        if start < 0 || end <= start || previous_end.is_some_and(|previous| start < previous) {
            return None;
        }
        previous_end = Some(end);
        let speaker = match span.get("speaker") {
            None | Some(Value::Null) => None,
            Some(Value::String(label)) => Some(
                LiveTranscriptBuffer::validated_provider_label(epoch, Some(label))?.to_string(),
            ),
            _ => return None,
        };
        spans.push(ProviderSpeakerSpan {
            start_ms: epoch.audio_origin_ms.checked_add(start)?,
            end_ms: epoch.audio_origin_ms.checked_add(end)?,
            speaker,
        });
    }
    Some(spans)
}

fn emit_partial<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
    v: &Value,
) {
    let sanitized = super::live_common::sanitize_provider_transcript_text(
        v.get("text").and_then(|t| t.as_str()).unwrap_or(""),
    );
    let txt = sanitized.trim();
    if txt.is_empty() {
        return;
    }
    let mut start_ms = v.get("startMs").and_then(|m| m.as_i64()).unwrap_or(0);
    let mut end_ms = v.get("endMs").and_then(|m| m.as_i64()).unwrap_or(start_ms);
    if let (Some(buffer), Some(epoch)) = (live_buffer, vendor_epoch) {
        start_ms = buffer.normalize_provider_ms(epoch, start_ms);
        end_ms = buffer.normalize_provider_ms(epoch, end_ms);
    }
    let vendor_speaker = LiveTranscriptBuffer::validated_provider_label_for_vendor(
        vendor_epoch
            .map(|epoch| epoch.vendor.as_str())
            .unwrap_or("relay"),
        v.get("speaker").and_then(|s| s.as_str()),
    );
    let speaker_id = live_buffer.and_then(|buf| {
        if buf.local_first() {
            buf.partial_speaker_at(start_ms, end_ms)
        } else {
            LiveTranscriptBuffer::vendor_identity_label(vendor_epoch, vendor_speaker)
                .and_then(|label| buf.observe_partial_label(&label).map(|r| r.cluster_id))
        }
    });
    let local_evidence = live_buffer.map(|buffer| buffer.local_range_evidence(start_ms, end_ms));
    let binding = match (live_buffer, vendor_epoch, local_evidence.as_ref()) {
        (Some(buffer), Some(epoch), Some(evidence)) => Some(buffer.observe_partial_turn(
            epoch,
            start_ms,
            end_ms,
            vendor_speaker,
            evidence.clone(),
        )),
        _ => None,
    };
    let owner_id = speaker_id.clone();
    let provider_turn_token = match (live_buffer, vendor_epoch) {
        (Some(buffer), Some(epoch)) => buffer.provider_turn_evidence_token(epoch, vendor_speaker),
        _ => None,
    };
    let local_candidate_id = live_buffer.and_then(|buffer| {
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
        app,
        live_buffer.map(Arc::as_ref),
        "transcript-partial",
        turn_key.as_deref(),
        payload,
    );
}

const MAX_SAFE_JSON_INTEGER: u64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RelaySpeakerBoundary {
    stability: BoundaryStability,
    observation_sequence: u64,
    at_ms: i64,
}

impl RelaySpeakerBoundary {
    fn parse(value: &Value) -> Option<Self> {
        const EXACT_KEYS: [&str; 5] = [
            "t",
            "boundaryReason",
            "boundaryStability",
            "observationSequence",
            "atMs",
        ];
        let object = value.as_object()?;
        if object.len() != EXACT_KEYS.len()
            || EXACT_KEYS.iter().any(|key| !object.contains_key(*key))
            || object.get("t").and_then(Value::as_str) != Some("speaker_boundary")
        {
            return None;
        }
        if value.get("boundaryReason").and_then(Value::as_str) != Some("speaker_change") {
            return None;
        }
        let stability = match value.get("boundaryStability").and_then(Value::as_str) {
            Some("provisional") => BoundaryStability::Provisional,
            Some("final") => BoundaryStability::Final,
            _ => return None,
        };
        let observation_sequence = value.get("observationSequence")?.as_u64()?;
        if observation_sequence == 0 || observation_sequence > MAX_SAFE_JSON_INTEGER {
            return None;
        }
        let at_ms = value.get("atMs")?.as_i64()?;
        if at_ms < 0 || at_ms as u64 > MAX_SAFE_JSON_INTEGER {
            return None;
        }
        Some(Self {
            stability,
            observation_sequence,
            at_ms,
        })
    }
}

fn activate_ready_boundary_epoch(
    live_buffer: Option<&LiveTranscriptBuffer>,
    vendor_epoch: Option<&VendorEpoch>,
) -> bool {
    match (live_buffer, vendor_epoch) {
        (Some(buffer), Some(epoch)) => buffer.activate_soniox_boundary_epoch(epoch),
        _ => false,
    }
}

pub(crate) fn handle_speaker_boundary(
    live_buffer: Option<&LiveTranscriptBuffer>,
    vendor_epoch: Option<&VendorEpoch>,
    value: &Value,
) {
    let (Some(boundary), Some(buffer), Some(epoch)) = (
        RelaySpeakerBoundary::parse(value),
        live_buffer,
        vendor_epoch,
    ) else {
        return;
    };
    let normalized_cut_ms = buffer.normalize_provider_ms(epoch, boundary.at_ms);
    let _ = buffer.observe_soniox_boundary(
        epoch,
        boundary.observation_sequence,
        normalized_cut_ms,
        boundary.stability,
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RelayFinalBoundary {
    Storage,
    Endpoint,
    SpeakerChange,
    Finished,
}

impl RelayFinalBoundary {
    fn parse(value: &Value) -> Option<Self> {
        match value.get("boundaryReason").and_then(Value::as_str) {
            Some("storage") => Some(Self::Storage),
            Some("endpoint") => Some(Self::Endpoint),
            Some("speaker_change") => Some(Self::SpeakerChange),
            Some("finished") => Some(Self::Finished),
            _ => None,
        }
    }

    fn closes_turn(self) -> bool {
        !matches!(self, Self::Storage)
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Storage => "storage",
            Self::Endpoint => "endpoint",
            Self::SpeakerChange => "speaker_change",
            Self::Finished => "finished",
        }
    }
}

fn commit_final<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
    v: &Value,
) -> Option<RelayFinalBoundary> {
    let boundary = RelayFinalBoundary::parse(v);
    if boundary.is_none() {
        if let Some(buffer) = live_buffer {
            buffer.mark_stream_incomplete("relay_final_boundary_rejected");
        }
        return None;
    }
    record_relay_progress(live_buffer, vendor_epoch, v.get("progress"));
    let text = super::live_common::sanitize_provider_transcript_text(
        v.get("text").and_then(|t| t.as_str()).unwrap_or(""),
    );
    let text = text.trim();
    if text.is_empty() {
        return boundary;
    }
    let mut start_ms = v.get("startMs").and_then(|m| m.as_i64()).unwrap_or(0);
    let mut end_ms = v.get("endMs").and_then(|m| m.as_i64()).unwrap_or(start_ms);
    let language = v
        .get("language")
        .and_then(|l| l.as_str())
        .map(str::to_string);
    let speaker = LiveTranscriptBuffer::validated_provider_label_for_vendor(
        vendor_epoch
            .map(|epoch| epoch.vendor.as_str())
            .unwrap_or("relay"),
        v.get("speaker").and_then(|s| s.as_str()),
    );
    let confidence =
        super::live_common::provider_confidence(v.get("confidence").and_then(Value::as_f64));
    let mut lexical_evidence = lexical_evidence_from_relay_final(v);

    let Some(buf) = live_buffer else {
        return boundary;
    };
    if let Some(epoch) = vendor_epoch {
        start_ms = buf.normalize_provider_ms(epoch, start_ms);
        end_ms = buf.normalize_provider_ms(epoch, end_ms);
        for unit in &mut lexical_evidence {
            unit.start_ms = buf.normalize_provider_ms(epoch, unit.start_ms);
            unit.end_ms = buf.normalize_provider_ms(epoch, unit.end_ms);
        }
    }
    let local_evidence = buf.local_range_evidence(start_ms, end_ms);
    let turn_evidence = vendor_epoch.map(|epoch| TurnEvidence {
        epoch: epoch.clone(),
        provider_token: speaker.map(str::to_string),
        local_evidence: local_evidence.clone(),
        // The relay forwards whole assembled finals rather than sub-word
        // tokens, so a word does not straddle two of them. If a relayed vendor
        // is ever added that does stream sub-word tokens, this is the line that
        // has to start telling the truth.
        continues_previous_word: false,
    });
    let (mut row, is_new) = buf.push_final_segment_with_turn_evidence(
        start_ms,
        end_ms,
        text.to_string(),
        language.clone(),
        confidence,
        speaker,
        lexical_evidence,
        turn_evidence.as_ref(),
    );
    if let (Some(epoch), Some(source)) =
        (vendor_epoch, v.get("sourceTurnId").and_then(Value::as_str))
    {
        buf.register_provider_source(epoch, source, &row.id);
        if let Some(spans) = provider_speaker_spans(epoch, v.get("speakerSegments")) {
            if buf.apply_provider_speaker_revision(epoch, source, spans) > 0 {
                if let Some(updated) = buf.provider_revision_row(&row.id) {
                    row = updated;
                }
            }
        }
    }
    if is_new {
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
        vendor_epoch.and_then(|epoch| buf.provider_turn_evidence_token(epoch, speaker));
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
            text: text.to_string(),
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
    boundary
}

fn lexical_evidence_from_relay_final(
    value: &Value,
) -> Vec<crate::db::TranscriptLexicalEvidenceJson> {
    value
        .get("lexicalEvidence")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|unit| {
            let text = unit.get("text").and_then(Value::as_str)?;
            // LUM-0131: a relayed vendor must not be able to smuggle a decoder
            // control token into transcript evidence either.
            if text.trim().is_empty()
                || text.chars().count() > 128
                || super::live_common::is_provider_control_token(text)
            {
                return None;
            }
            let start_ms = unit.get("startMs").and_then(Value::as_i64)?;
            let end_ms = unit.get("endMs").and_then(Value::as_i64)?;
            if start_ms < 0 || end_ms < start_ms {
                return None;
            }
            Some(crate::db::TranscriptLexicalEvidenceJson {
                text: text.to_string(),
                start_ms,
                end_ms,
                score: super::live_common::provider_confidence(
                    unit.get("score").and_then(Value::as_f64),
                ),
            })
        })
        .take(512)
        .collect()
}

fn record_relay_progress(
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
    progress: Option<&Value>,
) {
    if let Some(progress) = progress {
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
        if let Some(buffer) = live_buffer {
            let final_audio_ms = vendor_epoch
                .map(|epoch| buffer.normalize_provider_ms(epoch, final_audio_ms))
                .unwrap_or(final_audio_ms);
            let total_audio_ms = vendor_epoch
                .map(|epoch| buffer.normalize_provider_ms(epoch, total_audio_ms))
                .unwrap_or(total_audio_ms);
            buffer.record_provider_audio_progress(final_audio_ms, total_audio_ms);
            buffer.record_dropped_audio(dropped_audio_ms, "relay_dropped_audio");
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::AudioRingBuffer;
    use crate::live_transcript_buffer::LiveTranscriptBuffer;
    use futures_util::StreamExt;
    use serde_json::json;
    use std::sync::{Arc, Mutex as TestMutex};
    use std::time::Duration;
    use tauri::Listener;

    #[test]
    fn meta_mixed_final_keeps_text_unknown_without_word_timing_invention() {
        let app = tauri::test::mock_app();
        let buffer = Arc::new(LiveTranscriptBuffer::new("synthetic-meta-mixed".into()));
        let epoch = buffer.begin_vendor_epoch("meta");
        commit_final(
            app.handle(),
            buffer.meeting_id(),
            Some(&buffer),
            Some(&epoch),
            &json!({
                "t":"final","sourceTurnId":"meta:1","text":"whole transcript unchanged","startMs":0,"endMs":500,"speaker":"A","boundaryReason":"endpoint",
                "speakerSegments":[{"startMs":0,"endMs":200,"speaker":"A"},{"startMs":200,"endMs":500}]
            }),
        );
        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text, "whole transcript unchanged");
        assert!(rows[0].speaker_id.is_none());
        assert!(buffer.snapshot_lexical_evidence().is_empty());
        assert!(!buffer.provider_revision_allows_job(&rows[0].id));
    }

    #[test]
    fn new_vendor_pacing_completion_and_revision_validation_follow_contract() {
        assert_eq!(relay_recovery_speed("meta"), 1.0);
        assert_eq!(relay_recovery_speed("assemblyai"), 1.2);
        assert!(RELAY_COMPLETION_TIMEOUT >= Duration::from_secs(16));
        let epoch = VendorEpoch {
            vendor: "meta".into(),
            sequence: 1,
            audio_origin_ms: 1000,
        };
        let parsed = provider_speaker_spans(
            &epoch,
            Some(&json!([{"startMs":0,"endMs":100,"speaker":"ABC"}])),
        )
        .unwrap();
        assert_eq!((parsed[0].start_ms, parsed[0].end_ms), (1000, 1100));
        assert!(provider_speaker_spans(
            &epoch,
            Some(&json!([{"startMs":0,"endMs":100,"speaker":"UNKNOWN"}]))
        )
        .is_none());
        assert!(provider_speaker_spans(
            &epoch,
            Some(&json!([{"startMs":0,"endMs":100},{"startMs":50,"endMs":200}]))
        )
        .is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn meta_error_classifications_survive_without_raw_error_text() {
        for code in [
            "request_rejected",
            "backend_error",
            "rate_limited",
            "provider_error",
        ] {
            let app = tauri::test::mock_app();
            let buffer = Arc::new(LiveTranscriptBuffer::new("synthetic-meta-error".into()));
            let epoch = buffer.begin_vendor_epoch("meta");
            let (websocket,vendor)=super::super::socket_test_support::scripted_provider_websocket(vec![json!({"t":"error","code":format!("meta:{code}"),"message":"synthetic untrusted error detail"})]).await;
            let (_tx, rx) = websocket.split();
            let (ready, _) = tokio::sync::watch::channel(false);
            let error = receive_loop(
                rx,
                app.handle().clone(),
                buffer.meeting_id().into(),
                Some(buffer.clone()),
                Some(epoch),
                ready,
            )
            .await
            .unwrap_err();
            vendor.await.unwrap();
            assert_eq!(error, format!("relay: meta:{code}"));
            assert!(!error.contains("untrusted"));
            assert!(buffer
                .stream_evidence_snapshot()
                .degradation_signals
                .contains(&format!("meta:{code}")));
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn relay_new_vendor_revision_updates_exact_source_without_replaying_text() {
        for vendor_name in ["assemblyai", "meta"] {
            let app = tauri::test::mock_app();
            let buffer = Arc::new(LiveTranscriptBuffer::new("synthetic-relay-revision".into()));
            let epoch = buffer.begin_vendor_epoch(vendor_name);
            let source = format!("{vendor_name}:0");
            let script = vec![
                json!({"t":"ready"}),
                json!({"t":"final", "sourceTurnId":source, "text":"kept once", "startMs":0,"endMs":400,"speaker":"A","boundaryReason":"endpoint"}),
                json!({"t":"speaker_revision", "sourceTurnId":source,"segments":[{"startMs":0,"endMs":400,"speaker":"B"}]}),
                json!({"t":"complete"}),
            ];
            let (websocket, vendor) =
                super::super::socket_test_support::scripted_provider_websocket(script).await;
            let (_tx, rx) = websocket.split();
            let (ready, _) = tokio::sync::watch::channel(false);
            receive_loop(
                rx,
                app.handle().clone(),
                buffer.meeting_id().into(),
                Some(buffer.clone()),
                Some(epoch.clone()),
                ready,
            )
            .await
            .unwrap();
            vendor.await.unwrap();
            let rows = buffer.snapshot_segments();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].text, "kept once");
            let alias = LiveTranscriptBuffer::vendor_identity_label(Some(&epoch), Some("B"))
                .expect("new provider's valid alphabetic label");
            let target = buffer.speaker_id_by_label(&alias).expect("revision target");
            assert_eq!(rows[0].speaker_id.as_deref(), Some(target.as_str()));
            assert_eq!(
                buffer.stream_evidence_snapshot().completion_state,
                "complete"
            );
        }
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

        let buffer = Arc::new(LiveTranscriptBuffer::new("relay-stall-regression".into()));
        let (_ready_tx, ready_rx) = tokio::sync::watch::channel(true);
        let (_stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let result = tokio::time::timeout(
            UPLINK_WRITE_TIMEOUT + Duration::from_secs(12),
            send_audio_loop(
                ws_tx,
                Arc::clone(&ring),
                rate,
                RelaySendContext {
                    uplink: LiveTranscriptUplinkSettings::from_settings(
                        &crate::ipc::settings::Settings::default(),
                    ),
                    live_buffer: Some(Arc::clone(&buffer)),
                    relay_ready: ready_rx,
                    stop_signal: stop_rx,
                    pending_audio: new_pending_audio(),
                    recovery_speed: 100.0,
                },
            ),
        )
        .await
        .expect("relay sender exceeded its write bound");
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
                .any(|signal| signal.starts_with("relay_uplink_")),
            "{evidence:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cross_vendor_acceptance_relay_normalized_boundaries_keep_aba_and_drop_truth() {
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
        let buffer = Arc::new(LiveTranscriptBuffer::new("cross-vendor-relay".into()));
        buffer.set_local_first(true);
        buffer.record_local_speaker_segment(0, 3_000, "owner-a".into());
        buffer.record_local_speaker_segment(3_000, 4_200, "owner-b".into());
        buffer.record_local_speaker_segment(4_200, 7_200, "owner-a".into());
        let epoch = buffer.begin_vendor_epoch("soniox");
        let script = vec![
            json!({"t": "ready"}),
            json!({
                "t": "partial", "text": "brief reply", "startMs": 3_000,
                "speaker": "8", "language": "en"
            }),
            json!({
                "t": "speaker_boundary", "boundaryReason": "speaker_change",
                "boundaryStability": "final", "observationSequence": 1, "atMs": 3_000
            }),
            json!({
                "t": "final", "text": "opening words", "startMs": 0, "endMs": 3_000,
                "speaker": "7", "language": "en", "boundaryReason": "speaker_change"
            }),
            json!({
                "t": "final", "text": "brief reply", "startMs": 3_000, "endMs": 4_200,
                "speaker": "8", "language": "en", "boundaryReason": "speaker_change"
            }),
            json!({
                "t": "final", "text": "opening returns", "startMs": 4_200, "endMs": 7_200,
                "speaker": "7", "language": "en", "boundaryReason": "finished"
            }),
            json!({
                "t": "complete",
                "progress": {"finalAudioProcMs": 7_200, "totalAudioProcMs": 7_200}
            }),
        ];
        let (websocket, vendor) =
            super::super::socket_test_support::scripted_provider_websocket(script).await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (ready_tx, mut ready_rx) = tokio::sync::watch::channel(false);
        receive_loop(
            ws_rx,
            app.handle().clone(),
            "cross-vendor-relay".to_string(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            ready_tx,
        )
        .await
        .expect("relay normalized replay");
        let _ = vendor.await;
        assert!(*ready_rx.borrow_and_update(), "relay never reached ready");
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
        super::super::socket_test_support::assert_cross_vendor_aba_rows(
            &buffer.snapshot_segments(),
            &["opening words", "brief reply", "opening returns"],
            ["owner-a", "owner-b", "owner-a"],
        );
        let partial_key = emitted
            .lock()
            .unwrap()
            .iter()
            .find(|payload| payload.get("id").is_none() && payload["text"] == "brief reply")
            .and_then(|payload| payload["turn_key"].as_str().map(str::to_string))
            .expect("incoming relay partial membership");
        assert_eq!(
            buffer.snapshot_segments()[1].turn_key.as_deref(),
            Some(partial_key.as_str()),
            "the relay partial and matching final changed rows"
        );
        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            "complete"
        );
        let serialized = serde_json::to_string(&*emitted.lock().unwrap()).unwrap();
        super::super::socket_test_support::assert_no_raw_provider_label(
            &serialized,
            &["\"speaker\":\"7\"", "\"speaker\":\"8\""],
        );

        let dropped = Arc::new(LiveTranscriptBuffer::new("cross-vendor-relay-drop".into()));
        dropped.set_local_first(true);
        dropped.record_local_speaker_segment(0, 1_500, "owner-a".into());
        let dropped_epoch = dropped.begin_vendor_epoch("soniox");
        let (websocket, vendor) =
            super::super::socket_test_support::scripted_provider_websocket(vec![
                json!({"t": "ready"}),
                json!({
                    "t": "final", "text": "accepted before drop", "startMs": 0, "endMs": 1_500,
                    "speaker": "7", "boundaryReason": "storage"
                }),
            ])
            .await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (ready_tx, _ready_rx) = tokio::sync::watch::channel(false);
        receive_loop(
            ws_rx,
            app.handle().clone(),
            "cross-vendor-relay-drop".to_string(),
            Some(Arc::clone(&dropped)),
            Some(dropped_epoch),
            ready_tx,
        )
        .await
        .expect("relay drop replay");
        let _ = vendor.await;
        assert!(super::super::live_common::drain_ordered_events(
            &dropped,
            Duration::from_secs(2)
        ));
        let dropped_rows = dropped.snapshot_segments();
        assert_eq!(dropped_rows.len(), 1, "drop duplicated an accepted final");
        assert!(dropped_rows[0].turn_key.is_some());
        assert_eq!(
            dropped.stream_evidence_snapshot().completion_state,
            "incomplete",
            "a connected drop cannot masquerade as finished"
        );

        for (case, invalid_end) in [("missing", None), ("negative", Some(-1))] {
            let meeting_id = format!("cross-vendor-relay-{case}-cut");
            let fallback = Arc::new(LiveTranscriptBuffer::new(meeting_id.clone()));
            let fallback_epoch = fallback.begin_vendor_epoch("soniox");
            let mut outgoing = json!({
                "t": "final", "text": "opening words", "startMs": 0,
                "speaker": "7", "boundaryReason": "speaker_change"
            });
            if let Some(end_ms) = invalid_end {
                outgoing["endMs"] = json!(end_ms);
            }
            let script = vec![
                json!({"t": "ready"}),
                json!({
                    "t": "partial", "text": "future reply", "startMs": 3_000,
                    "speaker": "8", "language": "en"
                }),
                outgoing,
                json!({
                    "t": "final", "text": "future reply", "startMs": 3_000, "endMs": 4_200,
                    "speaker": "8", "boundaryReason": "finished"
                }),
                json!({"t": "complete"}),
            ];
            let (websocket, vendor) =
                super::super::socket_test_support::scripted_provider_websocket(script).await;
            let (_ws_tx, ws_rx) = websocket.split();
            let (ready_tx, _ready_rx) = tokio::sync::watch::channel(false);
            receive_loop(
                ws_rx,
                app.handle().clone(),
                meeting_id.clone(),
                Some(Arc::clone(&fallback)),
                Some(fallback_epoch),
                ready_tx,
            )
            .await
            .expect("relay invalid-cut replay");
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
                .expect("invalid-cut relay partial membership");
            assert_ne!(
                rows[1].turn_key.as_deref(),
                Some(partial_key),
                "{case} cut bypassed the coarse close fallback"
            );
        }
    }

    #[test]
    fn relay_ready_retention_preserves_a_bounded_handshake_window() {
        let defaults = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: false,
            max_ring_seconds: 2.0,
            skip_after_seconds: 1.0,
            skip_keep_ms: 300,
        };
        assert_eq!(
            relay_recovery_ring_frames(defaults),
            200,
            "the relay readiness phase keeps four seconds of 20ms frames, not the normal two-second cap"
        );

        let larger_user_cap = LiveTranscriptUplinkSettings {
            max_ring_seconds: 6.0,
            ..defaults
        };
        assert_eq!(relay_recovery_ring_frames(larger_user_cap), 300);
    }

    #[test]
    fn normalized_relay_final_rejects_model_control_tokens_as_lexical_evidence() {
        // LUM-0131: the relay carries provider-rendered text, so the same
        // control-token rule the direct adapters apply must hold here.
        let units = lexical_evidence_from_relay_final(&json!({
            "lexicalEvidence": [
                {"text": "<|en|>", "startMs": 0, "endMs": 20, "score": 0.9},
                {"text": "Alice", "startMs": 100, "endMs": 400, "score": 0.9},
                {"text": "a < b", "startMs": 400, "endMs": 800}
            ]
        }));
        assert_eq!(
            units.into_iter().map(|unit| unit.text).collect::<Vec<_>>(),
            vec!["Alice".to_string(), "a < b".to_string()]
        );
    }

    #[test]
    fn lossless_backlog_warning_is_rate_limited() {
        let started = tokio::time::Instant::now();
        let mut gate = BacklogWarningGate::default();

        assert!(gate.should_warn(started));
        assert!(!gate.should_warn(started + Duration::from_secs(1)));
        assert!(!gate.should_warn(started + Duration::from_secs(4)));
        assert!(gate.should_warn(started + Duration::from_secs(5)));

        gate.mark_recovered();
        assert!(
            gate.should_warn(started + Duration::from_secs(6)),
            "a separate backlog episode warns immediately"
        );
    }

    #[test]
    fn relay_progress_records_provider_coverage_and_irrecoverable_drop() {
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-relay-progress".into()));
        let progress = json!({
            "relayAudioReceivedMs": 10_000,
            "upstreamAudioSentMs": 9_800,
            "upstreamQueueMs": 200,
            "droppedAudioMs": 400,
            "finalAudioProcMs": 9_200,
            "totalAudioProcMs": 9_600
        });

        record_relay_progress(Some(&buffer), None, Some(&progress));
        buffer.mark_stream_complete("relay_finished");
        let evidence = buffer.stream_evidence_snapshot();
        assert_eq!(evidence.provider_final_audio_ms, Some(9_200));
        assert_eq!(evidence.provider_total_audio_ms, Some(9_600));
        assert_eq!(evidence.dropped_audio_ms, 400);
        assert_eq!(evidence.completion_state, "incomplete");
        assert!(evidence
            .degradation_signals
            .contains(&"relay_dropped_audio".to_string()));
    }

    #[test]
    fn relay_socket_relative_progress_is_normalized_once_at_reconnect_origin() {
        let rate = 16_000;
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-relay-reconnect-clock".into()));
        let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
            rate, 30,
        ));
        buffer.attach_turn_tap(Arc::clone(&tap));
        tap.push(&vec![0; rate as usize * 5]);
        let reconnect_epoch = buffer.begin_vendor_epoch("soniox");
        assert_eq!(reconnect_epoch.audio_origin_ms, 5_000);

        let progress = json!({
            "finalAudioProcMs": 200,
            "totalAudioProcMs": 300
        });
        record_relay_progress(Some(&buffer), Some(&reconnect_epoch), Some(&progress));

        let evidence = buffer.stream_evidence_snapshot();
        assert_eq!(evidence.provider_final_audio_ms, Some(5_200));
        assert_eq!(evidence.provider_total_audio_ms, Some(5_300));
    }

    #[test]
    fn normalized_relay_final_preserves_optional_lexical_scores() {
        let frame = json!({
            "t": "final",
            "text": "Alice ships",
            "lexicalEvidence": [
                {"text": "Alice", "startMs": 120, "endMs": 360, "score": 0.92},
                {"text": " ships", "startMs": 360, "endMs": 700},
                {"text": "bad", "startMs": 800, "endMs": 700, "score": 0.5}
            ]
        });

        assert_eq!(
            lexical_evidence_from_relay_final(&frame),
            vec![
                crate::db::TranscriptLexicalEvidenceJson {
                    text: "Alice".into(),
                    start_ms: 120,
                    end_ms: 360,
                    score: Some(0.92),
                },
                crate::db::TranscriptLexicalEvidenceJson {
                    text: " ships".into(),
                    start_ms: 360,
                    end_ms: 700,
                    score: None,
                },
            ]
        );
    }

    #[test]
    fn storage_finals_retain_membership_but_endpoint_closes_after_commit() {
        let app = tauri::test::mock_app();
        let storage_buffer = Arc::new(LiveTranscriptBuffer::new("m-relay-storage".into()));
        let storage_epoch = storage_buffer.begin_vendor_epoch("soniox");
        for frame in [
            json!({
                "t": "final", "text": "first stored words", "startMs": 0, "endMs": 900,
                "speaker": "1", "boundaryReason": "storage"
            }),
            json!({
                "t": "final", "text": "second stored words", "startMs": 900, "endMs": 1800,
                "speaker": "1", "boundaryReason": "storage"
            }),
        ] {
            let reason = commit_final(
                app.handle(),
                "m-relay-storage",
                Some(&storage_buffer),
                Some(&storage_epoch),
                &frame,
            )
            .expect("allowlisted storage boundary");
            assert_eq!(reason, RelayFinalBoundary::Storage);
        }
        let stored = storage_buffer.snapshot_segments();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0].turn_key, stored[1].turn_key);

        let endpoint_buffer = Arc::new(LiveTranscriptBuffer::new("m-relay-endpoint".into()));
        let endpoint_epoch = endpoint_buffer.begin_vendor_epoch("soniox");
        let endpoint = json!({
            "t": "final", "text": "utterance one", "startMs": 0, "endMs": 900,
            "speaker": "1", "boundaryReason": "endpoint"
        });
        let reason = commit_final(
            app.handle(),
            "m-relay-endpoint",
            Some(&endpoint_buffer),
            Some(&endpoint_epoch),
            &endpoint,
        )
        .expect("allowlisted endpoint boundary");
        endpoint_buffer.close_epoch_turns(&endpoint_epoch, reason.as_str());
        let next = json!({
            "t": "final", "text": "utterance two", "startMs": 1000, "endMs": 1900,
            "speaker": "1", "boundaryReason": "storage"
        });
        commit_final(
            app.handle(),
            "m-relay-endpoint",
            Some(&endpoint_buffer),
            Some(&endpoint_epoch),
            &next,
        )
        .expect("allowlisted storage boundary");
        let endpoint_rows = endpoint_buffer.snapshot_segments();
        assert_eq!(endpoint_rows.len(), 2);
        assert_ne!(endpoint_rows[0].turn_key, endpoint_rows[1].turn_key);
        assert!(super::super::live_common::drain_ordered_events(
            &storage_buffer,
            Duration::from_secs(2)
        ));
        assert!(super::super::live_common::drain_ordered_events(
            &endpoint_buffer,
            Duration::from_secs(2)
        ));
    }

    #[test]
    fn relay_final_boundary_reason_is_strictly_allowlisted() {
        for (raw, expected) in [
            ("storage", RelayFinalBoundary::Storage),
            ("endpoint", RelayFinalBoundary::Endpoint),
            ("speaker_change", RelayFinalBoundary::SpeakerChange),
            ("finished", RelayFinalBoundary::Finished),
        ] {
            assert_eq!(
                RelayFinalBoundary::parse(&json!({"boundaryReason": raw})),
                Some(expected)
            );
        }
        assert_eq!(RelayFinalBoundary::parse(&json!({})), None);
        assert_eq!(
            RelayFinalBoundary::parse(&json!({"boundaryReason": "provider-label"})),
            None
        );
    }

    #[test]
    fn speaker_boundary_relay_rejects_unknown_stability_without_rejecting_transcript_final() {
        let invalid = json!({
            "t": "speaker_boundary",
            "boundaryReason": "speaker_change",
            "boundaryStability": "certain",
            "observationSequence": 1,
            "atMs": 1_000
        });
        assert_eq!(RelaySpeakerBoundary::parse(&invalid), None);
        assert_eq!(
            RelayFinalBoundary::parse(&json!({"boundaryReason": "speaker_change"})),
            Some(RelayFinalBoundary::SpeakerChange),
            "an invalid boundary control must not poison a valid transcript final"
        );
    }

    #[test]
    fn speaker_boundary_relay_control_requires_positive_sequence_and_bounded_time() {
        for invalid in [
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":0,"atMs":1}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":-1,"atMs":1}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":-1}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":u64::MAX}),
            json!({"boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":1}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":1,"speaker":"S1"}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":1,"text":"private words"}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":1,"profileId":"vp-1"}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":1,"participant":"p-1"}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":1,"embedding":[0.1]}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":1,"audio":"AA=="}),
            json!({"t":"speaker_boundary","boundaryReason":"speaker_change","boundaryStability":"final","observationSequence":1,"atMs":1,"unexpected":true}),
        ] {
            assert_eq!(RelaySpeakerBoundary::parse(&invalid), None, "{invalid}");
        }
        assert_eq!(
            RelaySpeakerBoundary::parse(&json!({
                "t":"speaker_boundary",
                "boundaryReason":"speaker_change",
                "boundaryStability":"provisional",
                "observationSequence":1,
                "atMs":1
            })),
            Some(RelaySpeakerBoundary {
                stability: BoundaryStability::Provisional,
                observation_sequence: 1,
                at_ms: 1,
            })
        );
    }

    #[test]
    fn speaker_boundary_relay_forwards_equal_sequence_distinct_cuts_and_exact_replay_is_idempotent()
    {
        let (buffer, epoch, scheduled, _tap) = boundary_test_buffer(12_000);
        for at_ms in [4_000, 8_000, 4_000] {
            handle_speaker_boundary(
                Some(&buffer),
                Some(&epoch),
                &json!({
                    "t":"speaker_boundary",
                    "boundaryReason":"speaker_change",
                    "boundaryStability":"final",
                    "observationSequence":2,
                    "atMs":at_ms,
                }),
            );
        }
        assert_eq!(scheduled.drain_boundaries().len(), 2);
    }

    #[test]
    fn speaker_boundary_relay_rechecks_two_sided_normalized_clock_without_poisoning_valid_b() {
        let (buffer, epoch, scheduled, _tap) = boundary_test_buffer(6_000);
        for (sequence, at_ms) in [(1, i64::MAX), (2, 6_251), (3, -6_001), (4, 4_000)] {
            handle_speaker_boundary(
                Some(&buffer),
                Some(&epoch),
                &json!({
                    "t":"speaker_boundary",
                    "boundaryReason":"speaker_change",
                    "boundaryStability":"final",
                    "observationSequence":sequence,
                    "atMs":at_ms,
                }),
            );
        }
        let jobs = scheduled.drain_boundaries();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].cut_ms, 4_000);
        assert_eq!((jobs[0].start_ms, jobs[0].end_ms), (2_000, 6_000));
    }

    #[test]
    fn speaker_boundary_relay_lifecycle_activates_after_ready_and_retires_only_at_socket_terminal()
    {
        let buffer = LiveTranscriptBuffer::new("m-relay-boundary-lifecycle".into());
        let epoch = buffer.begin_vendor_epoch("soniox");
        assert!(!buffer.is_soniox_boundary_epoch_active(&epoch));
        assert!(activate_ready_boundary_epoch(Some(&buffer), Some(&epoch)));
        buffer.close_epoch_turns(&epoch, "speaker_change");
        assert!(buffer.is_soniox_boundary_epoch_active(&epoch));
        buffer.retire_soniox_boundary_epoch(&epoch);
        assert!(!buffer.is_soniox_boundary_epoch_active(&epoch));
    }

    fn boundary_test_buffer(
        stream_ms: usize,
    ) -> (
        Arc<LiveTranscriptBuffer>,
        VendorEpoch,
        crate::speaker_engine::embedding_worker::CapturedJobs,
        Arc<crate::speaker_engine::turn_audio::TurnAudioTap>,
    ) {
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-relay-boundary".into()));
        buffer.set_local_first(true);
        let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
            1_000, 30,
        ));
        buffer.attach_turn_tap(Arc::clone(&tap));
        let (sender, scheduled) = crate::speaker_engine::embedding_worker::test_job_channel();
        buffer.attach_embedding_pipeline(sender);
        let epoch = buffer.begin_vendor_epoch("soniox");
        buffer.activate_soniox_boundary_epoch(&epoch);
        tap.push(&vec![0; stream_ms]);
        (buffer, epoch, scheduled, tap)
    }
}
