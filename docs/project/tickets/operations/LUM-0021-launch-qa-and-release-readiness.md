# LUM — Launch QA and release readiness

**Status:** In Progress  
**Track:** operations  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-29  
**Related:** docs/phase3/03-LAUNCH-CHECKLIST-AND-PLAN-NUMBERS.md

## Problem

Before launch, the whole SaaS path needs an executable smoke suite and operator checklist.

## Goals

- Create manual and automated QA covering signup, trial, checkout, entitlement refresh, live STT, batch proxy, recap/chat, usage ledger, dashboard operations, and cancellation.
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

- `tests/e2e` — update/verify this surface.
- `docs/phase3/03-LAUNCH-CHECKLIST-AND-PLAN-NUMBERS.md` — update/verify this surface.
- `docs/guides/09-CLOUD_MONETIZATION_SETUP.md` — update/verify this surface.

## Data model / migrations

No schema changes expected.

## Acceptance criteria

- [x] Done requires a repeatable launch smoke script with pass/fail evidence and rollback steps.
- [ ] Relevant app typechecks pass.
- [ ] Relevant unit/integration tests pass.
- [ ] User-facing error/loading/empty states are clear where UI is touched.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification

- [x] Run targeted tests for touched app(s).
- [ ] Run typecheck for touched TypeScript package/app.
- [ ] Run `cargo check` or targeted Rust tests when `apps/desktop/src-tauri` changes.
- [ ] Manual smoke test for the user/operator flow if UI or vendor calls are involved.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-06-27 — Not implemented yet. This ticket is ready to be picked up once dependencies are satisfied.
- 2026-06-29 — Added `pnpm smoke:launch` (`tests/e2e/scripts/launch-smoke.mjs`) with JSON evidence under `reports/launch-smoke/`, strict launch-gate flags for Paddle/vendor checks, mutating staging checks for usage/trial paths, and rollback instructions in the launch checklist. Remaining work: run and attach full staging evidence with real vendor/Paddle credentials before moving to Done.
- 2026-06-29 — Verification: `node --check tests/e2e/scripts/launch-smoke.mjs`, `pnpm exec biome check tests/e2e/scripts/launch-smoke.mjs package.json tests/e2e/package.json`, and local `pnpm smoke:launch` against the running dev-cloud stack passed with 0 failures. Local dry-run report: `reports/launch-smoke/launch-smoke-2026-06-29T16-14-17-113Z.json` (8 pass, 6 warn, 3 skip; warnings are expected because this stack uses Postgres with an unentitled default smoke user and incomplete Paddle price mapping).
