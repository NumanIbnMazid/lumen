# LUM-0078 — Track B/3: voiceprint sync push/pull + count-weighted merge

**Status:** Blocked
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-11
**Issue:** #117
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
- 2026-07-26 — **/cso review of the assembled egress design: GO-WITH-CHANGES — all changes
  applied to the push leg (landed this iteration):**
  1. The merge weight is AUTHENTICATED: `acoustic_embedding_count` lives INSIDE the sealed
     payload (`encode/decode_voiceprint_envelope`, versioned) — no plaintext biometric metadata
     column exists remotely, and the `turso_bootstrap` "plaintext never replicated" absence
     sentinel stays intact (it caught the first draft, working as designed).
  2. Base row upserts stay byte-identical to the pre-biometric shape; ciphertext travels ONLY
     via a separate deliberate statement (`update_voice_profile_ciphertext_remote`), executed by
     the push tick strictly for the egress-scope profile — a sibling device without local
     consent renaming the profile can never clobber uploaded ciphertext (regression-tested).
  3. Wire-shape tests: a push row outside the egress scope never carries ciphertext; conflict
     snapshots are ciphertext-free by construction (narrow field list).
  4. Accepted v1 residual (threat model): replay/rollback of an OLD legitimate ciphertext by a
     malicious server — the AEAD (AAD = profile_id|model_tag) blocks forgery/lifting but not
     staleness. Documented; revisit with signed sync epochs post-GA if warranted.
  **Pull/merge leg remaining (with review hardening):** clamp decoded counts (reject ≤0, cap
  absolute + relative), use the LOCAL model tag as the AAD input, never overwrite existing local
  ciphertext with foreign-dek bytes (adopt opaquely only when local has none), decrypt-fail →
  keep local, and merge idempotency via a last-merged-ciphertext hash per profile.
  **Remote-wipe leg → LUM-0122 (hard blocker of LUM-0079/GA):** the consent copy promises
  "delete the cloud copy"; withdrawal must clear remote ciphertext + escrow.
- 2026-07-26 — **Leg B2 landed → In Review (build scope complete).** Pull-time merge in
  `sync/voiceprint_pull.rs`, implementing every /cso hardening item: authenticated count decoded
  from the sealed envelope AND clamped (≤10k absolute, ≤100× local); AAD uses the LOCAL engine
  tag; foreign-DEK bytes adopt only into an empty slot (never overwrite, never decrypt);
  decrypt/decode failure always keeps local; re-pull idempotency via `merged_ciphertext_sha256`
  (counts cannot inflate on round trips); the fold IS `speaker_engine::count_weighted_fold`
  (extracted, in-session merge refactored onto it); atomic persist. Wired after the row-level
  pull apply in `pull_tick`. 7 merge tests (round-trip, count-weighted-not-LWW, idempotent
  re-pull, inflated-count clamp, cross-tag refusal, foreign-DEK matrix, tamper/wrong-key).
  Rust 730/730; clippy clean. **Remaining outside this ticket:** LUM-0122 remote wipe (hard
  blocker of LUM-0079 UI), LUM-0079 opt-in surface, C4/C5 at GA.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.

## Board sync — 2026-09-26

Blocked: Needs an owner decision: Build is reportedly complete (7 tests, Rust 730/730) but cannot ship independently — the whole feature needs the same GDPR sign-off as its siblings, and this ticket isn't yet marked as waiting on it
