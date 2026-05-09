# Lumen — AI Meeting Companion

A privacy-first desktop app that records meetings without joining as a bot, streams live captions, labels speakers, and runs post-meeting batch recap through **Speechmatics** (same API key for real-time and Speech Intelligence). Keys and recordings stay on your machine unless you send audio to the vendor.

> **Stack:** Tauri 2 (Rust) · React · TailwindCSS · Speechmatics RT + batch APIs · optional Python sidecar (legacy/dev)  
> **Platform:** macOS (primary) · Linux  
> **Status:** Recording, Speechmatics streaming/batch, SQLite persistence — LLM-only recap paths removed in favor of Speech Intelligence summaries

---

## Product terminology

To keep the UI intuitive, the app uses standard terms:

| Previous term | Standard term |
|---|---|
| Sessions | Recordings |
| Spark | Record |
| Echo | Transcript |
| Margins | Notes |
| Recap | Summary |

---

## Table of contents

1. [Prerequisites](#prerequisites)
2. [First-time setup](#first-time-setup)
3. [Running the app](#running-the-app)
4. [Configuration](#configuration)
5. [Architecture](#architecture)
6. [Project structure](#project-structure)
7. [Development workflow](#development-workflow)
8. [What's implemented](#whats-implemented)

---

## Prerequisites

| Tool | Version | Purpose |
|------|---------|---------|
| [Rust](https://rustup.rs) | stable (≥ 1.78) | Tauri backend |
| [Node.js](https://nodejs.org) | ≥ 20 | Frontend build |
| [pnpm](https://pnpm.io) | ≥ 9 | Package manager |
| [Python](https://python.org) | 3.11.x | AI sidecar |
| [uv](https://github.com/astral-sh/uv) | latest | Python dependency manager |
| [Docker](https://docker.com) | ≥ 24 | Sidecar container (optional) |

**macOS system dependencies** (installed automatically by Tauri if missing):

```bash
xcode-select --install
```

---

## First-time setup

```bash
# 1. Clone
git clone https://github.com/NumanIbnMazid/lumen.git && cd lumen

# 2. Install Node dependencies
pnpm install

# 3. Install Python sidecar dependencies
pnpm sidecar:install        # runs: cd apps/sidecar && uv sync --dev
```

The sidecar installs `faster-whisper`, `pyannote.audio`, `anthropic`, and `ollama` into an isolated `.venv`. First install downloads model weights (~1–2 GB) on first run, not at install time.

---

## Running the app

### Option A — Convenience script (recommended)

Starts the Python sidecar in Docker, waits until healthy, then opens the native desktop app:

```bash
./scripts/start.sh
```

Requires Docker. On first run, Docker pulls the sidecar image and downloads ML model weights (~3–5 GB total). Subsequent starts are fast.

### Option B — Fully local (no Docker)

The sidecar runs as a subprocess of the Tauri app automatically:

```bash
cd apps/desktop
pnpm dev          # starts Vite + Tauri + Python sidecar together
```

### Option C — Sidecar in Docker, app in dev mode

```bash
# Terminal 1 — start sidecar container
docker compose up

# Terminal 2 — open native dev window connected to Docker sidecar
cd apps/desktop
LUMEN_SIDECAR_HOST=127.0.0.1 LUMEN_SIDECAR_PORT=8765 pnpm dev
```

### Build a production binary

```bash
cd apps/desktop
pnpm build          # outputs to src-tauri/target/release/bundle/
```

---

## Configuration

Open **Settings** (top-right button in the app) to configure:

| Setting | Description |
|---------|-------------|
| **LLM Provider** | `claude` (Anthropic API) or `ollama` (local) |
| **Anthropic API Key** | Required when provider is `claude`. Get one at [console.anthropic.com](https://console.anthropic.com) |
| **HuggingFace Token** | Required for speaker diarization. Generate at [huggingface.co/settings/tokens](https://huggingface.co/settings/tokens) after accepting the model agreements for [`pyannote/speaker-diarization-3.1`](https://huggingface.co/pyannote/speaker-diarization-3.1) and [`pyannote/embedding`](https://huggingface.co/pyannote/embedding) |
| **Ollama Model** | Model name to use when provider is `ollama` (default: `llama3.2`) |

Settings are saved to `~/.lumen/config.json`.

---

## Architecture

```
┌─────────────────────────────────────────────┐
│  Tauri desktop app (native macOS / Linux)    │
│                                              │
│  ┌──────────────┐   Tauri IPC   ┌──────────┐│
│  │  React + TW  │ ◄──────────► │   Rust   ││
│  │  (WebView)   │               │ backend  ││
│  └──────────────┘               └────┬─────┘│
│                                       │ HTTP  │
└───────────────────────────────────────┼──────┘
                                        │
                    ┌───────────────────▼──────┐
                    │  Python sidecar (FastAPI) │
                    │                          │
                    │  POST /transcribe        │
                    │    faster-whisper        │
                    │                          │
                    │  POST /diarize           │
                    │    pyannote.audio 3.1    │
                    │                          │
                    │  POST /summarize         │
                    │    Claude API / Ollama   │
                    └──────────────────────────┘
```

**Data flow after stopping a recording:**

1. Rust decrypts WAV → `~/.lumen/tmp/<meeting_id>.wav`
2. Rust POSTs to `/diarize` → speaker segments
3. React shows **SpeakerNameModal** — user names anonymous speakers
4. React triggers `/summarize` → structured JSON (sections, action items, timestamps)
5. **SummaryView** renders the summary with an audio player; timestamps are clickable and seek the recording

**Storage:** All data lives in `~/.lumen/`:

| Path | Contents |
|------|----------|
| `lumen.db` | SQLite — meetings, recordings, transcript segments, speakers, summaries |
| `recordings/` | AES-256-GCM encrypted `.wav.enc` files |
| `tmp/` | Temporary decrypted WAVs for playback (deleted after use) |
| `config.json` | Settings (API keys, provider choice) |
| `dev.key` | Local encryption key (600 permissions) |

---

## Project structure

```
lumen/
├── apps/
│   ├── desktop/                  Tauri desktop app
│   │   ├── src/                  React frontend
│   │   │   ├── components/       UI components
│   │   │   │   ├── RecordingControls.tsx
│   │   │   │   ├── TranscriptOverlay.tsx
│   │   │   │   ├── SpeakerNameModal.tsx
│   │   │   │   ├── SummaryView.tsx
│   │   │   │   └── SettingsModal.tsx
│   │   │   └── hooks/
│   │   │       ├── useRecording.ts
│   │   │       ├── useTranscript.ts
│   │   │       ├── useMeetingFlow.ts
│   │   │       └── useSettings.ts
│   │   └── src-tauri/            Rust backend
│   │       └── src/
│   │           ├── audio/        Mic + loopback capture, ring buffer
│   │           ├── crypto/       AES-256-GCM encrypt/decrypt
│   │           ├── db/           SQLite schema + helpers
│   │           ├── ipc/          Tauri commands exposed to React
│   │           ├── pipeline/     Post-recording orchestration
│   │           └── transcription/ Live Whisper streaming
│   └── sidecar/                  Python FastAPI AI backend
│       └── lumen_ai/
│           ├── api/              /transcribe  /diarize  /summarize
│           └── providers/        claude.py  ollama.py
├── packages/
│   └── core/                     Shared TypeScript entity types (TDD)
├── docker-compose.yml            Sidecar-only Docker service
├── scripts/
│   └── start.sh                  Start sidecar + launch native app
└── briefs/                       Phase implementation briefs
```

---

## Development workflow

```bash
# Run all TypeScript entity tests
pnpm test

# Run Python sidecar tests
cd apps/sidecar && .venv/bin/python -m pytest tests/ -q

# Type-check the frontend
cd apps/desktop && pnpm typecheck

# Check Rust
cd apps/desktop/src-tauri && cargo check

# Lint / format
pnpm lint
```

Pre-commit hooks (lefthook) run biome + tsc automatically on every commit.

---

## What's implemented

| Phase | Feature | Status |
|-------|---------|--------|
| 0 | Repository bootstrap, toolchain, CI | ✅ |
| 1 | Audio recording (mic + loopback), AES-256-GCM encryption | ✅ |
| 2 | Live Whisper transcription, floating overlay window | ✅ |
| 3 | Speaker diarization (pyannote), speaker naming, LLM summary, audio playback with clickable timestamps, settings modal | ✅ |
| 4 | In-meeting chat / Q&A, real-time speaking recommendations | 🔜 |
| 5 | Voice profile matching across meetings, more summary templates | 🔜 |
