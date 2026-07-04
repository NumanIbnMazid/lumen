# LUM — Speaker identification quality

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-07-04  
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

- [ ] Done requires named regression fixtures for same-voice, label churn, false wire echo, manual correction, and cross-session recognition.
- [ ] Relevant app typechecks pass.
- [ ] Relevant unit/integration tests pass.
- [ ] User-facing error/loading/empty states are clear where UI is touched.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification

- [ ] Run targeted tests for touched app(s).
- [ ] Run typecheck for touched TypeScript package/app.
- [ ] Run `cargo check` or targeted Rust tests when `apps/desktop/src-tauri` changes.
- [ ] Manual smoke test for the user/operator flow if UI or vendor calls are involved.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-06-27 — Partially implemented. The remaining tasks below must be finished before the ticket can move to Done.

- 2026-06-27 — Added over-detection mitigation: non-Team managed plans cap visible speakers to 8, Speechmatics generic max subtracts enrolled profiles, and live UI/document flush suppresses weak anonymous artifact clusters beyond the budget.
- 2026-07-04 — Reduced live garbage-speaker rows at turn boundaries: committed Speechmatics finals now use the dominant per-word speaker label instead of the last word's label, while partials still use the latest word for responsive handoff preview. Added regression tests for trailing speaker blips and dominant incoming speakers. Verification: `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speechmatics::tests`, `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen live_transcript_buffer::tests`, and `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --bin lumen speaker_engine`.
