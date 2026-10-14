# LUM-0337: Soniox gets its key with the connection before 15 January 2027

**Status:** In Review
**Issue:** #540
**Landed:** commit efa8e996 (PR #549)
**Created:** 2026-10-13
**Updated:** 2026-10-14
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
- 2026-10-14: work started on branch `fix/lum-0337-soniox-key-sent-with-the-connection`.
  What the vendor asks, read on 2026-10-14 in Soniox's guides "Migrate WebSocket
  authentication" (`https://soniox.com/docs/guides/migrate-websocket-authentication`; the
  `docs.soniox.com` link above now sends you to the documentation's front page) and "WebSocket
  authentication" (`https://soniox.com/docs/guides/websocket-authentication`):
  - Send the key when the connection opens: the header `Authorization: Bearer <key>` on the
    opening request, or, for a browser, the protocols list `soniox-api-key` followed by the key.
    Not both: both, `soniox-api-key` without a key, a malformed header or a key over the length
    limit get a `400` error frame and the connection closes.
  - The start request may leave `api_key` out or repeat the same key. A different key is
    refused with a `400 invalid_request` error frame and the connection closes.
  - Temporary keys that start with `snx_temp_` work both ways; a key in the older `temp:` form
    works only in the header. The header is therefore the one way that works for every key the
    app can hold: a managed temporary key and a user's own key.
  - The old way works until 15 January 2027. From that date a connection that does not send
    its key with the connection gets a `401 unauthenticated` error frame, "Missing API key. Send
    it with the connection: the Authorization header "Bearer <api_key>", or soniox-api-key
    and the key in the WebSocket protocols list.", and is closed.
  - A refused key does not fail the opening handshake: the connection opens, the error frame
    arrives, then the vendor closes it.
  - Other changes that come with the new way: no 20 second deadline for the start request, a
    keepalive before the start request is accepted, and the connection counts against the
    account's limit about one second after it opens instead of from the start request.
  - The guides say nothing about a relay in between. Lumen's managed relay
    (`apps/api/src/relay/live-relay.ts`) opens its own connection to Soniox from the server, so
    it needs the header itself.
  Plan: the desktop stream sends the header and leaves `api_key` out of the start request, the
  same way for a managed key and a user's own key; the relay and the probe script
  (`apps/api/scripts/live-stt-probe.mjs`) do the same; tests pin the opening request and the
  start request. Reading the new refusals as a bad key is left to LUM-0338, which already lists
  "Missing API key" among the messages it will read by the vendor's words.
  Capabilities chosen: the writing-for-humans skill for the ticket and pull request text, and a
  fresh read-only reviewer (no sub-agents, no file writes) for the independent review. No other
  skill or agent fits a change of this size.
- 2026-10-14, the change, on the branch:
  - Desktop (`apps/desktop/src-tauri/src/transcription/soniox.rs`): `soniox_connect_request`
    builds the opening request with the key in its `Authorization: Bearer` header, marked
    sensitive so debug printing hides it, for the real connection and for the loopback path the
    tests use. The start request (`soniox_meeting_config`) no longer takes or carries a key. A key
    that cannot be a header value ends the stream as a bad key, without the key in the message.
    A managed key and a user's own key go the same way, and so does the newly minted key after a
    reconnect.
  - Relay (`apps/api/src/relay/live-relay.ts`): `sonioxUpstreamOptions` puts the key in the
    header of the relay's own connection; its start request no longer carries it.
  - Probe script (`apps/api/scripts/live-stt-probe.mjs`): the same, through
    `sonioxSocketOptions` and `sonioxStartRequest`.
  - No other code opens a Soniox live connection (searched for `stt-rt.soniox.com` and for
    `api_key` in start requests). The live testing runbook names no step about how the key is
    sent, so it does not change.
- 2026-10-14, verification so far:
  - Tests: three new desktop tests (the start request carries no key; the key is in the header
    for both forms of temporary key and for an own key, marked sensitive, with no protocols
    list; a key that cannot be a header is a bad key). The reconnect test with a local vendor now
    reads the key from the header on both connections, the first key and then the newly minted
    one, and fails if a start request carries a key. Relay and probe tests pin their options and
    start requests. 58 desktop tests in the Soniox and reconnect groups pass, and 47 API tests;
    the API typecheck, biome and rustfmt are clean. Clippy, run as CI runs it over the whole
    workspace, warns about none of the changed files; the 26 warnings it prints are all in
    files this change does not touch. After the undo checks the test build was made again from
    the real source: 329 tests of the live transcription code pass.
  - Undo checks: each of five ways of undoing the change fails at least one test (the key back
    in the start request, the header gone, the header not marked sensitive, the loopback path
    without the header, the key also in the protocols list).
  - Direct check against Soniox with the key in the header only, on the public fixture
    `fixtures/audio/librispeech/1089.wav` (8 seconds): transcribed, 23 final words, first partial
    after 1.3 s, first final after 6.4 s, ending the stream the way the desktop does
    (`--soniox-stop-mode finalize-close`). Ended with an empty frame instead (`eos`, the script's
    default) the vendor answers `request_timeout`; `main`'s script does the same, so that is how
    the script ends a stream, not the key.
  - Still to do: the independent review, driven runs through the app with a managed key and with
    an own key, and the local gate.
- 2026-10-14, the first independent review (a fresh reader, read only): request changes, nothing
  blocking. Each finding and what was done:
  1. A key with a character outside ASCII, for example an own key pasted with a non-breaking
     space, passed the header check, and the WebSocket library's own refusal of it read as a
     passing fault, retried for about five minutes. Fixed: such a key is refused as a bad key
     before anything is sent. The reviewer's test is in as written.
  2. No test went through the connection call every real meeting makes; the loopback path the
     tests use is a different branch. The reviewer's test, which reads the opening request that
     call sends, is in as written.
  3. The relay test checked the helper, not the connection the relay opens, and its protocols
     check could not fail. The reviewer's test, which reads what the relay actually sends Soniox,
     is in as written, and the two checks that could not fail are gone. Undoing the relay change
     either way (the old options, or the key also in the protocols list) fails it.
  4. A small one: the reconnect test now reports the local vendor's own failure instead of a
     stalled caption.
  Notes taken from the review: the module comment named the audio format wrongly (fixed);
  "marked sensitive" now says what it does, which is hiding the key from debug printing (the
  app logs at Info, so the library's trace of the opening request is never written); Soniox's
  "Proxy stream" guide has a proxy send its own key in the `Authorization` header, which is what
  the relay now does; and, for LUM-0338, a malformed own key sent in the header gets Soniox's
  `400 invalid_request` rather than a 401.
  Two more undo checks, for the parts the review covered, each fail a new test: the real
  connection call handed the address without the header, and a key with bytes above ASCII let
  through.
  The app's own connection code against Soniox, with a real key (the ignored latency check in
  `soniox.rs`, 30 seconds of a public fixture): Soniox takes the header as the app writes it,
  first partial after 1.4 s, first final after 6.4 s. 331 tests of the live transcription code
  and 49 API tests pass; rustfmt, biome and the API typecheck are clean.
- 2026-10-14, the second independent review (a fresh reader, read only): approve with nits. All
  four answers to the first review were checked and each of its tests is in the code as written.
  Done with its points:
  1. The API read the relay's Soniox key without trimming it, and Node refuses a header value
     with a line break, so a key stored with a trailing newline would have stopped every relayed
     Soniox session. Trimmed now, as the other keys beside it are; the reviewer's test is in as
     written.
  2. No test saw the probe script's own connection. The script now exports `runSoniox`, and the
     reviewer's test, which reads what it sends Soniox, is in as written.
  Each of the two fails when its fix is undone. From the notes: a stale comment about where
  Soniox gets its key is corrected; a tab is the one control character a header may hold, and
  the comment says so; the relay test now matches header names whatever their case; the 400
  refusals of a malformed key are copied to LUM-0338. Still to run: a managed temporary key
  through the desktop's own code, which the driven runs cover.
- 2026-10-14, the run through the app (acceptance 2): a development build of the branch
  (commit 9c87a962) recorded three minutes of the registered public meeting ES2004b, played as
  the microphone, with a managed key from a test API built from the same branch. Soniox took the key
  from the header: final words arrived for the whole run, with no authentication error, no
  "Missing API key" and no reconnect, and the app saved 57 lines (about 262 words) over the three
  minutes, then made the recap. The own-key leg cannot be run through the app by an agent: an own
  key is typed into Settings by the owner, and agents never enter credentials. The app's own
  connection code was run against Soniox with an own key instead (the latency check above), and
  the owner can repeat the run with their key in Settings if they want it through the window too.
- 2026-10-14 (evening): landed; waiting for a release. Pull request #549 merged as
  commit efa8e996 on the owner's written authorization of 2026-10-14 ("Verify , observe and
  merge as needed.", given for #546, #547, #549 and #550). Hosted CI could not run (account
  billing), so the merge went through the recorded local verification of
  `.rules/blocked-verification.mdc`: after #546 and #547 had merged, the branch was rebased onto
  `main` (the status board only) and `pnpm ci:parity` gave `local-parity-pass` at the commit
  that merged ("2320 tests run: 2320 passed" in Rust). Criteria 1 to 4 are met. Criterion 5 asks
  for a release before 15 January 2027: none has been made, and making one is the owner's. Until
  one ships this ticket stays In Review and its issue open; if none can ship in time, the owner
  is to be told by 18 December 2026, four weeks before the date. The hosted run is owed on the
  merge commit and is listed in LUM-0243 (#305).
