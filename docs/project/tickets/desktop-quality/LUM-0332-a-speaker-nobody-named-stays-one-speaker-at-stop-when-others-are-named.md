# LUM-0332: A speaker nobody named stays one speaker at Stop when others are named

**Status:** Todo
**Issue:** #534
**Created:** 2026-10-12
**Updated:** 2026-10-12
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0328

## Problem

In a meeting longer than one stretch (about 24 minutes), Stop joins a person heard in two distant
parts of the meeting into one speaker (LUM-0328). When the reader has named two or more of the
other speakers, a participant the reader did not name can stay split in two.

Stop never joins two speakers that sit under different decisions of the reader, and it reads a
line that shows a named speaker as a line under that reader's decision. A stretch of a meeting
sits under the decision that holds most of its line time under a decision. A named person's own
name outweighs a stray line. An unnamed person has nothing to outweigh it with: one line of
theirs that the live view wrongly shows under a named speaker puts their whole stretch under that
name. When their two stretches each have such a line, under different names, the two stretches
sit under different decisions and are never joined.

The pass cannot tell a line the reader fixed (a correction, or the lines a rename fixed) from a
line that only shows a named speaker: both arrive as the same kind of mark.

Measured in the fifth review of LUM-0328 on made-up meetings (people 0 and 1 early and late,
people 2 and 3 between, every other line showing its own speaker):

- 160 lines in stretches of 40, three others named, one line of person 0 in each stretch shown
  under a different named speaker: person 0 ends as two speakers of 20 lines each. With nobody
  named, or with all four named: one speaker of 40 lines.
- 1,500 lines at the shipped stretch of 700, three others named, one line in ten astray: two
  speakers of 188 lines each. With nobody named: one speaker of 376 lines.

The live view puts about one line in ten under the wrong speaker on the bench, and readers often
name only the main speakers, so an ordinary long meeting can reach this.

**User impact:** after Stop, one person the reader did not name shows as two speakers in a long
meeting where the reader named others. No line gets a wrong name.

## Goals

A line that only shows a named speaker counts toward a stretch's decision only when that name
holds most of the stretch. A line the reader fixed counts as it does now.

## Scope

### In scope

- `apps/desktop/src-tauri/src/speaker_engine/row_attribution.rs` (`ReaderRow`): tell a line the
  reader fixed from a line that only shows a named speaker.
- `apps/desktop/src-tauri/src/speaker_engine/row_attribution/long_meeting.rs` (`decision_of`):
  let line time under no decision count against a name that is only shown.
- `apps/desktop/src-tauri/src/speaker_engine/live_rows.rs` (`reader_decisions`) and
  `apps/desktop/src-tauri/src/speaker_rederivation/row_replay.rs`: say which kind each mark is.
- Tests: the review's inputs, and the existing tests that pin corrected lines unchanged.

### Out of scope

- The group a named speaker keeps at Stop, and the small-group join (LUM-0328, LUM-0324).
- Speakers on screen while recording (LUM-0329, LUM-0330).

## Acceptance criteria

1. The inputs above end with person 0 as one speaker and no new speaker made.
2. Two speakers under different decisions the reader fixed are still never joined: the tests
   that pin this pass unchanged.
3. No run of the replay, library or long benches changes (none has a reader's decision).
4. Tests pin the rule and an independent review approves.

## Verification

Focused tests with undo checks; the full suite and both clippy forms; the replay bench for
"no run changes"; `pnpm ci:parity`.

## Notes

2026-10-12: Opened from the fifth review of LUM-0328 (its finding 2). The review tried the blunt
form, letting line time under no decision compete with every decision: it joins the inputs
above and fails two tests that pin the opposite for corrected lines on purpose, so the two kinds
of mark have to be told apart first. Not new in LUM-0328: before it, older lines were left as
the live view had them. Capabilities: the speaker tests and their undo checks; an independent
reviewer at review time.
