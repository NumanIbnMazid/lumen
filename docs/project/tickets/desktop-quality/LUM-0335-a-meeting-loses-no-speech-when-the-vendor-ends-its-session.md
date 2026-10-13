# LUM-0335: A meeting loses no speech when the vendor ends its session after an hour

**Status:** Todo
**Issue:** #538
**Created:** 2026-10-13
**Updated:** 2026-10-13
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0257, LUM-0333

## Problem

A meeting transcribed through Soniox with a managed key loses about four seconds of speech at
every hour mark, and the live captions stop for about 14 seconds there.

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

## Goals

- When the vendor ends a session because it reached its allowed length, the app reconnects as
  it does after a dropped connection: a new key, the short first wait, no speech lost.
- A real capacity refusal still waits as LUM-0257 decided.

## Scope

In scope:

- `apps/desktop/src-tauri/src/transcription/live_common.rs`: `classify_live_error` knows the
  vendor's end of an allowed session and does not call it a capacity refusal. The order of the
  checks stays: a credential problem is still judged first.
- `apps/desktop/src-tauri/src/transcription/soniox.rs`: the reconnect loop logs this case as
  what it is, not as a concurrency limit.
- The other live vendors' loops (`speechmatics.rs`, `elevenlabs.rs`) use the same classifier.
  Check what each sends when a session reaches its allowed length, from their documentation or
  from saved logs, and make sure this change does not turn a real capacity refusal of theirs
  into a quick retry.
- Tests at the classifier and at the Soniox reconnect loop.
- The runbook `docs/guides/11-LIVE-DESKTOP-TESTING.md` if a driven check is added.

Out of scope:

- Connecting a second session a little before the hour so that there is no pause at all. That
  is a larger change to the stream loop; open a ticket if the short pause still matters.
- Changing the 60 minute limit on the API side.
- The offset between transcript times and the recording after a real outage that drops audio.
  That is how the "stay close to live" buffer is meant to work (decision 0001).

## Acceptance criteria

1. The Soniox error above is classified as an ordinary reconnect. The first wait after it is
   the ordinary first step (500 ms), not the capacity wait (10 s or more).
2. A real capacity refusal is still classified as capacity and still waits at least 10 s:
   HTTP 429, `limit_exceeded`, `quota_exceeded`, close code 4005, "too many requests" and a
   concurrency message all keep their class. A wrong key is still an authentication failure.
3. A test that fails on today's code shows the reconnect after this error does not wait the
   capacity time.
4. A driven run through the app in which the vendor ends the session shows no loss: the app's
   clock keeps the same distance from the played file before and after the session ends, and
   the log has no `at concurrency limit` line for it. The run may shorten the allowed session
   on a test API so that it does not need an hour.
5. Rust gates pass: `cargo fmt --check`, both clippy forms, the desktop test suite.

## Verification

- Unit tests in `live_common.rs` for criteria 1 and 2 and a reconnect test in `soniox.rs` for
  criterion 3.
- A driven run with a public fixture for criterion 4, read with the app's own clock lines
  (`capture N ms / sent N ms` against the time since the file began to play).
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-13: found while working on LUM-0333. Scores of long driven runs did not add up, and
  the cause was that the app's line times and the played file's times are not one clock. Part
  of the difference is a test artefact (the app streams while the file loads). The steps of
  about four seconds at each hour are this fault, and they are the app's own behaviour: a real
  meeting meets the same vendor error at the same moment.
- 2026-10-13, capabilities selected: the plain-writing skill for the ticket, issue and pull
  request text; no helper for the implementation, which is one classifier and its tests; an
  independent reviewer in a fresh context before the pull request, as the workflow requires.
