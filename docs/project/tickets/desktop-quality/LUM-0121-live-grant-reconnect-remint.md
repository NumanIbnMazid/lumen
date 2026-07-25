# LUM-0121 — Re-mint the live grant on mid-session vendor reconnect

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-26
**Related:** LUM-0062 (managed vendor selection), LUM-0088 (live harness — reconnect injector), LUM-0090 (Soniox latency)

## Problem

Managed direct streaming now authenticates with **single-use** short-lived vendor
credentials (Soniox scoped temporary key, 60 s TTL; ElevenLabs single-use realtime
token). `stream_with_reconnect` in both adapters reuses the **same** credential on
every reconnect attempt. After a mid-meeting network blip the credential is already
spent/expired, so reconnection can never succeed: the session ends with an auth
error (best case, via `is_non_retryable_error`) or burns 6 futile backoff attempts
first. The pre-incident relay path reconnected server-side with the master key, so
this is a new operational gap for the direct route.

Surfaced during the 2026-07-26 review of the Soniox direct temp-key provisioning
work (commits `3a2ab00`, `7204164`).

## Scope

### In scope
- On a retryable disconnect in a managed direct session, request a fresh grant from
  `/session/token` (or a dedicated re-grant endpoint) before the next attempt,
  preserving meeting/session identity and metering (a re-grant must not double-count
  a session start).
- Keep BYO-key behavior unchanged (master keys are reusable).
- A deterministic test: kill the socket mid-stream, assert one re-grant request and
  a successful resume (pairs with LUM-0088's planned long-stall/reconnect injector).
- Falling back to the relay ticket when re-grant fails is acceptable as a second leg.

### Out of scope
- Vendor-side session resumption (no vendor supports resuming a closed realtime
  session; a reconnect is a new vendor session and the transcript buffer already
  tolerates that).

## Acceptance criteria
- [ ] A managed direct Soniox/ElevenLabs session survives a forced mid-session socket
      drop without user action (new grant, resumed captions).
- [ ] No duplicate session-start metering from re-grants.
- [ ] Regression test exercising the reconnect + re-grant path.
- [ ] `docs/project/status-board.md` reflects the current status.

## Notes / updates
- 2026-07-26 — Filed from the review pass on the live-STT direct-provisioning work.
