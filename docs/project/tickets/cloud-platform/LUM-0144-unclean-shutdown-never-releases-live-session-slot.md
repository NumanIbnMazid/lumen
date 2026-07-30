# LUM-0144 — Unclean shutdown can retain a live-session slot

**Status:** Todo
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-30
**Issue:** #185
**Related:** LUM-0121, LUM-0130, LUM-0138, LUM-0148

## Problem

If the desktop terminates without sending a close request, a server-side
`live_session` can remain active until expiry. A new recording may then be
rejected by the concurrency limit even though no capture is running. Local
recovery of a meeting row does not prove that the remote slot was released.

## User impact

After a crash or forced restart, the next recording can fail immediately and
the saved audio may not be transcribed.

## Goals

- Make live-session leases self-healing and bounded.
- Reconcile local interrupted sessions with the remote control plane.
- Keep repeated open/close/recovery calls idempotent.
- Explain recovery state and retry options in desktop UI.

## Non-goals

- Bypassing subscription concurrency.
- Reading or modifying non-test account rows during development.
- Assuming a clean shutdown callback always runs.

## Implementation plan

1. Give each slot a renewable lease with an explicit expiry and heartbeat.
2. On startup, reconcile isolated local sessions with their remote lease using
   an authenticated idempotent close/recover endpoint.
3. Repair soft-deleted or terminal local rows without restoring deleted content.
4. Make repeated recovery safe across network loss and app restarts.
5. Add synthetic crash, network-partition, duplicate-close, and expired-lease
   integration tests.
6. Surface whether audio is saved, transcription is pending, and recovery can
   be retried.

## Acceptance criteria

- [ ] A killed test client cannot block recording beyond the documented lease.
- [ ] Startup reconciliation releases or expires the matching remote slot.
- [ ] Duplicate close/recover calls are idempotent.
- [ ] Soft-deleted meetings stay deleted while stale recording state is repaired.
- [ ] The UI never suggests a transcript exists when only audio was saved.
- [ ] Isolated desktop/API integration tests cover crash and reconnect.

## Verification

- API lease/concurrency tests
- isolated Postgres integration test with synthetic account/session IDs
- native desktop crash/restart smoke in a temporary data root
- retry and empty-session UI tests
- `pnpm privacy:check`

## Rollout and risks

Lease duration balances rapid recovery against false expiry during long network
partitions. Server time is authoritative. Do not weaken concurrency checks;
repair stale ownership through authenticated lease semantics.

## Notes

- **2026-07-30:** private runtime IDs, logs, and database counts were removed.
  The ticket is Todo until the remote lease protocol is implemented.
