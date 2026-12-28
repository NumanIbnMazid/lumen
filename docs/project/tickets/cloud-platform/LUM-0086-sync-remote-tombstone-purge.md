# LUM-0086 — Cloud sync: heartbeat-gated remote tombstone purge job

**Status:** Done
**Track:** cloud-platform
**Priority:** P1
**Owner:** Desktop / Cloud sync
**Created:** 2026-07-12
**Issue:** #125
**Related:** LUM-0058 (parent design), `docs/project/redesign/cloud-sync-redesign-2026-07-12.md`
(phase 6), LUM-0065 (per-device `last_seen_at` heartbeat, the safety gate this job reuses),
`apps/desktop/src-tauri/src/sync/turso.rs`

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
- [x] Job purges only tombstones that pass the heartbeat safety check, or the 90-day fallback.
- [x] Regression test: a tombstone must never purge while any known active device's heartbeat predates it.
- [x] Relevant Rust tests + `cargo check` pass.
- [x] `docs/project/status-board.md` reflects the current status.

## Verification
- [x] Fixture test: multi-device heartbeat states, assert purge decision per tombstone age/heartbeat
      combination matches the policy exactly.
- [ ] **Owner-gated — remaining:** flip `LUMEN_SYNC_TOMBSTONE_PURGE=1` in production and run a live
      two-tick verification against a real Turso replica (delete on device A → purge fires only after
      device B's heartbeat crosses the tombstone). Cannot be exercised headless — no native/live cloud
      access from the agent environment.

## Implementation — In Review 2026-07-20 (loopdriver / feat/lum-0086-sync-tombstone-purge)

**Decision: desktop-triggered** (not API-cron). Both inputs the job needs — the tombstone rows and the
per-device `device.last_seen_at` heartbeats — live in Turso and are already read only from the Rust
desktop side; the API plane's heartbeat is a *different* one (`live_session.last_seen_at`, Postgres).
The existing FK-safe remote hard-delete (`delete_meeting_scope_remote`) is also Rust-side, so the whole
job reuses one libSQL connection with no new delete SQL.

- **Pure decision** `tombstone_purge_decision(deleted_at, &[DeviceHeartbeat], now)` — 90-day TTL first,
  else every device seen within 30 days *before* the delete must have a `last_seen_at` **strictly**
  after it; devices abandoned >30d before the delete never block; zero active devices ⇒ vacuously
  purgeable. No I/O, no clock, no env → fully fixture-tested (14 tests incl. the safety-invariant
  regression, TTL boundary, strict-equality boundary, and abandoned-device cases).
- **Reference timestamp is `deleted_at`** (the moment the row became a tombstone), *not* `created_at`
  (row birth). The ticket text said `created_at`; the schema's tombstone marker is `deleted_at`, and
  the design doc's phase-6 wording ("newer than the tombstone itself") confirms `deleted_at` is correct.
- **Flag** `LUMEN_SYNC_TOMBSTONE_PURGE`, default **OFF** (mirrors `occ_enabled` grammar). Landing this
  changes no production behavior; while off, tombstones accumulate exactly as today.
- **Entry point** `try_purge_remote_tombstones_best_effort()` — fire-and-forget on its own OS thread
  with a current-thread runtime (never nest `block_on` on a Tokio worker → STATUS_STACK_OVERFLOW on
  Windows), wired at startup after the local 30-day Trash purge (`main.rs`). Detached so a slow/flaky
  network never delays launch; logs and swallows every error.
- **Scope: meeting subtree** (the dominant tombstone volume — transcripts, recordings, summaries), via
  the existing FK-safe `delete_meeting_scope_remote`. Safe against a read→delete race because
  delete-beats-edit is the shipped precedence, so a tombstone every active device has observed cannot be
  resurrected before the hard-delete. **Non-meeting tombstones** (`voice_profile`, `user_preferences`,
  `summary_custom_template`, `voice_profile_identifier`) are **not** purged here — split to a follow-up
  (see LUM-0116); biometric voiceprint erasure rides LUM-0057's crypto-shred, not this job.
- **Verified:** 14 new fixture tests green; full `cargo test -p lumen sync` 133/133; `cargo check`,
  `cargo fmt --check` clean.

- 2026-07-25 — **Owner reviewed → Done.** Delivered via PR #152 (merged `fee67d5`). Owner enabled `LUMEN_SYNC_TOMBSTONE_PURGE=1` in local .env (pre-launch, local IS the deployment); go-live checklist: set the same var in production env. Live two-tick verify at owner convenience.
