# Brief 0008 — Voxtral Transcription Backend (Phase 2c)

## Goal

Add **Mistral AI's Voxtral** as a configurable alternative transcription backend, runnable in parallel with Whisper for quality comparison. Outcome: users can choose Voxtral (cloud API) or Whisper (local) per recording session, enabling real-time transcription quality evaluation.

## Scope

**In:**
- New `backends/voxtral.rs` module wrapping Mistral's Voxtral HTTP API
  ([docs](https://docs.mistral.ai/capabilities/function_calling/) or API docs TBD).
- Trait-based backend abstraction: `TranscriptionBackend` with `transcribe()` method;
  existing `WhisperBackend` implements it.
- Settings: new `transcription_backend` field (enum: `Whisper | Voxtral`) + optional
  Mistral API key (loaded from env `MISTRAL_API_KEY` or Settings UI).
- IPC: `start_transcription` command gains optional `backend` param to override default.
- React: SettingsModal has Transcription Backend picker + Mistral API key field (guarded
  by `if backend == Voxtral`).
- Logging: each transcript segment includes `[backend:whisper]` or `[backend:voxtral]`
  for comparison.

**Out:**
- Recording both in parallel (too expensive; deferred to later if useful).
- Streaming partial results from Voxtral (check API capability; if not supported,
  batch-transcribe fixed 1.5 s chunks like Whisper).
- Fallback logic (if Voxtral API fails, auto-switch to Whisper) — user chooses backend
  explicitly; errors are loud, not silent.

## Architecture decisions

1. **Backend trait**:
   ```rust
   pub trait TranscriptionBackend: Send + Sync {
       fn transcribe(
           &self,
           samples: &[i16],
           native_rate: u32,
           language: Option<&str>,
           model_name: &str,
       ) -> Result<Vec<Segment>, String>;
   }
   ```
   Both Whisper and Voxtral implement it. `transcription/mod.rs` holds the
   `TranscriptionHandle`, which owns a `Box<dyn TranscriptionBackend>` chosen
   at `start_transcription` time.

2. **Voxtral HTTP API shape** (TBD — verify against Mistral docs):
   - Endpoint: `https://api.mistral.ai/v1/audio/transcription` (or similar).
   - Auth: Bearer token from `MISTRAL_API_KEY` env or Settings.
   - Request: multipart form-data with audio chunk + language param.
   - Response: JSON with `text` field + optional timing info.
   - Rate limits: check Mistral's docs; may be 10–100 reqs/min. Live
     transcription (1.5 s chunks ≈ 40 chunks/min) is within most limits.

3. **Settings field** (three-place sync — Rust struct / TS interface / UI):
   - Rust: `ipc/settings.rs` gains `transcription_backend: String` (enum-like,
     values `"whisper" | "voxtral"`). Default `"whisper"`.
   - Rust: new `get_transcription_backend()` helper that parses the string
     and returns `Box<dyn TranscriptionBackend>`.
   - TS: `useSettings.ts` gains `transcription_backend: string`.
   - React: `SettingsModal.tsx` has a radio/select with Whisper + Voxtral
     options + conditionally-visible "Mistral API Key" field.

4. **Mistral API key handling**:
   - Stored in Settings (encrypted at rest, same as Anthropic key).
   - Env override: `MISTRAL_API_KEY=…` at startup takes precedence (dev convenience).
   - UI: masked input, "get one at mistral.ai/console" link (or verify actual URL).

5. **Model name mapping**:
   - Whisper expects `tiny` / `base` / `small` / `medium` / `large-v3`.
   - Voxtral likely has its own model identifier. Spike needed to clarify
     (Mistral docs may say "use default" or "specify a model"). Pass through as-is
     for now; add mapping table if Mistral uses different names.

6. **Error handling & UX**:
   - If Voxtral API key is missing and user picks Voxtral, show a banner
     in the Transcription tab: "Voxtral API key not set. Configure in Settings."
     Disable Record button or show a warning before starting.
   - Network errors (Voxtral unreachable): log with full error detail; emit
     a Tauri event `transcription-error` with reason so React can show a toast.
   - Suggestion: Whisper as the reliable default; Voxtral for evaluation / comparison.

## Risks & open questions

1. **Voxtral API not yet documented (as of May 2026).** This brief assumes an
   HTTP API exists. If Mistral only offers a Python SDK, we'd need to wrap it
   in the sidecar instead (defers this work to a separate brief or adds a Python
   endpoint).

2. **Streaming vs. batch.** If Voxtral doesn't support streaming, we batch 1.5 s
   chunks and POST each. If it does, we can stream and reduce latency. Spike or
   API review needed.

3. **Language support.** Verify that Voxtral accepts the same language codes as
   Whisper (`en` / `bn` / `hi` / etc.). If not, add a mapping layer.

4. **Cost.** Voxtral is a paid API. Users need to be aware they'll incur charges.
   Not our concern here, but worth surfacing in the UI ("Voxtral incurs API costs").

5. **Latency.** Network RTT + API processing will be slower than local Whisper.
   Acceptable for comparison; users should expect longer latency if they pick it.

## Task list

1. **Spike**: Review Mistral API docs (official + community), verify HTTP endpoint shape,
   auth method, response format. Duration: 30 min.

2. **Rust: Backend trait + impl for Whisper.**
   - Add `backends/mod.rs` with `TranscriptionBackend` trait.
   - Move `WhisperBackend` into `backends/whisper.rs`, impl trait.
   - Refactor `transcription/mod.rs::TranscriptionHandle` to hold
     `Box<dyn TranscriptionBackend>` instead of direct `WhisperBackend`.
   - Cargo check passes. No behavior change.

3. **Rust: Voxtral backend.**
   - New `backends/voxtral.rs` with `VoxtralBackend` struct + trait impl.
   - Requires new dep: `reqwest` (async HTTP client) if not already present.
   - Handle multipart form encoding + auth header + error parsing.
   - Resampling: same as Whisper (16 kHz mono). If Voxtral expects a different
     sample rate, adjust.

4. **Rust: Settings + IPC.**
   - `ipc/settings.rs`: add `transcription_backend: String` field.
   - `ipc/transcription.rs::start_transcription`: add optional `backend` param.
   - `main.rs::get_transcription_backend()` helper: parse setting + create backend.
   - Wire it into `TranscriptionHandle::new()`.
   - Type-check passes.

5. **TS: Settings interface + hook.**
   - `useSettings.ts`: add `transcription_backend: string` to interface.
   - `useSettings.ts`: add `set_transcription_backend(value)` invoker.
   - Tests: verify type shape.

6. **React: SettingsModal UI.**
   - Add Transcription Backend radio group (Whisper | Voxtral).
   - Conditionally show Mistral API Key input below it (only if Voxtral selected).
   - Add "Get an API key" link (URL TBD — verify correct URL in spike).
   - Test: pick Whisper, verify input hidden. Pick Voxtral, verify input visible.

7. **Integration: Verify end-to-end.**
   - Start app with `MISTRAL_API_KEY=test pnpm dev`.
   - Pick Voxtral in Settings, save.
   - Record 10 s. Check logs for successful Voxtral transcription.
   - Switch to Whisper, record same audio, compare results.

## Future work

- If Voxtral streaming is available, optimize for sub-1 s latency chunks.
- Add a UI side-by-side comparison view (both transcripts from same recording).
- Batch processing: upload full recording file to Voxtral for verification.
- Cost tracking: show cumulative Voxtral API spend in Settings.

## Notes

This brief assumes a standard HTTP REST API. If Mistral only offers a Python
SDK or a gRPC service, we'd integrate via the sidecar instead (separate brief).

The user is on macOS with internet access, so testing Voxtral's cloud API is
straightforward. Verify on launch that we don't break offline recording.
