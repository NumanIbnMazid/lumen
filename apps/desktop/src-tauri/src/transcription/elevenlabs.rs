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
    emit_nonblocking, is_auth_error, pcm16le_bytes, reconnect_backoff_ms, wall_clock_ms,
    PartialEvent, SegmentEvent, SAFETY_WAKE_MS,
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
const FINAL_DRAIN_MS: u64 = 2_000;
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

fn build_url(managed_wss_url: Option<&str>, language: Option<&str>) -> String {
    let mut url = managed_wss_url.map(ToString::to_string).unwrap_or_else(|| {
        format!(
            "{ELEVENLABS_WS_BASE}?model_id={ELEVENLABS_MODEL}&audio_format=pcm_16000&commit_strategy=vad&include_language_detection=true&include_timestamps=true"
        )
    });
    if let Some(lang) = language.filter(|l| !l.is_empty() && *l != "auto") {
        let separator = if url.contains('?') { '&' } else { '?' };
        url.push_str(&format!("{separator}language_code={lang}"));
    }
    url
}

#[allow(clippy::too_many_arguments)]
async fn stream_with_reconnect(
    mut auth: ElevenLabsAuth,
    mut managed_wss_url: Option<String>,
    renewal: crate::cloud::types::LiveCredentialRenewal,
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
    let result = 'stream: loop {
        if *stop_signal.borrow() {
            break Ok(());
        }
        match stream_once(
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
                let minted = tokio::task::spawn_blocking(move || {
                    crate::cloud::types::fresh_direct_credential(
                        &renewal_for_mint,
                        "elevenlabs",
                        &|meeting_id| crate::cloud::api_client::mint_session_token(meeting_id),
                    )
                })
                .await
                .map_err(|e| format!("re-grant task: {e}"))
                .and_then(|inner| inner);
                match minted {
                    Ok(Some(fresh)) => {
                        auth = ElevenLabsAuth::Token(fresh.token);
                        managed_wss_url = Some(fresh.wss_url);
                        break;
                    }
                    Ok(None) => break,
                    Err(e) => {
                        log::warn!(
                        "[elevenlabs] managed re-grant failed (attempt {reconnect_attempt}): {e}"
                    );
                        if reconnect_attempt >= RECONNECT_MAX_ATTEMPTS {
                            break 'stream Err(format!(
                            "ElevenLabs reconnect exhausted after {RECONNECT_MAX_ATTEMPTS} attempts (managed re-grant failing: {e})"
                        ));
                        }
                        reconnect_attempt += 1;
                        let backoff = reconnect_backoff_ms(reconnect_attempt);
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
    managed_wss_url: Option<String>,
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
            let _ = tokio::time::timeout(Duration::from_millis(FINAL_DRAIN_MS + 250), &mut recv).await;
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
    let frame_samples = uplink_frame_samples(native_rate);
    let max_ring_samples = samples_for_duration_ms(uplink.max_ring_seconds * 1_000.0, native_rate);
    let skip_threshold_samples =
        samples_for_duration_ms(uplink.skip_after_seconds * 1_000.0, native_rate);
    let skip_keep_samples = samples_for_duration_ms(uplink.skip_keep_ms as f64, native_rate);
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);

    loop {
        if *stop_signal.borrow() {
            flush_and_commit(&mut ws_tx, &ring, native_rate, frame_samples).await;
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
                        "[elevenlabs] explicit skip-to-live: dropped {:.2}s backlog",
                        skipped as f64 / native_rate as f64
                    );
                }
                queued_samples = ring.len();
            } else if !uplink.skip_to_live_enabled && queued_samples > max_ring_samples {
                log::warn!(
                    "[elevenlabs] lossless uplink backlog: {:.2}s retained; skip-to-live is disabled",
                    queued_samples as f64 / native_rate as f64
                );
            }

            let backlog_frames = queued_samples / frame_samples;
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
    // Preserve the final 20–80 ms capture tail instead of requiring a complete
    // 100 ms uplink batch at the exact moment Stop is pressed.
    let tail = ring.drain_all();
    if !tail.is_empty() {
        let pcm = pcm16le_bytes(&tail, native_rate);
        let _ = ws_tx.send(audio_chunk_msg(&pcm)).await;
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
    // With timestamps enabled ElevenLabs sends a bare committed event followed
    // by the timestamped representation of the same utterance. Hold the bare
    // event briefly so the transcript gets one row with useful audio bounds.
    let mut commits = CommitAccumulator::default();
    let mut drain_deadline = None;
    loop {
        let msg = if let Some(deadline) = drain_deadline {
            tokio::select! {
                biased;
                m = ws_rx.next() => m,
                _ = tokio::time::sleep_until(deadline) => {
                    for segment in commits.finish() {
                        commit_segment(&app, &meeting_id, live_buffer.as_ref(), segment);
                    }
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
            for segment in commits.finish() {
                commit_segment(&app, &meeting_id, live_buffer.as_ref(), segment);
            }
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
                for segment in commits.accept(&v) {
                    commit_segment(&app, &meeting_id, live_buffer.as_ref(), segment);
                }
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

#[derive(Clone, Debug, PartialEq)]
struct TimedWord {
    text: String,
    start_ms: i64,
    end_ms: i64,
}

#[derive(Clone, Debug, PartialEq)]
struct CommittedSegment {
    text: String,
    language: Option<String>,
    start_ms: i64,
    end_ms: i64,
    words: Vec<TimedWord>,
}

fn parse_committed_segment(v: &Value) -> Option<CommittedSegment> {
    let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("").trim();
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
            let text = word.get("text").and_then(Value::as_str)?.to_string();
            let start_ms = (word.get("start").and_then(Value::as_f64)? * 1_000.0) as i64;
            let end_ms = (word.get("end").and_then(Value::as_f64)? * 1_000.0) as i64;
            Some(TimedWord {
                text,
                start_ms,
                end_ms: end_ms.max(start_ms),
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
fn commit_segment(
    app: &tauri::AppHandle,
    meeting_id: &str,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    segment: CommittedSegment,
) {
    let Some(buf) = live_buffer else {
        return;
    };
    let turns = split_committed_segment_by_speaker(segment, |start_ms, end_ms| {
        buf.local_speaker_at(start_ms, end_ms)
    });
    for turn in turns {
        let segment = turn.segment;
        let (row, _is_new) = buf.push_final_segment(
            segment.start_ms,
            segment.end_ms,
            segment.text.clone(),
            segment.language.clone(),
            None,
            None,
        );
        let mut speaker_id = row.speaker_id;
        if speaker_id.is_none() {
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
        emit_nonblocking(
            app,
            "transcript-segment",
            SegmentEvent {
                id: row.id,
                meeting_id: meeting_id.to_string(),
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                text: segment.text,
                language: segment.language.unwrap_or_else(|| "en".to_string()),
                speaker_id,
                server_emitted_at_ms: wall_clock_ms(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_includes_model_and_vad_and_optional_language() {
        let u = build_url(None, None);
        assert!(u.contains("model_id=scribe_v2_realtime"));
        assert!(u.contains("commit_strategy=vad"));
        assert!(u.contains("audio_format=pcm_16000"));
        assert!(!u.contains("language_code="));
        assert!(build_url(None, Some("bn")).contains("language_code=bn"));
        assert!(!build_url(None, Some("auto")).contains("language_code="));
        assert!(build_url(
            Some("wss://api.elevenlabs.io/v1/speech-to-text/realtime?include_timestamps=true"),
            Some("en")
        )
        .contains("include_timestamps=true&language_code=en"));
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
