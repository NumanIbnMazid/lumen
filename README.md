# Lumen — AI Meeting Companion

> **Working name:** Lumen *(see `docs/01-NAMING.md` for alternatives — pick one before kickoff)*
> **Status:** Specification phase — ready to feed to Claude Code
> **Author:** Numan
> **Last updated:** May 5, 2026

A privacy-first, local-by-default desktop app that records meetings without joining as a bot, transcribes them live in English/Bengali/multi-language, identifies speakers, and produces structured AI summaries — all while letting you choose between local models (private) and cloud models (powerful).

Think of it as Otter + Granola + Jamie, but you own the data, you choose the AI, and you don't pay per minute.

---

## What's in this package

This repository is **specification only** — no code yet. The goal is to give Claude Code a complete, unambiguous brief so the actual implementation can begin cleanly.

```
lumen/
├── README.md                          ← you are here
└── docs/
    ├── 01-NAMING.md                   Name options & rationale
    ├── 02-SPECIFICATION.md            Functional + non-functional spec
    ├── 03-ARCHITECTURE.md             System architecture + diagrams
    ├── 04-DATABASE.md                 ERD, schema, migrations strategy
    ├── 05-TECH_STACK.md               Every library, with rationale
    ├── 06-PROJECT_PLAN.md             Phases, milestones, Gantt, critical path
    ├── 07-MAAGS.md                    The MAAGS development methodology
    ├── 08-DEVELOPMENT.md              TDD, CI/CD, Git workflow, conventions
    ├── 09-ROADMAP.md                  Post-v1 features, mobile, API, pricing
    └── 10-CLAUDE_CODE_BRIEF.md        ← Master prompt for Claude Code
```

## How to use this

1. **Read in order.** Documents 01 → 10 build on each other.
2. **Pick a name** from `01-NAMING.md` and globally rename if you don't want "Lumen".
3. **Validate the architecture** in `03-ARCHITECTURE.md` — push back if anything feels wrong for your workflow.
4. **Feed `10-CLAUDE_CODE_BRIEF.md` to Claude Code** to bootstrap the repo. That document references all the others.
5. **Iterate.** Specs are living documents. As you learn during build, edit and re-feed.

## Why this approach (a note for you)

You said you have strong web/Django/Python experience but haven't built desktop apps before. The stack chosen here (**Tauri 2 + React + TailwindCSS + Python sidecar**) is deliberately picked so:

- Your **frontend skills transfer 100%** — it's just React + Tailwind.
- Your **Python skills are still useful** — the AI/ML work happens in a Python sidecar (`faster-whisper`, `pyannote`, etc.) that the Tauri shell launches.
- The **Rust layer is thin** — mostly glue code for OS APIs (audio capture, screen capture, window management). Claude Code can write it; you don't need to be a Rust expert.
- Apple Silicon performance is excellent (Metal acceleration, native ARM64 builds).
- The bundle size is ~10MB instead of ~150MB (Electron), which matters for a paid product.
- Every architecture decision in `03-ARCHITECTURE.md` is justified — you can challenge any of them.

## Quick reference

| Topic | Document |
|-------|----------|
| What does the app actually do? | `02-SPECIFICATION.md` |
| Why Tauri instead of Electron? | `05-TECH_STACK.md` |
| What's the database schema? | `04-DATABASE.md` |
| When can I ship v1? | `06-PROJECT_PLAN.md` |
| How do I tell Claude Code what to build? | `10-CLAUDE_CODE_BRIEF.md` |
| How will subscription pricing work later? | `09-ROADMAP.md` |
