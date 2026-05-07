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
// 500 ms chunks materially improve "live feel" for local backends while still
// providing enough context for phrase-level accuracy.
const LIVE_CHUNK_MS: u64 = 500;
// Whisper benefits from slightly more context than 500ms for better word
// stability, while still remaining near real-time.
const WHISPER_CHUNK_MS: u64 = 650;
// Voxtral is network-bound and request-rate limited, so a slightly larger
// chunk reduces queue buildup and keeps end-to-end lag bounded.
const VOXTRAL_CHUNK_MS: u64 = 800;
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
    pub speaker_id: Option<String>,
}

#[derive(Clone)]
struct PendingSentence {
    start_ms: i64,
    end_ms: i64,
    text: String,
    language: String,
}

// ---------------------------------------------------------------------------
// Handle
// ---------------------------------------------------------------------------

pub struct TranscriptionHandle {
    stop_tx: Mutex<Option<mpsc::SyncSender<()>>>,
    join: Mutex<Option<JoinHandle<()>>>,
    active_backend: Arc<Mutex<Option<String>>>,
}

impl TranscriptionHandle {
    pub fn new() -> Self {
        Self {
            stop_tx: Mutex::new(None),
            join: Mutex::new(None),
            active_backend: Arc::new(Mutex::new(None)),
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

        let initial_backend = asr.active_backend_label();
        let live_chunk_ms = match initial_backend {
            "voxtral" => VOXTRAL_CHUNK_MS,
            "whisper" => WHISPER_CHUNK_MS,
            _ => LIVE_CHUNK_MS,
        };
        let chunk_samples = ((live_chunk_ms as f32 / 1000.0) * native_sample_rate as f32) as usize;
        let min_samples = ((MIN_TAIL_MS as f32 / 1000.0) * native_sample_rate as f32) as usize;
        let model_name = model.unwrap_or_else(|| "small".to_string());
        let active_backend_state = Arc::clone(&self.active_backend);
        *active_backend_state.lock().unwrap() = Some(asr.active_backend_label().to_string());
        let _ = app.emit(
            "transcription-backend-changed",
            asr.active_backend_label().to_string(),
        );
        let active_backend_state_for_thread = Arc::clone(&active_backend_state);

        let handle = std::thread::spawn(move || {
            let mut chunk_offset_s = 0.0_f64;
            // Emit the first backend error; suppress repeats to avoid UI spam.
            let mut error_emitted = false;
            let mut last_backend_label = asr.active_backend_label().to_string();
            let mut whisper_sentence_pending: Option<PendingSentence> = None;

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
                                    save_and_emit(
                                        &segs,
                                        chunk_offset_s,
                                        &meeting_id,
                                        &db,
                                        &app,
                                        &mut whisper_sentence_pending,
                                        asr.active_backend_label(),
                                        &model_name,
                                    )
                                }
                                Err(e) => {
                                    eprintln!("[lumen] transcription error (tail): {e}");
                                    if !error_emitted {
                                        let _ = app.emit("transcription-error", &e);
                                    }
                                }
                            }
                            let now_backend = asr.active_backend_label().to_string();
                            if now_backend != last_backend_label {
                                let _ = app.emit("transcription-backend-changed", now_backend.clone());
                                if let Ok(mut guard) = active_backend_state_for_thread.lock() {
                                    *guard = Some(now_backend.clone());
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
                        Ok(segs) => save_and_emit(
                            &segs,
                            chunk_offset_s,
                            &meeting_id,
                            &db,
                            &app,
                            &mut whisper_sentence_pending,
                            asr.active_backend_label(),
                            &model_name,
                        ),
                        Err(e) => {
                            eprintln!("[lumen] transcription error: {e}");
                            if !error_emitted {
                                let _ = app.emit("transcription-error", &e);
                                error_emitted = true;
                            }
                        }
                    }
                    let now_backend = asr.active_backend_label().to_string();
                    if now_backend != last_backend_label {
                        let _ = app.emit("transcription-backend-changed", now_backend.clone());
                        if let Ok(mut guard) = active_backend_state_for_thread.lock() {
                            *guard = Some(now_backend.clone());
                        }
                        last_backend_label = now_backend;
                    }
                    chunk_offset_s += chunk_samples as f64 / native_sample_rate as f64;
                } else {
                    std::thread::sleep(Duration::from_millis(IDLE_POLL_MS));
                }
            }

            flush_pending_sentence(&mut whisper_sentence_pending, &meeting_id, &db, &app);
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

        *self.active_backend.lock().unwrap() = Some("speechmatics".to_string());
        let _ = app.emit("transcription-backend-changed", "speechmatics");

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
        *self.active_backend.lock().unwrap() = None;
    }

    pub fn active_backend(&self) -> Option<String> {
        self.active_backend.lock().unwrap().clone()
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
    whisper_sentence_pending: &mut Option<PendingSentence>,
    active_backend: &str,
    model_name: &str,
) {
    let whisper_small_mode = active_backend == "whisper" && model_name == "small";

    for seg in segs {
        let start_ms = ((chunk_offset_s + seg.start_s) * 1000.0) as i64;
        let end_ms = ((chunk_offset_s + seg.end_s) * 1000.0) as i64;
        let text = seg.text.trim();
        if text.is_empty() {
            continue;
        }

        if !whisper_small_mode {
            flush_pending_sentence(whisper_sentence_pending, meeting_id, db, app);
            insert_and_emit_segment(meeting_id, start_ms, end_ms, text, &seg.language, db, app);
            continue;
        }

        let should_emit_now = if let Some(pending) = whisper_sentence_pending.as_mut() {
            if !pending.text.is_empty() {
                pending.text.push(' ');
            }
            pending.text.push_str(text);
            pending.end_ms = end_ms;
            pending.language = seg.language.clone();

            is_sentence_boundary(&pending.text)
                || sentence_word_count(&pending.text) >= 7
                || pending.end_ms - pending.start_ms >= 3800
        } else {
            *whisper_sentence_pending = Some(PendingSentence {
                start_ms,
                end_ms,
                text: text.to_string(),
                language: seg.language.clone(),
            });
            false
        };

        if should_emit_now {
            flush_pending_sentence(whisper_sentence_pending, meeting_id, db, app);
        }
    }
}

fn flush_pending_sentence(
    pending: &mut Option<PendingSentence>,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    app: &tauri::AppHandle,
) {
    let Some(seg) = pending.take() else {
        return;
    };
    let text = seg.text.trim();
    if text.is_empty() {
        return;
    }
    insert_and_emit_segment(meeting_id, seg.start_ms, seg.end_ms, text, &seg.language, db, app);
}

fn insert_and_emit_segment(
    meeting_id: &str,
    start_ms: i64,
    end_ms: i64,
    text: &str,
    language: &str,
    db: &Arc<DbHandle>,
    app: &tauri::AppHandle,
) {
    match db.insert_transcript_segment(meeting_id, start_ms, end_ms, text, Some(language), None) {
        Ok(row) => {
            if let Err(e) = app.emit(
                "transcript-segment",
                TranscriptSegmentEvent {
                    id: row.id,
                    meeting_id: meeting_id.to_string(),
                    start_ms,
                    end_ms,
                    text: text.to_string(),
                    language: language.to_string(),
                    speaker_id: row.speaker_id,
                },
            ) {
                eprintln!("[lumen] transcript-segment emit failed: {e}");
            }
        }
        Err(e) => eprintln!("[lumen] insert_transcript_segment failed: {e}"),
    }
}

fn sentence_word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

fn is_sentence_boundary(text: &str) -> bool {
    let t = text.trim_end();
    t.ends_with('.') || t.ends_with('!') || t.ends_with('?') || t.ends_with('…')
}
