# 07 — MAAGS

> The development methodology for this project. Both you and Claude Code will follow it.

---

## What MAAGS stands for

**MAAGS** = **M**ap → **A**rchitect → **A**tomize → **G**enerate → **S**anitize.

It's a five-phase loop applied to **every feature** — from "add a button" to "add live transcription". The goal: keep AI-assisted development reliable and reviewable instead of mystery-meat code dumps.

```mermaid
flowchart LR
    M[Map] --> A1[Architect] --> A2[Atomize] --> G[Generate] --> S[Sanitize]
    S -->|next feature| M
    S -->|defects found| A2
```

Why a process? Because solo dev + Claude Code without rails leads to:
- Code that "works" but breaks in 3 weeks
- Tests skipped because the AI didn't generate them
- Architecture drift — the docs in `03-ARCHITECTURE.md` ignored
- "Why does this file exist?" two months later

MAAGS prevents these by making the *human* (you) responsible for Map and Architect, and the *AI* (Claude Code) responsible for Atomize and Generate, with Sanitize a shared gate.

---

## Phase 1 — Map *(human, ~15 min)*

> Output: a 1-page Markdown brief describing **what** and **why**, not how.

For any feature, write a `briefs/<feature-slug>.md` containing:

1. **User story** — "As X, I want Y, so that Z."
2. **Acceptance criteria** — testable bullets. The test cases come from these.
3. **Touches** — which areas of the codebase / which docs sections.
4. **Out of scope** — what we're explicitly not doing.
5. **Open questions** — things you're unsure about. Resolve before next phase.

Template:

```markdown
# [FEATURE] Slug

## User story
As a <persona> I want <capability> so that <benefit>.

## Acceptance criteria
- [ ] Given X, when Y, then Z.
- [ ] ...

## Touches
- packages/core/use-cases/...
- apps/desktop/src-tauri/src/audio/...
- docs/02-SPECIFICATION.md §3.x

## Out of scope
- ...

## Open questions
- ...
```

**Rule:** No code is written until this brief is committed.

---

## Phase 2 — Architect *(human + Claude, ~20 min)*

> Output: a design note appended to the brief, plus updates to `03-ARCHITECTURE.md` if architecture is affected.

Decide:

- Which **layer** does this live in (UI / Application / Domain / Infra)?
- Does this require a **new port** or implement an **existing one**?
- What **data model changes** are needed? Schema migration?
- What **new IPC commands** appear? What are their signatures?
- What **third-party libraries** are introduced? Approve them against the policy in §5 below.

Use Claude in *chat* mode here, not Claude Code. Discuss alternatives, sketch interfaces, get to a decision. Write down the decision. **Lock it in** before Atomize.

Output goes into the brief under `## Design`.

---

## Phase 3 — Atomize *(human writes, Claude refines, ~15 min)*

> Output: an ordered task list, each task ≤ 1 hour of focused work.

Break the design into **vertical slices** (each touches all layers, ships something small and demoable) rather than horizontal layers (do all UI first, then all backend — bad pattern).

Example for "Live transcription":

```markdown
## Task list
1. [Domain] Define `Transcriber` port + `TranscriptSegment` entity (no logic yet)
2. [Infra] Stub `WhisperLocalTranscriber` implementing port (returns canned data)
3. [Application] Use case `StartLiveTranscription` consuming the port
4. [UI] Hook for use case + minimal display in floating window
5. [Sidecar] Real faster-whisper streaming endpoint
6. [Infra] Replace stub with real adapter calling sidecar
7. [Test] Integration test: 60s test fixture audio → ≥ 90% accuracy
8. [Polish] Loading states, error states, language picker
```

Each task gets a checkbox and an estimate. Claude Code is invoked **per task**, not on the whole feature.

---

## Phase 4 — Generate *(Claude Code does, you supervise)*

> Output: code, tests, and a PR per task.

Workflow per task:

1. Open Claude Code with this prompt scaffold:
   ```
   Task: [paste task line]
   Brief: [link to briefs/<slug>.md]
   Architecture: docs/03-ARCHITECTURE.md
   Conventions: docs/07-DEVELOPMENT.md

   Constraints:
   - TDD: write the failing test first, then implementation
   - Touch only files relevant to this task
   - Update the brief checkbox when complete
   - Do not introduce new dependencies without asking

   Begin with the test plan.
   ```

2. Review Claude Code's plan **before** it writes code. Push back if it hand-waves architecture.

3. Let it generate test → red → impl → green.

4. Inspect every file diff. Run tests yourself.

5. Commit with a Conventional Commits message: `feat(transcription): add WhisperLocalTranscriber stub`.

**Hard rules:**
- Never accept code from Claude Code that you cannot explain to another human.
- Never let it skip the test.
- Never let it touch a file outside the task's scope without justification.

---

## Phase 5 — Sanitize *(human + automated)*

> Output: PR merged, brief checkboxes done, docs updated.

Before merging the feature PR:

- [ ] All acceptance criteria from Map are testable and tested.
- [ ] CI green (lint, typecheck, unit, integration, e2e).
- [ ] Test coverage delta ≥ 0 for `core` and `ai-providers`.
- [ ] No new TODO comments without an issue link.
- [ ] No direct DB access from UI layer (architecture violation).
- [ ] No business logic in Rust (architecture violation).
- [ ] Updated relevant docs (spec, architecture, public docs) in the same PR.
- [ ] Demoable: opened the app, used the feature, recorded a 30-second screen capture, attached to PR.
- [ ] Performance budget respected (see NFRs).

**The PR description** uses this template:

```markdown
## What
<one-paragraph summary>

## Why
<link to brief>

## How
<2–3 bullets on the approach>

## Test evidence
- Unit: <file paths>
- Integration: <fixture used>
- Manual: <screen capture>

## Risk
<what could break, what's mitigated>

## Docs updated
- docs/02-SPECIFICATION.md §...
- docs/03-ARCHITECTURE.md §...
```

---

## 6. Library / dependency policy

A new dependency is a long-term liability. Before adding one, ask:

1. **Necessary?** Could we write < 100 LOC ourselves?
2. **Maintained?** Last release < 6 months, healthy issue tracker.
3. **Licensed compatibly?** Apache-2.0, MIT, BSD ok. AGPL/GPL only with explicit approval.
4. **Bundle cost?** Run `du` on `node_modules` before/after.
5. **Security?** No known CVEs. Run `pnpm audit`, `cargo audit`, `pip-audit`.

If yes to all, add to `package.json` / `Cargo.toml` / `pyproject.toml`, *and* document the choice in `05-TECH_STACK.md`.

---

## 7. Definition of "done" (project-wide)

A feature is **done** when:

1. Code merged to `main`.
2. Tests cover the acceptance criteria.
3. Docs mention it where applicable.
4. The feature is **discoverable** in the UI (no orphan code).
5. Telemetry hook added (opt-in metric for activation/usage).
6. Listed in CHANGELOG via Changesets.
7. You used it yourself at least once on real data.

---

## 8. Daily / weekly rituals

| Cadence | Ritual |
|---|---|
| Daily | 15-min wrap: what shipped, what's blocking, update brief checkboxes |
| Weekly | Re-read top of `05-PROJECT_PLAN.md` — are we on the critical path? |
| Weekly | Demo Friday — record a 60s GIF of new behavior |
| Bi-weekly | Architecture review — does anything in `03-ARCHITECTURE.md` need updating? |
| Monthly | Dependency audit — review all new dependencies, drop unused |
| Per-release | Retrospective — what worked, what to change, capture in `RETRO.md` |

---

## 9. When MAAGS is the wrong process

It isn't, for production code. But for these contexts, skip ahead:

- **Spike / proof of concept** — write throwaway code in `experiments/` directly, no MAAGS.
- **Hotfix** — go straight to Generate + Sanitize on a `hotfix/*` branch.
- **Trivial change** — typo fixes, version bumps, formatter runs. Just open the PR.

The point is to **lower the activation energy** for small things while **enforcing rigor** for new features.

---

## 10. AI usage rules

These are baked into every Claude Code prompt:

1. **Never invent a library.** If you don't know it exists, say so.
2. **Always show the test first.**
3. **Never refactor outside the task scope without asking.**
4. **Always read the relevant doc before writing code** (`02-SPECIFICATION.md`, `03-ARCHITECTURE.md`, `04-DATABASE.md`).
5. **Cite the spec line** justifying each behavior in code comments where non-obvious.
6. **Surface unknowns as questions**, not assumptions in code.
7. **Don't add comments that just restate code.** Comment intent, edge cases, and references.
