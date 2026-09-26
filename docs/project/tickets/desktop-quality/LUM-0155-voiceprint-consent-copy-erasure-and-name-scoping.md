# LUM-0155 — Voiceprint consent, erasure, and name scoping

**Status:** Blocked
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-09-26
**Issue:** #196
**Related:** LUM-0078, LUM-0079, LUM-0122, LUM-0145, LUM-0149, LUM-0159, decision 0002

## Problem

Consent copy, code gates, remote erasure, and name synchronization must describe
and enforce the same behavior. A partial withdrawal path, an unscoped name
write, or a rebuild that restores erased data makes consent misleading.

## User impact

Users cannot make an informed choice or reliably withdraw it if the application
silently leaves identifiers or linked names on another device or server.

## Goals

- Make consent claims mechanically true across every data plane.
- Attempt every erasure leg and report incomplete remote deletion.
- Gate linked names and identifiers at enqueue, push, pull, and rebuild.
- Prevent re-enrollment or resurrection after withdrawal.

## Non-goals

- Claiming transcript text and participant names never sync when another feature
  still synchronizes them.
- Conflating the account holder's consent with participant consent.
- Testing with existing profiles or databases.

## Implementation plan

1. Enumerate all voice identifier and linked-name readers, writers, serializers,
   queues, sync statements, and deletion paths.
2. Apply one versioned consent decision at each boundary and fail closed on
   missing/corrupt state.
3. Attempt local deletion, remote deletion, escrow deletion, tombstone
   propagation, and key rotation independently; persist retry state.
4. Ensure withdrawal and explicit erasure cannot be reversed by document rebuild
   or a stale remote row.
5. Add synthetic multi-device tests for opt-in, withdrawal, partial failure,
   offline retry, stale pull, re-consent, and account deletion.
6. Review every user-facing privacy sentence against the final trace.

## Acceptance criteria

- [ ] No identifier or linked voice-match name syncs without valid consent.
- [ ] Withdrawal attempts all erasure operations even when one fails.
- [ ] UI reports incomplete erasure and provides retry state.
- [ ] Stale remote data and rebuilds cannot restore erased identifiers.
- [ ] Re-consent begins from an empty state unless the user explicitly enrolls.
- [ ] Consent copy matches code, processors, retention, and failure behavior.
- [ ] Independent security/privacy review and synthetic multi-device tests pass.

## Verification

- consent and erasure unit tests
- isolated multi-device sync fixture
- network-failure and stale-row matrix
- payload inspection with synthetic identifiers
- copy-to-code trace
- full Rust suite
- `pnpm privacy:check`

## Rollout and risks

Empty, never-present, and explicitly-erased states must remain distinct.
Consent-version changes may require re-consent. Keep all remote verification on
isolated test tenants.

## Notes

- **2026-07-30:** private database measurements were removed. Related changes in
  the feature stack are not merge-ready until clean-history review.

## Board sync — 2026-09-26

Blocked: Needs an owner decision: Same decision as LUM-0149
