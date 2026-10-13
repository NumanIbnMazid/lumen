# LUM-0335: No audio is dropped when the vendor ends its session after an hour

**Status:** Done
**Issue:** #538
**Landed:** commit 987f4905 (PR #542)
**Created:** 2026-10-13
**Updated:** 2026-10-13
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0257, LUM-0333 (#535), LUM-0336, LUM-0337, LUM-0338

## Problem

A meeting transcribed through Soniox with a managed key has about four seconds of its audio
dropped at every hour mark, never sent for transcription, and the live captions stop for about
14 seconds there.

The API gives the app a temporary Soniox key whose session may last 60 minutes
(`max_session_duration_seconds` in `apps/api/src/providers/live-provisioning.ts`). When the
hour is up, Soniox closes the stream with this error:

```text
temp_api_key_session_expired: Temporary API key session duration limit exceeded. Create a new temporary API key to start a new session.
```

Nothing is wrong at that point. The app only has to ask for a new key and connect again, which
it already does after any dropped connection. But the error text contains the words "limit
exceeded", and the app reads those words as "the account has too many sessions open" (the
capacity refusal of LUM-0257). A capacity refusal waits at least 10 seconds before trying
again, on purpose, so that a full account is not hammered. The app logs
`[soniox] at concurrency limit; backing off` and waits.

While it waits, the meeting goes on. Audio that cannot be sent is held in a small buffer, and
when the buffer is full the oldest audio is dropped so that captions stay close to live. What
was dropped is never transcribed.

Measured on three driven two-hour runs of a public meeting (ES2004 a to d, 132 minutes), from
the app's own clock lines in its log and from the saved lines:

- the vendor ended the session twice in each run, 60 minutes after each session began;
- each time about 14 seconds passed before captions moved again;
- each time the stream lost between 3.8 and 4.2 seconds of audio: the app's clock ran 6.3 s
  ahead of the played file in the first hour, 2.5 s in the second and 1.7 s behind after it;
- the saved recording keeps all the audio, so every transcript line after the first hour is
  timed about four seconds earlier than the place it has in the recording, and about eight
  seconds after the second.

So a one-hour meeting is fine, and every longer meeting has a hole of a few seconds and a
frozen caption at each hour.

There is a second effect. A meeting whose audio was dropped is saved as "incomplete", and an
incomplete meeting gets a caution added to the prompt its recap is written from ("this
transcript is known to be incomplete"). So every managed Soniox meeting over an hour was
recapped under that caution.

## Goals

- When the vendor ends a session because it reached its allowed length, the app reconnects as
  it does after a dropped connection: a new key, the short first wait, and no audio dropped
  unsent.
- A real capacity refusal still waits as LUM-0257 decided.

This ticket does not bring back every word at the hour mark. The vendor first sends words as
provisional and confirms them a few seconds later, and the app saves confirmed words only.
The words still provisional when the session ends are lost with it. That is a different loss
with a different remedy, measured below and carried by LUM-0336.

## Scope

In scope:

- `apps/desktop/src-tauri/src/transcription/live_common.rs`: `classify_live_error` knows the
  vendor's end of an allowed session and does not call it a capacity refusal or a bad key.
- `apps/desktop/src-tauri/src/transcription/soniox.rs`: the reconnect loop logs this case as
  what it is, not as a concurrency limit.
- The other live vendors' loops (`speechmatics.rs`, `elevenlabs.rs`) use the same classifier.
  Check what each sends when a session reaches its allowed length, from the frames their loops
  already name, and make sure this change does not turn a real capacity refusal of theirs
  into a quick retry.
- Tests at the classifier and at the Soniox reconnect loop.
- The runbook `docs/guides/11-LIVE-DESKTOP-TESTING.md` if a driven check is added.

Out of scope:

- The words the vendor had not confirmed when it ended the session (LUM-0336). After this
  change they are what is still missing at the hour mark: 16 words over 7.7 seconds in the
  driven run below.
- Connecting a second session a little before the hour so that there is no pause at all. It
  is one of the remedies LUM-0336 weighs.
- Changing the 60 minute limit on the API side.
- The offset between transcript times and the recording after a real outage that drops audio.
  That is how the "stay close to live" buffer is meant to work (decision 0001).

## Acceptance criteria

1. The Soniox error above is classified as an ended session, whether it arrives with its type,
   with the vendor's other type for it (`permission_denied`), or with only its status number
   (403). The first wait after it is the ordinary first step (500 ms), not the capacity wait
   (10 s or more).
2. A real capacity refusal is still classified as capacity and still waits at least 10 s:
   HTTP 429, `limit_exceeded`, `quota_exceeded`, close code 4005, "too many requests" and a
   concurrency message all keep their class. A refused or expired key is not read as an ended
   session.
3. A test that fails on today's code shows the reconnect after this error does not wait the
   capacity time.
4. A driven run through the app in which the vendor ends the session shows no audio dropped:
   the app's own record of the stream says so (complete, nothing dropped), its clock keeps the
   same distance from the played file before and after the session ends, and the log has no
   `at concurrency limit` line for it. The run may shorten the allowed session on a test API
   so that it does not need an hour. The same run counts the reference's words around the end
   that no saved line covers, so that what is still missing is on record.
5. Rust gates pass: `cargo fmt --check`, both clippy forms, the desktop test suite.

## Verification

- Unit tests in `live_common.rs` for criteria 1 and 2 and a reconnect test in `soniox.rs` for
  criterion 3.
- A driven run with a public fixture for criterion 4, read with the app's saved record of the
  stream, its own clock lines (`capture N ms / sent N ms` against the time since the file
  began to play) and the reference's word times.
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-13: Done. Pull request #542 merged as commit 987f4905 on the owner's written authorization of 2026-10-13 ("Merge everything to main.", given for #537, #542 and #543).
  Hosted CI could not run (account billing), so the merge went through the recorded local
  verification of `.rules/blocked-verification.mdc`: after #537 had merged, the branch took
  `main` in and `pnpm ci:parity` gave `local-parity-pass` at the commit that merged (2289 Rust
  tests passed). All five acceptance criteria are met. The hosted run is owed on the merge
  commit and is listed in LUM-0243 (#305). The words the vendor had not confirmed when it ended
  the session are still lost: LUM-0336.

- 2026-10-13: Blocked on the owner. The change is pull request #542. Hosted CI cannot run on
  it (account billing: every job stops in seconds with no step run), so the merge needs a
  written authorization that names that pull request. The same checks are run locally at its
  commit (`pnpm ci:parity`) and recorded in the pull request. All five acceptance criteria are
  met; nothing else is waiting.
- 2026-10-13: No longer blocked. Asked about pull requests #537 and #542 by number, the
  owner answered in writing: "Merge everything to main." The branch takes in `main` as it
  is after #537 (commit 2c587ee6; the only overlap was the status board) and the local run
  of the CI gates is repeated at the new head before the merge, because the evidence has to
  be for the commit that merges.
- 2026-10-13: found while working on LUM-0333. Scores of long driven runs did not add up, and
  the cause was that the app's line times and the played file's times are not one clock. Part
  of the difference is a test artefact (the app streams while the file loads). The steps of
  about four seconds at each hour are this fault, and they are the app's own behaviour: a real
  meeting meets the same vendor error at the same moment.
- 2026-10-13, capabilities selected: the plain-writing skill for the ticket, issue and pull
  request text; no helper for the implementation, which is one classifier and its tests; an
  independent reviewer in a fresh context before the pull request, as the workflow requires.
- 2026-10-13: work started on branch
  `fix/lum-0335-a-meeting-loses-no-speech-when-the-vendor-ends-its-session`.
- 2026-10-13, built. `classify_live_error` has a class of its own for a session the vendor
  ended at its allowed length (`LiveErrorClass::SessionEnded`). It is read first, by the
  vendors' own names for the event and nothing looser: Soniox's error type
  (`temp_api_key_session_expired`), Soniox's sentence ("session duration limit exceeded") and
  the name ElevenLabs gives the same event (`session_time_limit_exceeded`, which
  `elevenlabs.rs` already lists among the frames that end a stream, and which also holds
  "limit_exceeded"). `backoff_for_class` gives the class the ordinary wait. The Soniox and
  ElevenLabs loops log it as an ended session. Speechmatics has no such frame in its loop, and
  nothing of its capacity refusals (`quota_exceeded`, close code 4005, a concurrency message)
  matches the new check.
- 2026-10-13, tests. Three in `live_common.rs`: the vendors' words are an ended session (the
  whole message, the type alone, the other type Soniox documents, the status number alone, the
  ElevenLabs name); the wait after one is the ordinary 500 ms; a refused or expired key is not
  an ended session. One in `soniox.rs` runs the real reconnect loop against a local vendor
  that ends the first session with Soniox's own frame, and fails unless the second session
  opens inside half the capacity wait. On today's code that test takes 10.3 seconds and
  fails; with the change the whole group runs in 0.8 seconds.
- 2026-10-13, independent review (a separate reviewer with no part in writing the change):
  approve with nits. It found no regression, traced the wait after an ended session to 500 ms
  on both paths of the loop, checked the three new phrases against the three vendors' public
  references (no documented capacity or bad-key message holds one), and ran the loopback test
  198 times, some under heavy load, without a failure (501 to 504 ms against a bar of 5,000).
  What it asked for, and what was done:
  - Soniox documents this event with status 403, and the classifier reads "403" anywhere in
    the text as a bad key, which is never retried. The app puts the number in the text only
    when the type is missing, so today nothing goes wrong; but had the vendor dropped the
    type, captions would have ended for good at the hour mark, and the test's made-up frame
    (it said 408) could not notice. The ended session is now read before the bad-key check,
    by the vendors' exact names only, the test's frame says 403, and a unit case pins the
    number-only form. A second case holds messages about a refused or expired key that must
    not be read as an ended session.
  - "Loses no speech" claimed more than the change does. The title, the goal and criterion 4
    now say what is shown (no audio dropped unsent), the driven run counts the words still
    missing, and LUM-0336 carries them.
  - A note here said the "incomplete" mark stays set after the change. It does not: a clean
    Stop clears it when no audio was dropped, so a long meeting is now saved as complete and
    its recap loses the caution. The note is gone and the problem statement says so.
  - Smaller things: the wait is named for every class instead of falling to a default; one
    assertion that added nothing is gone; the story is told once, at the classifier; "at
    once" became "without the capacity wait", because the ordinary 500 ms step stays.
  - Seen beside the change and not caused by it, now tickets of their own: words the vendor
    had not confirmed are lost at a session end (LUM-0336); Soniox will refuse a key sent
    only in the first frame from 15 January 2027 (LUM-0337); the bad-key and capacity words
    do not match what the vendors send, a number in an identifier can be read as a status,
    and the loops never forget a capacity refusal (LUM-0338).
- 2026-10-13, undo checks on the reviewed code, six of six caught: the new class never
  returned (today's behaviour; three tests fail), the check moved back behind the bad-key
  check, the class given the capacity wait, and each of the three phrases dropped in turn.
- 2026-10-13, gates at commit 051558f5 (the reviewed code): `cargo fmt --check` clean; `cargo
  clippy --workspace --all-targets` exit 0 with the 26 warnings `main` has, none in a changed
  file; `cargo clippy -- -D warnings` exit 0; `cargo nextest run --bin lumen`: "2214 tests run:
  2214 passed, 77 skipped". Criteria 1, 2, 3 and 5 are met.
- 2026-10-13, the driven run for criterion 4 (driven native lane, background variant; builds
  run from source; managed Soniox; the registered public ES2004b meeting, stopped after 450
  seconds because only the session end matters here; a fresh data folder per run; a test API
  whose session limit was shortened to 300 seconds in a scratch copy that was never
  committed):

  | | App from `main` (commit aa97f277) | This branch (commit 051558f5) |
  | --- | --- | --- |
  | The vendor ended the session | 303 s in | 303 s in |
  | The app's log | `at concurrency limit; backing off` | `the vendor ended the session at its allowed length; reconnecting with a new key` |
  | The app's saved record of the stream | incomplete; 3.4 s of audio dropped; signals `soniox:temp_api_key_session_expired` and `soniox_uplink_hard_limit` | complete; nothing dropped; one signal, `soniox:temp_api_key_session_expired` |
  | Most audio held back at once | 10.0 s (the limit) | 7.2 s |
  | The app's clock ahead of the played file, before and after | 3.8 s and 0.0 s | 3.8 s and 3.5 s |
  | First confirmed words after the end | 19 s later | 10 s later |
  | Longest run of the reference's words with no saved line | 28 words, 10.9 s | 17 words, 7.9 s |

  A run of the first form of the change (commit f0f831fb) read the same: complete, nothing
  dropped, 7.2 s held back, 3.96 s and 3.60 s, 9 s, 16 words over 7.7 s. So no audio is
  dropped, the meeting is saved as complete, and the captions resume in about half the time.
  Criterion 4 is met.

  Three things the run also shows:
  - The words still missing are the ones the vendor had not confirmed when it ended the
    session: the run with no saved line starts 6 to 7 seconds before the end. That is
    LUM-0336.
  - The pause is not short. Nothing was sent for about 7 seconds (the wait is half a second;
    the rest is getting a new key and connecting), and the audio buffer holds 10. A slow
    network at that moment could still drop audio. Ending the session before the vendor does,
    which LUM-0336 weighs, would remove that too.
  - In both runs of the change the clock fits about 0.35 seconds less after the end than
    before it. The two ranges overlap, the log's own lines say 0.1 to 0.2, and the app counted
    no dropped audio, so this measurement cannot say whether it is real. It is noted in
    LUM-0336, which will look at the same moment again.
- A first try of the driven run was thrown away: that build had been made without the key that
  verifies the test account's plan, so captions were blocked from the start
  (`live captions blocked: subscription_inactive`) and the run proved nothing.
