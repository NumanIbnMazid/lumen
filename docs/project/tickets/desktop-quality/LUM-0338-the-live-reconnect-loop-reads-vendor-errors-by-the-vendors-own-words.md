# LUM-0338: The live reconnect loop reads vendor errors by the vendors' own words

**Status:** Done
**Issue:** #541
**Landed:** commit a1dc6ea5 (PR #550)
**Created:** 2026-10-13
**Updated:** 2026-10-14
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
   time. A test holds every one of them, word for word. Two exceptions are deliberate and
   recorded: Soniox's expired temporary key is retried (the managed loop makes a new one, as
   Soniox asks), and Soniox's 503 is retried at the ordinary pace (Soniox routes the retry to a
   healthy backend).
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
- 2026-10-14: work started on branch
  `fix/lum-0338-reconnect-reads-vendor-errors-by-their-own-words`.
  The vendors' references were read again today and saved:
  - Soniox, the errors reference (`https://soniox.com/docs/api-reference/errors`): an error frame
    of the live API carries `error_code`, `error_type` and `error_message`, and the type is the
    thing to read. Its types there: `unauthenticated` (401), `permission_denied` (403),
    `temp_api_key_session_expired` (403), `invalid_request` and `model_not_available` (400),
    three kinds of spent balance or budget (402), `request_timeout` (408),
    `max_duration_reached` (413), `limit_exceeded` and `max_concurrent_connections_reached`
    (429), `internal_error` (500) and `service_unavailable` (503, "Retry with exponential
    backoff"). Its refused-key sentences include "Incorrect API key provided. You can get an API
    key at https://console.soniox.com" and, on the live API, "Invalid or expired temporary API
    key. Create a new temporary API key and retry." A message can end with a request
    identifier.
  - ElevenLabs, the realtime speech to text reference: an error event carries `message_type` and
    its text in `error`. Its types: `error`, `auth_error`, `quota_exceeded`, `commit_throttled`,
    `unaccepted_terms`, `rate_limited`, `queue_overflow`, `resource_exhausted`,
    `session_time_limit_exceeded`, `input_error`, `chunk_size_exceeded`,
    `insufficient_audio_activity` and `transcriber_error`. The only text it shows is for
    `rate_limited`: "You have reached your rate limit. Please try again later."
  - Speechmatics, the realtime API reference (`https://docs.speechmatics.com/rt-api-ref`): an
    `Error` message carries `type` and `reason`. Among its types: `not_authorised` ("User was
    not recognised, or the API key provided is not valid."), `not_allowed`, `quota_exceeded`
    ("Maximum number of concurrent connections allowed for the contract has been reached"),
    `timelimit_exceeded` ("Usage quota for the contract has been reached"), `job_error`,
    `protocol_error`, `idle_timeout` and `session_timeout`. Its close codes include 4001
    `not_authorised`, 4005 `quota_exceeded`, 4006 `timelimit_exceeded`, 4013 `job_error` and
    1011 `internal_error`.
  So every vendor names the kind of error in a field of its own. The plan is to read that field
  first and the words only where no field came, which is also what keeps a number inside a
  request identifier from deciding anything.
- 2026-10-14, the change, on the branch. A read-only map of the code came first
  (where each client words a vendor's error, and every place that reads those words):
  - `transcription/live_common.rs`: one shape for the text a client makes of a vendor's error
    frame, `<vendor> error <kind>: <the vendor's text>` (`vendor_error_text`), and the
    classifier reads the kind back from it first. A table holds every kind each vendor's
    reference lists, with what it means here; the words of the text decide only when no known
    kind came with it. An ended session is still read first, as LUM-0335 left it.
  - Refused key or account (never retried): Soniox `unauthenticated`, `permission_denied` and
    the three spent balance or budget types (402); ElevenLabs `auth_error` and
    `unaccepted_terms`; Speechmatics `not_authorised` and `not_allowed`. Full account or busy
    (the capacity wait, as LUM-0257 decided): Soniox `limit_exceeded` and
    `max_concurrent_connections_reached`; ElevenLabs `quota_exceeded`, `rate_limited` and
    `resource_exhausted`; Speechmatics `quota_exceeded` and `timelimit_exceeded`. Everything
    else each vendor lists is a passing fault, retried at the ordinary pace. Soniox's 503
    `service_unavailable` is one of those on purpose: Soniox says a retry is "routed to a
    healthy backend", and a ten second wait would drop audio the ring cannot hold.
  - A status number now counts only where the app puts one: tungstenite's text for a refused
    opening request (`HTTP error: 401 ...`) and Soniox's status when its frame has no type.
    "401", "403", "429" and "4005" anywhere else in the text no longer decide anything.
  - `elevenlabs.rs` reads the text from `error`, as the vendor documents it (falling back to
    `message`), and decides "stop for good" with the same classifier as the other vendors
    instead of its own looser check, which ended captions on any text holding "auth" or
    "api key".
  - `speechmatics.rs` puts the vendor's `type` into the text, which it used to leave out, so a
    bad Speechmatics key now ends the stream at once instead of after about forty tries.
  - The three reconnect loops forget a capacity refusal when a later connection ends cleanly.
  - Not changed: the relay (Lumen's own server, which sends codes, not vendor words), and close
    codes, which no client reads; noted for later, out of scope here.
- 2026-10-14, what the user sees: an error that ends captions now reads, for example,
  "Transcription error: Speechmatics error not_authorised: <the vendor's reason>" or
  "... elevenlabs error auth_error: <the vendor's text>". Soniox's already had this shape.
- 2026-10-14, tests: every refusal and limit Soniox documents for its live API, word for word,
  and the passing faults it documents (including a request ID that holds "401", "403" and
  "429"); ElevenLabs' and Speechmatics' types with their reference's texts where it gives one,
  and with texts that read as a different class where it does not, to show the type decides; a
  status number counted only where the app puts one. In each of the three reconnect loops, a
  test with a local vendor that refuses the first connection as a full account, closes the
  second cleanly and times the third: it must open well inside the capacity wait (the Soniox
  and Speechmatics ones fail on today's code; on today's code the ElevenLabs one does not,
  because today ElevenLabs' rate limit was never read as a full account, so it fails only when
  the clean close alone is undone). A key Speechmatics refuses ends the stream at once, during
  the handshake and after it (fails on today's code: the type was left out of the text). An
  ElevenLabs passing fault whose text talks of a key is retried. ElevenLabs' text is read from
  `error`.
- 2026-10-14, from the second review of LUM-0337: with the key now sent in the header, Soniox
  refuses a key in a shape it cannot take as `invalid_request` (400), a type that otherwise
  means a passing fault. Its four sentences for that ("Send the API key either in the
  Authorization header or in the WebSocket protocols list, not both.", "Authorization header
  must be "Bearer <api_key>".", "soniox-api-key must be sent in the WebSocket protocols list
  together with exactly one other entry, the API key." and "The api_key in the start request
  does not match the API key sent with the connection. Send the same key or omit it.") now read
  as a bad key, word for word; any other `invalid_request` stays a passing fault.
- 2026-10-14, verification so far: 339 tests of the live transcription code pass, with no new
  warning. Undo checks: each of eleven ways of undoing the change fails at least one test (in
  each loop, the clean close keeping the earlier capacity refusal; ElevenLabs reading only
  `message`; ElevenLabs stopping on its own looser check; Speechmatics leaving its type out;
  a number counted anywhere in the text; the vendor's kind not deciding; Soniox's 503 waiting
  the capacity time; a spent balance not read as a refusal; a malformed key read as a passing
  fault).
- 2026-10-14, the first independent review (a fresh reader, read only): request changes,
  nothing blocking. Each finding and what was done; every test the reviewer wrote is in as
  written:
  1. Speechmatics `timelimit_exceeded` ("Usage quota for the contract has been reached") was
     read as a full account and retried for about six minutes. A spent usage quota is a refused
     account, as Soniox's 402 types are, and Speechmatics' retry advice leaves it out: it ends
     the stream now.
  2. ElevenLabs' `invalid_request` ("The connection parameters were rejected; the session is
     closed afterwards") was not read at all, so the same parameters were sent again for about
     five minutes. It now ends the attempt with the vendor's text and is a passing fault, as
     Soniox's `invalid_request` is.
  3. Soniox's "Invalid or expired temporary API key. Create a new temporary API key and retry."
     ended captions. Only a managed session holds a temporary key, and its loop makes a new one
     before every reconnect, which is what Soniox asks, so this one refusal is retried.
  4. Speechmatics `job_error` is one of the errors its reference asks a client to retry "at least
     5-10 seconds" later; it now waits the capacity time.
  5. The catch-all types (ElevenLabs `error`, Speechmatics `unknown_error`) name nothing, so
     their words decide again.
  6. The WebSocket library's own "Space limit exceeded" (a frame over the size cap) is no longer
     read as a full account.
  7. An ElevenLabs frame whose `error` is not text falls back to `message`.
  8. A test now pins each status number to its place, and the overstated sentence about the loop
     tests above is corrected.
  From its notes: a managed user now sees vendor texts written for the account owner, such as
  "Please either add funds manually or enable autopay", where before they saw "reconnect
  exhausted". That is more honest about why captions stopped, but the words are the vendor's.
  ElevenLabs' `quota_exceeded` was left a full account here; the second review showed its
  JavaScript SDK reference says otherwise (next note).
- 2026-10-14, the second independent review (a fresh reader, read only): request changes,
  nothing blocking. All of the first review's answers were checked, and its nine tests are in as
  written. Each new finding and what was done; the reviewer's three tests are in as written:
  1. ElevenLabs' JavaScript SDK reference (read 2026-10-13) names each realtime error:
     `quota_exceeded` is "Usage quota exceeded." That is a spent account, as Speechmatics'
     `timelimit_exceeded` is, so it ends the stream now instead of retrying for six and a half
     minutes.
  2. The same table gives `queue_overflow` as "Processing queue full.", next to
     `resource_exhausted`, "Server resources at capacity.": both now wait the capacity time.
  3. A catch-all type (ElevenLabs `error`, Speechmatics `unknown_error`) is read by its words
     only between a full account and a passing fault: a word alone no longer ends captions.
  4. Speechmatics refusing a managed token after the connection opens (for example once its
     60 second start window lapsed) now ends captions, where `main` retried it with a new token.
     Kept, as a recorded trade-off: telling that from a refused own key would need the loop's
     renewal mode in the decision, and the case needs a token to lapse between its minting and
     the vendor's answer, which the reviewer and I both judge rare. A refusal at the opening
     request (HTTP 401) ended captions on `main` too.
  5. Wording: acceptance criterion 1 names the two deliberate exceptions; the refusal test's
     description says which refusals it leaves out and why; the capacity class and the three
     loops' log lines now say "the vendor asked us to wait" instead of "at concurrency limit".
- 2026-10-14, the third independent review (a fresh reader, read only): approve with nits. All
  answers to the first two reviews were checked, and their tests are in as written. Done with its
  four nits; its two tests are in as written:
  1. A Soniox frame without a type is named by its status, and the two Soniox sentences read
     apart from their type (an expired temporary key, retried; a key in a shape Soniox cannot
     take, refused) now read the same under the status (401, 400) as under the type.
  2. Not covered, recorded here: Speechmatics asks for at least 5 to 10 seconds before a retry
     after 4005 `quota_exceeded`, 4013 `job_error` and 1011 `internal_error`. The first two come
     as error messages and now wait the capacity time; 1011 comes only as a WebSocket close code,
     which no client reads, so a session Speechmatics closes with it is retried at the ordinary
     pace, as on `main`.
  3. A test now pins that Speechmatics' catch-all `unknown_error` cannot end captions on a word,
     and two comments say exactly what the rules do.
  4. This note: the final checks on the branch head.
- 2026-10-14, verification at the head of the branch: 353 tests of the live transcription code
  pass (`cargo test --bin lumen -- transcription::`); 25 undo checks over the change and the
  three reviews' answers each fail at least one test (11, then 8, 3 and 3); clippy as CI runs it
  (`cargo clippy --workspace --all-targets`) has no warning in the changed files; rustfmt, the
  privacy scan and the ticket checks are clean. Three independent reviews: request changes,
  request changes, approve with nits; every finding is answered above.
- 2026-10-14 (evening): Done. Pull request #550 merged as commit a1dc6ea5 on the owner's written
  authorization of 2026-10-14 ("Verify , observe and merge as needed.", given for #546, #547,
  #549 and #550). Hosted CI could not run (account billing), so the merge went through the
  recorded local verification of `.rules/blocked-verification.mdc`: after #546, #547 and #549
  had merged, the branch was rebased onto `main`; `transcription/soniox.rs`, which #549 also
  changed, merged without a conflict, and `pnpm ci:parity` gave `local-parity-pass` on the two
  together at the commit that merged ("2347 tests run: 2347 passed" in Rust). The six acceptance
  criteria are met as the notes above record. The hosted run is owed on the merge commit and is
  listed in LUM-0243 (#305).
