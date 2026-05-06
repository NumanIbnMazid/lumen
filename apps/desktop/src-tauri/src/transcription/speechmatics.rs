use std::sync::{mpsc, Arc};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tauri::Emitter;
use tokio_tungstenite::tungstenite::{
    client::IntoClientRequest,
    http::header::{HeaderValue, AUTHORIZATION},
    Message,
};

use super::TranscriptSegmentEvent;
use crate::{audio::AudioRingBuffer, db::DbHandle};

const ENDPOINT: &str = "wss://eu2.rt.speechmatics.com/v2";
// Send audio every 60 ms. The mixer emits at a 20 ms tick, so this is 3
// mixer ticks per frame — small enough to keep end-to-end latency tight,
// big enough that WebSocket framing overhead stays negligible.
const FRAME_MS: u64 = 60;

pub struct SpeechmaticsStreamer {
    api_key: String,
}

impl SpeechmaticsStreamer {
    pub fn new(api_key: String) -> Self {
        Self { api_key }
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
            db,
            stop_rx,
        )) {
            eprintln!("[lumen] Speechmatics: {e}");
            let _ = app.emit("transcription-error", e);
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
    db: Arc<DbHandle>,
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

    // Build the WebSocket upgrade request with the auth header.
    let mut request = ENDPOINT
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
                    "enable_partials": false,
                    // Lower max_delay = lower end-to-end latency; "flexible"
                    // mode lets Speechmatics extend slightly when the model
                    // is mid-token, so we keep accuracy without paying a
                    // full second of buffering.
                    "max_delay": 0.7,
                    "max_delay_mode": "flexible"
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
                // Forward a frame of audio to Speechmatics.
                if let Some(samples) = ring.try_drain_chunk(frame_samples) {
                    ws_tx
                        .send(Message::Binary(pcm_to_bytes(
                            &crate::asr::resample_to_16k(&samples, native_rate),
                        )))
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
                            .send(Message::Binary(pcm_to_bytes(
                                &crate::asr::resample_to_16k(&tail, native_rate),
                            )))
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
                                emit_segment(&v, &meeting_id, &db, &app);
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

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn emit_segment(v: &Value, meeting_id: &str, db: &Arc<DbHandle>, app: &tauri::AppHandle) {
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

    match db.insert_transcript_segment(meeting_id, start_ms, end_ms, &text, Some(&lang), None) {
        Ok(row) => {
            let _ = app.emit(
                "transcript-segment",
                TranscriptSegmentEvent {
                    id: row.id,
                    meeting_id: meeting_id.to_string(),
                    start_ms,
                    end_ms,
                    text,
                    language: lang,
                },
            );
        }
        Err(e) => eprintln!("[lumen] insert_transcript_segment: {e}"),
    }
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
