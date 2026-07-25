# LUM-0078 — Track B/3: voiceprint sync push/pull + count-weighted merge

**Status:** In Progress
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

## Notes / updates
- 2026-07-26 — **Leg A landed (C3 consent record + C1 self-scope, both code-enforced).**
  Per the recorded PROCEED-BEHIND-CONSENT decision: append-only `voiceprint_sync_consent`
  table (version id + SHA-256 of the copy + app version + timestamps; withdrawal stamps,
  re-grant inserts — Art. 7(1) demonstrability, Art. 7(3) instant stop). The D1 §2 copy is a
  pinned VERBATIM constant (`VOICEPRINT_CONSENT_TEXT_V1`; a byte change fails the pin test and
  requires a new version id + fresh consent). C1: `app_meta` self-profile marker +
  `voiceprint_push_scope` returns AT MOST the marked self profile and only under active
  consent — third-party profiles are unreachable by construction (tests assert the colleague
  profile can never enter scope). Single egress choke point:
  `crypto::voiceprint_key::voiceprint_egress_scope` (env dark-flag AND consent AND self-scope).
  C2 keychain DEK was already in place. 5 new tests; Rust 718/718; clippy clean.
  **Leg B next:** push/pull carrying `encrypted_acoustic_embedding` + `dek_key_id` +
  model tag through the C1 choke point; pull-time count-weighted centroid merge (reuse
  in-session math); tag guard; OCC round-trip + conflict tests. /cso review of the assembled
  egress path BEFORE the push call site merges.
