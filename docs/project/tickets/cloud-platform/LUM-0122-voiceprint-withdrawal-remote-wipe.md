# LUM-0122 — Voiceprint consent withdrawal: remote wipe of ciphertext + escrow

**Status:** Todo
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-26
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
- [ ] Withdrawal clears remote ciphertext columns + escrow row + local ciphertext.
- [ ] Wipe is durable across offline withdrawal (retried until acknowledged).
- [ ] Re-grant uses a fresh DEK (old escrow unusable).
- [ ] LUM-0079 opt-in UI is gated on this ticket being Done.
- [ ] `docs/project/status-board.md` reflects the current status.
