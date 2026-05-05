# Brief 0003 — Live Transcription (Phase 2)

## Goal

Floating window shows live captions within <2s latency during recording.
English and Bengali both work. Transcript persists to SQLite after stop.

## Scope

**In:** faster-whisper in sidecar, ring-buffer audio chunking, Tauri event push,
SQLite (meeting + recording + transcript_segment), floating overlay window, Bengali support.

**Out:** Speaker diarization, cloud ASR fallback, FTS/search, summary, full migration
system (Phase 4), Windows audio, model download progress UI.

## Architecture

1. **Ring buffer** — mic callback writes i16 mono samples to `Arc<AudioRingBuffer>`
   in parallel with the WAV writer. Buffer is cleared at recording start.

2. **Transcription background thread** — drains 3s chunks (at native sample rate),
   base64-encodes i16 PCM, POSTs to `POST /transcribe` on the sidecar.
   Saves segments to SQLite. Emits `transcript-segment` Tauri event.

3. **Sidecar /transcribe** — decodes base64 i16 PCM, resamples via scipy to 16kHz,
   runs faster-whisper `base` model (auto-detect language; Bengali + English).
   Returns `[{text, start_s, end_s, language}]`. Model loaded lazily on first call.

4. **SQLite** — Phase 2 tables only: `meeting`, `recording`, `transcript_segment`.
   Opened at `~/.lumen/lumen.db`. Single `Mutex<Connection>` (pool deferred to Phase 4).

5. **Overlay window** — second `WebviewWindow` opened from Rust when recording
   starts, closed on stop. URL `/?overlay=true`. Renders `<TranscriptOverlay />`.

6. **React** — `useTranscript` hook listens for `transcript-segment` events,
   accumulates segments. Overlay auto-scrolls. Main window unchanged.

## Sidecar launch change

Updated to use `.venv/bin/python3` (uv-managed) so faster-whisper is available.
Falls back to `python3` if venv absent (CI / fresh clone).

## Task list

1. Core TS: TranscriptSegment entity (TDD)
2. Sidecar: add faster-whisper + scipy; POST /transcribe
3. Rust: AudioRingBuffer (audio/buffer.rs); update mic callback
4. Rust: DbHandle (db/mod.rs) — Phase 2 schema, insert/query helpers
5. Rust: TranscriptionHandle (transcription/mod.rs) — background chunk→sidecar loop
6. Rust: IPC (ipc/transcription.rs); update main.rs + sidecar launch
7. React: useTranscript hook + TranscriptOverlay component + overlay routing
