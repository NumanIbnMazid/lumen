# LUM — Managed batch transcription proxy

**Status:** Done  
**Track:** cloud-platform  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-27  
**Issue:** #47
**Related:** briefs/0025-cloud-monetization-platform.md; docs/phase3/04-DESKTOP-INTEGRATION-SPEC.md

## Problem

Managed desktop batch transcription must not receive Speechmatics vendor keys. The API should own submission/polling with its master key.

## Goals

- API accepts multipart audio at /transcribe/batch, submits/polls Speechmatics server-side, returns json-v2; desktop uploads decrypted WAV and persists returned transcript using existing parser.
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

- `apps/api/src/providers/batch.ts` — update/verify this surface.
- `apps/api/src/app.ts` — update/verify this surface.
- `apps/api/src/server.ts` — update/verify this surface.
- `apps/desktop/src-tauri/src/cloud/api_client.rs` — update/verify this surface.
- `apps/desktop/src-tauri/src/post_meeting.rs` — update/verify this surface.
- `apps/desktop/src-tauri/src/speechmatics_batch.rs` — update/verify this surface.

## Data model / migrations

No new DB schema.

## Acceptance criteria

- [ ] Managed batch path uses API proxy; desktop BYOK path still works outside managed release; API multipart test passes.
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

- 2026-06-27 — Implementation is complete in the current branch. Keep this ticket for traceability; reopen only if verification regresses.

- 2026-06-27 — Added admin-managed postMeetingBatchEnabled config (default false) to control automatic post-meeting batch. Explicit re-transcribe remains separate.
