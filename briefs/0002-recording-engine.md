# Brief 0002 — Recording Engine (Phase 1)

## Goal

Click Record → WAV file on disk (mic + system audio mixed to mono) encrypted with AES-256-GCM.
No UI polish, no SQLite persistence, no sidecar. Pure capture pipeline.

## Scope

**In scope:**
- Mic capture via cpal (all sample formats, mono mix-down)
- System audio loopback — ScreenCaptureKit stub (silent; real implementation is Phase 1b)
- WAV writing via hound (device native sample rate, 16-bit PCM)
- AES-256-GCM encryption of final WAV on stop (dev key from `~/.lumen/dev.key`)
- Tauri IPC commands: start, stop, pause, resume, audio_level
- React hook `useRecording` + `RecordingControls` + `AudioLevelMeter` components
- Core domain entities: Meeting, Recording, AudioRecorder port (pure TS, no runtime deps)

**Out of scope (Phase 2+):**
- SQLite meeting/recording rows
- Sidecar interaction
- Real-time transcription
- Windows audio capture
- OS keychain (deferred to Phase 3)

## Architecture decisions

1. **cpal for mic** — cross-platform, supports f32/i16/u16 sample formats. Capture f32 internally, mix to mono, convert to i16 for WAV.
2. **ScreenCaptureKit stub** — returns silent samples (all zeros). Marked clearly in code. Phase 1b replaces with real implementation.
3. **Dev key** — `~/.lumen/dev.key` (32 random bytes). If absent, generated on first use. Never committed.
4. **WAV format** — 16-bit PCM, mono, native sample rate (typically 48000 Hz on macOS). faster-whisper handles resampling in Phase 2.
5. **File path** — `~/.lumen/recordings/<meeting-id>/<timestamp>.wav.enc`
6. **RMS level** — computed on mic samples, exposed via `get_audio_level` at ~10 Hz from UI.
7. **No SQLite in Phase 1** — meeting ID is a UUID generated at start_recording; persisted to DB in Phase 2.

## Task list

1. Core domain entities + ports (TS) — TDD first
2. Rust deps in Cargo.toml + audio/mod.rs scaffold
3. Rust audio/mic.rs — cpal stream, RMS, mono mix-down
4. Rust audio/loopback.rs — ScreenCaptureKit stub
5. Rust crypto/mod.rs — AES-GCM, dev key
6. Rust ipc/recording.rs — Tauri commands; update main.rs
7. React: useRecording hook + RecordingControls + AudioLevelMeter
8. Integration smoke test

## IPC command signatures

```typescript
// start_recording() -> { meeting_id: string }
// stop_recording()  -> { path: string }   (encrypted file path)
// pause_recording() -> void
// resume_recording()-> void
// get_audio_level() -> number             (0.0–1.0 RMS)
```
