# LUM-0311 — One person stays one speaker through a real meeting

**Status:** In Progress
**Issue:** #473
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0103, LUM-0292, LUM-0133, LUM-0303, LUM-0305

## Problem

After a real meeting the owner reported that "multiple speakers" is still wrong: one person shows
up as two or three speakers, or their lines land under someone else. The owner chose this as the
next focus on 2026-09-30.

What is measured so far covers only two minutes of one public meeting (AMI ES2004a, 720–840 s,
four people), replayed offline through the live speaker engine with nobody enrolled, at the
speech services' own line cuts:

| Service | Final speech under the right person | Groups for 4 people |
| --- | --- | --- |
| Soniox (managed, the owner's setup) | 85.8% | 4 |
| Soniox (own key) | 77.6% | 6 |
| ElevenLabs | 81.5% | 5 |
| Speechmatics | 73.5% | 8 |

Where the rest goes (a run-local breakdown, `tools/loss-decompose.py` in the run directory): lines
that hold more than one person's speech lose 12–16% on every service, because a line carries one
name; extra groups lose 0–6%; lines under another person's group lose 0–3%; unnamed lines about 1%.
Moving every line edge by up to 100 ms, a stand-in for where a service happens to cut, drops the
three non-managed legs to 57–73% with up to 11 groups, while managed Soniox holds 85%. Two
minutes is too short to show what builds up over a meeting, and the owner's meetings run far
longer.

## Goals

- Measure how accuracy is lost over whole meetings, not two minutes, and on more than one group
  of people.
- Fix the largest part the measurement finds, so one person's speech ends up under one speaker.

## Scope

### In scope

- Offline replay legs of whole registered AMI meetings (ES2004a, ES2002a, TS3004a; public,
  CC BY 4.0) with lines built from the corpus's own word timings, in two shapes: lines that end
  only at a pause (so they can hold two people, as a service's lines do) and lines that also end
  at every change of speaker (what a perfect line cut would give).
- The same breakdown on those legs, per category and over time.
- A real managed Soniox capture of a whole meeting if the offline legs point at something only a
  real service's lines can show.
- The fix, with tests at the narrowest layer, measured on every existing replay leg as well.

### Out of scope

- Naming people from the voice library (LUM-0300).
- Other people's one-word replies (LUM-0305).
- Two look-alike voices (LUM-0303).
- Cutting a service's line into two when two people share it, unless the measurement shows it is
  the largest part; that work belongs to LUM-0292 and LUM-0133.

## Plan

1. Build the whole-meeting legs (a run-local script; audio and truth stay in the evaluation cache,
   never in git) and record their provenance and checksums.
2. Replay them with today's engine and break the loss down by category, by meeting and by line
   shape.
3. Choose the change the numbers support; record the alternatives and why they lost.
4. Build it with tests; measure it on the whole-meeting legs and on every existing leg (AMI on
   three services plus managed Soniox, the LibriSpeech shapes, the look-alike legs, the composed
   meetings of LUM-0310).

## Acceptance criteria

1. The whole-meeting breakdown is recorded here: per meeting and line shape, the share of speech
   under the right person, the unnamed share, extra groups and lines under another person's group.
2. A shipped change raises final accuracy on the whole-meeting legs, and no existing leg loses
   final accuracy or gains groups or name changes.
3. The live display rules are unchanged, or a change to them is measured the same way.

## Verification

`live_rows::eval` replay legs (the LUM-0303, LUM-0309 and LUM-0310 tooling); focused Rust suites;
the desktop suite if the display changes; the native lane; an independent review before merge.

## Notes

2026-09-30 — Opened after the owner chose "One person, many speakers" as the next focus.
Capabilities: the session catalog lists no skills; the offline replay evaluator and run-local
scripts for the measurement (no model spend); a paid vendor session only if the offline legs call
for it; an independent reviewer (a separate agent) before any merge.
