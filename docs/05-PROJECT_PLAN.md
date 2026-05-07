# 06 — Project Plan

> Realistic plan for a solo developer (you) working with Claude Code as a force multiplier. Adjust calendar weeks based on your hours per week. The plan assumes ~25 focused hours/week.

---

## 1. Phasing

We split v1 into **6 phases**. Each phase has a "demoable outcome" — something you can show / use yourself. No phase exceeds 3 weeks; small batches reduce risk.

| # | Phase | Duration | Demoable outcome |
|---|---|---|---|
| 0 | Foundations | 1 week | Repo scaffolded, CI green, dummy app launches on Mac + Win |
| 1 | Recording engine | 3 weeks | Click record → audio file on disk with mic + system audio |
| 2 | Live transcription | 3 weeks | Floating window shows live captions during recording |
| 3 | Summary + speaker ID | 3 weeks | After stop, get a summary with named speakers |
| 4 | Library, search, playback | 2 weeks | Full meetings list, search, replay-with-transcript-sync |
| 5 | Export, themes, polish | 2 weeks | PDF/DOCX/PPTX export, theme switcher, glassmorphism |
| 6 | Onboarding, docs, beta | 2 weeks | First-run wizard, docs site, signed installers, private beta |

**Total: ~16 weeks (~4 months)** to private beta. Add 4 weeks for public release polish, marketing site, and bug fixes from beta feedback. **~5 months total to public v1.**

---

## 2. Gantt-style timeline

```mermaid
gantt
    title Lumen v1 Roadmap (calendar weeks)
    dateFormat  YYYY-MM-DD
    excludes    weekends

    section Phase 0
    Repo + CI scaffolding              :p0a, 2026-05-11, 5d
    Tooling + skeleton windows         :p0b, after p0a, 2d

    section Phase 1: Recording
    Audio capture (Mac)                :p1a, after p0b, 5d
    Audio capture (Windows)            :p1b, after p1a, 4d
    Video capture                      :p1c, after p1b, 3d
    Encryption + file lifecycle        :p1d, after p1c, 3d
    Phase 1 tests + demo               :milestone, p1m, after p1d, 0d

    section Phase 2: Transcription
    Python sidecar bootstrap           :p2a, after p1d, 3d
    faster-whisper integration         :p2b, after p2a, 4d
    Streaming pipeline + IPC           :p2c, after p2b, 4d
    Floating window UI                 :p2d, after p2c, 3d
    Bengali / multi-lang validation    :p2e, after p2d, 3d
    Phase 2 milestone                  :milestone, p2m, after p2e, 0d

    section Phase 3: Summary + Speakers
    Diarization integration            :p3a, after p2e, 4d
    Voice profile store + matching     :p3b, after p3a, 4d
    LLM provider adapters              :p3c, after p3b, 3d
    Templates + summary UI             :p3d, after p3c, 4d
    Insights visualizations            :p3e, after p3d, 2d
    Phase 3 milestone                  :milestone, p3m, after p3e, 0d

    section Phase 4: Library
    Meetings list + filters            :p4a, after p3e, 3d
    FTS + semantic search              :p4b, after p4a, 3d
    Playback with transcript sync      :p4c, after p4b, 4d
    Phase 4 milestone                  :milestone, p4m, after p4c, 0d

    section Phase 5: Export + Polish
    PDF/DOCX/PPTX exporters            :p5a, after p4c, 4d
    Themes + glass refinement          :p5b, after p5a, 3d
    Performance tuning                 :p5c, after p5b, 3d

    section Phase 6: Beta
    Onboarding + docs                  :p6a, after p5c, 4d
    Code signing + notarize            :p6b, after p6a, 2d
    Private beta launch                :milestone, beta, after p6b, 0d
    Beta fixes                         :p6c, after beta, 14d
    Public v1                          :milestone, v1, after p6c, 0d
```

---

## 3. Critical path

These are the items that, if delayed, push v1 right. Everything else can slip without moving the launch.

```mermaid
flowchart LR
    A[Audio capture<br/>both OS] --> B[Sidecar boots<br/>+ chunked transcription]
    B --> C[Streaming UI<br/>with sync] --> D[Diarization<br/>+ voice store]
    D --> E[LLM adapter<br/>+ first template] --> F[Playback sync]
    F --> G[Code signing<br/>+ notarization] --> H[Beta launch]

    style A fill:#fee,stroke:#c33
    style B fill:#fee,stroke:#c33
    style D fill:#fee,stroke:#c33
    style G fill:#fee,stroke:#c33
```

**Why these specifically are critical:**

- **Audio capture** — without this nothing else exists. Hardest in week 1 because OS APIs differ.
- **Sidecar streaming** — proves the < 2s latency target is achievable.
- **Diarization** — biggest unknown for accuracy on Bengali; if pyannote underperforms, we need to swap providers.
- **Code signing & notarization** — first-time Apple Developer Program enrollment can take days; do it during Phase 0.

Non-critical items (do in parallel as time allows): theming, additional templates, exporters, search UI.

---

## 4. Milestone exit criteria

| Milestone | Definition of done |
|---|---|
| **M0: Foundations** | `pnpm dev` launches an empty Tauri window on Mac + Win in CI; PR template + branch protections active |
| **M1: Recording demo** | 30-min recording on M-series Mac and Win 11 with mic + system audio mixed correctly, encrypted on disk, no glitches |
| **M2: Live transcription** | English + Bengali test clips show < 2s end-to-end latency in floating window; transcript persists post-stop |
| **M3: Summarization** | After a 30-min meeting, summary with named speakers + timestamps generated within 60s on M2; clicking timestamp seeks audio |
| **M4: Library** | 100 imported meetings searchable in < 200ms; replay scrubbing stays in sync with transcript |
| **M5: Polish** | PDF/DOCX/PPTX export of all 6 templates verified; dark/light/system theme; glass effect on Mac vibrancy + Win Mica |
| **M6: Beta** | Signed + notarized installers; first-run wizard works for 5 internal testers; opens issue tracker for beta feedback |

---

## 5. Risk register

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Bengali ASR accuracy below 90% | Med | High | Test early in Phase 2; have fallback to OpenAI Whisper Large via cloud |
| pyannote Apple Silicon GPU support flaky | Med | Med | CPU fallback; benchmark in Phase 0 |
| Tauri Windows screen capture quirks | Med | Med | Allocate 2 days of buffer in Phase 1; have native fallback |
| macOS notarization rejection | Low | High | Start enrollment Phase 0; pre-flight notarization in Phase 4 |
| Sidecar bundle size > 200 MB | Med | Med | PyInstaller `--exclude`, lazy model load, optional model download |
| You burn out on Rust glue | Med | High | Limit Rust to glue; pair with Claude Code; time-box Rust tasks |
| Local LLM is too slow on consumer hardware | Med | Med | Default to Claude API; clearly document local hardware needs |
| First-time desktop dev surprises | High | Med | Daily progress check; weekly review of plan; over-budget Phase 1 by 30% |

---

## 6. Resource & cost plan

### Tooling costs

| Item | Cost |
|---|---|
| Apple Developer Program | $99/year (required for notarization) |
| Code signing cert (Windows) | $200–400/year (DigiCert or SSL.com) |
| Domain (`<name>.app`) | ~$20/year |
| GitHub Pro / Actions minutes | $4/month |
| Sentry (Developer) | Free up to 5K events/mo |
| Supabase (when v2) | Free tier OK to start |
| **Total v1** | **~$330 first year** |

### LLM API testing

Budget ~$30 for development testing across Anthropic, OpenAI, Deepgram, AssemblyAI free tiers + minor paid usage.

### Hardware

You need a Windows test machine. Options:
- **Parallels on Apple Silicon** (~$100/year) — works for most testing, **does not** test native Windows audio capture. Need a real x64 box for the audio path.
- **Cheap used Win 11 box** — $300 one-time, recommended.
- **GitHub-hosted Windows runners** — ok for CI, no good for interactive debugging.

---

## 7. Success metrics for v1

These are how we'll judge whether the launch was a success at +30 days post public release.

- **Activation:** ≥ 60% of installs make it through onboarding to first recording.
- **Retention W1:** ≥ 35% of activated users record again in week 2.
- **Quality:** Crash-free sessions ≥ 99.5%.
- **Performance:** p95 transcription latency ≤ 2s on supported hardware.
- **NPS:** ≥ +30 from beta cohort.
- **Top complaint:** *not* about a missing v1 feature → indicates we shipped the right scope.

---

## 8. Recommended weekly cadence

- **Mon:** plan the week's tasks against the phase backlog; pick 5–8 items.
- **Tue–Fri:** focus blocks. Use Claude Code with the briefs from `09-CLAUDE_CODE_BRIEF.md`.
- **Daily:** 15-min "what did I ship, what's blocking me" journal entry.
- **Fri afternoon:** demo to yourself (or a friend) what you built. Update GIF for the README.
- **Sat:** off (or async catch-up if behind).
- **Sun:** review weekly progress; adjust next week's plan; tag a PR-quality release if applicable.
