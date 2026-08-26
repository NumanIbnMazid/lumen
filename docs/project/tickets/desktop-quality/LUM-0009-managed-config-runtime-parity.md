# LUM — Managed config runtime parity

**Status:** Done  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-27  
**Issue:** #49
**Related:** docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md#high-4; docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md#high-5

## Problem

The desktop displayed managed plan settings but did not apply some of them at runtime, causing COGS and speaker-quality mismatches.

## Goals

- Use signed managed liveAccuracy, speakerThreshold, and maxSpeakers in Speechmatics realtime handshake; show those values in UI.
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

- `apps/desktop/src-tauri/src/ipc/transcription.rs` — update/verify this surface.
- `apps/desktop/src-tauri/src/transcription/speechmatics.rs` — update/verify this surface.
- `apps/desktop/src/components/ManagedConfigPanel.tsx` — update/verify this surface.

## Data model / migrations

No schema changes.

## Acceptance criteria

- [ ] standard liveAccuracy reaches operating_point=standard; max_speakers and speaker_sensitivity derive from managed config.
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
