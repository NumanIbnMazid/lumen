# 05 — Tech Stack

> Every choice below comes with the question it answers and the alternatives we rejected. **You should challenge any of these before development starts.** Decisions made now are cheap; changes after the codebase grows are expensive.

---

## TL;DR

| Layer | Choice |
|---|---|
| Desktop shell | **Tauri 2** |
| Language (shell) | **Rust** (kept minimal) |
| Frontend framework | **React 18 + TypeScript** |
| Build tool | **Vite** |
| Styling | **TailwindCSS 4** + shadcn/ui |
| State | **Zustand** + **TanStack Query** |
| Routing | **TanStack Router** |
| AI sidecar | **Python 3.11 + FastAPI** |
| Local ASR | **faster-whisper** |
| Diarization | **pyannote.audio** |
| Local LLM | **Ollama** (HTTP client) |
| Cloud LLM | Anthropic / OpenAI / Gemini / Groq (pluggable) |
| Database | **SQLite** + **SQLCipher** + **FTS5** + **sqlite-vec** |
| Embedding model | `bge-small-en-v1.5` (semantic) + `pyannote/embedding` (voice) |
| Auth (v2) | **Better Auth** or **Clerk** |
| Sync (v2) | **Supabase** |
| Monorepo | **pnpm workspaces** + **Turborepo** |
| Testing (TS) | **Vitest** + **Playwright** + **Testing Library** |
| Testing (Rust) | **cargo test** + **cargo nextest** |
| Testing (Python) | **pytest** + **pytest-asyncio** |
| CI/CD | **GitHub Actions** |
| Code quality | **Biome** (lint+format), **ruff**, **rustfmt**, **clippy** |
| Docs site | **VitePress** |
| Marketing site | **Astro** (later) |
| Error reporting | **Sentry** (opt-in only) |
| Analytics | **PostHog** (self-hosted, opt-in only) |
| Versioning | **Changesets** + **conventional commits** |

---

## 1. Desktop shell: Tauri 2 (vs Electron)

**Question:** What wraps our React app into a native desktop app?

**Choice:** **Tauri 2.**

| Criterion | Tauri 2 | Electron |
|---|---|---|
| Bundle size | ~10 MB | ~150 MB |
| Memory | ~80 MB idle | ~250 MB idle |
| Startup time | ~0.4 s | ~1.5 s |
| Native APIs | First-class via Rust | Node + native modules |
| Apple Silicon | Native ARM64 | Native ARM64 |
| Multi-window | Yes, easy | Yes |
| Auto-updater | Built-in (Ed25519) | electron-updater |
| Maturity | 2.0 stable since Oct 2024 | Decade+ |
| Learning curve for you | Rust required for OS bits | Just JS |

**Why Tauri wins for this app specifically:**

1. **Performance for AI workloads** — your CPU/RAM headroom matters when faster-whisper is running.
2. **Bundle size for a paid product** — first impressions; nobody wants a 200MB notes app.
3. **Security model** — explicit allowlist; the WebView can only do what you list.
4. **Long-term cost** — a smaller stack to maintain, and Rust audio/video bindings are excellent.

**Honest downside for you:** you'll touch Rust. We minimize it — Rust handles audio capture, file I/O, encryption, IPC, window management. **No business logic in Rust.** All of that is TypeScript. Claude Code can write the Rust glue confidently.

**When to reconsider:** If pyannote / faster-whisper sidecar packaging becomes a nightmare, falling back to Electron with `electron-python` is a 2-week migration since the React + Python code is reused as-is.

---

## 2. Frontend: React + TypeScript + Vite

**Choice:** **React 18 + TypeScript 5 + Vite 5.**

- React because you know it (web dev background).
- TypeScript because the IPC contracts are auto-generated types — drift-free Rust↔TS↔Python.
- Vite because it's the fastest dev loop and Tauri ships first-class Vite integration.

**Alternatives weighed:**

- **SolidJS / Svelte:** smaller bundles, faster runtime — but smaller ecosystem for the niche components we'll need (waveform editors, virtualized lists).
- **Next.js:** SSR-oriented; we're a desktop app, no benefit.
- **Vanilla TS:** too much yak-shaving for this scope.

---

## 3. Styling: Tailwind CSS 4 + shadcn/ui + custom glass tokens

You asked specifically for **Tailwind** and **Apple Glass feel**. Good combo:

- **Tailwind 4** uses the new CSS engine — faster builds, native CSS variables.
- **shadcn/ui** gives accessible primitives we copy into the repo (no vendor lock-in).
- **Custom glass tokens** in `packages/ui/tokens.ts` define translucency, blur, vibrancy values to match macOS Liquid Glass aesthetics.

Glass effect recipe:
```css
.glass {
  background: color-mix(in srgb, var(--surface) 60%, transparent);
  backdrop-filter: blur(20px) saturate(180%);
  -webkit-backdrop-filter: blur(20px) saturate(180%);
  border: 1px solid color-mix(in srgb, var(--border) 50%, transparent);
}
```

On macOS, Tauri's `transparent` window flag + `vibrancy` set to `Hud` or `UnderWindowBackground` gives genuine OS-native vibrancy under the WebView for the *real* Apple feel. On Windows, we approximate with Mica (Windows 11) via `window-vibrancy` crate.

---

## 4. State management

| Concern | Tool | Why |
|---|---|---|
| **Server state** (DB query results) | **TanStack Query** | Caching, stale-while-revalidate, automatic invalidation. The DB *is* the server here. |
| **UI state** (drawer open, current tab) | **Zustand** | Minimal API, no providers, easy to test |
| **Forms** | **React Hook Form + Zod** | Standard combo, integrates with our shared schemas |

**No Redux, no MobX, no Recoil.** Modern React + Zustand + TanStack Query covers this app's needs without ceremony.

---

## 5. Routing: TanStack Router

Type-safe routes generated from file structure. Less popular than React Router, but the TS ergonomics are dramatically better — and we have a multi-window app where typed nav helps.

---

## 6. AI sidecar: Python 3.11 + FastAPI

**Question:** Where do we run faster-whisper, pyannote, and embedding models?

**Choice:** Bundled Python sidecar. Tauri spawns it on app start; FastAPI serves localhost:<random>.

**Why Python:**
- faster-whisper, pyannote.audio, sentence-transformers — all idiomatic Python, all production-grade
- Zero competitive Rust port for diarization at v1
- You already know Python

**Why FastAPI:**
- Async ergonomics, streaming responses (SSE) for live transcription
- Pydantic schemas double as docs and JSON contracts

**Packaging:** **PyInstaller** with `--onedir` for v1. Per platform: ~150 MB sidecar (mostly torch/numpy). Models downloaded on first use to user data dir (not bundled).

**Alternative considered:** Pure Rust via `whisper-rs`. Saves bundle size and one process, but loses pyannote and a known dev path. We may migrate transcription-only to whisper-rs in v2.

---

## 7. Database: SQLite + SQLCipher + FTS5 + sqlite-vec

Already discussed in `04-DATABASE.md`. Key library choices:

- **rusqlite** (Rust) with `bundled-sqlcipher-vendored-openssl` feature — single static link, no system OpenSSL drama.
- **sqlite-vec** loaded as runtime extension (not via Rust crate) so we get the latest performance work upstream.
- TS-side: we don't access SQLite from JS at all. Always via Rust IPC. This keeps a single source of truth and lets us add transactions/encryption uniformly.

---

## 8. AI providers (pluggable adapters)

| Capability | Default | Alternatives | Cloud option |
|---|---|---|---|
| Transcription (live) | `faster-whisper` (small.en or medium for code-switch) | whisper.cpp, MLX-Whisper (Mac), Vosk | Deepgram, AssemblyAI streaming, Groq Whisper |
| Diarization | pyannote.audio 3.1 | NeMo MSDD | Deepgram (built-in), AssemblyAI |
| Voice embedding | pyannote/embedding | speechbrain ECAPA | n/a (privacy) |
| Summarization | Ollama (`llama3.1:8b` default) | LM Studio | **Anthropic Claude** (recommended), OpenAI, Gemini, Groq, OpenAI-compatible |
| Semantic search embedding | `bge-small-en-v1.5` | `e5-small`, `gte-small` | OpenAI text-embedding-3-small |

**Why Claude as the default cloud LLM:** longest context window for full-meeting summarization, strong instruction following for templates, and our own dogfooding. (Plus, you're already using Claude.)

**Library:** for each cloud provider, we use the **official SDK** when available. For OpenAI-compatible endpoints (LM Studio, vLLM, Together, OpenRouter) we use the OpenAI SDK with custom `baseURL`.

---

## 9. Audio & video capture (Rust)

| Platform | Audio | Video |
|---|---|---|
| **macOS** | `cpal` for mic; `screencapturekit-rs` for system audio + screen | `screencapturekit-rs` |
| **Windows** | `cpal` for mic; `wasapi-loopback` for system audio | Windows Graphics Capture via `windows-capture` crate |
| **Linux (later)** | `cpal` (PipeWire) | `pipewire-rs` |

Cross-platform abstraction lives in `apps/desktop/src-tauri/src/audio/` with one trait `AudioRecorder` and per-OS impls.

**Encoding:**
- Audio: raw f32 PCM → resampled to 16 kHz mono for ASR; original 48 kHz stereo retained as `.flac` (lossless, ~50% the size of WAV).
- Video: H.264 via `ffmpeg-next` (system ffmpeg required) or hardware encoder (VideoToolbox on Mac, MediaFoundation on Win) for performance.

---

## 10. Authentication & cloud sync (v2)

**For v1, no auth.** Local user is implicit. The DB has a `user` table with one row.

**For v2, choose between:**

- **Better Auth** — open-source, runs on your own backend. More work upfront, full control. Recommended if you'll self-host.
- **Clerk** — managed, beautiful UI, SSO out of the box. Easy but $$ at scale. Recommended if speed-to-market wins.
- **Supabase Auth** — bundled with sync backend; OK SSO; OAuth providers built in. The pragmatic choice if you go with Supabase for sync anyway.

**Recommendation:** **Supabase** for the whole back-end (Auth + Postgres + Storage + Realtime). Single vendor, free tier covers early users, schema mirrors local SQLite.

---

## 11. Documentation

- **In-app help:** rendered Markdown from `/docs-source/*.md`, indexed at build time.
- **Public docs site:** **VitePress** — fast, Markdown-first, plays nicely with our existing TS tooling.
- **API reference (internal plugin SDK):** **TypeDoc** for the `packages/core` exports + `packages/ai-providers` interface contracts.

---

## 12. Marketing website (later)

**Astro** with the Tailwind integration. Pre-rendered static, image optimization built in, deployable to any static host (Vercel, Cloudflare Pages, Netlify, GitHub Pages). One `apps/website/` folder; no shared CSS code with the desktop app, but shared brand tokens.

---

## 13. Tooling, lint, format

- **Biome** for TS/JS — single tool replacing ESLint + Prettier. Fast, fewer configs.
- **ruff** + **black** for Python.
- **rustfmt** + **clippy --deny warnings** for Rust.
- **lefthook** for git hooks (faster than husky).
- **commitlint** with conventional commits.
- **Changesets** for versioning + changelog automation.

---

## 14. CI/CD

**GitHub Actions** — see `07-DEVELOPMENT.md` for the full pipeline. Highlights:

- PR pipeline: lint, typecheck, unit tests (TS/Rust/Python), e2e on Mac + Windows
- Release pipeline: build signed Tauri bundles, sign + notarize macOS, upload to GitHub Releases, generate updater manifest
- Docs deploy: every merge to `main` rebuilds VitePress, deploys to GitHub Pages

---

## 15. Why **NOT** these popular picks

| Rejected | Why |
|---|---|
| Electron | Bundle/RAM/perf — already covered |
| Next.js | We're not a server app |
| Redux Toolkit | Overkill for this scope |
| MUI / Chakra | Heavy, opinionated visuals fight Tailwind/glass |
| Prisma | Pulls Node into the runtime; rusqlite is plenty |
| Docker for sidecar | We need it bundled in the installer, not deployed |
| Yarn | pnpm is faster, lighter, monorepo-native |
| ESLint + Prettier | Biome replaces both with one binary |
| Cypress | Playwright covers what we need + works inside Tauri |
| Jest | Vitest is faster and ESM-native |
| GitHub-hosted Mac runners only | We'll need self-hosted or paid M1 runners — note in CI doc |
