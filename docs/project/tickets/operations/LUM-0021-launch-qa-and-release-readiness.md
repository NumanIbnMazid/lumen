# LUM — Launch QA and release readiness

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** operations  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-08-19
**Issue:** #61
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
- [x] Relevant app typechecks pass; root pre-commit typecheck passed for this docs/script slice.
- [x] Relevant unit/integration tests pass.
- [x] User-facing error/loading/empty states are clear; no user UI touched.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification

- [x] Run targeted tests for touched app(s).
- [x] Root pre-commit typecheck passed; no app package code touched.
- [x] Not applicable; no Rust touched.
- [ ] Full staging smoke with strict vendor/Paddle flags remains required before `Done`; latest local dry-run evidence summarizes with `pnpm smoke:launch:summary -- --limit 1`.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-07-05 — Evidence hygiene slice complete and moved to `In Review`. Added `pnpm smoke:launch:summary` plus docs so agents can inspect local/staging smoke evidence and credential gates without committing generated report JSON.

- 2026-07-05 — Loop checkpoint:
  - Agent/model: fugu via Codex, manual AI Loop mode.
  - Files changed: `tests/e2e/scripts/launch-smoke-summary.mjs`, `tests/e2e/scripts/launch-smoke-summary.test.mjs`, `docs/phase3/03-LAUNCH-CHECKLIST-AND-PLAN-NUMBERS.md`, `docs/guides/09-CLOUD_MONETIZATION_SETUP.md`, `package.json`.
  - Verification run: `pnpm smoke:launch:summary:test`; `pnpm smoke:launch:summary -- --limit 1`; `pnpm exec biome check tests/e2e/scripts/launch-smoke-summary.mjs tests/e2e/scripts/launch-smoke-summary.test.mjs package.json`.
  - Result: added source-controlled smoke evidence summarizer so generated launch reports can stay uncommitted while agents can see the latest pass/warn/skip/fail state and credential gates.
  - Remaining work: run strict staging smoke with real vendor/Paddle credentials before `Done`.
  - Blockers: live staging/Paddle/vendor credentials are external; local work continues without them.

- 2026-06-27 — Not implemented yet. This ticket is ready to be picked up once dependencies are satisfied.
- 2026-06-29 — Added `pnpm smoke:launch` (`tests/e2e/scripts/launch-smoke.mjs`) with JSON evidence under `reports/launch-smoke/`, strict launch-gate flags for Paddle/vendor checks, mutating staging checks for usage/trial paths, and rollback instructions in the launch checklist. Remaining work: run and attach full staging evidence with real vendor/Paddle credentials before moving to Done.
- 2026-06-29 — Verification: `node --check tests/e2e/scripts/launch-smoke.mjs`, `pnpm exec biome check tests/e2e/scripts/launch-smoke.mjs package.json tests/e2e/package.json`, and local `pnpm smoke:launch` against the running dev-cloud stack passed with 0 failures. Local dry-run report: `reports/launch-smoke/launch-smoke-2026-06-29T16-14-17-113Z.json` (8 pass, 6 warn, 3 skip; warnings are expected because this stack uses Postgres with an unentitled default smoke user and incomplete Paddle price mapping).

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `1b01946` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
