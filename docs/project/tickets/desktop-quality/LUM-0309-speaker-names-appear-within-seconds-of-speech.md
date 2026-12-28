# LUM-0309 — A speaker's name appears within a few seconds of their words

**Status:** Deferred
**Issue:** #468
**Created:** 2026-09-30
**Updated:** 2026-10-09
**Landed:** commit b48ca186 (PR #470; part of the work)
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

2026-09-30 — Measured with real services, test keys and public audio (the live vendor harness on
the AMI meeting slice — not the paused fixtures named in Scope, which were not run — and, for Soniox
only, four LibriSpeech readers read back to back as continuous speech; short paid runs, one to two
runs per setting; the replay of each capture for speaker accuracy; word errors against the AMI
manual transcript). "Words to name" is the time from the end of a line's words to its speaker name,
counted over the lines that got one.

| Setting | Words to name, median / p90 | Lines never named | Final speaker accuracy | Word errors |
| --- | --- | --- | --- | --- |
| Soniox, endpoint detection off (own-key sessions) | 7.1 s / 8.3–8.5 s | 4–5 of 68 | 78–82% | 18.2% |
| Soniox, managed endpointing (level 2, 0.3, 1.5 s) | 2.7 s / 6.9–7.0 s | 21 of 63–73 | 86% | 20.7% |
| Soniox, a faster setting (level 3, 0.6, 0.5 s) | 2.7–2.8 s / 5.5 s | 66 of 121–122 | 84% | 25.7% |
| ElevenLabs, 1.5 s pause (the old default) | 16 s / 31 s | 4–5 | 84.3% | 19.8% |
| ElevenLabs, 0.8 s pause | 8.0–8.8 s / 25 s | 4 | 84.2% | 16.7% |
| ElevenLabs, 0.5 s pause | 7.1–7.3 s / 26 s | 5 | 81% (one extra group) | 18.9% |

- **Built: ElevenLabs finishes a line after 0.8 s of silence** instead of 1.5 s, in the desktop's
  own-key URL and the API's managed URL (managed sessions change once the API is deployed). It
  halves the median wait with the same final speaker accuracy and no more word errors.
  - **Cost:** the first name shown was right 84.0% of the time against 85.9% at 1.5 s, and two
    lines — speaker B opening a turn at 15–18 s — first showed the previous speaker's name and
    changed to B's 25 s later, in all three 0.8 s runs (which returned identical lines); nothing
    changed at 1.5 s. So criterion 3 holds for final accuracy but
    not for the first name shown, on this clip.
  - **Criterion 2 is not met for ElevenLabs:** the median is 8.0–8.8 s against a 3 s target, and a
    line in ten waits about 25 s. In this meeting the service found a 0.8 s pause only eight times
    in two minutes, and finished no lines at all between 57.8 s and 93.1 s; that stretch makes the
    tail and lifts the median.
  - Plan step 2 — a manual commit at a pause the desktop hears — was not measured; it is the next
    ElevenLabs step if ElevenLabs needs to be faster still. This ticket stays open.
- **Not built, measured and rejected:**
  - The faster Soniox setting: the same median, a faster tail (5.5 s against 7.0 s), but more than
    half its lines never got a name (66 of 121–122, mostly 60 ms one-word replies) and more word
    errors (25.7% against 20.7%). Soniox documents sensitivity up to 1.0; nothing above 0.6 was
    tried.
  - Soniox's `max_non_final_tokens_duration_ms` (listed in its API reference, undocumented): no
    effect at 1.0 or 1.5 s, on the continuous recording (one run each, 7 lines).
  - Asking Soniox to finish words at a pause the desktop hears (at most every 2 s): on the
    continuous recording lines finish within 0.8 s and first word to name drops from 8.6 s to
    6.5–7.0 s (one run each, 9–10 lines), but on the meeting speaker accuracy falls from 86% to 80%
    (0.3 s pause) or 71% (0.2 s).
- **Managed Soniox**, what managed plans run today, is already fast on conversation for the lines
  that get a name. Three things still make a name slow or missing:
  - the service: on the continuous recording it held a speaker's words until they paused (lines
    4.4 s long), so a monologue's first words waited about 8.6 s for their name, with the product's
    choice not to name a still-moving caption;
  - the speaker engine: the first lines of the second and third readers then waited 3.1 s and 3.6 s
    after arriving, because a new speaker needs about 2 s of voice before it can be created;
  - the speaker engine: other people's one-word replies ("Yeah.", "Mm-hm.", "Right.") arrive as their
    own lines stamped 60 ms long — 27–34 of 63–73 lines on the meeting slice — and 21 were never
    named. Of the 19 that match a word in the AMI manual transcript, most — 14 to 16, depending on
    how the previous speaker is defined (tools/backchannel-owners.py in the run directory) — were
    said by someone other than the person speaking before them, mostly over that speaker's voice:
    that is LUM-0305's ground, and likely much of "a lot of unknown speakers".
- On the continuous recording the first finished lines arrived 8.5 s in, in every setting; on the
  meeting 2.6–2.9 s in with managed endpointing and 6.5 s with it off.

Evidence (run directory): bench/names-sooner-a, -b, -c, -d and -continuous, with their summaries;
an independent review (findings/reviewer-pr470-20260930.md) recomputed the numbers from them.

2026-10-09: Deferred on the owner's choice ("Defer both"). What landed: ElevenLabs finishes a line
after 0.8 s of silence (PR #470, commit b48ca186), which halved its median wait. Criterion 2 (a
median of at most 3 s) is not met for ElevenLabs, and for managed Soniox every option tried was
measured and rejected: the faster setting, `max_non_final_tokens_duration_ms`, and finishing words
at a pause the desktop hears. Since then the speaker floor (LUM-0318) makes a new anonymous
speaker wait for their number on purpose. Reconsider when a vendor offers a finalization control
that keeps speaker accuracy, or when the managed default changes.
