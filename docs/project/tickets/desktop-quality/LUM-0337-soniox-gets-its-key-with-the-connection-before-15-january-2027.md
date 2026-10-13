# LUM-0337: Soniox gets its key with the connection before 15 January 2027

**Status:** Todo
**Issue:** #540
**Created:** 2026-10-13
**Updated:** 2026-10-13
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0335

## Problem

From 15 January 2027 Soniox refuses a live connection that sends its key the way Lumen sends
it. Live transcription through Soniox, managed or with a user's own key, would stop working on
that day.

Soniox's WebSocket reference, as read on 2026-10-13
(`https://soniox.com/docs/stt/api-reference/websocket-api`), says:

```text
The `api_key` field of the start request is deprecated. From 15 January 2027 a connection that
sends its key only there is refused.
```

and asks for the key "with the connection, in the Authorization header or the protocols list".
It links a migration guide: `https://docs.soniox.com/guides/migrate-websocket-authentication`.

Lumen puts the key in the start request and nowhere else: `soniox_meeting_config` in
`apps/desktop/src-tauri/src/transcription/soniox.rs` writes `"api_key"` into the first frame,
and the connection is opened without a header or a protocol.

This was found by the independent review of LUM-0335, which read the vendor's reference to
check an error message. It has not been tested against the vendor.

## Goals

- Every place that opens a Soniox live connection sends the key the way the vendor asks, well
  before the date.
- A check exists that would have caught this: a real connection, opened the new way, that
  transcribes.

## Scope

In scope:

- Read the migration guide and record what it requires: which of the two ways works for a
  temporary key and for an ordinary key, whether the start request may still carry the key
  during the change-over, and whether a relay in between has to pass a header or a protocol
  along.
- The desktop stream (`transcription/soniox.rs`), for both a managed temporary key and a
  user's own key.
- Every other place that opens the same connection: the API's probe script
  (`apps/api/scripts/live-stt-probe.mjs`), the managed relay if it opens the vendor socket
  itself, and the replay and evaluation harnesses that talk to Soniox.
- The vendor's new error messages for a missing or mismatched key, so the reconnect loop reads
  them as a bad key and does not retry them (see LUM-0338).
- The live testing runbook if an operator step changes.

Out of scope:

- Other vendors.
- The session length limit (LUM-0335) and the words lost at a session end (LUM-0336).

## Acceptance criteria

1. The ticket records what the migration guide requires, with the date it was read.
2. The desktop opens its Soniox connection with the key sent with the connection, for a
   managed key and for a user's own key, and a driven run through the app transcribes a public
   fixture that way.
3. Every other caller found in scope is changed or listed with the reason it does not need to
   be.
4. Tests pin how the connection request is built, and an independent review approves.
5. The change is merged and released before 15 January 2027. If a release cannot be made in
   time, the owner is told at least four weeks before the date.

## Verification

- Unit tests for the connection request.
- The direct protocol probe against the vendor, then a driven run through the app.
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-13: opened from the review of LUM-0335. The vendor's page was read again the same
  day to confirm the wording quoted above. Nothing has been changed or tested yet.
