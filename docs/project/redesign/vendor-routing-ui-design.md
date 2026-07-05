# Design doc: dashboard vendor-routing UI (LUM-0037 / item 14)

Shaped via /office-hours (autonomous, owner away — taste/scope calls made by the agent per the
decision protocol). This is a design doc, not code. It is the input for the next implementation
slice.

## Problem

Operators can already SEE vendor usage/cost (`VendorOpsPage`) but cannot see or change how the
platform ROUTES a capability to a vendor. The routing backend is complete and unused from the UI:
`GET /admin/vendors` (registry + per-capability routing summary), `GET/PUT /admin/routing-policy`
(raw editable policy, validated), `POST /admin/routing-policy/preview` (margin/rate-card side
effects before commit). Without a UI, hot-swapping a vendor means hand-crafting a PUT — which no
operator will do. The dashboard-configurable, hot-swappable promise of LUM-0043 is invisible.

## Context (existing conventions — reuse, don't reinvent)

- Stack: React 18 + Vite + Tailwind v4 + react-router v7 + `@tanstack/react-table`.
- Component kit: `Card`, `Button`, `Badge`, `PageHeader`, `StatCard`, `AdminTable`, `Spinner`,
  `AdminGuidePanel`/`AdminHelpButton` (used by every page).
- API layer: `apps/dashboard/src/lib/admin-api.ts` with `adminGet/adminPost/adminPut` helpers.
  The vendor-routing endpoints are NOT wired here yet — that is part of the slice.
- Nav: `apps/dashboard/src/lib/nav.ts`; pages live in `apps/dashboard/src/pages/`.
- `VendorOpsPage` = usage/cost/snapshots. Routing policy is CONFIG, closer in spirit to
  `ConfigPage`/`RateCardsPage`, so it belongs on its own surface, not bolted onto VendorOps.

## Premises (agent-agreed)

1. Routing config is a distinct operator job from usage/cost — it gets its own page, not a
   VendorOps tab. AGREE.
2. Read-only first. A visible, trustworthy view of "what routes where" is more valuable this week
   than an editor, and it de-risks the editor (operators see the model before they mutate it).
   AGREE.
3. No new frontend deps. The component kit + admin-api pattern cover this entirely. AGREE.
4. The editor, when it lands, MUST run the preview endpoint before PUT — a vendor swap that
   silently breaks margins or leaves SKUs unpriced is the exact failure the preview exists to
   stop. AGREE.

## Alternatives

APPROACH A: New read-only `VendorRoutingPage`, editor as a follow-up (RECOMMENDED)
  Summary: New page + nav entry. Renders `GET /admin/vendors`: vendor registry table (id, status,
    Bengali support, capabilities) + per-capability routing summary (primary, fallbacks, active?,
    Bengali selector?). Wire `fetchVendors()` into admin-api. Editor (PUT + preview) is item 15.
  Effort: S. Risk: Low.
  Pros: ships the visible win fast; matches every other page's shape; safe (no mutation);
    de-risks the editor by making the model legible first.
  Cons: two slices instead of one (read then edit).
  Reuses: full component kit, admin-api helpers, AdminGuidePanel pattern.

APPROACH B: Full page in one slice — view + inline policy editor + preview + PUT
  Summary: Everything at once: summary view, an edit mode (change primary/fallbacks/selectors per
    capability), preview panel (POST preview → show margin deltas + missing rate cards), then PUT.
  Effort: L. Risk: Med.
  Pros: complete capability in one drop.
  Cons: a mutating admin surface with validation + preview + optimistic UI is a lot to get right
    unsupervised in one slice; taste calls on the edit UX compound; harder to verify atomically.
  Reuses: same kit, plus a form/modal pattern (see UserConfigOverrideModal).

APPROACH C: Embed a routing strip into the existing VendorOpsPage
  Summary: Add a "Routing" card to VendorOpsPage showing the per-capability summary inline.
  Effort: S. Risk: Low.
  Cons: conflates usage/cost with config; VendorOpsPage is already dense; no natural home for the
    eventual editor. Rejected — wrong information architecture (premise 1).

RECOMMENDATION: **Approach A.** It ships the operator-visible win now, keeps the mutating editor as
its own reviewable slice, and fits the codebase's one-page-per-job convention. Directly serves the
goal (make LUM-0043 usable) without betting a large unsupervised frontend slice on edit-UX taste.

## Scope of the recommended first slice (item 14)

1. `admin-api.ts`: add `fetchVendors(): Promise<{ vendors, routing, policyVersion }>` hitting
   `GET /admin/vendors` (types from `@lumen/shared-contracts` — Vendor, RoutingSummaryRow).
2. `pages/VendorRoutingPage.tsx`: `PageHeader` + `AdminGuidePanel`; a vendor registry `AdminTable`
   (id, status Badge, Bengali Badge, capabilities) and a routing-summary `AdminTable` (capability,
   primary vendor, primary-active Badge, fallbacks, Bengali-selector Badge). Loading `Spinner`,
   empty/error states. Show `policyVersion` in the header.
3. `nav.ts` + `App.tsx` route: add "Vendor Routing" under the vendor/config group.
4. Tests: the page's data shaping + any new pure lib helper (mirror `vendor-period.test.ts` style);
   whatever the dashboard package's test setup supports for component render.
5. Verify: `pnpm --filter @lumen/dashboard typecheck` AND its tests.

Deliberately deferred to item 15 (the editor slice): edit mode, `POST preview` panel, `PUT` with
optimistic update + conflict handling, audit-trail surfacing.

## The assignment (next implementation slice)

Build Approach A read-only `VendorRoutingPage` as item 14, verified against
`pnpm --filter @lumen/dashboard typecheck` + tests. Then item 15 = the editor (preview-before-PUT).
This is the FIRST frontend slice of the redesign; make visual-taste calls via /design-review if any
genuinely arise, but the component kit already constrains most of them.

## Status

DONE_WITH_CONCERNS — design approved (agent-decided, owner delegated). Open question deferred, not
blocking: exact nav grouping/label ("Vendor Routing" vs a "Vendors" group containing Ops + Routing)
is a small IA taste call to settle during implementation via /design-review.
