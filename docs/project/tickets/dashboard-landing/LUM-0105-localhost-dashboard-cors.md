# LUM-0105 — Support dashboard access through localhost in local development

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** dashboard-landing  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-14  
**Updated:** 2026-08-19
**Issue:** #221
**Related:** LUM-0022

## Problem

The dashboard's generic “Cannot reach API” banner appears when it is opened at
`http://localhost:1440`: the development API default CORS policy only allows
the equivalent `127.0.0.1` origin. The API is healthy, but the browser blocks
the request before the dashboard can receive it.

## Goals

- Allow both documented local hostnames for dashboard and landing development.
- Keep an explicit allowlist; do not broaden CORS to arbitrary origins.

## Scope

### In scope

- Add localhost dashboard/landing origins to the default API environment.
- Add regression coverage for the default allowlist.

### Out of scope

- Production CORS configuration, which remains operator-defined through
  `LUMEN_CORS_ORIGINS`.

## Acceptance criteria

- [x] A default local API accepts requests from `http://localhost:1440`.
- [x] Explicit `LUMEN_CORS_ORIGINS` overrides remain unchanged.

## Verification

- [x] API environment tests pass.
- [x] Browser-equivalent localhost CORS preflight succeeds.

## Notes / updates

- 2026-07-14 — Reproduced against a healthy local API: 127.0.0.1 preflight
  returned an allow-origin header, while localhost did not.
- 2026-07-14 — `env.test.ts` + `app.test.ts` (99 tests) and API typecheck pass.
  A live dev-server preflight now returns the localhost allow-origin header.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
