# LUM-0078 — Track B/3: voiceprint sync push/pull + count-weighted merge

**Status:** Todo
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-11
**Related:** LUM-0073b (parent), LUM-0076, LUM-0077, LUM-0033 (sync framework)

## Summary

Wire the actual cross-device sync: push encrypted voiceprints, pull other devices' updates, and
resolve the same-voice-enriched-on-two-devices conflict by count-weighted centroid merge (D3), not
last-write-wins.

## Problem

With local ciphertext (LUM-0076) and server storage (LUM-0077) in place, the sync layer must carry the
encrypted voiceprint and merge concurrent enrichment without discarding evidence. Last-write-wins would
throw away one device's observations; the engine already does count-weighted centroid averaging
in-session, and pull-time merge should reuse that math.

## User stories

- As a user with two devices, a voice enrolled/enriched on device A is recognized on device B.
- Concurrent enrichment on both devices merges by observation count, not clobber.

## Scope

### In scope

- Extend the existing voice-profile sync push/pull rows to carry `encrypted_acoustic_embedding` +
  `dek_key_id` + `acoustic_embedding_model`.
- On pull: decrypt both centroids locally, count-weighted average (reuse the in-session merge math),
  re-encrypt, persist.
- Tag guard: never merge across model generations (CAM++ vs ResNet34).
- OCC/conflict handling consistent with LUM-0033.

### Out of scope

- Server schema (LUM-0077); UI/onboarding (LUM-0079); DER.

## Acceptance criteria

- Two-device round-trip test: encrypt on A → push → pull on B → decrypt → recognize.
- Conflict test: both devices enrich → merged centroid is count-weighted, not LWW.
- Cross-generation (tag-mismatch) merge rejected.
- Sync remains OCC-safe (no regression to existing profile sync).

## Verification

- Integration test simulating two devices against a test backend; assert merged centroid =
  count-weighted; assert cross-generation rejected.

## Risks / edge cases

- Decrypt → merge → re-encrypt must be atomic per profile.
- DEK must be present on both devices (depends on LUM-0079 onboarding).
- Do not regress existing (non-biometric) profile-row sync.
