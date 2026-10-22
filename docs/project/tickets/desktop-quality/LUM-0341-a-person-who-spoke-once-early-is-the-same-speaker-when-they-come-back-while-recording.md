# LUM-0341: A person who spoke once early is the same speaker when they come back while recording

**Status:** Todo
**Issue:** #551
**Created:** 2026-10-14
**Updated:** 2026-10-14
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0330, LUM-0340

## Problem

While a long meeting records, a person who said one long thing early (ten seconds or more, in
one turn) and then nothing until the live window has moved past it comes back under a new
speaker. Later live passes keep the two apart. The meeting shows one more speaker than it has.

LUM-0330 lets a speaker's earlier lines keep their speaker's place in each live pass. A speaker
with ten seconds or more of lines before the window gets earlier lines, also when all of it was
heard as one unit. One unit never makes a home in the pass (`silent_earlier_lines`), so that line
says nothing. But it makes its speaker one the pass has, and the voice remembered for a speaker
the pass has is not tried against a return (`recall`). Without earlier lines that voice is
tried and brings the person back.

The same loss has two other roads in (LUM-0330's eighth review): a speaker who said more, but
only one of whose units was heard (the others too short, or refused by the voice model); and a
meeting with more than about twenty speakers before the window, where the earlier lines are
dealt one unit per speaker per round and the last speakers get one unit each.

LUM-0330's seventh review found this and asked for a fix: a speaker is taken only when heard on
two units or more, and the units go to at most half as many speakers. It was built and measured
on the long reference meetings and taken out: up to 9.3 points more speech under a wrong speaker
on a run at 60 lines and up to 3.5 at 120 (LUM-0330, the note on the seventh review). The case
is recorded as a test in `apps/desktop/src-tauri/src/speaker_engine/live_rows.rs`
(`a_speaker_whose_one_earlier_line_can_never_be_a_home_is_not_looked_for_by_voice`).

## Goals

- A person heard on one unit before the window is looked for by their remembered voice when
  they come back, as a person with no earlier lines is, and keeps their speaker.
- Whatever rule does it is measured on the long meetings before it lands.

## Scope

In scope:

- A narrower rule than the review's, for example leaving out only speakers heard on one unit
  without changing how the others' units are dealt (on three meetings at 60 lines that alone
  made 6 of 9 runs worse, by at most 0.7 points of speech under a wrong speaker; not measured on
  the other runs or at 120 and 700, so the rule LUM-0330 was judged by has not decided it), or
  trying the remembered voice for a speaker whose earlier lines all say nothing.
- Measuring it on the long legs at the windows the app runs (120 and 700 lines) and at 60.

Out of scope:

- What is saved at Stop, which decides the whole meeting again.
- A look-alike shown under a quiet speaker's name (LUM-0340).

## Acceptance criteria

1. The recorded-cost test above is turned back into the seventh review's test: the person is
   recalled and no speaker is added.
2. A rule lands only if, on the long legs, it is not worse than the form without it by more
   than 0.3 points of wrong speech on average and 1 point on any run, at 120 and 700 lines; at
   60 the same is reported.
3. Rust gates pass and an independent review approves.

## Verification

- The long legs (`live_row_attribution_replay`, reference-timed long meetings) at 60, 120 and
  700 lines.
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-14: opened from LUM-0330's seventh review, whose fix for this case was measured and
  taken out.
- 2026-10-14 (evening): widened after LUM-0330's eighth review: the two other roads to the same
  loss, and the narrower rule is undecided, not ruled out.
