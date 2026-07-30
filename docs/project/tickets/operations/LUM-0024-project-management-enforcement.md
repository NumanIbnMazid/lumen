# LUM — Project-management enforcement

**Status:** Done  
**Track:** operations  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-27  
**Issue:** #64
**Related:** docs/project/PROCESS.md

## Problem

The repo needs durable Jira/Asana-style planning that stays updated over time and is mandatory for future work.

## Goals

- Add docs/project structure, ticket template, status board, roadmap, AGENTS rule, and optional CI/doc check later.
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

- `docs/project` — update/verify this surface.
- `AGENTS.md` — update/verify this surface.
- `future scripts/check-ticket-status.mjs` — update/verify this surface.

## Data model / migrations

No app schema changes.

## Acceptance criteria

- [ ] Done requires process docs merged and future PRs referencing ticket ids; optional CI check can enforce later.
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

- 2026-06-27 — Project-management structure, roadmap, status board, ticket template, ticket index, and AGENTS.md mandatory workflow are implemented in the current branch. Optional future CI enforcement should be a new ticket if desired.
