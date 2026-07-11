# LUM-0076 — Track B/1: desktop encrypted voiceprint columns + seal/open wiring

**Status:** In Progress — dark slice landed 2026-07-11 (22e8f13): encrypted columns + device DEK + seal-on-enroll behind `LUMEN_VOICEPRINT_SYNC`. **C2 keychain-wrap of the DEK DONE (6fd8c7a):** keychain-primary + 0600 file fallback + plaintext purge (GDPR condition C2 closed). Enabling by default stays gated on D1 GDPR opt-in/consent (LUM-0079, condition C3).
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-11
**Related:** LUM-0073b (parent), crypto core commit 17650c6, LUM-0077 (server schema), LUM-0079 (opt-in UI + D1)

## Summary

Wire the shipped voiceprint crypto core (`crypto/voiceprint.rs`) into the desktop: persist the
ENCRYPTED voiceprint locally + manage the DEK, so a later slice can sync ciphertext. Plaintext stays
device-local. First slice that touches biometric-data-destined-for-cloud → enabled only behind the
D1-gated opt-in, but the columns + local seal/open can be built dark.

## Problem

The crypto core is tested but unused. To sync voiceprints we must store the encrypted blob + a key id
locally and manage the DEK lifecycle (generate at opt-in, wrap in the OS keychain, load per session).
Today `voice_profile.acoustic_embedding` is plaintext and intentionally NOT synced
(`db/mod.rs:3622`); this slice adds the encrypted-at-rest path alongside it.

## User stories

- As a developer, the `voice_profile` row carries `encrypted_acoustic_embedding` + `dek_key_id` so a
  later sync slice can push ciphertext; the plaintext embedding never leaves the device.

## Scope

### In scope

- SQLite columns `encrypted_acoustic_embedding` BLOB + `dek_key_id` TEXT on `voice_profile` (desktop
  migration).
- DEK lifecycle: generate at opt-in; store wrapped in the OS keychain (`keyring` v3, already a dep);
  load into memory per session; zeroize on drop.
- On enrollment, `seal_voiceprint(plaintext, profile_id, model_tag)` → store ciphertext + dek_key_id;
  keep the plaintext column device-local (unchanged).
- All behind the opt-in flag, default OFF; no network in this slice.

### Out of scope

- Server schema (LUM-0077), sync push/pull (LUM-0078), UI/onboarding (LUM-0079), the D1 consent
  decision (owner, tracked in LUM-0079).

## Acceptance criteria

- With opt-in ON, enrolling a voice writes plaintext (local) AND ciphertext + dek_key_id; ciphertext
  round-trips via the keychain DEK.
- With opt-in OFF, behavior is unchanged and no ciphertext is written.
- Unit + a desktop DB integration test cover both.

## Verification

- `cargo test` on the DB + crypto wiring; inspect a test DB shows ciphertext present only when opted in.

## Risks / edge cases

- D1 GDPR gate — do NOT enable by default.
- Keychain availability varies per-OS → degrade to device-local only, logged.
- Model-tag guard so CAM++ rows are never sealed under the ResNet34 AAD.
