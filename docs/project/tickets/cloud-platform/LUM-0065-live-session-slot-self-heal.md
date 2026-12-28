# LUM-0065 — Live-session concurrency slot self-heal (fix permanent `concurrency_limit` lockout)

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-09
**Updated:** 2026-08-19
**Issue:** #105
**Related:** LUM-0062 (managed vendor selection / session token minting)

## Problem

Owner-reported in live testing (2026-07-09): starting live captions fails with
**"Another live transcription session is already running on your account. Stop it first, then try again."** (`concurrency_limit`, HTTP 429) even when no session is actually running.

**Root cause.** The API reserves a concurrency slot per live session in the `live_session` table (`tryOpenSession`, `apps/api/src/db/postgres.ts`) and releases it via `/session/close`. The desktop calls `close_session` **only on graceful finalize** (`apps/desktop/src-tauri/src/ipc/recording.rs:373`, fire-and-forget, no retry). Any ungraceful exit — crash, force-quit, dropped network, killed process during testing — never fires it, leaving a row with `closed_at = null`. Because `sessionId == meeting_id` (a fresh UUID per recording) and the default `concurrencyLimit` is 1, every subsequent recording gets a **different** id and is blocked by the orphaned slot. There was **no TTL or reaper**, so the account was bricked until a manual DB edit.

## Fix (shipped b69b969)

Track per-session liveness and reap dead slots before enforcing the cap:

- `live_session.last_seen_at` column, backfilled to `opened_at` — so any currently orphaned row is immediately stale and **self-heals on the first deploy**.
- `tryOpenSession` reaps the user's sessions with no heartbeat within `STALE_LIVE_SESSION_TTL_MS` (120 s) before counting; `getActiveSessionCount` ignores stale rows; a re-mint for the same `sessionId` (reconnect) refreshes liveness instead of blocking.
- `POST /session/heartbeat` → `store.bumpSession`; both Postgres and in-memory stores implement it.
- Desktop heartbeats every 30 s while the recording is active (polls `RecordingHandle::is_active` / `active_meeting_id`, exits on stop), so a long meeting is never reaped while a genuinely-concurrent session is still correctly blocked.

## Deploy / unblock

- **Redeploy the API** — the schema patch backfills `last_seen_at`, so the existing orphan becomes stale and is reaped on the next recording start (no manual step).
- **Immediate unblock without waiting for deploy** (optional): on the API Postgres, `update live_session set closed_at = now() where closed_at is null;`
- Rebuild the desktop app to pick up the heartbeat (prevents any future edge where a long meeting could be reaped before the heartbeat rolls out).

## Acceptance
- After an ungraceful desktop exit, the next recording starts without `concurrency_limit`.
- A long (>2 min) live meeting is never reaped while active (heartbeat keeps it alive).
- A genuinely concurrent second session at limit 1 is still blocked.
- API suite green incl. new store-level reap/heartbeat tests.

## Follow-up
- Consider a periodic server-side sweep (cron) to close ancient stale rows even without an open attempt (housekeeping; not required for correctness).

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `1b01946` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
