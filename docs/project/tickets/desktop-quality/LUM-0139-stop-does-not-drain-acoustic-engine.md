# LUM-0139 — Stop does not drain the local acoustic engine, so late speech loses its speaker

**Status:** Retracted (invalid premise)  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-26  
**Updated:** 2026-07-26  
**Issue:** #180
**Related:** LUM-0103, LUM-0130, LUM-0133, LUM-0137

## Problem

Stop waits for the **vendor** to finalize — Speechmatics `EndOfTranscript`,
Soniox `<fin>` — but nothing waits for the **local acoustic speaker engine** to
finish embedding the audio it has already been handed. Its timeline therefore
trails the transcript, and any attribution lookup for speech newer than the last
embedded window misses permanently once the session ends.

New instrumentation makes the lag directly visible mid-meeting:

```
[speaker-timeline] miss query=8580..8640 timeline_len=4 extent=Some((607, 7439))
```

A lookup at 8.58 s against a timeline that only extends to 7.44 s — the window
for that speech had not been produced yet.

The consequence is measurable and severe at the end of a meeting, where the
engine has no further audio to ride and simply never catches up before Stop:

| Post-audio drain before Stop | Last-decile rows with no speaker |
| ---: | ---: |
| 129 s | 91% |
| 147 s | 95% |
| 155 s | 63% |
| 282 s | 28% |
| 299 s | 7% |
| 314 s | 9% |

Six runs, three vendors, two meetings. The separation is clean and monotonic in
drain time. A real user presses Stop seconds after a meeting ends — far inside
the bad regime — so the closing minutes, where decisions, owners and next steps
are agreed, are exactly where speaker attribution is most likely to be missing.

## Goals

- Stop should not discard acoustic work already owed on captured audio.
- Late speech should keep its speaker without the user waiting minutes.

## Non-goals

- Making the embedder faster.
- Blocking Stop indefinitely; any drain must be bounded and cancellable.

## User stories

- As a user who stops recording when the meeting ends, I want the last few
  minutes attributed to the right people, because that is where the commitments
  are.

## Scope

### In scope

- A bounded stop-time drain barrier for the local acoustic engine, alongside the
  existing vendor finalization barrier.
- Re-running attribution for rows whose lookup missed, once late windows land —
  the stop-time repair path already exists for provider/local correlation.

### Out of scope

- Changing embedding cadence or model.

## Acceptance criteria

- [ ] Stopping promptly after audio ends yields a last-decile unattributed rate
      comparable to the mid-meeting rate, not 60–95%.
- [ ] The drain is bounded and cannot hang Stop.
- [ ] No regression in durable speaker count or false-merge safety.

## Verification

- [ ] Replay the registered AMI fixtures stopping ~15 s after audio ends, and
      compare last-decile attribution against the long-drain runs above.
- [ ] `LUMEN_DEBUG_SPEAKER_TIMELINE=1` log shows the timeline extent reaching the
      end of captured audio before persistence completes.

## Risks / edge cases

- An unbounded drain would make Stop feel broken; bound it and surface
  "finishing up" rather than freezing.
- The tail rows may already be persisted when late windows arrive, so this likely
  needs the existing stop-time repair path rather than blocking persistence.

## Notes / updates

- 2026-07-26 — Found via new opt-in instrumentation
  (`LUMEN_DEBUG_SPEAKER_TIMELINE=1`) added to `record_local_speaker_segment` and
  `local_speaker_at`. Both the LUM-0133 investigation and the LUM-0103
  tail-collapse work had independently asked for exactly this logging.
- 2026-07-26 — **This supersedes the "content-dependent tail collapse" reading
  recorded earlier under LUM-0103.** That analysis concluded the collapse was
  meeting-specific because ES2002a collapsed and ES2004a did not. The real
  variable was the replay's post-audio drain time (~2.5 min vs ~5 min), not the
  content. The earlier note ruled out silence and segment-shortening correctly,
  but attributed the residual to content; it was measurement method.

## RETRACTED (2026-07-26) — the premise is refuted

**This ticket is invalid. Do not implement it.** The drain-time hypothesis was
tested directly and failed.

A controlled replay held the meeting and vendor fixed (AMI `ES2004a`, Soniox) and
varied only the post-audio drain before Stop:

| Drain | Unattributed by decile | Last decile |
| ---: | --- | ---: |
| 281.5 s (baseline) | 14 4 45 42 19 42 5 24 16 | 28% |
| **46.5 s** | 17 3 41 45 16 41 12 23 8 | **32%** |

No collapse. And the new instrumentation shows the engine was not behind at all:
at Stop the local timeline extent was `(0, 1048000)` against 1,049,400 ms of
audio — caught up to within **1.4 seconds**.

**The original correlation was a confound.** In the six earlier runs, drain time
and meeting identity were perfectly collinear: every ES2002a run happened to use
a ~2.5-minute drain and every ES2004a run a ~5-minute drain. Drain time therefore
appeared to explain the tail collapse when the meeting did. I never varied drain
within a single meeting until this test, which is exactly the check that would
have caught it earlier.

Consequence: the "SUPERSEDED" note added to LUM-0103 was itself wrong. The
tail collapse **is** meeting-specific — the original reading stands — and its
cause remains unknown.

What survives and is genuinely useful: the instrumentation works, and it rules
out a whole class of explanation. The acoustic engine keeps pace with captured
audio and finishes within ~1.4 s of the end, so neither embedder lag nor a
missing stop-time drain can explain ES2002a's 63–95% tail loss.
