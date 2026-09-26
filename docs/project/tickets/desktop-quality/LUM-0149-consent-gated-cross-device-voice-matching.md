# LUM-0149 — Consent-gated cross-device voice matching

**Status:** Blocked
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-09-26
**Issue:** #190
**Related:** LUM-0078, LUM-0079, LUM-0122, LUM-0145, LUM-0155, decision 0002

## Problem

Cross-device voice matching processes biometric identifiers. It must be off by
default, require explicit informed consent, minimize uploaded data, support
withdrawal and erasure, and never imply that a meeting participant consented
because the account holder did.

## User impact

Users need useful speaker learning without surprising cloud processing or false
privacy assurances. A consent or erasure defect creates legal and trust risk
that outweighs convenience.

## Goals

- Keep cross-device voice matching disabled by default.
- Use explicit, versioned, reversible consent.
- Encrypt permitted identifiers and minimize associated metadata.
- Make local and remote erasure observable, retryable, and complete.
- Separate account-holder choices from third-party participant rights.

## Non-goals

- Uploading raw audio or transcript text for voice matching.
- Inferring consent from ordinary cloud sync.
- Syncing person names when voice-match consent is absent.

## Implementation plan

1. Define a versioned consent contract with purpose, data categories,
   processors, retention, withdrawal, and failure behavior.
2. Gate enqueue, push, pull, match, name sync, and re-enrollment independently.
3. Seal identifiers before storage or transmission and avoid reversible
   identifiers where comparison does not require them.
4. Implement local deletion, remote deletion, retry/outbox state, and explicit
   incomplete-erasure UI.
5. Add multi-device tests for opt-in, partial failure, withdrawal, re-consent,
   stale remote rows, tombstones, and account deletion.
6. Verify legal and product copy against actual code paths.

## Acceptance criteria

- [ ] Fresh installs and upgrades leave cross-device voice matching off.
- [ ] No identifier or linked name leaves the device before valid consent.
- [ ] Withdrawal attempts every erasure leg and clearly reports incomplete
      remote deletion.
- [ ] Re-consent does not resurrect data erased before the new consent.
- [ ] Raw audio and transcript text are never part of this feature's payload.
- [ ] The UI identifies the processor, purpose, retention, and withdrawal path.
- [ ] Security/privacy review and multi-device integration tests pass.

## Verification

- consent decision unit tests
- isolated local/remote sync integration tests
- encrypted-payload inspection with synthetic identities
- withdrawal and network-failure UI tests
- privacy copy/code trace
- `pnpm privacy:check`

## Rollout and risks

Consent-version changes may require re-consent. Fail closed when state is
missing, corrupt, or ambiguous. Never use production accounts or participant
data for validation; use isolated test tenants and synthetic voice templates.

## Notes

- **2026-07-30:** private database measurements were removed. Related security
  fixes remain in the unmerged feature stack and require clean-history review.

## Board sync — 2026-09-26

Blocked: Needs an owner decision: Same GDPR/legal sign-off as LUM-0076/77, plus: significant scope overlap with LUM-0155 — decide whether to merge the two tickets
