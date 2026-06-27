# LUM — Transcription quality and latency

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-27  
**Related:** briefs/0016-live-transcription-latency.md; docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md

## Problem

Users report transcription quality and slowness. Managed mode must balance operating point, region, latency mode, and backlog behavior.

## Goals

- Runtime honors managed accuracy/latency; batch proxy works. Remaining: vendor QA matrix, latency metrics, language-specific tests, and UI guidance.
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

- `apps/desktop/src-tauri/src/transcription/speechmatics.rs` — update/verify this surface.
- `apps/desktop/src-tauri/src/speechmatics_batch.rs` — update/verify this surface.
- `apps/api/src/providers/batch.ts` — update/verify this surface.

## Data model / migrations

No schema changes.

## Acceptance criteria

- [ ] Done requires measured p50/p95 live caption latency and transcript quality smoke tests across configured plans/regions.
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

- 2026-06-27 — Fixed Stop-button hang caused by synchronous usage ingest + entitlement refresh on the stop IPC path. Stop now persists the usage event to disk synchronously and flushes network usage in a background thread.

- 2026-06-27 — Added meeting mute privacy mode: when system audio capture is enabled, Lumen starts its local mic muted by default so Google Meet/Zoom mute does not still record private local speech. Users can explicitly unmute Lumen or disable the privacy setting to record themselves while meeting-muted.

- 2026-06-27 — Automatic post-meeting batch STT is now default-off and gated by signed admin config in managed mode or a local BYOK setting. This avoids surprise post-stop batch work/cost.
