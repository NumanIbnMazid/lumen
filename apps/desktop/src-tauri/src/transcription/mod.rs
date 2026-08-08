//! Live streaming transcription — **Speechmatics** (default), **Soniox**, and
//! **ElevenLabs** real-time WebSocket backends, selected by the
//! `live_transcription_backend` setting (managed cloud or per-user BYO).
//! Post-meeting batch ASR + summarization lives in [`crate::speechmatics_batch`].

pub mod elevenlabs;
pub mod live_common;
#[cfg(test)]
mod live_vendor_conditions;
#[cfg(test)]
mod live_vendor_session;
pub mod local;
pub mod moonshine;
pub mod relay;
pub mod soniox;
pub mod speechmatics;

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::JoinHandle,
};

use serde::Serialize;
use tauri::Emitter;
use thiserror::Error;

use crate::{
    audio::AudioRingBuffer, db::DbHandle, ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::LiveTranscriptBuffer,
};

fn configure_ring_hard_limit(ring: &AudioRingBuffer, native_rate: u32) {
    // A ring can outlive a failed kickoff. Never let a prior session's
    // producer-drop counter leak into the next meeting's evidence.
    let _ = ring.take_hard_limit_dropped_samples();
    let ceiling_seconds = live_common::uplink_ring_ceiling_seconds(0.0);
    let samples = (ceiling_seconds * native_rate.max(1) as f64).ceil() as usize;
    ring.set_hard_limit_samples(samples);
}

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
    /// Wall-clock ms since Unix epoch at emit — aligned to JS on receive.
    pub server_emitted_at_ms: i64,
}

// ---------------------------------------------------------------------------
// Handle
// ---------------------------------------------------------------------------

pub struct TranscriptionHandle {
    stop_tx: Mutex<Option<mpsc::SyncSender<()>>>,
    join: Mutex<Option<JoinHandle<()>>>,
    active_backend: Arc<Mutex<Option<String>>>,
    /// True while a background thread is minting a cloud token / opening Speechmatics.
    kickoff_in_flight: AtomicBool,
}

impl TranscriptionHandle {
    pub fn new() -> Self {
        Self {
            stop_tx: Mutex::new(None),
            join: Mutex::new(None),
            active_backend: Arc::new(Mutex::new(None)),
            kickoff_in_flight: AtomicBool::new(false),
        }
    }

    /// Reserves a single kick-off attempt (managed cloud mint + WS handshake runs off-thread).
    pub fn try_begin_kickoff(&self) -> bool {
        if self.active_backend().is_some() {
            return false;
        }
        !self.kickoff_in_flight.swap(true, Ordering::SeqCst)
    }

    pub fn end_kickoff(&self) {
        self.kickoff_in_flight.store(false, Ordering::SeqCst);
    }

    pub fn kickoff_in_flight(&self) -> bool {
        self.kickoff_in_flight.load(Ordering::SeqCst)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_speechmatics<R: tauri::Runtime>(
        &self,
        app: tauri::AppHandle<R>,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        api_key: String,
        managed_wss_url: Option<String>,
        speechmatics_region: String,
        live_caption_mode: String,
        live_transcript_max_delay: f64,
        transcript_mode: String,
        speaker_match_threshold: f32,
        max_speakers: u32,
        uplink: LiveTranscriptUplinkSettings,
        db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }

        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);
        configure_ring_hard_limit(&ring, native_rate);

        *self.active_backend.lock().unwrap() = Some("speechmatics".to_string());
        let _ = app.emit("transcription-backend-changed", "speechmatics");

        let streamer = speechmatics::SpeechmaticsStreamer::new(
            api_key,
            managed_wss_url,
            speechmatics_region,
            live_caption_mode,
            live_transcript_max_delay,
            transcript_mode,
            speaker_match_threshold,
            max_speakers,
            uplink,
        );
        let handle = std::thread::spawn(move || {
            streamer.run(
                app,
                meeting_id,
                ring,
                native_rate,
                language,
                db,
                live_buffer,
                rx,
            );
        });

        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    /// Starts the **Soniox** direct real-time streamer on a worker thread. Mirrors
    /// `start_speechmatics`: same ring/live-buffer wiring, so the frontend
    /// renders a Soniox session identically. `api_key` may be a BYO master key
    /// or a managed, scoped temporary key.
    /// Generic over the Tauri runtime purely so the stop-wedge injector can
    /// drive the *real* `start_soniox` → `stop_and_join` pair under the mock
    /// runtime. The production call sites infer `Wry` and are unchanged; without
    /// this the only bound that keeps the streamer slot from leaking forever
    /// could not be tested through the handle that owns it.
    #[allow(clippy::too_many_arguments)]
    pub fn start_soniox<R: tauri::Runtime>(
        &self,
        app: tauri::AppHandle<R>,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        api_key: String,
        managed_wss_url: Option<String>,
        uplink: LiveTranscriptUplinkSettings,
        endpointing: Option<crate::cloud::types::SonioxEndpointing>,
        renewal: crate::cloud::types::LiveCredentialRenewal,
        db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);
        configure_ring_hard_limit(&ring, native_rate);

        *self.active_backend.lock().unwrap() = Some("soniox".to_string());
        let _ = app.emit("transcription-backend-changed", "soniox");

        let streamer =
            soniox::SonioxStreamer::new(api_key, managed_wss_url, uplink, endpointing, renewal);
        let handle = std::thread::spawn(move || {
            streamer.run(
                app,
                meeting_id,
                ring,
                native_rate,
                language,
                db,
                live_buffer,
                rx,
            );
        });

        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    /// Starts the **ElevenLabs** Scribe v2 Realtime streamer. Same wiring as the
    /// other backends; sets `active_backend = "elevenlabs"` for the indicator.
    #[allow(clippy::too_many_arguments)]
    pub fn start_elevenlabs<R: tauri::Runtime>(
        &self,
        app: tauri::AppHandle<R>,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        auth: elevenlabs::ElevenLabsAuth,
        managed_wss_url: Option<String>,
        uplink: LiveTranscriptUplinkSettings,
        renewal: crate::cloud::types::LiveCredentialRenewal,
        db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);
        configure_ring_hard_limit(&ring, native_rate);

        *self.active_backend.lock().unwrap() = Some("elevenlabs".to_string());
        let _ = app.emit("transcription-backend-changed", "elevenlabs");

        let streamer =
            elevenlabs::ElevenLabsStreamer::from_auth(auth, managed_wss_url, uplink, renewal);
        let handle = std::thread::spawn(move || {
            streamer.run(
                app,
                meeting_id,
                ring,
                native_rate,
                language,
                db,
                live_buffer,
                rx,
            );
        });

        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    /// Starts the **local** on-device zipformer streamer (LUM-0210). No API key,
    /// no network — the decoder runs in-process via `ort`. Sets
    /// `active_backend = "local"` for the indicator.
    #[allow(clippy::too_many_arguments)]
    pub fn start_local<R: tauri::Runtime>(
        &self,
        app: tauri::AppHandle<R>,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);
        configure_ring_hard_limit(&ring, native_rate);

        *self.active_backend.lock().unwrap() = Some("local".to_string());
        let _ = app.emit("transcription-backend-changed", "local");

        let streamer = local::LocalStreamer::new(language.clone());
        let handle = std::thread::spawn(move || {
            streamer.run(
                app,
                meeting_id,
                ring,
                native_rate,
                language,
                db,
                live_buffer,
                rx,
            );
        });

        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    /// Starts the **moonshine** on-device streamer (LUM-0211). Also no API key,
    /// no network — runs via `libmoonshine` FFI. Sets `active_backend =
    /// "moonshine"` for the indicator. Kept behind the same `local` auth mode
    /// (no credential) so contracts need no second offline value.
    #[allow(clippy::too_many_arguments)]
    pub fn start_moonshine<R: tauri::Runtime>(
        &self,
        app: tauri::AppHandle<R>,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);
        configure_ring_hard_limit(&ring, native_rate);

        *self.active_backend.lock().unwrap() = Some("moonshine".to_string());
        let _ = app.emit("transcription-backend-changed", "moonshine");

        let streamer = moonshine::MoonshineStreamer::new(language.clone());
        let handle = std::thread::spawn(move || {
            streamer.run(
                app,
                meeting_id,
                ring,
                native_rate,
                language,
                db,
                live_buffer,
                rx,
            );
        });

        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    /// Starts the **Lumen relay** fallback client for a server-proxy vendor.
    /// The desktop holds no vendor key — only the single-use relay
    /// ticket. `active_backend` is set to the actual vendor for the indicator.
    #[allow(clippy::too_many_arguments)]
    pub fn start_relay<R: tauri::Runtime>(
        &self,
        app: tauri::AppHandle<R>,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        relay_wss_url: String,
        relay_ticket: String,
        vendor: String,
        uplink: LiveTranscriptUplinkSettings,
        db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    ) -> Result<(), TranscriptionError> {
        let mut tx_guard = self.stop_tx.lock().unwrap();
        if tx_guard.is_some() {
            return Err(TranscriptionError::AlreadyRunning);
        }
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        *tx_guard = Some(tx);
        drop(tx_guard);
        configure_ring_hard_limit(&ring, native_rate);

        *self.active_backend.lock().unwrap() = Some(vendor.clone());
        let _ = app.emit("transcription-backend-changed", vendor.clone());

        let streamer = relay::RelayStreamer::new(relay_wss_url, relay_ticket, vendor, uplink);
        let handle = std::thread::spawn(move || {
            streamer.run(app, meeting_id, ring, native_rate, db, live_buffer, rx);
        });
        *self.join.lock().unwrap() = Some(handle);
        Ok(())
    }

    /// Stops the Speechmatics thread and **joins** it so the live transcript buffer is quiescent.
    pub fn stop_and_join(&self) {
        let tx = self.stop_tx.lock().unwrap().take();
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
        let join = self.join.lock().unwrap().take();
        if let Some(h) = join {
            let _ = h.join();
        }
        *self.active_backend.lock().unwrap() = None;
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

#[cfg(test)]
mod kickoff_latch_tests {
    use super::TranscriptionHandle;

    #[test]
    fn only_the_first_kickoff_reserves_while_in_flight() {
        let h = TranscriptionHandle::new();
        // First caller wins the reservation.
        assert!(h.try_begin_kickoff());
        assert!(h.kickoff_in_flight());
        // A second concurrent kickoff (Record double-click, or start_recording's
        // Rust kickoff racing the start_transcription fallback) is refused — this
        // is what stops a duplicate live session / duplicate WS handshake.
        assert!(!h.try_begin_kickoff());
    }

    #[test]
    fn end_kickoff_re_arms_when_no_backend_started() {
        let h = TranscriptionHandle::new();
        assert!(h.try_begin_kickoff());
        // Kickoff finished WITHOUT a backend coming up (missing key / token mint
        // failure): a later deliberate retry must be allowed (the "second chance"
        // the frontend relies on when the user configures a key then hits Record).
        h.end_kickoff();
        assert!(!h.kickoff_in_flight());
        assert!(h.try_begin_kickoff());
    }

    #[test]
    fn a_running_backend_blocks_a_new_kickoff_even_after_end_kickoff() {
        let h = TranscriptionHandle::new();
        assert!(h.try_begin_kickoff());
        // Streamer came up: active_backend is set, then the in-flight flag clears.
        *h.active_backend.lock().unwrap() = Some("speechmatics".to_string());
        h.end_kickoff();
        // kickoff_in_flight is false now, but a LIVE backend must still refuse a
        // second kickoff via the guard's active_backend arm.
        assert!(!h.kickoff_in_flight());
        assert!(!h.try_begin_kickoff());
    }
}

#[cfg(test)]
mod reconnect_injector;

#[cfg(test)]
mod socket_test_support;

#[cfg(test)]
mod stop_wedge_injector;
