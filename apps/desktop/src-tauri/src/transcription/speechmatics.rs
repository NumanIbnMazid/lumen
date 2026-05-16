use std::sync::{mpsc, Arc};

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::Emitter;
use tokio_tungstenite::tungstenite::{
    client::IntoClientRequest,
    http::header::{HeaderValue, AUTHORIZATION},
    Message,
};

use super::TranscriptSegmentEvent;
use crate::{audio::AudioRingBuffer, db::DbHandle, live_transcript_buffer::LiveTranscriptBuffer};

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
        // AU batch exists; public RT table lists EU + US only — EU RT is the documented default pairing.
        "au1" => "eu.rt.speechmatics.com",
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
// Send audio every 20 ms for lower wire latency.
const FRAME_MS: u64 = 20;
// Allow bounded catch-up when network/CPU jitter causes ring-buffer backlog.
const MAX_FRAMES_PER_TICK: usize = 5;

#[derive(Clone, serde::Serialize)]
struct TranscriptPartialEvent {
    meeting_id: String,
    start_ms: i64,
    end_ms: i64,
    text: String,
    language: String,
    speaker_id: Option<String>,
}

#[derive(Clone)]
struct Enrollment {
    label: String,
    identifiers: Vec<String>,
}

pub struct SpeechmaticsStreamer {
    api_key: String,
    region: String,
}

impl SpeechmaticsStreamer {
    pub fn new(api_key: String, region: String) -> Self {
        Self { api_key, region }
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

        if let Err(e) = rt.block_on(stream_loop(
            self.api_key,
            app.clone(),
            meeting_id,
            ring,
            native_rate,
            language,
            self.region.clone(),
            db,
            live_buffer,
            stop_rx,
        )) {
            eprintln!("[lumen] Speechmatics: {e}");
            emit_nonblocking(&app, "transcription-error", e);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn stream_loop(
    api_key: String,
    app: tauri::AppHandle,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    region_slug: String,
    db: Arc<DbHandle>,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_rx: mpsc::Receiver<()>,
) -> Result<(), String> {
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

    let (ws, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|e| format!("Speechmatics connect: {e}"))?;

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
                    "operating_point": "enhanced",
                    "diarization": "speaker",
                    "speaker_diarization_config": diarization_cfg,
                    // Best-practice for realtime UX: show partial hypotheses
                    // while waiting for final stabilized transcript packets.
                    "enable_partials": true,
                    // Lower max_delay reduces final transcript latency.
                    "max_delay": 0.7,
                    // Fixed mode avoids flexible extensions that can add lag.
                    "max_delay_mode": "fixed"
                }
            })
            .to_string(),
        ))
        .await
        .map_err(|e| e.to_string())?;

    loop {
        match ws_rx.next().await {
            Some(Ok(Message::Text(t))) => {
                let v: Value = serde_json::from_str(&t).unwrap_or_default();
                match v["message"].as_str() {
                    Some("RecognitionStarted") => break,
                    Some("Error") => {
                        return Err(format!(
                            "Speechmatics: {}",
                            v["reason"].as_str().unwrap_or("unknown error")
                        ));
                    }
                    _ => {}
                }
            }
            None => return Err("Speechmatics: connection closed during handshake".into()),
            _ => {}
        }
    }

    // ── 2. Stream audio + receive transcripts ────────────────────────────────

    // How many native-rate samples fit in one FRAME_MS window.
    let frame_samples = (FRAME_MS as f64 / 1000.0 * native_rate as f64) as usize;
    let mut ticker = tokio::time::interval(tokio::time::Duration::from_millis(FRAME_MS));
    let mut seq_no = 0u64;
    // Once true: no more audio ticks; we've sent EndOfStream and are waiting
    // for the server to flush remaining transcripts.
    let mut stopping = false;

    loop {
        tokio::select! {
            _ = ticker.tick(), if !stopping => {
                // Forward audio frames to Speechmatics.
                // Drain up to MAX_FRAMES_PER_TICK per tick to reduce backlog lag.
                let backlog_frames = (ring.len() / frame_samples).max(1);
                let frames_to_send = backlog_frames.min(MAX_FRAMES_PER_TICK);
                for _ in 0..frames_to_send {
                    let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                        break;
                    };
                    ws_tx
                        .send(Message::Binary(encode_frame_bytes(&samples, native_rate)))
                        .await
                        .map_err(|e| e.to_string())?;
                    seq_no += 1;
                }

                // Non-blocking poll of the stop channel.
                if matches!(
                    stop_rx.try_recv(),
                    Ok(()) | Err(std::sync::mpsc::TryRecvError::Disconnected)
                ) {
                    stopping = true;

                    // Flush any remaining audio before signalling end-of-stream.
                    let tail = ring.drain_all();
                    if !tail.is_empty() {
                        ws_tx
                            .send(Message::Binary(encode_frame_bytes(&tail, native_rate)))
                            .await
                            .map_err(|e| e.to_string())?;
                        seq_no += 1;
                    }

                    ws_tx
                        .send(Message::Text(
                            json!({ "message": "EndOfStream", "last_seq_no": seq_no })
                                .to_string(),
                        ))
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }

            msg = ws_rx.next() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        let v: Value = serde_json::from_str(&t).unwrap_or_default();
                        match v["message"].as_str() {
                            Some("AddTranscript") => {
                                emit_segment(
                                    &v,
                                    &meeting_id,
                                    &db,
                                    &app,
                                    live_buffer.as_ref(),
                                );
                            }
                            Some("AddPartialTranscript") => {
                                emit_partial(&v, &meeting_id, &app);
                            }
                            Some("SpeakersResult") => {
                                persist_speakers_result(&v, &meeting_id, &db, live_buffer.as_ref());
                            }
                            Some("EndOfTranscript") => break,
                            Some("Error") => {
                                return Err(format!(
                                    "Speechmatics: {}",
                                    v["reason"].as_str().unwrap_or("unknown")
                                ));
                            }
                            _ => {}
                        }
                    }
                    // Connection closed unexpectedly — treat as clean end.
                    None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    Ok(())
}

fn build_speechmatics_enrollments(db: &Arc<DbHandle>) -> Result<Vec<Enrollment>, String> {
    let enrollments = db
        .get_enrollments_by_vendor("speechmatics")
        .map_err(|e| e.to_string())?;
    Ok(enrollments
        .into_iter()
        .filter(|e| !e.profile_name.trim().is_empty() && !e.identifiers.is_empty())
        .map(|e| Enrollment {
            label: e.profile_name,
            identifiers: e.identifiers,
        })
        .collect())
}

fn persist_speakers_result(
    v: &Value,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
) {
    if let Some(buf) = live_buffer {
        buf.queue_speakers_result(v.clone());
        return;
    }
    persist_speakers_result_db(v, meeting_id, db);
}

fn persist_speakers_result_db(v: &Value, meeting_id: &str, db: &Arc<DbHandle>) {
    let Some(items) = v["speakers"].as_array() else {
        return;
    };
    for item in items {
        let Some(label) = item["label"].as_str() else {
            continue;
        };
        let identifiers = item["speaker_identifiers"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if identifiers.is_empty() {
            continue;
        }
        let Ok(Some(speaker)) = db.get_speaker_by_label(meeting_id, label) else {
            continue;
        };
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
        for identifier in identifiers {
            let _ = db.insert_voice_profile_identifier(&profile_id, "speechmatics", &identifier);
        }
    }
}

/// After live transcript rows are persisted from RAM, applies queued
/// `SpeakersResult` payloads now that `speaker` rows exist in SQLite.
pub fn replay_pending_speaker_results(
    db: &Arc<DbHandle>,
    meeting_id: &str,
    buffer: &LiveTranscriptBuffer,
) {
    for v in buffer.take_pending_speaker_results() {
        persist_speakers_result_db(&v, meeting_id, db);
    }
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
                },
            );
        }
        Err(e) => eprintln!("[lumen] insert_transcript_segment: {e}"),
    }
}

fn emit_partial(v: &Value, meeting_id: &str, app: &tauri::AppHandle) {
    let meta = &v["metadata"];
    let start_ms = (meta["start_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let end_ms = (meta["end_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let text = meta["transcript"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return;
    }

    let lang = v["results"]
        .as_array()
        .and_then(|r| r.iter().find(|w| w["type"] == "word"))
        .and_then(|w| w["alternatives"][0]["language"].as_str())
        .unwrap_or("en")
        .to_string();
    emit_nonblocking(
        app,
        "transcript-partial",
        TranscriptPartialEvent {
            meeting_id: meeting_id.to_string(),
            start_ms,
            end_ms,
            text,
            language: lang,
            speaker_id: None,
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
