# LUM-0079 — Track B/4: opt-in + recovery-passphrase UI + new-device onboarding

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-11
**Issue:** #118
**Related:** LUM-0073b (parent), LUM-0076, LUM-0077, LUM-0078; D1 consent copy owner/legal-gated

## D1 GDPR verdict (2026-07-11) — GO-WITH-CONDITIONS

Full analysis: `docs/project/redesign/gdpr-voiceprint-sync-d1-2026-07-11.md`. Before ANY
biometric-egress code (this ticket + LUM-0078) ships to real users, these must hold:

- **C1 (gating, scope change):** v1 cross-device sync is limited to the **account holder's
  OWN voiceprint**. A Lumen voiceprint is often a THIRD PARTY's (a meeting participant), and
  the app user cannot give Art. 9(2)(a) consent on their behalf. Third-party voices never
  leave a device until a per-data-subject consent path exists (deferred).
- **C2:** wrap the device DEK in the OS keychain (design D2), not the current 0600 file.
- **C3:** persist a versioned, timestamped consent record (Art. 7(1) demonstrability) + wire
  the literal consent string from the analysis doc §2.
- **C4:** confirm Turso region + Chapter V transfer basis + Art. 28 DPA with Turso; add RoPA entry.
- **C5:** complete the full DPIA (Art. 35); confirm no Art. 36 prior consultation needed.

Lawful basis = Art. 9(2)(a) + 6(1)(a) explicit consent. Erasure = delete ciphertext + escrow
row + rotate DEK (sufficient for the cloud copy). Dark dev (no egress) may continue now.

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

- 2026-07-26 — **Consent surface landed (slice 1 of 2).** Settings › Cloud & sync gains the
  "Voice sync" section: renders `VOICEPRINT_CONSENT_TEXT_V1` VERBATIM (bold/list presentation
  only; the ☐ statement backs a REAL, never pre-ticked checkbox), Enable gated on checkbox AND
  a self-profile pick (C1 picker), one-click "Turn off & delete cloud copy" running the full
  LUM-0122 withdrawal, honest "not armed yet" + queued-deletion status lines. IPC:
  `get/enable/disable_voiceprint_sync` (app version recorded with consent). 4 interaction tests
  + full browser QA of the opt-in→withdraw loop in mock mode (zero console errors; the pending-
  wipe status invisible-after-withdrawal gap was caught by test and fixed). **Slice 2 remaining:**
  recovery-passphrase escrow flow (seal DEK via Argon2id escrow API, push to
  `voiceprint_key_escrow`, new-device restore prompt) — the dark egress flag stays OFF until it
  lands, so consent alone still cannot egress anything.
- 2026-07-26 — **Slice 2 landed → In Review (both slices complete).** Recovery-passphrase escrow:
  the enable flow is now consent → self-profile → passphrase (10+ chars, confirm field, mismatch
  warning, the irrecoverability warning restated at the point of choice). `set_voiceprint_recovery_
  passphrase` wraps the device DEK (Argon2id KEK, existing /cso-reviewed crypto) and upserts the
  opaque blob to `voiceprint_key_escrow` (user-scoped; re-set overwrites + un-tombstones);
  `restore_voiceprint_dek` fetches + unwraps (wrong passphrase fails the AEAD tag — can never
  yield a wrong key) and installs via the new keychain-primary `install_device_dek`. Passphrases
  zeroized after use, never persisted. Escrow-set marker cleared on withdrawal (fresh DEK ⇒ old
  escrow unusable ⇒ new passphrase required). Consented-but-no-escrow shows a "Set it now" retry.
  Browser-QAed end-to-end (two-step gating, mismatch warning, both IPC payloads, zero console
  errors); 4 interaction tests updated. **Owner smoke remaining:** real two-device restore
  (enable + passphrase on device A → restore on device B) once the owner arms the dark egress
  flag — recorded on the owner checklist. Egress default stays OFF.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
