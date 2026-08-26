# LUM-0122 — Voiceprint consent withdrawal: remote wipe of ciphertext + escrow

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-26
**Issue:** #160
**Related:** LUM-0078 (push/pull), LUM-0079 (opt-in UI — HARD DEPENDENCY: the consent copy may not be shown to a user before this exists), D1 §4 (Art. 17)

## Problem

The pinned consent copy promises "You can **turn this off and delete the cloud copy at any
time**", and D1 §4 maps withdrawal to Art. 17 erasure of the remote ciphertext row AND the
`voiceprint_key_escrow` row. `withdraw_voiceprint_consent` currently stops FUTURE egress only
(scope → None). Identified as a required leg by the 2026-07-26 /cso review of LUM-0078 Leg B
(verdict E, change 6). The deliberate ciphertext-write statement shape landed in Leg B is what
makes this wipe implementable as an explicit operation.

## Scope

### In scope
- On withdrawal: clear `encrypted_acoustic_embedding` / `dek_key_id` / `acoustic_embedding_model`
  for the user's profile remotely, delete the user's `voiceprint_key_escrow` row, clear the local
  ciphertext columns, and (on any later re-grant) generate a FRESH DEK.
- Durable outbox semantics: the wipe must survive being offline at withdrawal time (queued and
  retried until confirmed) — withdrawal must never silently fail to erase.
- Tests: withdrawal wipes remote + escrow + local ciphertext; re-grant re-seals with a new
  dek_key_id; offline withdrawal completes after reconnect.

### Out of scope
- Server-side DSAR erasure endpoints (tracked by the LUM-0041 follow-up).

## Acceptance criteria
- [x] Withdrawal clears remote ciphertext columns + escrow row + local ciphertext (user-scoped SQL, other users untouched — regression-tested).
- [x] Wipe is durable across offline withdrawal: `voiceprint_wipe_outbox` rows stay pending until the data plane acknowledges; the push tick retries every tick, wipes run BEFORE any push work.
- [x] Re-grant uses a fresh DEK: withdrawal destroys the keychain entry + files; behavioral test proves an old-DEK blob cannot open under the new key.
- [x] Gate recorded: LUM-0079 (#118) must not ship its opt-in copy before this merges.
- [x] `docs/project/status-board.md` reflects the current status.

## Notes / updates
- 2026-07-26 — **Implemented → In Review.** `sync/voiceprint_wipe.rs`: `withdraw_voiceprint_sync`
  orchestrator (stamp consent withdrawn → clear ALL local ciphertext+merge hashes → enqueue
  durable wipe → rotate device DEK) + `process_pending_wipes` push-tick hook (Art. 17 erasure
  runs before any push work; failures stay pending). Remote statements user-scoped
  (`VOICE_PROFILE_WIPE_CIPHERTEXT_SQL` + escrow DELETE) with a rusqlite isolation test.
  Plaintext embeddings deliberately untouched (device-local recognition state; D1 scopes
  withdrawal to the cloud copy). 4 new tests; Rust 734/734; clippy clean. LUM-0079 will call
  `withdraw_voiceprint_sync` from its Settings toggle.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
