# LUM-0104 — Backfill provider rate cards on existing databases

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** cloud-platform  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-14  
**Updated:** 2026-08-19
**Issue:** #220
**Related:** LUM-0062, LUM-0043

## Problem

The API's Postgres initialization seeded `provider_rate_card` only when the
pricing-plan table was empty. Databases created before Soniox rate cards were
added already have plans, so live Soniox usage fails COGS enrichment with
`no rate card for soniox/rt_standard` and `POST /usage/ingest` returns 500.

## Goals

- Backfill missing seed rate cards on every idempotent API startup.
- Preserve dashboard-edited rate cards and existing plan revisions.
- Prevent managed live usage from failing solely because a seed card was added
  after a database was first initialized.

## Non-goals

- Changing vendor prices or overwriting an operator-edited rate card.
- Masking a genuinely unsupported vendor/SKU combination.

## Scope

### In scope

- Decouple plan seeding from rate-card seeding in the Postgres catalog setup.
- Add a regression test for an existing plan catalog with missing Soniox cards.

### Out of scope

- Historical usage-event replay or production price reconciliation.

## Data model / migrations

None. Existing idempotent `INSERT ... ON CONFLICT DO NOTHING` is the safe
backfill mechanism.

## Acceptance criteria

- [x] Existing plan revisions do not prevent missing seed cards from being inserted.
- [x] Existing matching card IDs are not overwritten.
- [x] Soniox `rt_standard` ingestion no longer reaches the missing-rate-card branch after startup backfill.

## Verification

- [x] Focused Postgres seed regression test passes.
- [x] Focused usage-enrichment tests pass.

## Risks / edge cases

- A seed card is deliberately deleted by an operator. Startup will restore it;
  operators should change its price rather than delete a required routed SKU.

## Notes / updates

- 2026-07-14 — Created from local API logs showing repeated
  `no rate card for soniox/rt_standard` 500 responses.
- 2026-07-14 — Regression test and API typecheck pass. A local memory-store
  startup confirmed both Soniox cards are exposed; Postgres deployment/restart
  remains the final operational verification.
- 2026-07-14 — Verified the actual local Postgres path with
  `LUMEN_DEV_USE_POSTGRES=1`: after startup, authenticated `/admin/rate-cards`
  returned both Soniox live SKUs. The local stack was then stopped. Production
  deployment remains subject to the normal release process.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
