# Brief 0004 — Summary + Speaker ID (Phase 3)

## Goal

After stopping a recording: detect speakers (pyannote.audio), let the user
name them, generate a structured summary (Claude API / Ollama), display it
with clickable timestamps that seek the audio.

## Architecture

**Post-stop pipeline (auto-triggered):**
1. Rust decrypts WAV → `~/.lumen/temp/<meeting_id>.wav`
2. Rust POSTs to `POST /diarize` → speaker segments + embeddings
3. Rust matches embeddings against stored voice profiles (cosine sim > 0.85)
4. Auto-names matched speakers; new speakers are anonymous
5. Emits `diarization-complete` event → React shows SpeakerNameModal
6. User names anonymous speakers → Rust updates DB + stores voice profiles
7. React triggers `POST /summarize` → Claude API structures the transcript
8. Summary saved to DB; SummaryView shown

**Diarization:** `pyannote/speaker-diarization-3.1` (HF token required).
Embeddings via `pyannote/embedding` — stored as f32 BLOBs in SQLite.
Cosine similarity for voice profile matching; linear scan (< 50 profiles).

**LLM:** Claude API default (user's API key). Ollama fallback.
3 templates: `meeting`, `interview`, `lecture`. Others in Phase 5.

**Audio playback:** Tauri `asset://` protocol with scope `$HOME/.lumen/**`.
Rust command `prepare_playback(meeting_id)` decrypts to temp; React uses
`convertFileSrc(path)` + HTML5 `<audio>` element for timestamp seeking.

**Settings:** `~/.lumen/config.json` — `llm_provider`, `anthropic_api_key`,
`hf_token`, `ollama_model`. Managed via Tauri IPC + Settings modal.

## HuggingFace setup (one-time)
User must accept model agreements on HuggingFace for:
- `pyannote/speaker-diarization-3.1`
- `pyannote/embedding`
Then generate an access token and enter it in Lumen settings.

## New SQLite tables (added to Phase 2 schema)
`speaker`, `voice_profile`, `voice_embedding`, `summary`, `summary_section`,
`summary_action_item`, `summary_timestamp`. Column `speaker_id` added to
`transcript_segment` via `ALTER TABLE … ADD COLUMN`.

## Task list
1. Core TS: Speaker + Summary entities (TDD)
2. Settings: Rust IPC + React modal
3. Sidecar: POST /diarize (pyannote), POST /summarize (Claude + Ollama)
4. Rust DB: Phase 3 schema + helpers
5. Rust crypto: decrypt_to_temp
6. Rust pipeline: post-recording orchestration
7. Rust IPC: diarization, speaker assignment, summary, playback commands
8. React: useMeetingFlow, SpeakerNameModal, SummaryView, audio player
