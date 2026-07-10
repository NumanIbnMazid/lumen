# LUM-0079 — Track B/4: opt-in + recovery-passphrase UI + new-device onboarding

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-11
**Related:** LUM-0073b (parent), LUM-0076, LUM-0077, LUM-0078; D1 consent copy owner/legal-gated

## Summary

The user-facing surface for cross-device voice recognition: an explicit opt-in with GDPR consent (D1),
recovery-passphrase capture (to escrow the DEK), and a new-device onboarding flow. Lost passphrase =
re-enroll (D5) — stated unambiguously.

## Problem

Cross-device sync moves GDPR Art. 9 special-category data to the cloud. That requires informed opt-in
consent, a recovery passphrase to wrap the DEK for escrow, and a restore flow on a new device (fetch
escrow → passphrase → Argon2id → unwrap DEK → keychain). Without clear UX the feature is both a legal
risk and a data-loss footgun.

## User stories

- As a user, I can opt into cross-device voice recognition with a clear consent explaining the data is
  encrypted and the key never leaves my control.
- As a user, I set a recovery passphrase; on a new device I enter it to restore recognition; if I lose
  it I am told plainly I must re-enroll.

## Scope

### In scope

- Desktop settings opt-in toggle + consent string (owner/legal-approved copy).
- Recovery-passphrase capture + strength guidance; escrow upload on opt-in.
- New-device onboarding wizard: fetch escrow → passphrase → `recover_dek` → store in keychain.
- "Lost passphrase → re-enroll" messaging (D5).
- Opt-out / erase path: revoke = delete cloud ciphertext + escrow + rotate DEK.

### Out of scope

- Crypto core (done); schema/sync (LUM-0077/0078); the D1 legal sign-off itself (owner provides the
  consent copy).

## Acceptance criteria

- Opt-in flow captures consent + passphrase and uploads the escrow blob.
- A second device restores recognition via the passphrase; a wrong passphrase is rejected with clear
  guidance (fails the GCM tag, never a wrong key).
- Opt-out erases cloud ciphertext + escrow.
- Consent copy is owner/legal-approved before enable.

## Verification

- Manual two-device walkthrough + component tests; verify opt-out deletes the server rows.

## Risks / edge cases

- D1 consent wording is legal-gated (owner).
- Passphrase loss = data loss by design — the copy must be unambiguous.
- Onboarding wizard accessibility.
