# LUM — Regression fixtures for transcription/speaker/sync

**Status:** Todo  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-27  
**Related:** briefs/0019-speaker-misidentification-analysis.md; docs/audits/speaker-identification-feature-audit-2026-06-11.md

## Problem

Core quality bugs are hard to prevent without reproducible fixture data and expected outputs.

## Goals

- Create fixture corpus and tests for transcription segmentation, speaker identity, manual correction, cloud sync conflict resolution, and recap citations.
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

- `tests/fixtures` — update/verify this surface.
- `apps/desktop/src-tauri/src/speaker_engine/tests.rs` — update/verify this surface.
- `apps/desktop/src/lib/*.test.ts` — update/verify this surface.

## Data model / migrations

No production schema changes.

## Acceptance criteria

- [ ] Done requires fixtures checked into repo or generated deterministically, plus tests consuming them.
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

- 2026-06-27 — Not implemented yet. This ticket is ready to be picked up once dependencies are satisfied.
