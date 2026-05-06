# Brief 0005 — System Audio Capture (Phase 1b)

## Goal

When recording a meeting, capture both the user's microphone *and* the system
audio output (Zoom/Meet/Teams participants, browser tabs, any app sound), mix
them to a single mono stream, and feed the mix into the existing WAV writer +
transcription ring buffer. The user should hear their own voice **and** every
other participant transcribed live, not just themselves.

Replaces the silent stub at `apps/desktop/src-tauri/src/audio/loopback.rs`
left over from Phase 1.

## Scope

**In scope:**
- macOS 13+ system audio capture via ScreenCaptureKit (`SCStream` with
  `audio` content) on a dedicated thread
- Stereo→mono down-mix of the system stream
- Sample-rate align both streams to the mic's native rate (typically 48 kHz)
- Per-sample mixer that sums mic + system into a single mono i16 stream
  feeding `WavWriter` *and* `AudioRingBuffer`
- Settings toggle: "Capture system audio" (default **on**)
- Permission probe + Settings indicator showing whether screen-recording
  permission is granted; deep-link button to the System Settings pane
- Graceful fallback: if permission denied or capture fails, log + continue
  with mic-only (do not block recording)
- Updated mic RMS handler to also reflect system-audio activity in the level
  meter (combined RMS)

**Out of scope (later):**
- Per-source separation in diarization (mic vs system). Phase 1b mixes both
  into one stream; pyannote treats every speaker uniformly. Re-introducing
  source separation can wait until users ask for it.
- Windows / Linux loopback (Phase X — WASAPI loopback / PulseAudio monitor)
- Per-app audio capture (SCStream supports it but adds UX complexity)
- Selectable input device for the mic (separate TODO #4 in `PROGRESS.md`)
- macOS 12 support — ScreenCaptureKit audio requires 13.0+

## Architecture decisions

1. **Crate** — use [`screencapturekit`](https://crates.io/crates/screencapturekit)
   (pure-Rust ObjC binding maintained by svtlabs). Already supports
   `SCStreamConfiguration::set_captures_audio(true)` and yields
   `CMSampleBuffer`s with PCM audio. Avoids hand-rolling FFI via `objc2`.
   Pin the version after a quick spike — the crate is pre-1.0 and ships
   breaking changes.

2. **Capture thread** — mirror the mic thread pattern in
   `audio/mic.rs`: spawn a dedicated thread that owns the `SCStream` (which
   like cpal's `Stream` is `!Send + !Sync` on macOS), hands incoming audio
   buffers to a callback, and exits when a `OnceLock<Mutex<Option<Sender>>>`
   sender is dropped.

3. **Format** — ScreenCaptureKit delivers 48 kHz **stereo Float32**. The mic
   defaults to 48 kHz mono i16 on Apple Silicon. Pipeline in
   `audio/loopback.rs`:
   - stereo Float32 → mono Float32 (mean of L/R)
   - if mic native rate ≠ 48 kHz, resample (rare on macOS; defer until needed)

4. **Mixer** — new `audio/mixer.rs`:
   ```
   mixed_i16 = clip( (mic_f32 + system_f32) * 0.5 ) → i16
   ```
   Both streams are pushed by their capture callbacks into a small
   `Mutex<VecDeque<f32>>` per source. A background mixer thread pops in
   lock-step (waiting for whichever side is short), applies the mix, and
   forwards to `WavWriter` + `AudioRingBuffer`. The existing per-source
   writes are removed.

   Buffer sizing: ~200 ms per side. If one side stalls (e.g. system audio
   is silent and the OS doesn't deliver buffers quickly), the mixer
   substitutes silence rather than blocking.

5. **Permission flow** — `screencapturekit` exposes a permission check
   (`SCShareableContent::request_with_completion_handler`). If denied:
   - emit a Tauri event so React shows a toast
   - skip starting the system capture; mic-only recording proceeds
   - Settings shows "Screen recording: ❌ Not granted — Open System Settings"
     (link uses `open x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture`)

6. **Settings** — extend `Settings` struct + TS interface:
   - `capture_system_audio: bool` (default `true`)
   - Wire into `RecordingHandle::start` so the handle decides whether to
     spawn the loopback thread.

7. **Diarization** — no schema change. The mixed audio file goes to pyannote
   as today; speakers from system + mic are treated as separate participants.
   (Edge case: if the user's mic also picks up the system speakers acoustically,
   pyannote may merge them — we accept this; users wearing headphones get
   clean separation.)

8. **Info.plist** — add `NSScreenCaptureUsageDescription`. ScreenCaptureKit
   does not need a separate entitlement on unsigned dev builds, but the
   string is required in the Info.plist for the system permission prompt.

## Risks / open questions

- **ScreenCaptureKit silently drops audio if no display content is being
  captured** in some macOS minor versions. Workaround: configure
  `SCStreamConfiguration` with a 2×2 px display capture region (cheapest
  possible) alongside `captures_audio = true`. Validate during the spike.
- **`screencapturekit` crate maturity** — verify the audio path actually
  delivers samples in a reproducible test before committing to it. If it
  doesn't, fall back to `cidre` (more code but battle-tested).
- **Latency budget** — the mixer adds ~50–100 ms. Live-caption budget is
  <2 s end-to-end; fine.
- **Stop-recording clean shutdown** — must drop both capture threads
  cleanly so `WavWriter` Arc count goes to zero before
  `Arc::try_unwrap`. The current mic shutdown pattern in
  `audio/mod.rs:119` extends to two threads via `join.join()` on each.

## Task list

1. Spike: minimal Rust binary that proves `screencapturekit` delivers
   audio buffers. Throwaway code; outputs samples to stdout with peak/RMS.
2. Add `screencapturekit` to `Cargo.toml`. Pin version.
3. `audio/loopback.rs` — replace stub with real capture thread; expose
   `start_stream(callback) -> JoinHandle`, `stop_stream()`, and a
   permission-status accessor mirroring `mic.rs`.
4. `audio/mixer.rs` — per-source FIFO + mixer thread; emits mixed i16
   mono samples to `WavWriter` + `AudioRingBuffer`.
5. Refactor `audio/mod.rs::start` to spawn mic + (optional) loopback,
   wire both into the mixer instead of writing to WAV directly.
6. `audio/mod.rs::stop` — join both capture threads, then mixer thread,
   then finalize WAV (Arc dance unchanged).
7. Settings: add `capture_system_audio` (Rust + TS) + Settings modal toggle.
8. Permission UX: Tauri command `check_screen_recording_permission`,
   React component in Settings showing status + "Open System Settings" deep
   link.
9. `Info.plist` — add `NSScreenCaptureUsageDescription`.
10. Smoke test: record a tab playing audio → confirm transcript captures
    both mic words and system speech in the same stream.

## Future work spawned by this brief

- Per-source diarization (run two parallel pyannote streams and tag each
  speaker with `source: mic | system`). Useful when the user wants to
  highlight their own contributions in the summary.
- Windows audio loopback via WASAPI loopback (a separate brief).
- Mic device selector (TODO #4) — small, fits naturally next to the system
  audio toggle in Settings.
