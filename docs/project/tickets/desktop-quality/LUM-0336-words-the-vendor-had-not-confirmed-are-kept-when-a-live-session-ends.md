# LUM-0336: Words the vendor had not confirmed are kept when a live session ends

**Status:** In Review
**Landed:** 5baee69ec610b4bc998f76fb1c5d6c13d8b740bd
**Issue:** #539
**Created:** 2026-10-13
**Updated:** 2026-10-23
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0335, LUM-0342

## Problem

When a live speech session ends in the middle of a meeting, the last few seconds of speech
before the end never reach the transcript. With a managed Soniox key this happens at every
hour mark, because the vendor ends each session after 60 minutes (LUM-0335). It also happens
at any other reconnect: a network drop, a vendor fault.

The reason is how a live transcript is built. The vendor first sends words as provisional, and
confirms them a few seconds later. The app saves only confirmed words. When the session ends,
the words that were still provisional are thrown away with it, and the next session starts
from the audio that had not been sent yet. The audio in between was sent, heard and never
written down.

LUM-0335 removed the other loss at the same moment (audio dropped unsent while the app waited
to reconnect). What is left was measured in its driven runs, on a public meeting with the
vendor's session limit shortened to five minutes:

- The app built from `main`: the vendor ended the session 303 seconds in. Around that moment
  a run of 28 of the reference's words, 10.9 seconds long, has no saved line over it. That is
  the audio dropped while the app waited (3.4 seconds by the app's own count) together with
  the words not yet confirmed before it.
- The app with LUM-0335, two runs: the session ended 303 to 304 seconds in, no audio was
  dropped, and a run of 16 words over 7.7 seconds (17 words over 7.9 seconds in the second
  run) still has no saved line. It starts 6 to 7 seconds before the end. In the ten seconds
  before the end the saved lines cover 10 of the reference's 26 words (14 of 27); in the
  twenty seconds before that they cover 56 of 57 (52 of 57).

In these runs the vendor confirmed half of the words within 1.8 seconds of hearing them and
nine in ten within 5.5 to 6.8 seconds. That delay is the size of the hole.

## Goals

- A meeting loses no words when a live session ends and the next one begins, at the hour mark
  and at any other reconnect the app survives.

## Scope

In scope, to be chosen by measurement:

- For the session limit, which the app can see coming: end the session properly a little
  before the vendor does. The app already knows how to ask the vendor to confirm everything it
  has heard (it does so at Stop); doing that first and then opening the next session leaves
  nothing provisional behind. The app needs to know the limit: the API sets it
  (`SONIOX_SESSION_MAX_SECONDS` in `apps/api/src/providers/live-provisioning.ts`) and would
  have to pass it along with the key.
- For an end the app cannot see coming: send the next session the audio from the last
  confirmed word onward, taken from the audio the app still holds (it keeps the last two
  minutes for speaker voices), with the times of the new session's words placed accordingly;
  or save the provisional words as they stood. Each has a cost to weigh: the first needs care
  not to write words twice, the second keeps words the vendor might have corrected.
- Tests with a local vendor that ends a session with provisional words outstanding.
- A driven run through the app that shows the words around the end are all there.

Out of scope:

- The audio dropped unsent while waiting (LUM-0335).
- Vendors other than Soniox, unless the chosen change is in code they share.

## Plan

1. `apps/desktop/src-tauri/src/transcription/soniox.rs`, `receive_loop`: keep the provisional
   tokens of the last message that carried tokens (Soniox re-sends its whole provisional window
   in every message). At every end that is not Stop's `<fin>` (the vendor's error frame, which
   is how the session limit arrives; a close frame; the socket ending; a receive error; Stop's
   drain running out), put those tokens through the same path as final ones before the last
   `flush_segment`, so the last words heard are saved as they stood.
2. The same file, `stream_once`: when the send side ends first, let the receiver flush and end
   within a short bound instead of aborting it, so confirmed words not yet flushed are never
   dropped either.
3. Tests with a local vendor (the `uplink_replay` mock vendor in `soniox.rs`, and
   `reconnect_injector.rs` with a provisional-token frame): the provisional words are saved
   once, on the old session's clock, before the next session's first line; the same for a
   close frame, a socket end and a send side that fails first.
4. A driven run as in LUM-0335 (a test API with the session limit shortened to five minutes, a
   registered public meeting, the reference's word times), before and after: the words covered
   in the ten seconds before the end, and no line repeating the one before it.
5. Left for measurement, not built first: ending the session properly a little before the
   vendor's limit (needs the limit from the API and the Stop-only finalize untangled), and
   sending the next session the audio the old one had not processed.

## Acceptance criteria

1. In a driven run where the vendor's session limit is reached, the saved lines cover the
   reference's words around the end as well as they cover the rest of the meeting, and the
   run is compared with the same run before the change.
2. Nothing is written twice: no saved line repeats words of the line before it across the
   session change.
3. A reconnect after a dropped connection is measured the same way, and the result recorded,
   whether or not it is changed here.
4. Tests pin the behaviour, Rust gates pass, and an independent review approves.

## Verification

- Loop tests with a local vendor; a driven run with the session limit shortened on a test API
  (as LUM-0335 did), read with the reference's word times.
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-13: opened from LUM-0335. Its independent review pointed out that fixing the dropped
  audio would not bring back words the vendor had not confirmed; the driven runs then measured
  it. Nothing has been changed yet.
- 2026-10-13, two more things from the same runs to look at here. With LUM-0335 nothing was
  sent for about 7 seconds at the session end (half a second of waiting, the rest getting a new
  key and connecting), against a buffer of 10, so a slow network there could still drop audio.
  And in both runs the app's clock fitted about 0.35 seconds less ahead of the played file
  after the end than before it; the ranges overlap and the app counted no dropped audio, so
  that measurement could not say whether the times of the new session's words are a little
  off.
- 2026-10-14: started, after LUM-0337 (#549) and LUM-0338 (#550) merged, which change the same
  file. The plan above is the smallest change that covers every end the app does not choose:
  save the words still provisional when a session ends, as they stood, and never drop the
  confirmed ones when the send side ends first. Nothing is written twice by it: the next session
  starts from audio that was never sent. The cost is that those words are the vendor's guess
  before it confirmed them; in LUM-0335's runs half the words were confirmed within 1.8 s, so
  most of what is kept is the last second or two of guessing. Capabilities: the repository's own
  tests and mock vendors, the driven-run lane of the runbook, an independent read-only reviewer
  at review time, and the writing-for-humans skill for owner-facing text; no other skill or
  agent fits this work.
- 2026-10-14 (evening): steps 1 and 2 of the plan are built (commit 186ce29c and
  commit 216ca345). `receive_loop` keeps Soniox's last window of unconfirmed words and, at every
  end but Stop's acknowledged finalize, saves them as they stood through the same path as
  confirmed words (`take_word`, lifted out of the message loop, and `keep_unconfirmed_words`,
  which logs how many). When the send side ends first in the middle of a session, the receive
  side is told to save what it holds and end, with half a second before it is aborted
  (`end_receive_side`); at Stop it is aborted at once as before, so Stop's timing and
  `WORST_CASE_STOP_HOLD_MS` do not change. Tests: seven new, through a scripted vendor and a
  real receive loop (a session the vendor ends at its limit, a closed connection, a revised
  window, a control token, the finalize at Stop, a send side that ends first, and Stop
  unchanged); 365 tests of the live transcription code pass; seven undo checks each make a new
  test fail. One of them caught a fault in the first form: the shared check for control tokens
  knows only `<|...|>` tokens, not Soniox's own `<end>` and `<fin>`, which are now named. Not
  built, as planned: ending the session before the vendor's limit, and sending the next session
  the audio the old one had not processed. Still to do: the driven runs (criterion 1), the
  review, the gate.
- 2026-10-14 (night): the first independent review (a fresh reader, read only) asked for changes, and it
  was right. Its blocking finding: step 2 did not work in the app. The send side owns the only
  sender of the finalize signal, so by the time the send side has ended that sender is gone; the
  receive side read the closed channel as Stop's finalize, armed Stop's drain, and in that wait
  it never listened for the signal to end, so after the half second it was aborted and the words
  were lost as before. The test of step 2 passed only because it kept the finalize sender alive.
  Its six tests, run as written on commit d60ebf89, came out as it said: its two tests of step 2
  (one through the real `stream_once` and send loop against a vendor that stops reading) failed
  with nothing saved, and its four tests of the other ends (a `finished` message, a socket
  dropped without a close, Stop's drain running out, an error frame that also confirms the
  window) passed.
- What changed: a finalize sender gone without a finalize now switches that branch off instead
  of arming Stop's drain. Stop is not affected, since `flush_and_finalize` sends the finalize on
  every path, a wedged one included, before its sender goes. The test of step 2 now drops the
  finalize sender as the app does. All six of the review's tests are in as written and pass;
  eight undo checks each make a test fail, one of them putting the old reading of a gone sender
  back. Smaller points: the grace's comment says a Stop during it waits for it (still inside
  `WORST_CASE_STOP_HOLD_MS`) and that saving can take longer when the event emitter is
  saturated; the log counts tokens, not words; a test comment says which empty message it means.
  Left as they are: the repeated keep-and-flush at each end (a helper was considered; every end
  now has a test), and the receive side's own result, which is still dropped when the send side
  ended first, so a vendor's refusal read in that half second is not what the reconnect loop
  classifies (that frame was never read before this change; it goes to a follow-up). 371 tests
  of the live transcription code pass; clippy is clean in the file.
- Corrections to the notes above: the words are kept at every end the receive side sees itself;
  when it is aborted (after the half second, at Stop's outer bound, at the hard stop) nothing is
  kept. Plan step 3 named tests through the reconnect loop; the review's test through
  `stream_once` with a vendor that stops reading stands in for them.
- 2026-10-14 (night, later): the second independent review (a fresh reader, read only): approve
  with nits, nothing blocking. It found the answer right for every receiver the app makes. Its
  four tests, run as written on commit 253a0399, came out as it said: three pass (a Stop whose
  send side failed first gets no drain and no grace, as on `main`; a close after the send side
  went is recorded as a closed socket, not as Stop's barrier failing; and the hour mark through
  the real reconnect loop, where the words held when the vendor ends the session are saved once,
  after the confirmed ones and before the next session's line), and one fails: a finalize
  already seen by its receiver, with its sender gone, did not arm Stop's drain. The app makes no
  such receiver, but the branch now reads a gone sender by its last value, as its comment says,
  and the test passes. Two comments that said more than the code are corrected: the words are
  kept at every end the receive side sees itself, and nothing is kept when it is aborted (after
  the grace, at Stop's outer bound, at the hard stop, or at a Stop whose send side failed
  first). The socket-end branch keeps the words too, but no test can reach it: the WebSocket
  library reports a close or a reset first. 375 tests of the live transcription code pass; nine
  undo checks each make a test fail.
- Follow-up: LUM-0342 (#553) takes the two points both reviews left out of this change: the
  receive side's own result when the send side failed first (a vendor's refusal read in the
  grace does not decide the reconnect), and the grace for a Stop whose send side failed first.
- 2026-10-14 (night, runs through the app): criteria 1 and 2 measured, and the hole is closed.
  In the 10 seconds before the vendor ended the session the branch saved 28 of the reference's
  28 words, where `main` saved 14 of 35, and nothing was written twice. Two runs through the app
  of the registered public ES2004b (its first 450 s played as the microphone, managed Soniox,
  nobody enrolled), on a test API from a scratch copy of `main` whose Soniox session limit is
  cut to 300 s (never committed), so the vendor ends the session about five minutes in: a
  development build of `main` (commit 015c839a), then one of this branch (commit 36064dff), each
  with a fresh data folder, the Mac idle and nothing else of mine running. Scored on the audio
  file's clock, fitted from each run's lines, a reference word counting as covered when a saved
  line overlaps it with 0.3 s of slack; counts and times only:

  | | `main` | This branch |
  | --- | --- | --- |
  | The vendor ended the session, seconds into the file | 317 | 303 |
  | Tokens not yet confirmed, kept at the end (the app's log) | none kept | 14 |
  | Words covered, 30 to 10 s before the end | 58 of 58 | 57 of 57 |
  | Words covered, the 10 s before the end | 14 of 35 | 28 of 28 |
  | Words covered, the 20 s after the end | 86 of 86 | 72 of 73 |
  | Longest run of words with no saved line, within a minute of the end | 21 words over 5.3 s, from 5.5 s before the end | 1 word over 0.3 s, 0.2 s after the end |
  | Last line before the end, first line after it | ends 5.9 s before, starts 0.4 s after | ends 0.2 s before, starts 1.1 s after |
  | Lines after the end that overlap a line before it in time | 0 | 0 |
  | Words covered over the whole run (to 440 s) | 934 of 968 | 952 of 968 |

  So the words the vendor had not confirmed when it ended the session (here one line of about
  three seconds) are saved on the old session's clock, just before the next session's first
  line, and the one word left without a line lies at the change itself. Criterion 2, nothing
  written twice: no line after the end overlaps one before it in time, in either run. The
  longest run of words a line after the end shares with a line before it is four on the branch
  (two on `main`): a phrase the speaker says again in the next sentence, six seconds later. Two
  things differ between the runs and do not touch these numbers, since each run is scored on its
  own fitted clock around its own end. In the `main` run the first connection to Soniox timed
  out after 10 s and the next one took over; from then on its lines sit 10.7 s earlier against
  the file than the branch run's (the app's clock 6.9 s behind the file, against 3.8 s ahead),
  and the app's own count of captured audio is 10.6 s lower at the same moment: its clock
  started about 11 s after the recording was asked for, against at once in the branch run. Why is
  not known, and it is not looked into here; it is listed for the owner to decide on a ticket.
  And the session ended at a different place in the meeting in each run. My scoring script first read the session end from the wall
  time since the run started, which put it about 7 s late in the `main` run, because there the
  app's clock started well after the file; it now reads the end on the app's own clock, and the
  numbers above come from that version.
- Criterion 3, a reconnect after a dropped connection: not measured through the app. A run
  through the app cannot drop its connection on cue: cutting the network needs administrator
  rights, and the app accepts a live address only if it is Soniox's own, so a local relay that
  drops the connection works only in the tests (`validate_direct_wss_url` lets a test build use
  a loopback address; app builds do not). What this change does at a dropped connection is
  pinned by tests through the real code instead: a connection that closes, one dropped without a
  close, and a send side that stops because the vendor stopped reading (through the real
  `stream_once` and its send loop); in each the words the vendor had not confirmed are saved
  once, after the confirmed ones. A connection that stalls loses more than that, on `main` and
  on this branch alike: the audio written into it before the app notices (what the socket's own
  buffer takes, then a write that waits 3 s) never reaches the vendor. That loss is not changed
  here. Measuring it through the app needs the owner: either a command with administrator rights
  that blocks the vendor's address for a few seconds during a run, or a development-only setting
  that lets the app use a local relay, which loosens a security check.

2026-10-23: PR #554 merged as commit 5baee69e after a fresh independent review and local-parity-pass at commit 73197833 (3121 TypeScript tests, 2364 Rust tests). Hosted CI was retried and remains billing-blocked with zero steps. The current request authorized review and merge. The session-limit native comparison remains the recorded evidence; an actual dropped-connection native measurement remains unverified, so this ticket is In Review. LUM-0342 keeps the forced-abort and sender-error follow-up.

2026-10-23: The strict repository gate found that the added receive-loop signal made the Soniox function exceed Clippy's argument limit. The workflow parity gate uses Clippy without warning denial, so the earlier parity pass did not establish this stricter gate. A behavior-preserving typed group for receive lifecycle signals is being prepared with existing Soniox tests and fresh strict verification; no lint suppression or gate change.

2026-10-23: The receive-signal grouping passed independent review, strict cargo clippy with warnings denied, and the existing Soniox suite (77 passed, one ignored real-vendor latency probe). No receive-loop logic, signal values, waits or lint rules changed. Full integration verification follows in PR #558.

2026-10-23: The behavior-preserving receive-signal cleanup landed in PR #558 as commit 4a92af27. Full strict pnpm verify and clean-worktree CI parity passed at commit d5a535e5; the verified and squash trees match. Session-end preservation remains in review because the actual native network-drop acceptance measurement has not been performed; LUM-0342 remains open for the separate send-side failure case.
