# LUM-0117 — Make admin bonus grants persist with development admin auth

**Status:** Done
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-22
**Updated:** 2026-07-22
**Issue:** #227
**Related:** LUM-0012 (admin user management), LUM-0002 (signed entitlements)

## Problem

The local admin token resolves to the non-UUID actor identity `dev-admin`, but
Postgres stores `usage_admin_adjustment.actor_user_id` as UUID. Granting a bonus
therefore returned HTTP 500 before inserting the adjustment. The dashboard also
closed the user drawer after submission instead of visibly confirming the
server-returned allowance.

## Goals

- Allow development-admin adjustments without weakening production actor
  attribution.
- Ensure minutes and AI credits use the same persistence and entitlement path.
- Immediately show the authoritative post-adjustment allowance in the user
  drawer.

## Non-goals

- Changing plan billing periods or Paddle subscription synchronization.
- Changing current-period bonus or usage-reduction semantics.

## User stories

- As an administrator, I can grant an allowance and know it remains reflected
  in the user’s entitlement for its defined lifetime.

## Scope

### In scope

- Normalize non-persistable development actor identities before the audit row
  is stored.
- Add a regression covering the development admin token identity.
- Keep the selected user drawer synchronized with the adjustment response.

### Out of scope

- Subscription rollover policy changes.

## Implementation plan

- `apps/api/src/services/usage-adjustments*.ts` — validate the audit actor and
  test the development identity.
- `apps/dashboard/src/pages/UsersPage.tsx` — show the returned active allowance.

## Data model / migrations

None.

## Acceptance criteria

- [x] A development-admin grant no longer attempts to store a non-UUID actor.
- [x] Production UUID admin identities remain attributed in the audit row.
- [x] Minutes and AI credits follow the same adjustment contract.
- [x] The open user drawer immediately displays the returned effective totals.
- [x] Automated regression coverage fails on the previous behavior.

## Verification

- [x] Relevant API tests pass.
- [x] API and dashboard typechecks pass for changed code.

## Risks / edge cases

- Preserve append-only auditability and production actor attribution.
- Do not mask malformed production UUID identities as development identities.

## Notes / updates

- 2026-07-22 — Exact endpoint reproduction returned HTTP 500. Direct service
  execution with a null actor succeeded, isolating the failure to persistence
  of `dev-admin` in the UUID actor column. The requested 100-minute adjustment
  was then applied through the corrected service path; the account reports
  42/160 minutes in the current period.
