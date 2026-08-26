# LUM-0026 — Managed config studio, per-user overrides, and vendor ops

**Status:** Done  
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-02  
**Updated:** 2026-07-02  
**Issue:** #66
**Related:** `briefs/0025-cloud-monetization-platform.md`, `docs/phase2/04-ARCHITECTURE.md`, `packages/shared-contracts/src/config.ts`, `packages/billing-core/src/plan-studio.ts`

## Problem

Operators cannot configure the technical profile embedded in plan revisions (live/batch STT accuracy, transcript latency mode, recap/chat models, speaker tuning, post-meeting batch) from the dashboard — only pricing and visibility fields are editable in Plan Studio / Plans. Global defaults exist on `/config`, but plan-level and per-user managed settings are invisible or read-only.

Per-user overrides are partially implemented in the API (`PUT /admin/users/:id/config-override`) but not exposed in the Users UI, cannot set admin-only scalars (models, speakers), and there is no bulk apply for selected users or an entire plan cohort.

Finance tooling (Plan Studio, Finance page) computes margins from rate cards but does not surface **live impact** when an operator changes a plan's technical profile before saving.

Vendor usage and billing visibility is limited to internal usage rollups and static rate-card catalogues. There is no consolidated **Vendor Ops** view showing current-period spend by provider (Speechmatics STT, AssemblyAI LLM gateway), estimated vs invoiced cost, active Paddle subscriptions, or next billing-cycle boundaries.

## Research — how established SaaS products handle this

| Pattern | Examples | Lumen approach |
|---|---|---|
| **Plan templates with immutable revisions** | Stripe Prices + Product metadata; Paddle catalog | Keep revision pinning; technical profile edits fork or in-place update when no subscribers pinned |
| **Feature flags / entitlements layered on plans** | LaunchDarkly segments, Statsig gates | `PlanTechnicalProfile` field policies (locked vs allowed set) + per-user override JSON |
| **Admin override with audit trail** | Intercom, Zendesk agent overrides | Extend `app_config_override`; audit via existing `audit_log` |
| **Bulk cohort actions** | HubSpot lists, Customer.io segments | Bulk endpoint keyed by `userIds`, `planRevisionId`, or `planSlug` |
| **Unit-economics guardrails** | AWS Cost Explorer anomaly detection; Stripe Billing meter alerts | Margin delta preview using `@lumen/billing-core` before save; drift monitor for vendor list prices |
| **Vendor-agnostic catalogue** | Twilio usage by product SID | `Provider` + `ProviderRateCard` SKU namespace; map usage event kinds → provider |
| **External vendor billing sync** | Datadog/AWS CUR imports | Phase 2: optional Speechmatics/AssemblyAI usage API pull; Phase 1: authoritative internal ledger |

## Goals

- Edit plan technical profiles (live/batch accuracy, latency, models, speakers, post-meeting batch) when creating or updating revisions.
- Show gross-margin and COGS delta when technical settings change, with suggestions when margin drops below target.
- Vendor-neutral UI: group STT under provider catalogue; model pickers sourced from rate cards (`llm:*` SKUs).
- Per-user managed-config override drawer in Users (single user) with effective-config preview.
- Bulk override for selected users or all users on a plan revision / slug.
- Vendor Ops page: current-period usage by provider and event kind, estimated spend, subscription/billing-cycle summary from Paddle data.
- API contracts and merge logic stay in `shared-contracts` / `billing-core`; dashboard is a thin admin shell.

## Non-goals

- Live pull from Speechmatics or AssemblyAI billing APIs (deferred to Phase 2 — requires credential storage and reconciliation job).
- End-user self-service for admin-only scalars (models remain operator-controlled unless plan policy unlocks accuracy/latency).
- Replacing Paddle as MoR or building invoice PDF generation.

## User stories

- As an operator, I want to set live STT to enhanced and batch to standard on the Pro plan revision, so subscribers get the right quality tier without code changes.
- As an operator, I want to see margin impact before saving a plan change, so I do not accidentally ship a loss-making configuration.
- As an operator, I want to override recap model for one enterprise user, so I can honour a support commitment without forking a plan.
- As an operator, I want to push a config change to all users on `rev_pro_2`, so I can roll out a model swap safely.
- As an operator, I want to see Speechmatics and AssemblyAI spend this month alongside next Paddle renewal dates, so I can reconcile vendor invoices.

## Scope

### In scope (Phase 1 — this PR)

- `PlanTechnicalProfileUpdate` contract; extend create/update plan revision requests.
- `mergeTechnicalProfile` in API; tests.
- Enhanced COGS estimate (batch STT when `postMeetingBatchEnabled`).
- `revisionTechnicalMarginDelta` helper in billing-core.
- Dashboard: technical profile editor in plan revision modal with margin preview.
- Extend `UserConfigOverride` for admin scalars; update merge path.
- Users drawer: managed-config override modal; bulk override modal (selected rows + by plan).
- `GET /admin/vendor-usage` aggregating internal usage ledger + subscription billing summary.
- Dashboard Vendor Ops page and nav entry.
- Global Config page: align fields with plan editor (region, accuracy, latency pickers from catalogue).

### Out of scope (Phase 2)

- External vendor billing API sync and invoice reconciliation.
- Automated config rollout jobs with canary percentage.
- Historical margin simulation across telemetry percentiles (P50/P95 usage).

## Implementation plan

- `packages/shared-contracts/src/admin.ts` — `PlanTechnicalProfileUpdate`, extended override + bulk request, `VendorUsageSummary`.
- `packages/billing-core/src/drift.ts` — batch SKU helper, richer COGS, `revisionTechnicalMarginDelta`.
- `packages/billing-core/src/config-merge.ts` — admin scalar overrides in merge.
- `apps/api/src/services/admin-plans.ts` — merge technical on create/update.
- `apps/api/src/services/vendor-usage.ts` — aggregate usage events + billing cycles.
- `apps/api/src/app.ts` — bulk override route, vendor usage route.
- `apps/dashboard/src/components/plans/PlanTechnicalProfileEditor.tsx` — form + margin preview.
- `apps/dashboard/src/components/plans/PlanRevisionModal.tsx` — integrate editor.
- `apps/dashboard/src/components/users/UserConfigOverrideModal.tsx` — single + bulk.
- `apps/dashboard/src/pages/VendorOpsPage.tsx` — usage + billing snapshot.
- `apps/dashboard/src/pages/UsersPage.tsx` — wire override UI + row selection.
- `apps/dashboard/src/pages/ConfigPage.tsx` — catalogue-driven pickers.

## Data model / migrations

None for Phase 1 — `app_config_override` JSON already stores arbitrary override shape; usage aggregation reads existing `usage_event`.

## Acceptance criteria

- [x] Creating or editing a plan revision persists technical profile changes via API.
- [x] Plan revision modal shows margin/COGS delta when live accuracy or post-meeting batch toggles change.
- [x] Operator can set per-user override (accuracy, models, speakers) from Users drawer; effective merge respects plan locks for user-facing fields.
- [x] Operator can bulk-apply override to selected users or all users on a plan revision.
- [x] Vendor Ops page shows current-period STT/LLM usage totals and estimated USD by provider.
- [x] Vendor Ops page lists active subscriptions with current period end (next billing cycle).
- [x] Automated tests cover technical profile merge, margin delta helper, and bulk override validation.

## Verification

- [x] `pnpm --filter @lumen/billing-core test`
- [x] `pnpm --filter @lumen/api test`
- [x] `pnpm --filter @lumen/dashboard test`
- [ ] Manual: Plan Studio → fork revision → change live accuracy → margin banner updates → save → Plans detail reflects change.
- [ ] Manual: Users → override chat model → desktop `/me/config` reflects override.

## Risks / edge cases

- **Pinned subscribers:** technical profile can change in-place (unlike pricing); document that COGS changes affect existing users immediately.
- **Missing rate card:** model picker falls back to free-text with warning if SKU not in catalogue.
- **Bulk override:** cap at 500 users per request; audit each target.

## Notes / updates

- 2026-07-02 — Ticket opened; Phase 1 implementation started (plan technical editor, overrides, vendor ops ledger view).
- 2026-07-02 — Phase 1 complete: global config catalogue pickers, effective-config preview, table row selection for bulk, API/tests for bulk override + effective config endpoint.
- 2026-07-02 — Phase 2 delivered in [LUM-0027](./LUM-0027-vendor-sync-rollouts-utilization.md) (vendor sync, rollouts, utilization margins).
