# LUM-0340: A look-alike is not shown under a quiet speaker's name while recording

**Status:** Todo
**Issue:** #548
**Created:** 2026-10-14
**Updated:** 2026-10-14
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0330

## Problem

While a long meeting records, a person whose voice is close to a quiet speaker's can have their
lines shown under that quiet speaker until a later pass or Stop sorts them out. It is most
visible when the reader has named the quiet speaker: their name shows on somebody else's words.

LUM-0330 lets a speaker's earlier lines keep their speaker's place in each live pass. Two rules
in its review rounds tried to stop those earlier lines from pulling a look-alike's lines under
them:

- an earlier line said nothing when the window's lines in its group fitted the voice remembered
  for another speaker heard apart from its own better than its own;
- a group's remembered voice left out the audio of earlier lines that said nothing, so a
  talker's voice was not blended with a quiet speaker's.

Both were built and measured on the long reference meetings, and both were taken out: at the
bench's smallest window (60 lines) each by itself put far more speech under a wrong speaker on
some meetings, up to 40 and 26 points (LUM-0330, the tables in its ticket). The live view kept
the form without them. The cases the two rules were for are now recorded as tests of the cost
in `apps/desktop/src-tauri/src/speaker_engine/live_rows.rs`.

The bench cannot see the named case at all: the replay never names a speaker or fixes a line
(`live_rows/eval.rs` has no step that does), so nothing measures what a rule for named speakers
would cost.

## Goals

- A look-alike's lines are not shown under a quiet speaker's name while recording, at least
  when the reader named that speaker.
- Whatever rule does it is measured on the long meetings, named and unnamed, before it lands.

## Scope

In scope:

- A bench step that names speakers part way through a long replay, the way a reader does (the
  app fixes every line the speaker has under the name), so the long legs can measure named
  speakers.
- A narrower form of either rule, for example one that acts only for named speakers, or only
  with a clear margin between the two voices, measured on the long legs at the windows the app
  runs (120 and 700 lines) and at 60.

Out of scope:

- What is saved at Stop, which decides the whole meeting again.

## Acceptance criteria

1. The bench can replay a long meeting with speakers named part way through, and the ticket
   records how today's form does on it.
2. A rule lands only if, on the long legs with and without names, it is not worse than the
   form without it by more than 0.3 points of wrong speech on average and 1 point on any run,
   at 120 and 700 lines; at 60 the same is reported.
3. The recorded-cost tests of LUM-0330 for these cases are turned back into tests of the fix.
4. Rust gates pass and an independent review approves.

## Verification

- The long legs (`live_row_attribution_replay`, reference-timed long meetings), named and
  unnamed, at 60, 120 and 700 lines.
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-14: opened from LUM-0330, which measured and removed the two rules above.
