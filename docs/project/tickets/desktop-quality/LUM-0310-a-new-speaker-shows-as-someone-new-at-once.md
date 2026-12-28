# LUM-0310 — A new speaker shows as someone new as soon as their first line arrives

**Status:** Deferred
**Issue:** #471
**Created:** 2026-09-30
**Updated:** 2026-10-09
**Landed:** commit fa286690 (#472; part of the work, the ticket stays open)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0299, LUM-0103, LUM-0309, LUM-0305

## Problem

The owner reported after a real meeting that speaker identification "struggles a lot when a totally
new speaker is talking". When someone new starts talking, their first line shows no name, or
another person's, until the speaker engine has enough of their voice to create a new speaker.

Measured on 2026-09-30 (LUM-0309, the live vendor harness with managed Soniox on four LibriSpeech
readers read back to back): the first lines of the second and third readers waited 3.1 s and 3.6 s
after arriving before a name appeared. On the AMI meeting replay, one person's first line showed
another person's group for about 40 s. LUM-0299 (In Review) already brought a new voice's own label
to a median of about 4.4 s after its first line on the native run.

Why: a line may create a new speaker only with at least 2 s of voiced audio
(`row_attribution::MIN_VOICED_SAMPLES_TO_FOUND`), or when two shorter unexplained lines agree
(corroboration). A new person's first line is often shorter, so it waits for the next one. Lowering
that bar has been tried and measured before: at 400 ms a five-person call showed twelve speakers.

## Goals

- A new person's first line shows, as soon as it arrives, that someone new is talking — without
  putting a wrong name on it and without adding phantom speakers.
- A real new speaker gets their own stable label sooner than today.

## Scope

### In scope

- Measure first, on the offline replay legs (AMI on three services, the LibriSpeech shapes, the
  held-out look-alike legs): for lines too short to create a speaker, how well "matches none of the
  speakers so far" separates a genuinely new voice from a known voice's noisy short line.
- Then, only if that holds up: a provisional "new speaker" display for such a line until the engine
  confirms or refuses a new speaker, and/or an earlier creation rule that measurement supports.
- The transcript's live surfaces and the saved view if the display changes, with the runbook.

### Out of scope

- Naming who the new person is (the voice library's job).
- Other people's one-word replies (LUM-0305).
- The founding bar for well-heard lines, and phantom groups from mixed lines (LUM-0103).

## Plan

1. Measure the separation (replay traces carry each unassigned line's best score against the
   speakers so far; join with the reference speakers).
2. Choose a rule only if it is precise enough that a "new speaker" mark is rarely shown on a known
   person's line; record the trade-off.
3. Build it with tests at the narrowest layer; check the live surfaces in the browser lane and the
   native lane.

## Acceptance criteria

1. On the replay legs, a new voice's first line shows its own label or a "new speaker" mark within
   about 1 s of arriving in most cases (the exact share set from step 1 and recorded).
2. No leg gains phantom speakers (groups over the reference count) and final accuracy is unchanged.
3. Names that change after being shown are no more frequent on any leg.

## Verification

`live_rows::eval` replay legs (the LUM-0303 and LUM-0309 tooling); focused Rust suites; the
desktop suite if the display changes; browser and native lanes; an independent review.

## Notes

2026-09-30 — Opened after the owner chose "New speakers sooner" as the next step. Capabilities: the
session catalog lists no skills; the offline evaluator and this session's own analysis for the
measurement; an independent reviewer (a separate agent) before any merge.

2026-09-30 — Measured on the offline replay of the live attributor, nobody enrolled: 14 legs (AMI
on three services plus a managed Soniox capture, six LibriSpeech shapes, four held-out look-alike
legs, the LUM-0303/0309 cuts) and 16 small meetings composed from the committed public LibriSpeech
clips, three to five readers each, new people joining one at a time — half with a short interjection
between the current speaker's lines, half with a longer turn (tools/new-voice-meetings.py in the run
directory; audio under the evaluation cache). Nothing was measured with enrolled voices.

- **A "new speaker" mark is not built.** Lines heard but unassigned when first judged, scoring under
  z 0.5 against every group: on the composed meetings all 21 new-voice lines and none of 4 known-voice
  lines; on the AMI legs none of their one new-voice line, and 4 known-voice lines falsely (2 on
  Soniox, 2 on managed Soniox, the owner's configuration). It works on clean synthetic speech and
  fails on real conversation; real-meeting cases are what it needs next.
- **A defect found on the way, now fixed:** the neighbour fill ("the lines on both sides agree") also
  named lines whose voice was heard but not placed. Judged by the name a reader saw
  (tools/fill-counts.py and bench/fill-counts.txt in the run directory):

  | Lines filled from neighbours (old rule) | 14 replay legs | 16 composed meetings |
  | --- | --- | --- |
  | Too short to hear | 20, all right | none |
  | Heard, voice under the recognition bar | 7: 6 wrong, 1 right | 20, all wrong |
  | Heard, voice cleared the bar | 3, no name shown while filled | 1, right name at first, then a wrong one |

  The 6 wrong on the legs are two newcomer moments, repeated across shapes built from the same
  recordings; typically a new person's first line between two of the current speaker's lines, shown
  under that speaker's name until the newcomer existed.
- **Three rules measured** (`Opts::heard_fill`; bench fill-c and new-voice-e, with the replay's
  scorer made deterministic first):

  | Rule | Composed meetings: first name wrong / name changes / never named | Replay legs against the old rule |
  | --- | --- | --- |
  | Fill any line (before) | 23 / 21 / 3 | — |
  | **Fill a heard line only if its voice cleared the bar and its best match is the neighbours' group (default)** | **3 / 3 / 6** | final accuracy unchanged on every leg; name changes no more frequent on any leg (AMI Speechmatics 176 → 175, shapes 7 → 1); one more wrong first name on AMI Speechmatics (139 → 140) |
  | Never fill a heard line | 3 / 3 / 6 | AMI Soniox final 72.0% → 71.5% and changes 15 → 16 |

  A first version of the default checked only the bar; the review found it filled two heard lines
  on the composed meetings with the neighbours' group although their voice matched another group
  (one ended the meeting under the wrong name). Requiring the voice's best match to be the
  neighbours' group removed both. With the default, final accuracy stays 96.5% on the composed
  meetings; the first name shown is right 98.4% of the time against 93.9%, and in the final
  transcript wrong-name time falls from 2.8% to 1.9% and unnamed time rises from 0.7% to 1.6%. The review
  measured that the right name also arrives about 1 s sooner on the composed meetings; a newcomer's
  own label still waits for enough of their voice.
- Tests: the gate on its own (each rule, the bar, a best match that is not the neighbours' group);
  a heard newcomer's line between one speaker's lines keeps no name by default and with `Never`, and
  takes that speaker's with `Any`; a heard line refused its own group (cannot-link) is not named
  after another group's neighbours; an unheard line still takes its neighbours' name; the two
  guards of the old path (overlap, rejected name) keep their tests with `Any`. Undo checks: the old
  default, a gate ignoring the bar or the best match, the call site's best match forced true, or no
  gate each fail a test. Speaker-engine, live-buffer and re-derivation tests: 812 passed; the strict
  `cargo clippy -- -D warnings` passes.

  Library note: a heard row whose library match decisively differs from its best group's, or that the
  library vouches for as a person cannot-link keeps out of that person's group, gets no recorded best
  match and so is never filled — by code; not yet tested or measured with enrolled voices, since
  every replay here ran with nobody enrolled.

2026-10-01 — Landing record: PR #472 merged on 2026-09-30 as commit fa286690 (the owner authorized
it under the local-verification protocol while hosted CI was blocked). The ticket stays In Progress:
acceptance criterion 1 is not met, and the new-speaker mark is not built.

2026-10-09: Deferred on the owner's choice ("Defer both"). Criterion 1 (a new voice's first line
shows its own label within about 1 s) now conflicts with the speaker floor the owner chose on
2026-10-06 (LUM-0318): a new anonymous speaker is numbered once they hold 2 s early in a meeting,
rising to 3% of the line time (at most 20 s), because a live test had shown 13 speakers for a
15.6-minute meeting. What landed here: PR #472 (commit fa286690). Reconsider if a rule can tell a
real newcomer from a fragment within a second, so the floor is no longer needed for that speaker.
