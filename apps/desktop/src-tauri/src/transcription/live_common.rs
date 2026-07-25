//! Shared scaffolding for the alternate live-STT streamers (Soniox, ElevenLabs).
//! The mature Speechmatics streamer predates this and keeps its own copies; new
//! backends build on these so the audio-path constants, event shapes, and
//! backpressure math stay identical across vendors.

use serde::Serialize;
use tauri::Emitter;

/// PCM frame size fed to every uplink. Matches the mixer tick and Speechmatics.
pub const FRAME_MS: u64 = 20;
/// Slow safety wake so backlog management + stop still run during long silences.
pub const SAFETY_WAKE_MS: u64 = 200;

/// Tauri `transcript-segment` payload — identical JSON to the Speechmatics
/// streamer's so the frontend listener is reused verbatim across vendors.
#[derive(Clone, Serialize)]
pub struct SegmentEvent {
    pub id: String,
    pub meeting_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub language: String,
    pub speaker_id: Option<String>,
    pub server_emitted_at_ms: i64,
}

/// Tauri `transcript-partial` payload (same shape, minus the row id).
#[derive(Clone, Serialize)]
pub struct PartialEvent {
    pub meeting_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub language: String,
    pub speaker_id: Option<String>,
    pub server_emitted_at_ms: i64,
}

pub fn wall_clock_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Emit off the async runtime so a stop-time worker join can never deadlock the
/// WebView (the same guard the Speechmatics streamer uses for finals).
pub fn emit_nonblocking<R: tauri::Runtime, S: Serialize + Send + 'static + Clone>(
    app: &tauri::AppHandle<R>,
    event: &'static str,
    payload: S,
) {
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = app.emit(event, payload);
    });
}

pub fn seconds_to_frames(seconds: f64) -> usize {
    ((seconds * 1000.0) / FRAME_MS as f64).ceil().max(1.0) as usize
}

pub fn duration_ms_to_frames(ms: f64) -> usize {
    (ms / FRAME_MS as f64).ceil().max(1.0) as usize
}

/// Bounded exponential backoff, capped at 8 s (matches Speechmatics).
pub fn reconnect_backoff_ms(attempt: u32) -> u64 {
    let base = 500u64;
    base.saturating_mul(1 << (attempt.saturating_sub(1)).min(4))
        .min(8_000)
}

/// Resample native-rate i16 PCM to 16 kHz mono little-endian i16 bytes — the raw
/// `s16le`/`pcm_16000` payload every vendor here consumes. 16 kHz passes through.
pub fn pcm16le_bytes(samples: &[i16], native_rate: u32) -> Vec<u8> {
    if native_rate == 16_000 {
        return samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    }
    crate::audio::resample_to_16k(samples, native_rate)
        .iter()
        .flat_map(|&s| {
            let i = (s * 32767.0).clamp(-32768.0, 32767.0) as i16;
            i.to_le_bytes()
        })
        .collect()
}

/// A generic auth-error classifier: 4xx/auth messages must not be retried.
pub fn is_auth_error(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("401")
        || e.contains("403")
        || e.contains("unauthorized")
        || e.contains("invalid api key")
        || e.contains("api key")
        || e.contains("auth")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_is_bounded_exponential() {
        assert_eq!(reconnect_backoff_ms(1), 500);
        assert_eq!(reconnect_backoff_ms(5), 8_000);
        assert_eq!(reconnect_backoff_ms(9), 8_000);
    }

    #[test]
    fn pcm_passes_through_16k() {
        let s = [0i16, 32767, -32768];
        let b = pcm16le_bytes(&s, 16_000);
        assert_eq!(b.len(), 6);
        assert_eq!(&b[2..4], &32767i16.to_le_bytes());
    }

    #[test]
    fn auth_errors_classified() {
        assert!(is_auth_error("HTTP 401 Unauthorized"));
        assert!(!is_auth_error("connection reset"));
    }
}
