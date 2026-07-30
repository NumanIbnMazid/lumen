# LUM-0027 — Vendor billing sync, config rollouts, utilization margins

**Status:** Done  
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-02  
**Updated:** 2026-07-02  
**Issue:** #67
**Related:** [LUM-0026](./LUM-0026-managed-config-studio-and-vendor-ops.md), `briefs/0025-cloud-monetization-platform.md`

## Problem

Phase 1 of LUM-0026 shipped internal ledger vendor ops and instant bulk overrides, but operators still cannot reconcile against vendor-reported spend, roll out config changes with a canary cohort, or see margin bands at P50/P95 utilization before changing plan economics.

## Goals

- Pull Speechmatics batch usage via API and compare against internal STT ledger.
- Record manual AssemblyAI MTD spend (no public billing API).
- Managed config rollout jobs with deterministic canary fractions and promotion.
- P50 / P95 / full utilization margin simulation in Plan Studio.

## Non-goals

- Automated AssemblyAI billing API integration.
- Undo / rollback of applied overrides after rollout promotion.
- Historical percentile telemetry from production (uses included-quota scaling until telemetry lands).

## Scope

### In scope

- `VendorUsageSummaryExtended` + reconciliation rows.
- `vendor_billing_snapshot` + `config_rollout` tables (migration `0008`).
- API: sync Speechmatics, manual AssemblyAI snapshot, config rollout CRUD/advance/cancel.
- Dashboard: Vendor Ops reconciliation + sync UI, Config Rollouts page, Plan Studio utilization bands.
- Tests for utilization margins, vendor sync, config rollout.

### Out of scope

- Scheduled cron sync jobs (manual operator trigger only).
- Desktop client changes.

## Acceptance criteria

- [x] `POST /admin/vendor-usage/sync` stores Speechmatics snapshot and returns extended summary with reconciliation.
- [x] `POST /admin/vendor-usage/assemblyai-snapshot` records manual MTD spend.
- [x] Config rollout create/advance/cancel applies overrides to canary cohort deterministically.
- [x] Plan Studio shows P50/P95/full margin bands per paid plan.
- [x] Automated tests cover rollout lifecycle, reconciliation, utilization margins.

## Verification

- [x] `pnpm --filter @lumen/billing-core test`
- [x] `pnpm --filter @lumen/api test`
- [x] `pnpm --filter @lumen/dashboard test`
- [ ] Manual: Vendor Ops → Sync Speechmatics → reconciliation row updates.
- [ ] Manual: Config rollouts → create → advance canary → promote all.

## Notes / updates

- 2026-07-02 — Phase 2 implementation complete (LUM-0026 follow-on).
