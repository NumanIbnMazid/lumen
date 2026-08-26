# LUM-0128 — Prevent provisional speaker labels from masquerading as identity in Assistant

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #169
**Related:** LUM-0115, LUM-0118, LUM-0126

## Problem

In a rebuilt native session, asking “Who said GitOps was canceled?” returned
“A6 said…” with a valid timestamp. `A6` is a provisional acoustic cluster, not
a durable or human-confirmed identity. The live Assistant context already hides
provisional labels, but the ended-session database path exposes them. This
creates false identity confidence and leaks an internal diarization artifact.

## Goals

- Preserve transcript evidence without representing provisional or unknown
  clusters as named people.
- Make identity certainty consistent between live and ended sessions.
- Keep distinct durable unknown speakers distinguishable where useful.

## Non-goals

- Fixing the underlying speaker-convergence failure tracked by LUM-0118.
- Automatically naming a speaker without voice-library or manual evidence.

## User stories

- As a meeting participant, I want the Assistant to say when a speaker is
  unidentified, so that I do not treat an internal cluster label as a person.

## Scope

### In scope

- Centralize Assistant speaker display semantics for live and ended contexts.
- Render provisional attribution as an unidentified speaker without its
  unstable cluster label.
- Render durable-but-unnamed attribution with explicit uncertainty.
- Add regression tests for provisional, unknown, manual, and voice-library
  speaker states.
- Verify the exact native question against the recorded session.

### Out of scope

- Speaker clustering, merging, or voiceprint threshold changes.
- Transcript UI speaker-count convergence.

## Implementation plan

- `apps/desktop/src-tauri/src/session_chat_ai.rs` — share a certainty-aware
  display-label helper across live and ended transcript context builders.

## Data model / migrations

None.

## Acceptance criteria

- [x] Ended-session Assistant context never exposes a provisional cluster label.
- [x] Live and ended contexts use the same speaker-certainty semantics.
- [x] Named manual/voice-library identities remain available to the Assistant.
- [x] Durable unknown clusters are explicitly described as unidentified.
- [x] Native “who said” QA does not claim that `A6` is a person.

## Verification

- [x] Focused Rust tests pass.
- [x] Full Rust suite passes.
- [x] Rebuilt native app passes the exact “Who said GitOps was canceled?” probe.

## Risks / edge cases

- Collapsing every unknown label to identical text can obscure turn boundaries;
  only provisional labels should lose their unstable identifier.
- A model may still paraphrase uncertainty, so native semantic verification is
  required in addition to prompt-context tests.

## Notes / updates

- 2026-07-26 — Reproduced in the exact rebuilt app. SQLite showed `A6` had
  `match_source=provisional`; the ended-session builder used `sp.label`
  unconditionally, unlike the guarded live builder.
- 2026-07-26 — Live and ended transcript builders now share one certainty-aware
  label helper: provisional becomes `Unidentified speaker`, durable unknown
  becomes `Unidentified speaker (<cluster>)`, and confirmed names survive.
  The prompt explicitly says an unidentified marker is not a name. Thirteen
  focused tests and the full 748-test Rust suite pass. In the exact rebuilt app
  the same question safely returned source silence and never exposed `A6`.
  This is conservative; a future UX iteration may deterministically say
  “identity not captured” while still quoting the cited utterance.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
