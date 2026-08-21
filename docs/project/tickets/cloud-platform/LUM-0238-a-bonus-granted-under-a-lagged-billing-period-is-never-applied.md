# LUM-0238 — A bonus granted under a lagged billing period is never applied

**Status:** In Progress
**Track:** cloud-platform
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-21
**Updated:** 2026-08-21
**Issue:** #300
**Related:** LUM-0237 (found while preparing the background replay lane)

## What happens

An admin grants bonus minutes/credits in the dashboard. The audit log records
`user.usage_adjustment`. The user's entitlements never change — remaining stays
0, and "Includes admin bonus" never becomes true for any later read.

Reproduced live on the local control plane against the UUID-backed test
account: grant recorded at 03:53:32, `/me/entitlements` still `minutesRemaining
= 0` hours later.

## Why

Three facts compose:

1. `resolveUsagePeriodForUser` (postgres.ts) extends a lagged period through
   "now": when `subscription.currentPeriodEnd < nowMs`, the effective window's
   end becomes `nowMs + 60_000` — a **moving target** that is different on
   every read. The code comment says why the extension exists: "Paddle may lag
   advancing currentPeriodEnd; keep counting usage through now."
2. `recordUsageAdjustment` stamps the adjustment with the period as computed
   **at grant time** — including that ephemeral extended `periodEnd`.
3. `getUsageAdjustmentTotals` (postgres **and** memory stores) matches
   adjustments by **exact equality on both `period_start` and `period_end`**.

So any grant made while the period lags is stamped with a `period_end` no later
read will ever compute again, and the exact-match join finds nothing. This is
not test-environment-only: it bites any real account whose Paddle renewal is
late — exactly the window when support is most likely to grant a goodwill
bonus.

## Fix

Match adjustments by the billing window's **stable identity — `period_start`
alone**. `period_start` is `max(currentPeriodEnd − interval, createdAt)` before
the extension, so it does not move while the period lags; when Paddle genuinely
advances the period, `period_start` changes and old adjustments correctly age
out of the new window. Fix both stores; the writer is unchanged (its stored
`period_end` becomes informational).

Already-stranded rows (like the one that motivated this) become visible again
with no migration, because their `period_start` is the stable value.

## Acceptance

1. A bonus granted while `currentPeriodEnd < now` is reflected by
   `/me/entitlements` built at any later time, in both stores.
2. A bonus granted in a previous, genuinely-rolled period does not leak into
   the new period (the `period_start` key changes).
3. Regression test fails before the fix in both stores.

## Verification

- `pnpm --filter @lumen/api test` (or the package's vitest invocation)
- Live: the stranded 03:53 grant on the local control plane becomes visible to
  `/me/entitlements` after the fix deploys to the dev API, with no re-grant.

## Notes

- 2026-08-21 — Found during LUM-0237's live verification: the runbook's
  sanctioned bonus-grant remedy silently did nothing. Capabilities: direct
  implementation (small, two store methods + tests), independent review at the
  publication boundary.
- 2026-08-21 — **Fixed and verified live.** Both stores now key adjustment
  totals on `period_start` alone. Regression test proven red without the fix
  (memory store stashed → 1 failed; restored → 7 passed); full API suite 449
  passed / 8 skipped. Live on the local control plane: `/me/entitlements` for
  the test account went from `minutesRemaining=0` to `includedMinutes=3660 /
  minutesRemaining=2545` and `aiCredits=3200 / remaining=2311` with **no
  re-grant** — the fix surfaced not only the 03:53 grant but earlier sessions'
  stranded grants too, all present in the audit log all along. That
  retroactivity is the design: the stranded rows always carried the stable
  `period_start`.
