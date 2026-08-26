# LUM-0121 — Re-mint the live grant on mid-session vendor reconnect

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-26
**Issue:** #159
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
- [x] A managed direct session survives a forced mid-session socket drop without user
      action — proven by the LUM-0088 reconnect injector (`transcription/reconnect_injector.rs`):
      loopback mock vendor kills the socket mid-stream → exactly ONE re-grant is minted from the
      mock `/session/token` → the second connection authenticates with the re-minted token →
      captions from both connections commit → clean stop through the `<fin>` barrier.
- [x] No duplicate session-start metering from re-grants (`openSession` is an upsert keyed
      on (user, session) — a re-grant refreshes the same row; verified in `postgres.ts`).
- [x] Regression tests exercising the re-grant path (4 minter-injected unit tests: BYO never
      mints, fresh pinned credential on managed reconnect, vendor/relay/missing-grant switches
      rejected, redirected URL re-pinned). Socket-level drop test = LUM-0088 injector.
- [x] `docs/project/status-board.md` reflects the current status.

## Notes / updates
- 2026-07-26 — Filed from the review pass on the live-STT direct-provisioning work.
- 2026-07-26 — **Implemented → In Review.** `LiveCredentialRenewal` (Reusable | Managed) +
  `fresh_direct_credential` in `cloud/types.rs` (minter injected; re-validates the vendor WSS pin —
  a redirected URL never receives the token). Both adapters re-mint via `spawn_blocking` +
  `/session/token` after the reconnect backoff; re-grant failures consume reconnect attempts and
  back off (during a network blip the API is unreachable too) instead of hard-failing or replaying
  the spent key. BYO paths unchanged. `validate_direct_wss_url` moved to `cloud/types.rs` (shared).
  Speechmatics managed tokens share the TTL-expiry class — the helper is vendor-generic and ready;
  wiring it is a small follow-up if its 60 s TTL bites in practice. Rust 713/713, clippy clean.
- 2026-07-26 — **Socket-drop AC closed by the reconnect injector** (see LUM-0088 note). All ACs now met.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
