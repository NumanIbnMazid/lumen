# LUM — Dashboard performance and data loading

**Status:** In Progress  
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-27  
**Issue:** #53
**Related:** docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md#med-1; docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md#med-2

## Problem

Dashboard data refresh should not overlap, race stale data, or degrade as users grow.

## Goals

- Implemented abort/dedupe baseline and /admin/users limit/offset/q. Remaining: bulk usage summary query, route-level fetching, and table pagination UI.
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

- `apps/dashboard/src/hooks/useAdminData.tsx` — update/verify this surface.
- `apps/dashboard/src/lib/admin-api.ts` — update/verify this surface.
- `apps/api/src/app.ts` — update/verify this surface.
- `apps/api/src/db/postgres.ts` — update/verify this surface.

## Data model / migrations

No schema changes yet; possible future materialized/admin summary query.

## Acceptance criteria

- [ ] No overlapping reloads; users endpoint supports pagination params; future Done requires UI pagination and bulk DB query.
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

- 2026-06-27 — Managed Config page now includes an Automatic post-meeting batch toggle for operators; default is off.

## Notes / updates

- 2026-07-12 — **Quadratic user-list lookups removed (a810012).** `/admin/users` did `subs.find`/`trials.find` inside both the filter and the per-row build — O(N²) in user count on every dashboard user-list load. Precomputed `subByUserId`/`trialByUserId` maps once (first-occurrence-wins, matching the prior `.find`) → O(1) lookups. Behavior identical (208 api tests green, incl. the users endpoint). **Remaining:** the per-user `resolveEffectiveUsage` + `getActiveSessionCount` are still one query each (parallelized via Promise.all, so latency-bounded but N queries) — a true bulk usage/session-count query needs a store-interface method (postgres + memory); plus table pagination UI.
- 2026-07-12 — **Bulk session-count query landed (97c95a6).** Added `getActiveSessionCounts(userIds)` to the store (postgres: one GROUP BY with the same liveness/TTL filter as the single query; memory: mirrors it, reaping stale per user). `/admin/users` now fetches the whole page's counts in ONE call instead of one query per user. Combined with the O(N²)→O(N) lookup-map fix (a810012), the endpoint's remaining per-user work is just `resolveEffectiveUsage`. New live-session test asserts bulk == single-query path (fresh/stale/never-had). **Remaining:** a bulk usage query (resolveEffectiveUsage is still one call per user — the larger store change) + the table pagination UI.
- 2026-07-12 — **Fixed a silent plan-distribution under-count (a real correctness bug surfaced while scoping server-side users pagination).** `PlansPage`'s "subscribers on this plan" figure was `data.users.filter(u => u.subscription?.planRevisionId === selectedId).length` — but `data.users` is the `/admin/users` bundle **capped at the first 100 users**, so once an org has >100 subscribers the per-plan count silently **under-reported** (operators would read a wrong plan-distribution number with no error). Rather than block on the larger server-side users-pagination refactor (it touches the shared 15-consumer `AdminTable`; deferred), fixed the count at its source: `/admin/overview` now returns `planDistribution` (subscriber count per `planRevisionId`), computed from the **same `subs` list already loaded** for the subscriber totals — zero extra queries, and `Σ planDistribution === subscribers.total` by construction (an authoritative full-population count, not a 100-capped page tally). `PlansPage` reads `data.overview.planDistribution[selectedId] ?? 0`. Added the `AdminOverview.planDistribution` contract field + an api overview-test assertion locking the sum invariant. api 239 + dashboard 50 green; both tsc 0; biome clean. **Remaining unchanged** (see next note): true server-side users pagination + the bulk usage query.
- 2026-07-12 — **Audited pagination + added a rows-per-page selector (f978a3b).** Found the operator tables ALREADY paginate client-side (`AdminTable` via TanStack — Previous/Next, "Showing X–Y of Z", search resets to page 0), so the "pagination UI" item was largely done. Added a **rows-per-page selector** (12/25/50/100) to `AdminTable` so operators scan at their preferred density; every admin table gets it. tsc+biome clean, dashboard 47 green, build. **Remaining (both lower-priority pre-launch):** true **server-side** pagination for the users list (the fetch caps at 100 with no offset — needs decoupling the users fetch from the bundled `useAdminData` so pages >100 load from the API; the `/admin/users` backend already accepts `limit`/`offset`), and the bulk usage query (`resolveEffectiveUsage` still per-user — the larger, Postgres-path store change).
