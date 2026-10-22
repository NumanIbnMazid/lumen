# LUM-0343: A rename made early on a return keeps the person's next lines while recording

**Status:** Todo
**Issue:** #555
**Created:** 2026-10-14
**Updated:** 2026-10-14
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0330, LUM-0340, LUM-0341

## Problem

While a long meeting records, a person who comes back after a long silence can first show under
a new speaker; LUM-0330 lets the live view join them with their earlier lines. When the reader
renames that new speaker within a few lines of the return, the person's next lines can still
show their old, unnamed speaker until Stop. Stop saves every line of theirs under the name, so
the saved meeting is right, but while recording the live view does not follow the rename the
reader just made.

The reason is the vote for which speaker a group is. In a group a name leads, the old speaker's
earlier lines (up to six of its longest) and any lines of the return it shows count by their
line time against the name's lines, and right after a rename the name holds little of it.
LUM-0330's eighth and ninth reviews found the case and pinned it in tests
(`a_name_the_reader_gave_early_on_the_return_shows_the_old_speaker_until_stop` and the four
beside it in `apps/desktop/src-tauri/src/speaker_engine/live_rows.rs`).

Two fixes were built and measured on LUM-0330's branch, on long public meetings where the bench
names the speaker shown on the most line time ten minutes in: an unnamed speaker's earlier lines
saying nothing in a group a name leads, and those lines voting with a token weight of 1 ms. Each
put one run more than a point further under a wrong speaker while recording, so by the rule
written before measuring neither was taken. Two things that rule did not see:

- That bench never renames a return's speaker, so the case itself was never measured, for the
  code or for either fix.
- At Stop the first fix saved a better meeting on two of the six runs and a worse one on none,
  and the kept code saved one person as two speakers on one run (TS3004, every edge moved: 22.3%
  of the speech under a wrong speaker and 20 speakers, against 21.3% and 19 with the first fix,
  21.4% and 19 with today's live view). Why is not known.

**User impact:** a reader who renames a speaker as soon as a person comes back sees the next
lines keep the old speaker until Stop, and on some meetings with a rename the saved meeting may
show one person as two.

## Goals

- While recording, a rename made on a person's return keeps their next lines under the name.
- No meeting, with a rename or without, saves more speech under a wrong speaker, or more
  speakers, than it does today.

## Scope

In scope:

- A bench step that renames a return's speaker a few lines into the return, the way a reader
  does (the app fixes the speaker's lines under the name), and one that only shows a name, on
  the long public meetings of LUM-0330 (`live_rows/eval.rs`, next to `LUMEN_LRA_RENAME_AT_MS`).
- Measure the kept code, both fixes and today's live view on it, while recording and at Stop,
  with a rule written before measuring that covers both.
- Find why the kept code saved one person as two speakers on the TS3004 run with a rename.

Out of scope:

- A look-alike shown under a quiet speaker's name (LUM-0340).
- A person heard on one unit early who comes back (LUM-0341).

## Plan

1. `apps/desktop/src-tauri/src/speaker_engine/live_rows/eval.rs`: a switch that renames the
   newest speaker given on a return, a set number of lines after its first line, and one that
   names it without fixing lines.
2. Runs on the three two-hour public meetings of LUM-0330 at 120 and 700 lines, each form
   against the code, live and saved; the rule written in this ticket first.
3. Take a form only if it passes the rule; record the result here either way. The code lives in
   `settle_pass` (`named_in`, `stands_for`) and `silent_earlier_lines` in `live_rows.rs`.

## Acceptance criteria

1. The bench renames a return's speaker, and this ticket records how each form does on it, while
   recording and at Stop.
2. The form taken puts no run more than a point further under a wrong speaker than today, while
   recording or at Stop, and saves no more speakers than today on any run.
3. Tests pin the behaviour, Rust gates pass, and an independent review approves.

## Verification

- The long replay runs of LUM-0330 (`live_row_attribution_replay`, ignored by default) with the
  new switches.
- `pnpm tickets:issues` and `pnpm tickets:check` for the ticket files.

## Notes

- 2026-10-14: opened from LUM-0330's ninth review, which asked that the case its eighth review
  found be measured where it happens, and that the saved meeting be part of the rule.
  Capabilities: the repository's own bench and tests, and an independent read-only reviewer at
  review time; no other skill or agent fits this work.
