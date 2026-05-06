use std::{
    sync::{mpsc, Arc, Mutex},
    thread::JoinHandle,
    time::Duration,
};

use base64::Engine as _;
use serde::Serialize;
use tauri::Emitter;
use thiserror::Error;

use crate::{audio::AudioRingBuffer, db::DbHandle};

#[derive(Debug, Error)]
#[allow(dead_code)]
pub enum TranscriptionError {
    #[error("already transcribing")]
    AlreadyRunning,
    #[error("not transcribing")]
    NotRunning,
    #[error("sidecar unavailable")]
    NoSidecar,
    #[error("http: {0}")]
    Http(String),
    #[error("db: {0}")]
    Db(#[from] crate::db::DbError),
}

// ---------------------------------------------------------------------------
// Sidecar request / response — mirrors lumen_ai/api/transcribe.py
// ---------------------------------------------------------------------------

#[derive(serde::Serialize)]
struct TranscribeRequest<'a> {
    audio_b64: &'a str,
    sample_rate: u32,
    language: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<&'a str>,
}

#[derive(serde::Deserialize)]
struct SegmentOut {
    text: String,
    start_s: f64,
    end_s: f64,
    language: String,
}

#[derive(serde::Deserialize)]
struct TranscribeResponse {
    segments: Vec<SegmentOut>,
}

// ---------------------------------------------------------------------------
// Tauri event payload
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
pub struct TranscriptSegmentEvent {
    pub id: String,
    pub meeting_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub language: String,
}

// ---------------------------------------------------------------------------
// Handle
// ---------------------------------------------------------------------------

pub struct TranscriptionHandle {
    stop_tx: Mutex<Option<mpsc::SyncSender<()>>>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl TranscriptionHandle {
    pub fn new() -> Self {
        Self { stop_tx: Mutex::new(None), join: Mutex::new(None) }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        app: tauri::AppHandle,
        meeting_id: String,
        sidecar_base_url: String,
        ring: Arc<AudioRingBuffer>,
        native_sample_rate: u32,
        language: Option<String>,
        model: Option<String>,
        db: Arc<DbHandle>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }

        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);

        // 1.5-second chunks for low-latency live captions. Whisper-base can
        // handle this reliably for clear speech; reduce to 1.0 if you have
        // a faster machine or need even tighter turnaround.
        let chunk_samples = (1.5 * native_sample_rate as f32) as usize;
        // Minimum chunk to transcribe on stop (0.5 s).
        let min_samples = (0.5 * native_sample_rate as f32) as usize;

        let handle = std::thread::spawn(move || {
            let mut chunk_offset_s = 0.0_f64;

            loop {
                match rx.try_recv() {
                    Ok(_) | Err(mpsc::TryRecvError::Disconnected) => {
                        // Drain remaining audio before exit.
                        let tail = ring.drain_all();
                        if tail.len() >= min_samples {
                            if let Ok(segs) = transcribe_samples(
                                &tail, &sidecar_base_url, native_sample_rate,
                                language.as_deref(), model.as_deref(),
                            ) {
                                save_and_emit(&segs, chunk_offset_s, &meeting_id, &db, &app);
                            }
                        }
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }

                if let Some(chunk) = ring.try_drain_chunk(chunk_samples) {
                    if let Ok(segs) = transcribe_samples(
                        &chunk, &sidecar_base_url, native_sample_rate,
                        language.as_deref(), model.as_deref(),
                    ) {
                        save_and_emit(&segs, chunk_offset_s, &meeting_id, &db, &app);
                    }
                    chunk_offset_s += chunk_samples as f64 / native_sample_rate as f64;
                } else {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });

        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    pub fn stop(&self) {
        // Send the stop signal so the worker exits at its next loop iteration.
        let tx = self.stop_tx.lock().unwrap().take();
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
        // Detach the join — the worker may still be inside a blocking HTTP
        // transcribe call (up to 30s) and will also do one final drain
        // transcribe before exiting. We don't want stop_transcription to block
        // the UI on that work; remaining segments arrive via Tauri events.
        let join = self.join.lock().unwrap().take();
        if let Some(h) = join {
            std::thread::spawn(move || {
                h.join().ok();
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn transcribe_samples(
    samples: &[i16],
    base_url: &str,
    sample_rate: u32,
    language: Option<&str>,
    model: Option<&str>,
) -> Result<Vec<SegmentOut>, String> {
    let b64 = base64::engine::general_purpose::STANDARD.encode(
        // Encode as little-endian i16 bytes.
        samples.iter().flat_map(|&s| s.to_le_bytes()).collect::<Vec<_>>(),
    );
    let body = TranscribeRequest { audio_b64: &b64, sample_rate, language, model };
    let resp = reqwest::blocking::Client::new()
        .post(format!("{base_url}/transcribe"))
        .json(&body)
        .timeout(Duration::from_secs(30))
        .send()
        .map_err(|e| e.to_string())?
        .json::<TranscribeResponse>()
        .map_err(|e| e.to_string())?;
    Ok(resp.segments)
}

fn save_and_emit(
    segs: &[SegmentOut],
    chunk_offset_s: f64,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    app: &tauri::AppHandle,
) {
    for seg in segs {
        let start_ms = ((chunk_offset_s + seg.start_s) * 1000.0) as i64;
        let end_ms = ((chunk_offset_s + seg.end_s) * 1000.0) as i64;

        match db.insert_transcript_segment(
            meeting_id, start_ms, end_ms, &seg.text,
            Some(&seg.language), None,
        ) {
            Ok(row) => {
                if let Err(e) = app.emit("transcript-segment", TranscriptSegmentEvent {
                    id: row.id,
                    meeting_id: meeting_id.to_string(),
                    start_ms,
                    end_ms,
                    text: seg.text.clone(),
                    language: seg.language.clone(),
                }) {
                    eprintln!("[lumen] transcript-segment emit failed: {e}");
                }
            }
            Err(e) => eprintln!("[lumen] insert_transcript_segment failed: {e}"),
        }
    }
}
