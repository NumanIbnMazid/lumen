# 02 — Specification

> **Audience:** Claude Code, you, future contributors.
> **Status:** v1.0 draft. Anything marked **[v1]** is in scope for the first shipped release; **[v2]** / **[v3]** / **[later]** are future work, captured for architectural decisions.

---

## 1. Product summary

**Lumen** is a cross-platform desktop application (macOS Apple Silicon + Windows x64/ARM64) that:

1. **Records** any meeting on your computer — Zoom, Meet, Teams, in-person, podcasts — by capturing system audio + microphone + (optionally) screen, *without joining the call as a bot*.
2. **Transcribes live** with near-instant latency, supporting English, Bengali, and 50+ other languages (whichever the chosen model supports).
3. **Identifies speakers** using on-device diarization, lets you tag/rename them once, then auto-recognizes them in future meetings via a voice-print store.
4. **Summarizes** the meeting using an LLM — local (Ollama) or cloud (Claude / OpenAI / Gemini with user-supplied keys) — into one of several structured templates.
5. **Stores everything locally** by default, encrypted, searchable, exportable.
6. **Is configurable** — every AI service is pluggable, every UI element themeable, every workflow scriptable.

The core philosophy: **your meetings, your data, your AI choice.**

---

## 2. Target users

| Persona | Use case |
|---|---|
| **Numan-style consultant** | Client calls in English + Bengali, needs verbatim record + action items |
| **Engineering manager** | Standups, 1:1s, design reviews — wants summaries & decisions log |
| **Researcher / journalist** | Interviews — needs accurate quotes with timestamps |
| **Solopreneur** | Sales calls + customer interviews — wants searchable archive |
| **Privacy-conscious user** | Refuses to use cloud-bot tools — wants 100% local pipeline |

---

## 3. Functional requirements

### 3.1 Recording **[v1]**

- **R-1.1** Capture system audio (loopback) + microphone simultaneously, mixed into a single stream and stored as separate channels for later isolation.
- **R-1.2** Capture screen video optionally (off by default, user toggleable per recording).
- **R-1.3** Save raw audio as `.wav` (16-bit PCM, 16 kHz mono mixed + 48 kHz stereo originals retained for export) and video as `.mp4` (H.264 + AAC).
- **R-1.4** Recording starts within **500 ms** of the user clicking record.
- **R-1.5** Recording works **without joining the meeting as a bot** — purely OS-level capture.
- **R-1.6** Pause / resume support without file fragmentation (pauses are markers, not splits).
- **R-1.7** Auto-detect when a meeting app (Zoom, Meet, Teams) is in foreground and offer one-click "Record this meeting." **[v2]**
- **R-1.8** Automatic recording start when calendar event begins. **[v2]**

### 3.2 Live transcription **[v1]**

- **R-2.1** Transcription appears in the floating window with **< 2 second** end-to-end latency (audio capture → display) when using local `faster-whisper` small/medium model on M-series silicon, or **< 1 second** when using Deepgram/AssemblyAI streaming.
- **R-2.2** Streaming-style display: partial hypotheses update in place until a sentence boundary is reached, then the line is finalized.
- **R-2.3** Language auto-detection on first 30 seconds, with manual override.
- **R-2.4** Code-switching (English ↔ Bengali in the same sentence) handled gracefully by Whisper-large or Bengali-specific models.
- **R-2.5** All transcription happens against **timestamps** (start_ms, end_ms) per word/segment for later replay sync.

### 3.3 Speaker identification **[v1]**

- **R-3.1** On-device diarization using `pyannote.audio` (Python sidecar) — labels speakers as `Speaker_1`, `Speaker_2`, etc.
- **R-3.2** After meeting, user can rename `Speaker_1` → "Sarah" in the transcript review UI.
- **R-3.3** When user names a speaker, the embedding is saved to a per-user **voice-print store**.
- **R-3.4** In subsequent meetings, the diarizer matches new voice embeddings against the store and auto-labels with confidence ≥ 0.75; below that it falls back to `Speaker_N` and asks for confirmation.
- **R-3.5** User can merge two speaker labels in the review UI (handy when diarization splits one person across two clusters).

### 3.4 Summarization **[v1]**

- **R-4.1** After recording stops, transcript + speaker labels are sent to the chosen LLM with a user-selected template.
- **R-4.2** Templates available at v1:
  - **General Meeting** — purpose, attendees, key topics, decisions, action items, open questions
  - **1:1 Meeting** — discussion items, blockers, growth/feedback, follow-ups
  - **Standup** — what was done, what's next, blockers per person
  - **Sales Call** — customer pain, objections, commitments, next steps
  - **Interview** — candidate background, key answers, evaluator notes
  - **Custom** — user-provided system prompt
- **R-4.3** Each section in the summary is anchored with **timestamps** that link back to the audio/video and transcript position. Clicking a timestamp jumps the player.
- **R-4.4** Summarization works with: local Ollama (any installed model), Anthropic Claude API, OpenAI, Google Gemini, Groq, OpenAI-compatible endpoints (LM Studio, vLLM, etc.).
- **R-4.5** Summary regeneration with a different template or model is one click.

### 3.5 AI provider configuration **[v1]**

- **R-5.1** Settings page lists each AI capability (transcription, diarization, summarization, embedding) and lets the user pick a provider per capability.
- **R-5.2** Cloud API keys stored in OS keychain (macOS Keychain, Windows Credential Manager) — **never** in plain config files.
- **R-5.3** Local model selector lists installed Ollama models / Whisper variants and allows download from within the app.
- **R-5.4** "Test connection" button per provider before saving.

### 3.6 Search **[v1]**

- **R-6.1** Full-text search across all transcripts, summaries, and titles using SQLite FTS5.
- **R-6.2** Semantic search across summaries using local embeddings (gte-small or bge-small) stored in `sqlite-vec`.
- **R-6.3** Search filters: date range, speaker, language, template type.
- **R-6.4** Click a result → opens the meeting at the matching timestamp.

### 3.7 Playback & review **[v1]**

- **R-7.1** Per-meeting view shows: video player (if captured) OR audio waveform, synchronized transcript, summary panel.
- **R-7.2** Click any word in the transcript to seek the player to that timestamp.
- **R-7.3** Edit transcript inline (corrections persist; original audio is the immutable source).
- **R-7.4** Highlight + add private notes anchored to timestamps.
- **R-7.5** Playback speed 0.5x – 2x.

### 3.8 Export & share **[v1]**

- **R-8.1** Export summary + transcript as: **PDF**, **DOCX**, **PPTX**, **Markdown**, **plain text**, **SRT subtitles**.
- **R-8.2** Export uses templating (Handlebars-style) so user can customize the look of exported docs.
- **R-8.3** "Share link" generates a local HTML file with the summary; cloud share is **[v2]**.

### 3.9 Graphical summary **[v1]**

- **R-9.1** After summarization, an "Insights" panel can render an auto-generated visual: timeline of topics, speaker talk-time pie chart, word cloud, key-decisions flowchart.
- **R-9.2** Visuals generated client-side (D3 / Recharts) from structured data the LLM produced — not generated as raster images. They're crisp at any zoom and exportable to SVG/PNG.

### 3.10 Floating recorder window **[v1]**

- **R-10.1** Always-on-top, frameless, draggable, resizable.
- **R-10.2** Compact mode: ~280×80 px showing record/pause/stop, timer, audio meter, language pill.
- **R-10.3** Expanded mode: ~480×640 px showing live transcript, speaker labels, recent meetings list.
- **R-10.4** Toggle compact ↔ expanded with one click; remembers last position.
- **R-10.5** Glassmorphism / Apple "Liquid Glass" look (translucent background, soft blur, vibrant accents) implemented with TailwindCSS + backdrop-filter.

### 3.11 Authentication & sync **[v2]**

- **R-11.1** App is **fully usable offline without an account** — local-first.
- **R-11.2** Optional sign-in (email + password, Google SSO, Apple Sign-In, Microsoft) for: settings sync, voice-print store sync, license validation, cloud backup.
- **R-11.3** Sync via Supabase or self-hosted backend; conflict resolution last-write-wins per record with a "view history" option.

### 3.12 Themes **[v1]**

- **R-12.1** Light / Dark / System.
- **R-12.2** Accent color picker (8 presets + custom).
- **R-12.3** Optional "high-contrast" theme for accessibility.
- **R-12.4** Theme defined as CSS variables so users can author custom themes via JSON file. **[v2]**

### 3.13 Onboarding & documentation **[v1]**

- **R-13.1** First-run wizard: permissions (microphone, screen recording), choose AI providers, run a 30-second test recording, see your first transcript.
- **R-13.2** In-app help drawer with searchable docs.
- **R-13.3** Public documentation site (Docusaurus or VitePress) deployed via GitHub Pages.

### 3.14 Marketing website **[later]**

- **R-14.1** Static site (Astro or Next.js static export) with hero, features, pricing, demo video, blog, docs link, download buttons.

---

## 4. Non-functional requirements

| ID | Requirement | Target |
|---|---|---|
| **NFR-1** Performance | Idle CPU | < 2% on M-series, < 5% on Windows |
| **NFR-2** Performance | Recording CPU | < 15% (excluding ML) |
| **NFR-3** Performance | Live transcription latency | < 2 s local, < 1 s cloud |
| **NFR-4** Performance | App startup | < 1.5 s cold launch |
| **NFR-5** Memory | Idle | < 200 MB |
| **NFR-6** Memory | Recording 1 hr meeting | < 600 MB |
| **NFR-7** Bundle size | Installer | < 50 MB (excl. local models) |
| **NFR-8** Reliability | Crash-free sessions | > 99.5% |
| **NFR-9** Reliability | No data loss on app crash mid-recording | Audio chunked + flushed every 5 s |
| **NFR-10** Security | Recordings encrypted at rest | AES-256 (SQLCipher + file encryption) |
| **NFR-11** Security | API keys | OS keychain only |
| **NFR-12** Privacy | No telemetry without explicit opt-in | Zero by default |
| **NFR-13** Accessibility | WCAG 2.1 AA | Keyboard nav, screen-reader labels, focus rings |
| **NFR-14** i18n | UI strings externalized | i18next, English + Bengali at v1 |
| **NFR-15** Modularity | Replace any AI provider | Single interface, no core code change |
| **NFR-16** Testability | Unit test coverage | ≥ 80% for `core` and `ai-providers` packages |

---

## 5. User stories (ranked)

These map directly to v1 sprint planning in `06-PROJECT_PLAN.md`.

1. As a user, I can click "Record" and capture system audio + mic into a local file.
2. As a user, I see live transcription in a floating window during the call.
3. As a user, after I stop recording, I get a summarized note with timestamps.
4. As a user, I can rename `Speaker_1` to a real name and have it stick.
5. As a user, I can use my own OpenAI/Anthropic API key.
6. As a user, I can run everything fully locally with no cloud calls.
7. As a user, I can search "what did Sarah say about pricing last month?" and find it.
8. As a user, I can replay the audio with the transcript scrolling in sync.
9. As a user, I can export a meeting as a PDF and email it.
10. As a user, I can pick a 1:1 / standup / sales template before the call.
11. As a user on Windows, the app works as well as on Mac.
12. As a Bengali speaker, code-switched English + Bengali is transcribed accurately.
13. As a user, the floating window stays out of the way but is always reachable.
14. As a user, my data is encrypted on disk.
15. As a user, I can undo / re-run summarization with a different model.

---

## 6. Out of scope for v1

- Real-time meeting bot that joins calls
- Live translation (only transcription in the spoken language)
- Mobile apps (iOS/Android) — architecture supports it, no v1 build
- Linux desktop (planned, but not v1)
- Team / multi-user collaboration features
- Cloud-only mode (we are local-first)
- Calendar integration (auto-detect & start)
- Integrations with Notion / Slack / etc.
- Real-time collaboration on transcripts

These are tracked in `09-ROADMAP.md`.

---

## 7. Acceptance criteria (gates for v1 release)

- [ ] Records 1 hour meeting with mic + system audio without dropouts on Mac M1/M2/M3 and Windows 11.
- [ ] Live transcription reaches < 2 s latency with `faster-whisper-medium` on M2 Pro.
- [ ] English and Bengali transcripts achieve ≥ 90% word accuracy on a held-out test set of 10 sample meetings.
- [ ] Speaker auto-recognition reaches ≥ 80% accuracy after 3 named meetings per speaker.
- [ ] Summarization with default Claude template completes within 30 s for a 60-minute transcript.
- [ ] Search returns results in < 200 ms over 100 stored meetings.
- [ ] Floating window is fully draggable, resizable, always-on-top, and remembers position across launches.
- [ ] Export to PDF/DOCX/PPTX produces correctly formatted output for all 6 templates.
- [ ] Crash-free session rate ≥ 99.5% in dogfooding for 2 weeks.
- [ ] Bundle size < 50 MB; cold start < 1.5 s on M2.
- [ ] All security requirements (NFR-10/11/12) verified by audit checklist.
- [ ] Documentation site live with quickstart, full feature docs, and API reference (for the internal plugin API).
