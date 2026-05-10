# 03 — Architecture

> Read `02-SPECIFICATION.md` first. This document describes **how** the spec is delivered.

> **Current desktop build:** Live captions, post-meeting batch processing, speaker diarization, and Speech Intelligence summaries are implemented through **Speechmatics** (real-time WebSocket in `transcription/speechmatics.rs`, batch REST in `speechmatics_batch.rs`). The module layout keeps a clear seam so another vendor can be added later without rewriting the session pipeline. A Python sidecar process may still launch for development compatibility, but the primary speech stack no longer depends on it for transcription or recap.

---

## 1. Architectural drivers

The architecture must satisfy these competing forces:

| Driver | Implication |
|---|---|
| Local-first, privacy-first | All processing must work offline; no mandatory cloud |
| Pluggable AI providers | Hexagonal architecture, ports & adapters for every AI capability |
| Cross-platform (Mac + Win, later Linux + Mobile) | Thin platform layer, all business logic platform-agnostic |
| Future API/SaaS extension | Core domain logic must be deployable headlessly |
| Real-time UX (< 2s latency) | Streaming pipelines, no batch architecture |
| Subscription-ready | Feature flags, license checks at the domain edge, not scattered |
| Beginner-desktop-friendly developer | Familiar tech where possible; Rust kept minimal |

These drivers lead directly to the design below.

---

## 2. High-level architecture

The app is a **multi-process, layered, hexagonal architecture** with three runtimes living together:

```mermaid
flowchart TB
    subgraph User["User's Machine"]
        subgraph Tauri["Tauri Shell (Rust)"]
            MainWin[Main Window<br/>WebView]
            FloatWin[Floating Window<br/>WebView]
            RustCore[Rust Core<br/>Audio/Video Capture<br/>Window Mgmt<br/>FS, IPC]
        end

        subgraph WebApp["React App (TypeScript)"]
            UI[UI Layer<br/>shadcn + Tailwind]
            State[State<br/>Zustand + TanStack Query]
            Domain[Domain Layer<br/>Use cases]
            Ports[Ports<br/>interfaces]
        end

        subgraph Sidecar["Python Sidecar (FastAPI)"]
            ASR[Transcription<br/>faster-whisper]
            Diar[Diarization<br/>pyannote]
            Embed[Embeddings<br/>sentence-transformers]
            LLMLocal[Local LLM<br/>Ollama client]
        end

        subgraph Storage["Local Storage"]
            SQLite[(SQLite +<br/>SQLCipher +<br/>FTS5 + sqlite-vec)]
            Files[Audio/Video Files<br/>encrypted]
            Keychain[OS Keychain<br/>API keys]
        end
    end

    subgraph Cloud["Optional Cloud Services"]
        Anthropic[Anthropic API]
        OpenAI[OpenAI API]
        Deepgram[Deepgram]
        Sync[Sync Backend<br/>Supabase - v2]
    end

    MainWin <--> WebApp
    FloatWin <--> WebApp
    WebApp <-->|Tauri IPC| RustCore
    WebApp <-->|HTTP localhost| Sidecar
    RustCore --> Files
    RustCore --> SQLite
    RustCore --> Keychain
    Sidecar --> SQLite
    Sidecar -.->|optional| Anthropic
    Sidecar -.->|optional| OpenAI
    Sidecar -.->|optional| Deepgram
    WebApp -.->|v2| Sync
```

**Why three runtimes?**

- **Rust (Tauri)** — owns the OS. Audio/video capture, window management, filesystem, encryption. Tiny, fast, secure.
- **Python sidecar** — owns the AI. faster-whisper, pyannote, sentence-transformers all have first-class Python implementations and zero serious Rust equivalents at v1. Spawning it as a child process is standard Tauri practice.
- **TypeScript / React** — owns the UX. Where you (Numan) live. Domain logic stays here too because it must run identically on future mobile/web targets.

---

## 3. Layered view (Clean Architecture / Hexagonal)

```mermaid
flowchart LR
    subgraph UI["1. UI Layer"]
        Pages[Pages / Routes]
        Components[Components]
    end

    subgraph App["2. Application Layer"]
        UseCases[Use Cases<br/>StartRecording<br/>SummarizeMeeting<br/>SearchMeetings]
    end

    subgraph Domain["3. Domain Layer"]
        Entities[Entities<br/>Meeting, Speaker,<br/>Transcript, Summary]
        DomainSvc[Domain Services]
        Ports2[Ports / Interfaces]
    end

    subgraph Infra["4. Infrastructure Layer"]
        AudioAdapter[AudioRecorder<br/>via Tauri IPC]
        ASRAdapter[Transcriber<br/>faster-whisper / Deepgram]
        LLMAdapter[Summarizer<br/>Claude / OpenAI / Ollama]
        DBAdapter[Repository<br/>SQLite]
        FSAdapter[FileStore]
        KeyAdapter[KeyStore<br/>OS Keychain]
    end

    UI --> App
    App --> Domain
    Infra -->|implements| Ports2
    App -->|uses via DI| Ports2
```

### Dependency rule

Source dependencies point **inward**. Domain knows nothing about React, Tauri, or HTTP. Infrastructure depends on Domain (to implement its ports), never the other way. This is what makes the app:

- Easy to test (mock the ports)
- Easy to port to mobile (swap UI + Infra, keep Domain + App)
- Easy to expose as an API later (Domain runs server-side just as well)

---

## 4. Module structure (monorepo)

```
lumen/
├── apps/
│   ├── desktop/                       # Tauri app
│   │   ├── src/                       # React frontend
│   │   │   ├── pages/
│   │   │   ├── components/            # shadcn-ui based
│   │   │   ├── windows/               # main, floating
│   │   │   └── main.tsx
│   │   └── src-tauri/                 # Rust backend
│   │       ├── src/
│   │       │   ├── audio/             # cpal-based capture
│   │       │   ├── video/             # screencapture bindings
│   │       │   ├── windows/           # window management
│   │       │   ├── crypto/            # at-rest encryption
│   │       │   ├── ipc/               # Tauri commands
│   │       │   └── main.rs
│   │       └── Cargo.toml
│   ├── sidecar/                       # Python AI services
│   │   ├── lumen_ai/
│   │   │   ├── transcription/
│   │   │   ├── diarization/
│   │   │   ├── summarization/
│   │   │   ├── embeddings/
│   │   │   ├── api/                   # FastAPI routes
│   │   │   └── main.py
│   │   ├── pyproject.toml
│   │   └── tests/
│   └── website/                       # marketing site (later)
├── packages/
│   ├── core/                          # Domain + Application layers (TS)
│   │   ├── entities/
│   │   ├── use-cases/
│   │   ├── ports/
│   │   └── package.json
│   ├── ai-providers/                  # Pluggable AI adapters
│   │   ├── transcription/
│   │   │   ├── whisper-local.ts
│   │   │   ├── deepgram.ts
│   │   │   └── assemblyai.ts
│   │   ├── llm/
│   │   │   ├── anthropic.ts
│   │   │   ├── openai.ts
│   │   │   ├── ollama.ts
│   │   │   └── openai-compatible.ts
│   │   ├── diarization/
│   │   └── embeddings/
│   ├── ui/                            # Shared components, theme
│   ├── storage/                       # SQLite repos, migrations
│   ├── exporters/                     # PDF/DOCX/PPTX/MD generators
│   ├── i18n/                          # Translation files
│   └── config/                        # Shared TS/eslint/tsconfig
├── docs/                              # This folder
├── scripts/                           # Build, release, codegen
├── .github/workflows/                 # CI/CD
├── turbo.json                         # Turborepo config
├── pnpm-workspace.yaml
└── package.json
```

**Why monorepo?** When mobile lands, `packages/core` and `packages/ai-providers` ship unchanged. The mobile app becomes another `apps/*` consumer.

---

## 5. The plugin / adapter pattern (concrete)

Every AI capability is defined as an interface in `packages/core/ports/`:

```typescript
// packages/core/ports/transcriber.ts
export interface Transcriber {
  readonly id: string;
  readonly displayName: string;
  readonly supportsStreaming: boolean;
  readonly supportedLanguages: readonly string[];

  /** Streaming transcription. Pushes partial then final segments. */
  transcribeStream(
    audioStream: AsyncIterable<Float32Array>,
    options: TranscribeOptions,
    onSegment: (s: TranscriptSegment) => void,
  ): Promise<void>;

  /** One-shot transcription of a complete file. */
  transcribeFile(
    filePath: string,
    options: TranscribeOptions,
  ): Promise<TranscriptSegment[]>;
}
```

Adapters in `packages/ai-providers/transcription/`:

- `WhisperLocalTranscriber` — calls Python sidecar over HTTP
- `DeepgramTranscriber` — calls Deepgram WebSocket API
- `AssemblyAITranscriber` — REST polling
- `GroqWhisperTranscriber` — fast cloud Whisper

A simple **registry** maps user choice → adapter instance, and dependency injection wires it into use cases.

```typescript
// packages/ai-providers/registry.ts
export const transcribers = {
  'whisper-local': () => new WhisperLocalTranscriber(),
  'deepgram': (cfg) => new DeepgramTranscriber(cfg.apiKey),
  'assemblyai': (cfg) => new AssemblyAITranscriber(cfg.apiKey),
  'groq': (cfg) => new GroqWhisperTranscriber(cfg.apiKey),
} as const;
```

Adding a 5th provider = 1 new file + 1 line in the registry. **Open–closed principle satisfied.**

---

## 6. Critical flow: live recording + transcription

```mermaid
sequenceDiagram
    actor User
    participant UI as React UI<br/>(Floating Win)
    participant Rust as Rust Core
    participant Sidecar as Python Sidecar
    participant DB as SQLite

    User->>UI: Click Record
    UI->>Rust: invoke('start_recording', meeting_id)
    Rust->>Rust: Open mic + loopback streams<br/>(cpal / ScreenCaptureKit)
    Rust->>DB: INSERT meeting row
    Rust-->>UI: Recording started

    loop Every 200 ms chunk
        Rust->>Rust: Capture audio chunk
        Rust->>Rust: Append to .wav (encrypted)
        Rust-->>UI: emit('audio_level', rms)
        Rust->>Sidecar: POST /transcribe/stream<br/>(chunk bytes)
        Sidecar->>Sidecar: faster-whisper inference
        Sidecar-->>Rust: SSE: partial segment
        Rust-->>UI: emit('transcript_segment', seg)
        UI->>UI: Render live transcript
    end

    User->>UI: Click Stop
    UI->>Rust: invoke('stop_recording')
    Rust->>Rust: Close streams, finalize file
    Rust->>Sidecar: POST /diarize (full file)
    Sidecar-->>Rust: Speaker turns
    Rust->>DB: UPDATE transcript with speakers
    Rust->>Sidecar: POST /summarize
    Sidecar->>Sidecar: Call configured LLM
    Sidecar-->>Rust: Structured summary
    Rust->>DB: INSERT summary
    Rust-->>UI: emit('meeting_complete')
    UI->>UI: Show summary view
```

### Why streaming chunks of 200 ms?

- **Latency:** smaller chunks = faster partial transcripts.
- **Robustness:** if the app crashes, you've lost at most 200 ms of audio.
- **Memory:** never holds the full meeting in RAM.

A bigger window (~3 s) is internally maintained by `faster-whisper` for context, but the I/O unit is 200 ms.

---

## 7. Critical flow: speaker re-identification

```mermaid
flowchart TD
    Start([Diarization completes for meeting M]) --> ForEach{For each<br/>speaker turn}
    ForEach --> Extract[Compute voice embedding<br/>from turn audio]
    Extract --> Search[(Search voice-print store<br/>cosine similarity)]
    Search --> Match{Best match<br/>≥ 0.75?}
    Match -->|Yes| Auto[Auto-label with<br/>matched name]
    Match -->|No| Anon[Label as Speaker_N]
    Auto --> Next
    Anon --> Next{More turns?}
    Next -->|Yes| ForEach
    Next -->|No| Done([Display transcript])

    Done --> UserAction{User renames<br/>Speaker_N?}
    UserAction -->|Yes| Save[Average all embeddings<br/>for Speaker_N → store<br/>under user-chosen name]
    UserAction -->|No| End([End])
    Save --> End
```

- Voice-prints stored in `sqlite-vec` table: `(name, user_id, embedding[256])`.
- Whenever a speaker is named, we **append** to that name's embedding list and use **mean** for matching — robustness improves with each meeting.
- A "Voice profile" settings page lets users delete or merge profiles.

---

## 8. Activity diagram: end-to-end meeting workflow

```mermaid
flowchart TD
    A([App opens]) --> B{First run?}
    B -->|Yes| O[Onboarding wizard<br/>permissions + AI setup]
    B -->|No| H[Home screen]
    O --> H

    H --> C{User intent}
    C -->|Record now| FW[Open floating window]
    C -->|Browse history| LIST[Meetings list view]
    C -->|Search| SEARCH[Search view]
    C -->|Settings| SET[Settings view]

    FW --> REC[Click Record]
    REC --> CAP[Capture audio + mic]
    CAP --> LIVE[Live transcript streams<br/>to floating window]
    LIVE --> STOP{User stops?}
    STOP -->|No| CAP
    STOP -->|Yes| FINALIZE[Finalize recording]

    FINALIZE --> DIAR[Run diarization]
    DIAR --> RECOG[Match voices vs profiles]
    RECOG --> SUM[Run summarization with<br/>selected template]
    SUM --> VIZ[Generate insights visuals]
    VIZ --> SAVE[(Save to DB)]
    SAVE --> SHOW[Show review screen]

    SHOW --> EDIT{User edits?}
    EDIT -->|Rename speaker| RN[Update voice profile]
    EDIT -->|Fix transcript| FIX[Update transcript text]
    EDIT -->|Re-summarize| RES[Pick new template/model<br/>regenerate]
    EDIT -->|Export| EXP[Generate PDF/DOCX/PPTX]
    EDIT -->|None| DONE([Meeting saved])

    RN --> SHOW
    FIX --> SHOW
    RES --> SHOW
    EXP --> DONE
```

---

## 9. Component diagram (React side)

```mermaid
flowchart TB
    subgraph Windows
        Main[MainWindow<br/>BrowserRouter]
        Float[FloatingWindow<br/>BrowserRouter]
    end

    subgraph Pages
        Home[HomePage]
        MeetingDetail[MeetingDetailPage]
        Settings[SettingsPage]
        Search[SearchPage]
        Onboard[OnboardingPage]
    end

    subgraph SharedComponents
        Player[AudioVideoPlayer]
        TranscriptView[TranscriptView]
        SummaryView[SummaryView]
        SpeakerEditor[SpeakerEditor]
        InsightsPanel[InsightsPanel]
        ThemeProvider[ThemeProvider]
        I18nProvider[I18nProvider]
    end

    subgraph State
        ZRecord[recordingStore<br/>Zustand]
        ZSettings[settingsStore]
        ZTheme[themeStore]
        TQ[TanStack Query<br/>server state]
    end

    subgraph DataAccess
        TauriClient[tauriClient<br/>typed wrapper]
        SidecarClient[sidecarClient<br/>HTTP/SSE]
        UseCases[Use cases from core]
    end

    Main --> Pages
    Float --> TranscriptView
    Pages --> SharedComponents
    SharedComponents --> State
    Pages --> State
    State --> DataAccess
    DataAccess --> UseCases
```

---

## 10. Caching & performance strategy

| Cache layer | What it caches | Why | Invalidation |
|---|---|---|---|
| **TanStack Query** | DB read responses (meeting list, summaries, settings) | Avoid round-trip on tab switches; stale-while-revalidate UX | On mutation via cache keys |
| **In-memory ASR window** | Last 30s of audio context for streaming transcriber | Whisper accuracy improves with context; can't re-fetch from disk fast enough | Rolling buffer, FIFO |
| **Embedding cache** | Voice-print embeddings (≤ 1000 profiles) | Cosine similarity must be ms-fast during diarization | On profile add/delete |
| **Model cache** | Whisper / Ollama models on disk | Avoid re-download | Manual via Settings |
| **Summary cache** | (transcript_hash, template, model) → summary | Avoid re-billing API for same input + idempotency | On transcript edit, hash changes |
| **OS file cache** | Audio/video file blocks | Free, courtesy of OS | OS-managed |

We deliberately **do not** cache:
- Live partial transcripts (they're ephemeral)
- Search results (FTS5 is fast enough)
- Theme tokens (CSS handles it)

---

## 11. IPC contracts

Tauri commands are the **only** Rust↔JS interface. Each is typed via `specta` (Rust) → auto-generated TypeScript types so the contract can't drift.

```rust
// src-tauri/src/ipc/recording.rs
#[tauri::command]
#[specta::specta]
pub async fn start_recording(
    meeting_title: Option<String>,
    capture_video: bool,
    state: State<'_, AppState>,
) -> Result<MeetingId, AppError> { /* ... */ }
```

The frontend imports the generated bindings: `import { startRecording } from '@/bindings'`. No magic strings.

The Python sidecar exposes a small **localhost-only** FastAPI on a random ephemeral port (passed into the Rust core at spawn). The frontend never talks to it directly — Rust proxies. This keeps the sidecar isolated and not exposed to the WebView's origin policy quirks.

---

## 12. Security model

| Concern | Mitigation |
|---|---|
| At-rest data theft | SQLCipher (database) + AES-GCM file encryption (audio/video). Master key in OS keychain. |
| API key leakage | Keys never touch JS — Rust reads from keychain and proxies the call. |
| Tauri WebView XSS | CSP locked to `default-src 'self'`; no `unsafe-inline`; all assets bundled. |
| Sidecar exposure | Bind 127.0.0.1 only; auth token required on every request, generated at spawn. |
| Update security | Tauri updater with Ed25519 signing. |
| Telemetry | Off by default. Opt-in only. Anonymous, aggregated. |
| Microphone abuse | Visible recording indicator at all times during capture. |

---

## 13. Future-proofing decisions

| Future need | What we did now |
|---|---|
| Mobile app (iOS/Android) | All business logic in `packages/core` (pure TS). React Native or Capacitor app reuses it. |
| Linux desktop | Tauri supports Linux out of the box; only audio capture adapter needs a Linux variant (PipeWire/PulseAudio). |
| Headless API / SaaS | `packages/core` runs in Node.js. Domain layer doesn't know it's not in a browser. |
| Subscription tiers | `packages/core/feature-flags.ts` checks `license.tier` at use-case entry — gates are centralized. |
| Self-hosted enterprise | Sync backend can be deployed by customer; license server pluggable. |
| Plugin marketplace | Adapter pattern + signed plugin format → 3rd parties can add transcribers/summarizers. |

---

## 14. Open architectural questions

These should be resolved early in implementation but are non-blocking for kickoff:

1. **Bundle Python sidecar or require user install?** *Recommendation: bundle via PyInstaller for v1; optional system Python for power users.*
2. **whisper.cpp vs faster-whisper?** *Recommendation: start with faster-whisper (Python sidecar already there); evaluate whisper.cpp Rust port if startup time is too slow.*
3. **Local LLM via Ollama HTTP or llama.cpp embedded?** *Recommendation: Ollama — user already has it for other tools, less for us to maintain.*
4. **Single binary vs separate updater?** *Recommendation: Tauri's built-in updater.*

---

## 15. Phase 2 cloud data plane (additive; supersedes lone SQLite as SoT)

The product direction on the **`feat/deepgram-integration` / Phase 2 track** is documented in **`docs/phase2/`**: **managed PostgreSQL** is the **system of record** for all **syncable application data** (meetings, transcripts, summaries, metering, entitlements, etc.), while **SQLite on desktop** acts as an **offline-capable cache** with an **outbox**. **Audio, video, and other media files remain local**; only **metadata** syncs unless a future feature explicitly uploads blobs.

Auth, subscription webhooks, usage ingest, and conflict policy are specified in **`docs/phase2/11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`**. The canonical monolith diagram in §2 still applies at the logical layer; the **Sync** and **Platform API** boxes materialize as concrete services in that plan.
