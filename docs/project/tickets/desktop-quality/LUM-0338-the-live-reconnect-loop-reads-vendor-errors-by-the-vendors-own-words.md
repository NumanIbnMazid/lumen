# LUM-0338: The live reconnect loop reads vendor errors by the vendors' own words

**Status:** Todo
**Issue:** #541
**Created:** 2026-10-13
**Updated:** 2026-10-13
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0257, LUM-0335

## Problem

When a live speech connection ends with an error, the app decides what to do from the words in
the error text: stop for good (a bad key), wait a long time (a full account), or try again
soon. The independent review of LUM-0335 checked those words against what the vendors'
references say they send, and found four places where they do not match. None was caused by
LUM-0335, and none has been seen in a run. They were found by reading the code and running
the classifier on the vendors' documented messages.

1. **A wrong Soniox key is retried forty times.** Soniox's documented refusals are type
   `unauthenticated` with "Incorrect API key provided", "Invalid or expired temporary API key"
   or "Missing API key", and type `permission_denied` with "The API key does not have
   permission for this product". The app builds its text from the type and the message, so the
   status number never appears, and none of those words is in the bad-key list
   (`classify_live_error` in `apps/desktop/src-tauri/src/transcription/live_common.rs`). All
   four are read as a passing fault and retried until the retry budget runs out, about five
   minutes later. The existing tests pass because their Soniox messages are made up ("invalid
   api key", "401 Unauthorized").
2. **A number inside an identifier can be read as a status.** The bad-key check matches "401"
   or "403" anywhere in the text, and the capacity check matches "429". Soniox's reference
   shows messages that end with a request identifier. About one random identifier in a hundred
   holds "401" or "403"; an ordinary error carrying one would end captions for the meeting.
3. **After one real capacity refusal, every later clean close waits ten seconds.** The loops
   remember the kind of the last error and never clear it (`last_error_class` in `soniox.rs`,
   `elevenlabs.rs` and `speechmatics.rs`). When the vendor later closes a connection cleanly
   and the app reconnects, it waits the capacity time again, and audio the ring cannot hold is
   dropped, as in LUM-0335.
4. **ElevenLabs' own words never reach the log.** Its reference says an error frame carries
   its text in `error`; `elevenlabs.rs` reads `message`, so the log shows the error's type
   twice. Its `rate_limited` and `resource_exhausted` ("Server resources at capacity") are
   read as passing faults and retried every 500 ms.

## Goals

- A key the vendor refuses ends the stream at once with a message the reader can act on.
- A full account or a busy vendor is retried slowly; everything else quickly.
- The decision does not depend on a number that happens to sit inside an identifier.

## Scope

In scope:

- `classify_live_error` and its tests: the vendors' documented types and messages for a
  refused key, a full account and a busy server, each copied from the vendor's reference with
  the date it was read, in place of made-up strings.
- Status numbers matched as numbers in the place the app puts them, not anywhere in the text.
- `last_error_class` cleared when a connection ends cleanly, in the three loops.
- `elevenlabs.rs` reads the field the vendor sends.

Out of scope:

- The ended session of LUM-0335, which is already read by the vendors' own names.
- How the key is sent to Soniox (LUM-0337).

## Acceptance criteria

1. Each documented refused-key message of Soniox, ElevenLabs and Speechmatics is classed as a
   bad key and is not retried. Each documented capacity or busy message waits the capacity
   time. A test holds every one of them, word for word.
2. An error whose text holds "401", "403" or "429" only inside an identifier is classed by its
   type and message.
3. After a capacity refusal and a later clean close, the next connection waits the ordinary
   time. A test that fails on today's code shows it.
4. The ElevenLabs log line shows the vendor's own text.
5. No change to what LUM-0257 decided for a real capacity refusal, or to LUM-0335.
6. Rust gates pass and an independent review approves.

## Verification

- Unit tests at the classifier and loop tests with a local vendor, as LUM-0335 has.
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-13: opened from the review of LUM-0335
  (the reviewer ran each documented message through the classifier in a scratch copy). The
  vendor references were read on that day: Soniox's WebSocket reference, ElevenLabs' realtime
  reference, Speechmatics' realtime reference. Nothing has been changed yet.
