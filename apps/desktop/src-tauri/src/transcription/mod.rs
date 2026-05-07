pub mod speechmatics;

use std::{
    sync::{mpsc, Arc, Mutex},
    thread::JoinHandle,
    time::Duration,
};

use serde::Serialize;
use tauri::Emitter;
use thiserror::Error;

use crate::{asr::TranscriptionBackend, audio::AudioRingBuffer, db::DbHandle};

// Latency tuning for chunk-based backends (Whisper/Voxtral).
// 600 ms chunks materially improve "live feel" versus 1.0 s while still
// providing enough context for phrase-level accuracy.
const LIVE_CHUNK_MS: u64 = 500;
// On stop, flush even short tails so final words appear quickly.
const MIN_TAIL_MS: u64 = 80;
// Worker wake cadence when waiting for enough buffered audio.
const IDLE_POLL_MS: u64 = 10;

#[derive(Debug, Error)]
#[allow(dead_code)]
pub enum TranscriptionError {
    #[error("already transcribing")]
    AlreadyRunning,
    #[error("not transcribing")]
    NotRunning,
    #[error("asr error: {0}")]
    Asr(String),
    #[error("db: {0}")]
    Db(#[from] crate::db::DbError),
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
        Self {
            stop_tx: Mutex::new(None),
            join: Mutex::new(None),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        app: tauri::AppHandle,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_sample_rate: u32,
        language: Option<String>,
        model: Option<String>,
        asr: Arc<dyn TranscriptionBackend>,
        db: Arc<DbHandle>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }

        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);

        let chunk_samples = ((LIVE_CHUNK_MS as f32 / 1000.0) * native_sample_rate as f32) as usize;
        let min_samples = ((MIN_TAIL_MS as f32 / 1000.0) * native_sample_rate as f32) as usize;
        let model_name = model.unwrap_or_else(|| "small".to_string());

        let handle = std::thread::spawn(move || {
            let mut chunk_offset_s = 0.0_f64;
            // Emit the first backend error; suppress repeats to avoid UI spam.
            let mut error_emitted = false;

            loop {
                match rx.try_recv() {
                    Ok(_) | Err(mpsc::TryRecvError::Disconnected) => {
                        let tail = ring.drain_all();
                        if tail.len() >= min_samples {
                            match asr.transcribe(
                                &tail,
                                native_sample_rate,
                                language.as_deref(),
                                &model_name,
                            ) {
                                Ok(segs) => {
                                    save_and_emit(&segs, chunk_offset_s, &meeting_id, &db, &app)
                                }
                                Err(e) => {
                                    eprintln!("[lumen] transcription error (tail): {e}");
                                    if !error_emitted {
                                        let _ = app.emit("transcription-error", &e);
                                    }
                                }
                            }
                        }
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }

                if let Some(chunk) = ring.try_drain_chunk(chunk_samples) {
                    match asr.transcribe(
                        &chunk,
                        native_sample_rate,
                        language.as_deref(),
                        &model_name,
                    ) {
                        Ok(segs) => save_and_emit(&segs, chunk_offset_s, &meeting_id, &db, &app),
                        Err(e) => {
                            eprintln!("[lumen] transcription error: {e}");
                            if !error_emitted {
                                let _ = app.emit("transcription-error", &e);
                                error_emitted = true;
                            }
                        }
                    }
                    chunk_offset_s += chunk_samples as f64 / native_sample_rate as f64;
                } else {
                    std::thread::sleep(Duration::from_millis(IDLE_POLL_MS));
                }
            }
        });

        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_speechmatics(
        &self,
        app: tauri::AppHandle,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        api_key: String,
        db: Arc<DbHandle>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }

        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);

        let streamer = speechmatics::SpeechmaticsStreamer::new(api_key);
        let handle = std::thread::spawn(move || {
            streamer.run(app, meeting_id, ring, native_rate, language, db, rx);
        });

        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    pub fn stop(&self) {
        let tx = self.stop_tx.lock().unwrap().take();
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
        // Detach join — the worker may be inside a blocking whisper-rs call.
        // Remaining segments arrive via Tauri events once it finishes.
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

fn save_and_emit(
    segs: &[crate::asr::Segment],
    chunk_offset_s: f64,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    app: &tauri::AppHandle,
) {
    for seg in segs {
        let start_ms = ((chunk_offset_s + seg.start_s) * 1000.0) as i64;
        let end_ms = ((chunk_offset_s + seg.end_s) * 1000.0) as i64;

        match db.insert_transcript_segment(
            meeting_id,
            start_ms,
            end_ms,
            &seg.text,
            Some(&seg.language),
            None,
        ) {
            Ok(row) => {
                if let Err(e) = app.emit(
                    "transcript-segment",
                    TranscriptSegmentEvent {
                        id: row.id,
                        meeting_id: meeting_id.to_string(),
                        start_ms,
                        end_ms,
                        text: seg.text.clone(),
                        language: seg.language.clone(),
                    },
                ) {
                    eprintln!("[lumen] transcript-segment emit failed: {e}");
                }
            }
            Err(e) => eprintln!("[lumen] insert_transcript_segment failed: {e}"),
        }
    }
}
