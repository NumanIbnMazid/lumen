# LUM-0116 — Cloud sync: extend tombstone purge to non-meeting tables

**Status:** Todo
**Track:** cloud-platform
**Priority:** P3
**Owner:** Unassigned
**Created:** 2026-07-20
**Related:** LUM-0086 (meeting-scope purge — this splits off its documented follow-up),
LUM-0058 (parent design), LUM-0057 (biometric voiceprint crypto-shred — a *separate* mechanism)

## Problem

LUM-0086 hard-deletes tombstoned **meetings** and their subtree (the dominant tombstone volume:
transcripts, recordings, summaries) by reusing the existing FK-safe `delete_meeting_scope_remote`.
Tombstones on **non-meeting-scoped** content tables are not yet purged and will still accumulate,
just at far lower volume:

- `voice_profile`, `voice_profile_identifier`
- `user_preferences`
- `summary_custom_template`
- (audit whether `session_chat_message` / `private_notes_document` are reachable via the meeting
  subtree delete or need their own path — the current `delete_meeting_scope_remote` does **not**
  delete these two.)

## Scope

### In scope
- Reuse the already-tested pure `tombstone_purge_decision(deleted_at, &[DeviceHeartbeat], now)` from
  LUM-0086 (no new policy).
- Add per-table `SELECT id/pk, deleted_at FROM <t> WHERE deleted_at IS NOT NULL` scans and a guarded
  `DELETE FROM <t> WHERE <pk> = ?1 AND deleted_at = ?2` for each safe tombstone.
- Fold the new tables into `purge_remote_tombstones` under the same `LUMEN_SYNC_TOMBSTONE_PURGE` flag.

### Out of scope
- `voiceprint_key_escrow` and biometric voiceprint erasure — governed by LUM-0057's crypto-shred /
  consent gate, **not** this hygiene job. Do not egress or delete biometric material here.
- Any change to the meeting-subtree purge already shipped in LUM-0086.

## Acceptance criteria
- [ ] Each in-scope table's tombstones purge only when `tombstone_purge_decision` passes (or the 90-day
      TTL), reusing the LUM-0086 pure fn.
- [ ] `DELETE` is guarded on the exact `deleted_at` read, so a row resurrected between scan and delete
      is skipped (no live-row loss).
- [ ] Rust tests + `cargo check` + `cargo fmt --check` pass.
- [ ] `docs/project/status-board.md` reflects the current status.

## Notes / updates
- 2026-07-20 — Split from LUM-0086 during implementation. Deferred as P3: non-meeting tombstones are
  low-volume, and the meeting subtree (LUM-0086) captures the storage-growth risk the parent design
  (phase 6) was primarily concerned with.
