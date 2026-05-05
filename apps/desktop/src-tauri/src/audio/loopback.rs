// Phase 1b stub — system audio loopback via ScreenCaptureKit.
//
// Real implementation is deferred to Phase 1b. This stub is intentionally
// silent (all-zero samples) so the mic pipeline can be developed and tested
// independently. Remove this file and replace with the ScreenCaptureKit
// integration when ready.

/// Returns 0.0 — no system audio is captured in Phase 1.
#[allow(dead_code)]
pub fn system_audio_rms() -> f32 {
    0.0
}
