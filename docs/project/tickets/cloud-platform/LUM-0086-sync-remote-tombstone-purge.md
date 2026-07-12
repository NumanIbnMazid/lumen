# LUM-0086 — Cloud sync: heartbeat-gated remote tombstone purge job

**Status:** Todo
**Track:** cloud-platform
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md`
(phase 6), LUM-0065 (per-device `last_seen_at` heartbeat, the safety gate this job reuses),
`apps/desktop/src-tauri/src/sync/turso.rs:1758-1874`

## Problem

The only Turso-side hard-delete today is best-effort, fired opportunistically from the local 30-day
Trash-empty flow. A device that never empties its own trash, or stays offline past that point, leaves
tombstoned (`deleted_at`-set) rows in Turso indefinitely — unbounded storage growth with no dedicated
purge job.

## Scope

### In scope
- Standalone background job (desktop-triggered or API-side cron — pick during implementation based on
  where the device-heartbeat data is queryable) that hard-deletes a Turso tombstone once every device
  with `last_seen_at > tombstone.created_at - 30d` also has `last_seen_at > tombstone.created_at`
  (i.e. every still-active device has observed the delete).
- 90-day TTL fallback: hard-delete unconditionally after 90 days regardless of heartbeat state, to
  bound growth from abandoned/never-returning devices.
- Flag `LUMEN_SYNC_TOMBSTONE_PURGE`.

### Out of scope
- Local Trash retention (already exists, unrelated column semantics reused, not the target here).
- Crypto-shred for LUM-0057 voiceprints (separate mechanism, that ticket's own scope).

## Acceptance criteria
- [ ] Job purges only tombstones that pass the heartbeat safety check, or the 90-day fallback.
- [ ] Regression test: a tombstone must never purge while any known device's heartbeat predates it.
- [ ] Relevant Rust tests + `cargo check` pass.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification
- [ ] Fixture test: multi-device heartbeat states, assert purge decision per tombstone age/heartbeat
      combination matches the policy exactly.
