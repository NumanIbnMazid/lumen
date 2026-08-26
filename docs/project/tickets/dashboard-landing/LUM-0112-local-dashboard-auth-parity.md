# LUM-0112 — Local dashboard admin-auth parity

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** dashboard-landing
**Priority:** P0
**Owner:** Lumen engineering
**Created:** 2026-07-17
**Updated:** 2026-08-19
**Issue:** #224
**Related:** [LUM-0105](LUM-0105-localhost-dashboard-cors.md), [LUM-0043](../cloud-platform/LUM-0043-vendor-abstraction-and-routing-platform.md)

## Problem

The local dashboard can have both Supabase settings and an explicit local admin
token. In that configuration it prefers the persisted Supabase browser session,
but the local API development verifier expects the explicit development admin
token. Every admin request then fails with HTTP 401, including Vendor routing,
preventing the required Speechmatics/Soniox switching and verification flow.

## Goals

- Make the dashboard use its explicit development admin token only for a
  loopback API target.
- Preserve Supabase-admin authentication for non-local control planes.
- Lock the mode selection with a small deterministic test matrix.

## Non-goals

- Changing production API authentication or Supabase role policy.
- Sending vendor audio before dashboard route verification is restored.

## Implementation plan

- `apps/dashboard/src/lib/auth-mode.ts` — select a safe local development auth
  mode from the API host, explicit token presence, and Supabase configuration.
- `apps/dashboard/src/lib/auth.tsx` — use the selector before hydrating a
  browser Supabase session.
- `apps/dashboard/src/lib/auth-mode.test.ts` — cover loopback, cloud, and
  unconfigured cases.

## Data model / migrations

None.

## Acceptance criteria

- [x] With a loopback API and explicit development token, Vendor routing loads
  instead of returning HTTP 401 even if a Supabase browser session exists.
- [x] A non-loopback API with Supabase configuration continues to use Supabase
  authentication.
- [x] The production dashboard build passes.

## Verification

- [x] Reproduced in Chrome against the live local dashboard: `/admin/vendors`
  returned HTTP 401 while the same local token returned HTTP 200 by curl.
- [x] `pnpm --filter @lumen/dashboard test -- auth-mode.test.ts` (3 passed),
  dashboard typecheck, and Biome check passed.
- [x] Re-opened Vendor routing in Chrome against the live local API. It loaded
  the routing policy (Speechmatics primary, Soniox fallback) without a 401.
  A route save remains a separate vendor-replay action to avoid needless live
  vendor usage during this repair.

## Risks / edge cases

- The local-token override is constrained to loopback hosts so a committed
  development token cannot displace a real cloud admin session.

## Notes / updates

- 2026-07-17 — Filed during live vendor verification. The reproducible cause
  is dashboard auth-mode selection, not a missing API server or an absent plan.
- 2026-07-17 — Fixed locally and verified in Chrome. The selector uses an
  explicit development token only for loopback API URLs; cloud URLs continue
  to prefer Supabase admin authentication. Focused tests, typecheck, Biome,
  and the production dashboard build pass.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
