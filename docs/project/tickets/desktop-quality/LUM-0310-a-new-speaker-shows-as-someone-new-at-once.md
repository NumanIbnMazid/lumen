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
