# Lumen — AI meeting companion (desktop)

A local-first **Tauri** desktop app that records system + microphone audio (no “meeting bot”), shows **live captions** over your work, runs **post-meeting batch transcription** and **AI recaps**, and keeps **encrypted recordings** and **SQLite** data on your machine. Cloud vendors only receive audio or text when you use their APIs.

> **Stack:** Tauri 2 (Rust) · React 18 · Vite · Tailwind CSS 4 · **Speechmatics** (real-time WebSocket + batch REST) · **AssemblyAI** (LLM Gateway for recaps)

> **Platform:** macOS and Windows (Tauri bundle targets); Linux-friendly Rust paths exist — validate capture APIs on your distro before relying on them.

> **Status:** Live captions, Speechmatics batch transcription, AssemblyAI-powered session recaps, voice library / speaker matching, trash & restore, diagnostics — actively iterated in-repo.

**Capabilities today:** multi-window UX (main browser, floating live transcript overlay, in-session Pulse), encrypted recording storage, searchable meeting library, per-session transcript / recap / playback / notes, customizable recap templates, settings with clear required vs optional API fields, and built-in help / diagnostics for support.

---

## Product terminology

Standard UI terms:

| Previous term | Standard term |
|---------------|---------------|
| Sessions | Recordings |
| Spark | Record |
| Echo | Transcript |
| Margins | Notes |
| Recap | Summary |

---

## Table of contents

- [Lumen — AI meeting companion (desktop)](#lumen--ai-meeting-companion-desktop)
  - [Product terminology](#product-terminology)
  - [Table of contents](#table-of-contents)
  - [Prerequisites](#prerequisites)
  - [First-time setup](#first-time-setup)
  - [Running the app](#running-the-app)
    - [Option A — Convenience script (recommended for dev)](#option-a--convenience-script-recommended-for-dev)
    - [Option B — Desktop package directly](#option-b--desktop-package-directly)
    - [Production build](#production-build)
  - [Configuration](#configuration)
  - [Architecture](#architecture)
  - [Project structure](#project-structure)
  - [Development workflow](#development-workflow)
    - [Versioning \& GitHub releases](#versioning--github-releases)
  - [Documentation](#documentation)

---

## Prerequisites

| Tool | Version | Purpose |
|------|---------|---------|
| [Rust](https://rustup.rs) | stable (≥ 1.82) | Tauri / native backend |
| [Node.js](https://nodejs.org) | ≥ 20 | Frontend build |
| [pnpm](https://pnpm.io) | ≥ 9 | Monorepo package manager |

**macOS:** Xcode Command Line Tools are required for native builds (`xcode-select --install`).

---

## First-time setup

```bash
git clone https://github.com/NumanIbnMazid/lumen.git && cd lumen

pnpm install
```

**Windows:** from the cloned folder in **PowerShell** or **cmd**, run the same `pnpm install` line.

---

## Running the app

### Option A — Convenience script (recommended for dev)

```bash
./scripts/start.sh
```

**Windows:**

```powershell
# cmd.exe, from repo root
scripts\start.cmd
```

```powershell
# PowerShell, from repo root
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\start.ps1
```

On Windows, if script execution is restricted, either pass `-ExecutionPolicy Bypass` as above or run once:
`Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser`.

### Option B — Desktop package directly

```bash
cd apps/desktop
pnpm dev          # Vite + `tauri dev` (Rust rebuilds as needed)
```

Same from **PowerShell** on Windows: `cd apps\desktop` then `pnpm dev`.

### Production build

```bash
cd apps/desktop
pnpm build          # artifacts under src-tauri/target/release/bundle/
```

---

## Configuration

Settings live in **`~/.lumen/config.json`** (auto-saved from the in-app **Settings** page). Fields marked **required** in the UI are mandatory **for that integration** (for example, Speechmatics keys for captions/transcription; AssemblyAI key for LLM recaps).

| Area | Setting | Notes |
|------|---------|--------|
| General | Theme | Optional; supports system-aware themes. |
| General | Recordings folder | Optional; default `~/.lumen/recordings`. |
| Transcription | Spoken language | Optional; drives live + batch language selection (`auto` supported). |
| Speechmatics | API key | **Required** for live captions and Speechmatics batch jobs. |
| Speechmatics | Portal region | **Required**; must match where the API key was issued. |
| Speechmatics | Speaker match sensitivity | Optional; cosine threshold for voice-library auto-match (0.6–0.95). |
| AssemblyAI | API key | **Required** for session recaps via the **LLM Gateway** (not used for Speechmatics transcription). |
| Recap | LLM Gateway model / region | Optional; defaults are tuned for fast recaps (see in-app hints). |
| Recap | First-recap defaults | Template, output language, length — optional defaults for the first automatic recap. |

**Privacy:** API keys and recordings stay local unless you configure cloud keys; vendor APIs process only the requests you trigger.

---

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│  Tauri desktop (native window + WebView)                     │
│                                                              │
│  ┌──────────────┐   Tauri IPC   ┌──────────────────────────┐│
│  │ React + Vite │ ◄──────────► │ Rust: audio, crypto, DB,    ││
│  │ + Tailwind   │               │ Speechmatics RT/batch,      ││
│  └──────────────┘               │ AssemblyAI recap HTTP, IPC  ││
│                                 └─────────────┬────────────┘│
└─────────────────────────────────────────────────┼─────────────┘
                                                  │
                                                  │ HTTPS / WSS
                                                  ▼
                                       ┌───────────────────────────┐
                                       │ Speechmatics + AssemblyAI │
                                       │ (customer API accounts)   │
                                       └───────────────────────────┘
```

**Typical flow after you stop recording**

1. Rust decrypts session audio as needed and runs **Speechmatics batch** transcription; results persist to **SQLite** (`transcript_segments`, speakers, etc.).
2. Recap text is produced via **AssemblyAI unified LLM Gateway** (OpenAI-compatible chat completions from Rust), using recap prompts and template contracts embedded at compile time from `apps/desktop/src-tauri/prompts/`.
3. The UI updates session views (transcript, recap, playback with timed highlights); optional **desktop notifications** fire when a recap is ready.

**Local data under `~/.lumen/`** (high level):

| Path | Role |
|------|------|
| `lumen.db` | SQLite — meetings, segments, speakers, summaries, notes, … |
| `recordings/` | Encrypted audio artifacts |
| `config.json` | User settings |
| `tmp/` | Short-lived decrypted audio for processing / playback where applicable |

---

## Project structure

```
lumen/
├── apps/
│   ├── desktop/                 Primary Tauri application
│   │   ├── src/                 React UI (pages, components, hooks)
│   │   │   ├── pages/           Home, sessions, session detail, settings, trash, voices…
│   │   │   ├── windows/         Main shell, Pulse (in-session), overlay entrypoints
│   │   │   └── components/      Shared UI (recap editor, transcript, diagnostics, …)
│   │   └── src-tauri/           Rust: IPC, audio, DB, Speechmatics, AssemblyAI recap
│   │       └── prompts/         Recap prompt-library Markdown + manifest (embedded via include_str!)
│   └── website-docs/            VitePress docs site (optional)
├── packages/                    Shared TypeScript workspaces (domain, UI tokens, …)
│   ├── core/
│   ├── ui/
│   ├── storage/
│   ├── ai-providers/
│   ├── exporters/
│   ├── i18n/
│   └── config/                  Shared tsconfig / biome presets
├── docs/                        Deep-dive architecture & product docs
├── scripts/                     Dev helpers (e.g. `start.sh`)
└── briefs/                      Implementation briefs / phases
```

The desktop app’s UI state is built from **React hooks and context** (no Zustand / TanStack Query in the current desktop package).

---

## Development workflow

```bash
pnpm install
pnpm test                    # Vitest (workspace tests)
pnpm typecheck               # Turbo: TS projects
pnpm lint                    # Biome + package linters (see turbo pipeline)

# Rust (from desktop crate)
cd apps/desktop/src-tauri && cargo test
```

Full contributor setup and conventions: [`docs/07-DEVELOPMENT.md`](docs/07-DEVELOPMENT.md) · [`CONTRIBUTING.md`](CONTRIBUTING.md).

### Versioning & GitHub releases

- **Source of truth:** `apps/desktop/package.json` `version` (also mirrored in the repo root `package.json`, `apps/desktop/src-tauri/Cargo.toml`, and `tauri.conf.json`). The in-app **Settings → About** page shows the Rust crate version (`CARGO_PKG_VERSION`), which stays aligned via the sync script.

```bash
pnpm sync-version              # write Cargo + Tauri + root package.json from desktop package.json
pnpm check-version             # fail if any manifest disagrees (runs in CI)
node scripts/sync-app-version.mjs --set 0.2.0   # bump all manifests to 0.2.0
```

- **Shipping:** Push an annotated tag `v*` (for example `v0.2.0`). [`.github/workflows/release.yml`](.github/workflows/release.yml) aligns manifests to the tag, then builds **six** native targets: **macOS** (`aarch64-apple-darwin`, `x86_64-apple-darwin`), **Linux** (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`), **Windows** (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`). Each job uploads installers under an artifact folder named **`lumen-<rust-target-triple>`** (for example `lumen-aarch64-pc-windows-msvc`). macOS ships `.dmg`; Linux ships `.deb` and `.AppImage`; Windows ships **`*-setup.exe`** (NSIS) and **`.msi`** (WiX). A **published** GitHub Release attaches all artifacts. Tags containing `-` (for example `v1.0.0-rc.1`) are marked **prerelease**. Regenerate branded installer bitmaps after changing colors: `pnpm generate-installer-assets`.

---

## Documentation

| Doc | Topic |
|-----|--------|
| [`docs/03-ARCHITECTURE.md`](docs/03-ARCHITECTURE.md) | High-level architecture (includes Speechmatics-centric desktop notes) |
| [`docs/07-DEVELOPMENT.md`](docs/07-DEVELOPMENT.md) | Toolchain, verify scripts, contribution workflow |
| [`docs/04-DATABASE.md`](docs/04-DATABASE.md) | SQLite-oriented data model |
| [`docs/guides/11-LIVE-DESKTOP-TESTING.md`](docs/guides/11-LIVE-DESKTOP-TESTING.md) | Canonical live desktop/dashboard operator runbook, test accounts, vendor switching, labelled audio, and evidence |
| [`docs/project/`](docs/project/) | Canonical roadmap, status board, and Jira/Asana-style implementation tickets |
| [`briefs/`](briefs/) | Per-phase implementation briefs (numbered) |
