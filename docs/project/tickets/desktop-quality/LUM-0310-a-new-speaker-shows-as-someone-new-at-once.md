# LUM-0310 — A new speaker shows as someone new as soon as their first line arrives

**Status:** In Progress
**Issue:** #471
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:**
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

2026-09-30 — Step 1 measured on the offline replay (14 legs: AMI on three services plus a managed
Soniox capture, six LibriSpeech shapes, four held-out look-alike legs).

- **"Matches none of the speakers so far" is not yet a usable mark.** Only 32 lines across the 14
  legs were heard but unassigned when first judged: 19 from a voice with no group yet, 13 from a
  known voice. Marking lines that score under z 0.25 against every group would catch 15 of the 19
  new-voice lines but also mark 5 of the 13 known-voice lines — about 75% precise, on too few cases
  to build on. More synthetic meetings are needed before deciding (the owner's choice: keep
  measuring).
- **A defect found on the way, now fixed:** the neighbour fill ("the lines on both sides agree")
  also filled lines whose voice was heard but undecided. Filling lines too short to hear was right
  20 times in 20; filling lines whose voice had been heard was wrong 8 times in 10
  (tools/fill-counts.py in the run directory) — typically a new person's first short line between
  two of the current speaker's lines, scoring near zero against that speaker, shown under that
  speaker's name until the newcomer existed (12 s in the balanced shape). The fill now
  takes only lines that carried no voice to judge (`Opts::fill_only_unheard`, on by default;
  `LUMEN_LRA_FILL_ONLY_UNHEARD=0` restores the old behaviour for measurement). Replay (bench
  fill-a in the run directory, the same cuts as before): shapes' lines first shown with a wrong
  name 7 → 3 and names changed after showing 7 → 1; AMI and held-out unchanged on every measure
  except one AMI leg's final accuracy (72.0% → 71.5%) and one shape's extra wrong first name. It
  makes such lines honest (no name) rather than faster; a newcomer's own label still waits for
  enough of their voice.
- Tests: a heard newcomer's line between one speaker's lines keeps no name (and takes that
  speaker's with the old rule); an unheard line there still takes it; the two guards of the old
  path (overlap, a rejected name) keep their tests with the old rule switched on. Undo checks: the
  old default, or the rule removed, fails the new test. Speaker-engine, live-buffer and
  re-derivation tests: 810 passed.

2026-09-30 — More new-voice cases (the owner's "keep measuring"): 16 small meetings composed from the
committed public LibriSpeech clips, three to five readers each, new people joining one at a time —
half with a short interjection between the current speaker's lines, half with a longer turn
(tools/new-voice-meetings.py in the run directory; audio under the evaluation cache).

- **The fill fix, on those 16 meetings:** lines first shown with a wrong name 23 → 3, names changed
  after showing 21 → 3, first name shown right 93.9% → 98.4%, wrong-name time 2.8% → 1.9%; final
  accuracy unchanged (96.5%); the cost is unnamed time 0.7% → 1.6% and lines never named 3 → 6. On
  clean audio filling a heard line is often right (16 of 21 fills ended in the right group), but the
  name it shows first is the one that changes.
- **The "new speaker" mark:** on the clean meetings, lines scoring under z 0.5 against every group
  were all 21 new-voice lines and none of the 4 known-voice lines. On the real AMI meeting legs it
  marked none of their one new-voice line and falsely marked 3 known-voice lines — two of them with
  managed Soniox, the configuration the owner uses. It works on clean synthetic speech and fails on
  real conversation, so it is not built; real-meeting cases are what it needs next.
