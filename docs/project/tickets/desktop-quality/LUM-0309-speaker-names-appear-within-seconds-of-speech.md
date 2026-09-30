# LUM-0309 — A speaker's name appears within a few seconds of their words

**Status:** In Progress
**Issue:** #468
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0191, LUM-0287, LUM-0299, LUM-0305

## Problem

The owner reported on 2026-09-29, after a real meeting, that speaker identification is slow. A line
only gets its speaker once the transcription service has finished ("finalised") the line; until
then the words show with no name. Only then does the live speaker engine judge the line, and that
takes about 1–1.6 s more. So how long a name takes is mostly how long the service takes to finish a
line.

What is measured so far, and what is not:

- **ElevenLabs** finishes a line only when its own pause detector fires
  (`commit_strategy=vad`, the same in managed and own-key sessions). On the committed replay
  capture a line arrived a median 13.8 s after its words ended (p90 30 s), and the LUM-0191 probe
  saw its first finished line after 14–21 s of speech.
- **Soniox** without endpoint detection (own-key sessions, and the committed replay capture) sends
  a line a median 5.5 s after its words end; the LUM-0191 probe measured the first finished line at
  6.4 s. **Managed sessions are different**: they turn endpoint detection on (latency level 2,
  sensitivity 0.3, at most 1.5 s), and the one managed sample available — a native run on
  2026-09-30 — logged a line finished 2.2 s after its audio. So managed Soniox may already be close
  to the goal; it has not been measured properly.
- **Speechmatics** sends a line a median 0.9 s after its words end on the replay capture.
- The engine's own step: the first name appears a median 1.0–1.6 s (p90 2.0–2.4 s) after a line
  arrives, on the AMI replay for all three services.

During the 2026-09-30 decision, the owner was told "about 5.5 s on Soniox". That figure is the
own-key and replay-capture configuration, not what managed sessions get. This ticket corrects it
by measuring first.

## Goals

- For each service, in the configuration users actually run, the time from the end of a spoken
  line to that line's speaker name on screen is measured.
- Where the service's finishing time dominates, it is brought down so a name appears about 2–3 s
  after the words, without losing transcript accuracy or speaker accuracy, and without extra cost.

## Scope

### In scope

- **Measurement**, per service, managed configuration: end of speech → finished line → speaker
  name, on registered public fixtures with natural pauses (the `paused-meeting-late-entry`
  transformation and the LibriSpeech five-voice meeting), plus transcript accuracy (WER/CER) and
  speaker accuracy from the same runs.
- **Levers**, each measured before it is built:
  - ElevenLabs: finish a line at a pause the desktop hears itself (a manual commit) instead of
    waiting for the service's detector;
  - Soniox: the endpoint settings managed sessions already send, or a manual finalize at a heard
    pause, for any configuration still slow after measurement;
  - the engine's own step, if the services become fast enough for it to matter.
- The live-desktop runbook, if what a person sees changes.

### Out of scope

- A name on the still-changing caption before the service finishes the line. The desktop
  deliberately shows none there (`partial_speaker_at`): an instant guess on the moving caption
  would flash one name there and another on the finished line.
- Changing which service a plan uses, or adding a service.
- Speaker accuracy work (LUM-0103, LUM-0292, LUM-0305).

## Plan

1. Measure the managed configurations (paid calls kept short; registered fixtures only):
   the live vendor harness with the managed Soniox endpoint policy, ElevenLabs as shipped, and
   Speechmatics as shipped; per line: speech end, finished-line arrival, first name.
2. If ElevenLabs stays slow: measure a desktop-heard pause triggering a manual commit — latency,
   WER, speaker accuracy, cost.
3. If managed Soniox is still slow on paused speech: measure a manual finalize at a heard pause the
   same way.
4. Build only what the measurement supports, with tests at the narrowest layer, and check it in
   the native lane.

## Acceptance criteria

1. A measured table, per service, of end-of-speech → name (median and p90) in the configuration
   users run, before and after any change.
2. With the change: median end-of-speech → name at most 3 s for each service it touches, on the
   paused fixtures.
3. Word error rate no more than 1 point worse (absolute) on the same fixtures, and the speaker
   replay legs no worse.
4. No new cost per meeting minute, or the cost stated and accepted by the owner.

## Verification

Direct and harness probes with test credentials (short, paid); the offline live replay for
speaker accuracy; focused Rust tests for any protocol change; the native driven lane; an
independent review.

## Notes

2026-09-30 — Opened after the owner chose "Faster speaker names" as the next focus. Capabilities:
the session catalog lists no skills; agent types available are general-purpose, Explore, Plan and
specialised helpers. Selected: none for the measurement, which this session runs in place;
an independent reviewer (a separate agent) before any merge.

2026-09-30 — Measured with real services, test keys and public audio (the live vendor harness:
the AMI meeting slice, and four LibriSpeech readers read back to back for continuous speech; short
paid runs; one to two runs per setting; the replay of each capture for speaker accuracy; word errors
against the AMI manual transcript). "Words to name" is the time from the end of a line's words to
its speaker name.

| Setting | Words to name, median / p90 | Speaker accuracy | Word errors |
| --- | --- | --- | --- |
| Soniox, endpoint detection off (own-key sessions) | 7.1 s / 8.3–8.5 s | 78–82% | 18.2% |
| Soniox, managed endpointing (level 2, 0.3, 1.5 s) | 2.7 s / 6.9–7.0 s | 86% | 20.7% |
| Soniox, the fastest documented settings | 2.7 s / 5.5 s | 84% | 25.7% |
| ElevenLabs, 1.5 s pause (the old default) | 16 s / 31 s | 84% | 19.8% |
| ElevenLabs, 0.8 s pause | 8.0–8.8 s / 25 s | 84% | 16.7% |
| ElevenLabs, 0.5 s pause | 7.1–7.3 s / 26 s | 81% (one extra group) | 18.9% |

- **Built: ElevenLabs finishes a line after 0.8 s of silence** instead of 1.5 s, in the desktop's
  own-key URL and the API's managed URL. It halves the median wait with the same speaker accuracy
  and no more word errors. It does not meet criterion 2 for ElevenLabs: a line in ten still waits
  about 25 s, because some stretches hold no 0.8 s pause.
- **Not built, measured and rejected:**
  - Soniox's fastest settings: no faster than managed, and more word errors.
  - Soniox's `max_non_final_tokens_duration_ms` (listed in its API reference, undocumented):
    no effect at 1.0 or 1.5 s.
  - Asking Soniox to finish words at a pause the desktop hears (at most every 2 s): lines finish
    within 0.8 s during continuous speech, and first word to name drops from 8.6 s to 6.5–7.0 s,
    but on the real meeting speaker accuracy falls from 86% to 80% (0.3 s pause) or 71% (0.2 s).
- **Managed Soniox**, what managed plans run today, is already fast on conversation. Two things
  still make a name slow or missing, both in the speaker engine rather than the service:
  - a continuous speaker's words are held until they pause, so a monologue's first words wait
    about 8.6 s for their name; the first short line of a *new* voice then waits 4.7–5.3 s more,
    because a new speaker needs 2 s of voice before it can be created;
  - other people's backchannels ("Yeah.", "Mm-hm.", "Right.") arrive as their own lines stamped
    60 ms long — 27–34 of 63–73 lines on the meeting slice — and 21 were never named: that is
    LUM-0305's ground, and likely much of "a lot of unknown speakers".
- The first finished lines of every Soniox session arrived about 8.5 s in, in every setting.

Evidence (run directory): bench/names-sooner-a, -b, -c, -d and -continuous, with their summaries.
