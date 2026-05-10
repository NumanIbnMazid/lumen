//! Live streaming transcription — **Speechmatics** real-time WebSocket.
//! Post-meeting batch ASR + summarization lives in [`crate::speechmatics_batch`].

pub mod speechmatics;

use std::{
    sync::{mpsc, Arc, Mutex},
    thread::JoinHandle,
};

use serde::Serialize;
use tauri::Emitter;
use thiserror::Error;

use crate::{audio::AudioRingBuffer, db::DbHandle};

#[derive(Debug, Error)]
pub enum TranscriptionError {
    #[error("already transcribing")]
    AlreadyRunning,
    #[error("not transcribing")]
    #[allow(dead_code)]
    NotRunning,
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

    pub fn start_speechmatics(
        &self,
        app: tauri::AppHandle,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        api_key: String,
        speechmatics_region: String,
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

        let streamer = speechmatics::SpeechmaticsStreamer::new(api_key, speechmatics_region);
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
