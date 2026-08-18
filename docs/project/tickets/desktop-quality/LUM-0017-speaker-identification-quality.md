# LUM — Speaker identification quality

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-08-19
**Issue:** #57
**Related:** briefs/0010-speaker-identification.md; briefs/0019-speaker-misidentification-analysis.md

## Problem

Speaker identification remains a core quality risk: false merges, over-splitting, and cross-session mislabeling must be caught by fixtures and UX repair flows.

## Goals

- Managed thresholds are wired. Added visible-speaker budget filtering for weak anonymous over-detection artifacts. Remaining: broader fixture corpus, scenario tests, UX repair metrics, and QA scripts for multi-speaker meetings.
- Keep behavior consistent across desktop, API, dashboard, landing, and shared contracts where applicable.
- Maintain automated verification for the critical path.

## Non-goals

- Do not introduce unrelated product scope.
- Do not weaken local-first guarantees, secret handling, or signed entitlement invariants.
- Do not ship UI changes that bypass Lumen theme tokens.

## User stories

- As a Lumen user, I want this flow to work predictably without hidden setup traps.
- As an operator, I want clear controls and diagnostics for this capability.
- As an engineer, I want a bounded implementation with tests and rollback notes.

## Scope

### In scope

- Implement or maintain the behavior described in the goals.
- Update all affected app/package surfaces listed in the implementation plan.
- Add or update tests where the behavior is not trivial.
- Update docs/runbooks if operator or user behavior changes.

### Out of scope

- Unrelated redesigns or speculative future platform work.
- Vendor contract changes unless explicitly called out in this ticket.

## Implementation plan

- `apps/desktop/src-tauri/src/speaker_engine/*` — update/verify this surface.
- `apps/desktop/src-tauri/src/transcription/speechmatics.rs` — update/verify this surface.
- `apps/desktop/src/components/LiveTranscript.tsx` — update/verify this surface.
- `apps/desktop/src/pages/VoicesLibrary.tsx` — update/verify this surface.

## Data model / migrations

No new schema planned unless fixtures expose missing audit fields.

## Acceptance criteria

- [x] Done requires named regression fixtures for same-voice, label churn, false wire echo, manual correction, and cross-session recognition.
- [x] Relevant app typechecks pass.
- [x] Relevant unit/integration tests pass.
- [x] User-facing error/loading/empty states are clear where UI is touched; no UI changed in this fixture slice.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification

- [x] `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speaker_engine`
- [x] Not applicable; no TypeScript touched in this slice.
- [x] `cargo fmt --check` and `cargo check -p lumen`
- [x] Not applicable; pure speaker-engine regression fixture slice.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-07-05 — Named regression fixture slice complete. Added a fixture catalog and fixture-driven scenario runner in `speaker_engine/tests.rs`; moved the ticket acceptance criteria to verified for this slice.

- 2026-07-05 — Loop checkpoint:
  - Agent/model: fugu via Codex, manual AI Loop mode.
  - Files changed: `apps/desktop/src-tauri/src/speaker_engine/tests.rs`.
  - Verification run: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speaker_engine`; `cargo fmt --check`; `cargo check -p lumen`.
  - Result: added searchable named fixtures `speaker-same-voice-overlap`, `speaker-label-churn-five-voices`, `speaker-false-wire-echo-manual-refusal`, `speaker-manual-correction-future-routing`, and `speaker-cross-session-enrolled-warmup`; all targeted checks passed.
  - Remaining work: live multi-speaker QA remains covered by broader `LUM-0042`/release QA, not this pure fixture slice.
  - Blockers: none.

- 2026-06-27 — Partially implemented. The remaining tasks below must be finished before the ticket can move to Done.

- 2026-06-27 — Added over-detection mitigation: non-Team managed plans cap visible speakers to 8, Speechmatics generic max subtracts enrolled profiles, and live UI/document flush suppresses weak anonymous artifact clusters beyond the budget.
- 2026-07-04 — Reduced live garbage-speaker rows at turn boundaries: committed Speechmatics finals now use the dominant per-word speaker label instead of the last word's label, while partials still use the latest word for responsive handoff preview. Added regression tests for trailing speaker blips and dominant incoming speakers. Verification: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speechmatics::tests`, `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen live_transcript_buffer::tests`, and `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speaker_engine`.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
