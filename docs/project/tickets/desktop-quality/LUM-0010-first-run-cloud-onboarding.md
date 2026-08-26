# LUM — First-run cloud onboarding

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-08-19
**Issue:** #50
**Related:** docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md#high-6

## Problem

First-run setup should not leave SaaS users in a dead end. Users need a clear path to sign in, claim/start a plan, refresh entitlements, and understand local-only mode.

## Goals

- Current branch routes Sign in now to desktop sign-in after setup. Remaining work: embedded sign-in/trial claim and immediate entitlement/config refresh inside wizard.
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

- `apps/desktop/src/components/FirstRunWizard.tsx` — update/verify this surface.
- `apps/desktop/src/App.tsx` — update/verify this surface.
- `apps/desktop/src/pages/SignInPage.tsx` — update/verify this surface.
- `apps/desktop/src/hooks/useCloudEntitlements.ts` — update/verify this surface.

## Data model / migrations

No schema changes.

## Acceptance criteria

- [x] User can choose local-only or sign-in now; wizard now embeds sign-in, trial claim, entitlement/config refresh, and a plan snapshot before Done.
- [x] Relevant app typechecks pass.
- [x] Relevant unit/integration tests pass.
- [x] User-facing error/loading/empty states are clear where UI is touched.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification

- [x] `pnpm --filter @lumen/desktop test -- src/components/FirstRunWizard.test.tsx`
- [x] `pnpm --filter @lumen/desktop typecheck`
- [x] `cargo fmt --check` and `cargo check -p lumen`
- [ ] Manual smoke test against a configured Supabase/API environment remains for release QA.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-07-05 — Implementation complete and moved to `In Review`; release QA should smoke the live Supabase/API trial-claim path.

- 2026-07-05 — Loop checkpoint:
  - Agent/model: fugu via Codex, manual AI Loop mode.
  - Files changed: `apps/desktop/src/components/FirstRunWizard.tsx`, `apps/desktop/src/components/FirstRunWizard.test.tsx`, `apps/desktop/src-tauri/src/cloud/api_client.rs`, `apps/desktop/src-tauri/src/cloud/types.rs`, `apps/desktop/src-tauri/src/ipc/cloud_platform.rs`, `apps/desktop/src-tauri/src/main.rs`.
  - Verification run: `pnpm --filter @lumen/desktop test -- src/components/FirstRunWizard.test.tsx`; `pnpm --filter @lumen/desktop typecheck`; `pnpm exec biome check apps/desktop/src/components/FirstRunWizard.tsx apps/desktop/src/components/FirstRunWizard.test.tsx`; `cargo fmt --check`; `cargo check -p lumen`.
  - Result: embedded sign-in now claims/handles trial, refreshes entitlements/config, triggers cloud sync, and shows the plan snapshot before Finish setup.
  - Remaining work: real environment smoke with configured Supabase/API before release.
  - Blockers: none for local implementation.

- 2026-06-27 — Partially implemented. The remaining tasks below must be finished before the ticket can move to Done.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
