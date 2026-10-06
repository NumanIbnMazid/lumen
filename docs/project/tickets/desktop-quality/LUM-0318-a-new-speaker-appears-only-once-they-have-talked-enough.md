# LUM-0318 — A new speaker appears only once they have talked enough

**Status:** In Progress
**Issue:** #494
**Created:** 2026-10-06
**Updated:** 2026-10-06
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0311, LUM-0299, LUM-0310, LUM-0193

## Problem

On real meetings Lumen shows many more speakers than were present. In the owner's live test on
2026-10-06, a 15.6-minute meeting showed 13 speakers: four held the talk, and nine held between 2
and 9 seconds each. The replay bench shows the same shape: on three whole public meetings (AMI), 71
of 81 extra "Speaker N" groups hold under 10 seconds of speech, while every real person there holds
over 20. Today a new speaker is numbered once the speaker engine gives it about 2 seconds of speech
(`MIN_ATTRIBUTOR_SPEECH_MS` in `apps/desktop/src-tauri/src/live_transcript_buffer.rs`, LUM-0299).

Attribution fixes for these fragments were measured and deferred (LUM-0311): each made some test
runs worse.

**User impact:** a meeting of four people reads as a meeting of thirteen, live and after Stop.

## Goals

Far fewer phantom speakers on screen and in saved meetings, with a clear, measured cost to brief
real participants.

## Scope

### In scope

- A lab first: an eval-only setting in the replay harness
  (`apps/desktop/src-tauri/src/speaker_engine/live_rows/eval.rs`) that shows an anonymous group only
  once its lines hold a talk-time floor, live and at Stop, with its lines counted as "Unknown
  speaker" until then; named (enrolled) groups are unaffected.
- Measure floors of 2 (today's numbering), 5, 10 and 20 seconds on the replay bench.

### Out of scope

- Any app change before the owner decides on the numbers.
- Attribution changes (LUM-0311).

## Plan

1. The eval-only setting and a unit test.
2. The replay bench (72 runs, nobody enrolled): groups shown, right, wrong and Unknown speech, live
   and final, and how long a real newcomer waits for a label; then the library bench if it helps.
3. The numbers to the owner, with the trade-off stated.

## Acceptance criteria (for the lab)

1. Per floor: how many extra groups it hides, how many real people it hides or delays and for how
   long, and how right, wrong and Unknown speech move.
2. The numbers reach the owner before anything ships.

## Verification

`cargo test --bin lumen -- live_rows::eval`; the replay bench (`tools/regress-bench.py` in the run
directory) with the setting at each floor.

## Notes

2026-10-06 — Opened from the owner's live test and the bench measurement of fragment sizes. The
owner chose "Lab the floor next": measure a talk-time floor before a new Speaker N appears, live and
at Stop, bench first, numbers before anything ships. Capabilities: none loaded for the lab (an
eval-only change and bench runs); an independent reviewer before anything ships.
