# LUM-0299 — A new voice gets its own speaker label within seconds

**Status:** In Review
**Issue:** #437
**Created:** 2026-09-30
**Updated:** 2026-09-30
**Landed:** commit 361eeaf901339e44d0373e90c565a71fb45635a8 (PR #447)
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Related:** LUM-0287, LUM-0295, LUM-0296, LUM-0292

## Problem

When someone Lumen has never heard starts talking, the live captions handle it badly:

- **Their lines wait as "Unknown speaker".** In native run 7 (2026-09-26, the registered five-voice
  fixture, nobody enrolled) the speaker engine gave lines a speaker about 2 s after they appeared,
  but the first speaker still read "Unknown speaker" for about 14 s. The transcript's speaker roster
  keeps a new group "provisional" — shown as unknown — until it passes evidence bars (repeated or
  long lines, sustained speech, being the only voice, or sounding unlike every other group). Those
  bars were written for the older grid engine, before the live row attributor (LUM-0287); whether
  they still fit what that attributor knows is not measured.
- **Their first lines borrow someone else's name.** Before a new voice has a group of its own, its
  first lines are shown under the most similar voice the engine already knows. Its own group forms
  2–3 s later and the lines move. On the LUM-0296 benchmark one line in five was first shown with
  the wrong speaker; about a third of those stayed wrong for more than 8 s.
- **A real meeting reported on 2026-09-29** (four or more people, few of them enrolled) "struggles a
  lot when a totally new speaker is talking", with many unknown speakers and slow identification.
  That meeting ran an older build (commit 3b1a3f0f, before the live redesign), so it shows the
  symptom but not yet how the current code behaves; a read-only replay of it through the current
  engine is planned (owner-approved, counts and timings only).

**User impact:** in the meetings people actually have — several participants, few of them enrolled —
new people appear as "Unknown speaker" or under a colleague's name for the first seconds they speak,
which reads as the product not working.

## Goals

- A new voice's lines show a speaker label of their own (for example "Speaker 3") within a few
  seconds of that person saying enough to recognise.
- A new voice's lines are not shown under a known speaker's label while its own group forms; if the
  engine is unsure, the line waits rather than borrowing a name.
- The saved transcript is unchanged or better.

## Scope

### In scope

- The roster's provisional rule in `apps/desktop/src-tauri/src/live_transcript_buffer.rs` (the
  speaker roster and `cluster_is_acoustically_distinct`) as it applies to live-attributor groups.
- How the live attributor treats a turn that is far from every existing group
  (`apps/desktop/src-tauri/src/speaker_engine/live_rows.rs`, `live_rows/stable_ids.rs`).
- Measurement on the offline benchmark (`live_rows::eval`: native fixture runs and the AMI meeting,
  with and without an enrolled library), on the reported 2026-09-29 meeting (read-only; counts and
  timings only; nothing published), and in the real app.

### Out of scope

- A voice-library name shown on a voice that is not that person's (an unenrolled voice named as
  an enrolled person, or one enrolled person named as another): LUM-0300.
- Where turns begin and end: LUM-0292.
- The wording "Unknown speaker" (the owner's choice, LUM-0294).

## Plan

1. Measure, per new voice: time from its first line to its own label on screen, how long its lines
   show another speaker's label, and how long they show "Unknown speaker" — split by cause
   (attributor waiting, attributor wrong, roster provisional).
2. Fix the largest measured cause, with regression tests that fail before the fix.
3. Confirm on the benchmark (final accuracy must not fall on any leg) and in a native run.

## Acceptance criteria

1. On the registered fixture with nobody enrolled, in the real app, every speaker shows a label of
   their own within 5 s (median) of their first line appearing, and the first speaker of the meeting
   within 10 s of the start (the LUM-0295 criterion this ticket carries forward).
2. On the benchmark, time a new voice's lines spend under another speaker's label falls by at least
   half, with final accuracy unchanged or better on every leg.
3. The read-only replay of the reported meeting shows the same direction (reported as counts only).

## Verification

`live_rows::eval` benchmark legs; focused Rust suites; the speaker-harness legs; a native interactive
run with per-line timing (temporary logging, never committed); independent review.

## Notes

2026-09-30 — Opened from the independent review of LUM-0295 (its first-name criterion was not met in
run 7) and the 2026-09-29 real-meeting report. Capabilities: none selected yet; this will need the
offline evaluator, an implementer and an independent reviewer, as LUM-0296 used.

2026-09-30 — In Progress. Cause located in code (live_transcript_buffer.rs, the speaker roster):
the live row attributor creates its speakers through the engine and records their voice
(`set_live_row_evidence`), so the roster treated each of them as a "local hypothesis" of the older
grid engine and held it provisional — shown as "Unknown speaker" — until it had more than 5 s across
three finals, two substantial finals, 8 s at once, or (as the only voice) 5 s; and it counted none of
a speaker's lines from the last two grid contexts (about 8 s, the settle watermark). The attributor
had already founded that speaker from 2 s of voiced audio or two agreeing rows, and the live view had
waited two agreeing passes, so these grid gates only added the ~10 s between "the engine named the
line" (about 2 s in native run 7) and "the line shows a speaker" (about 14 s). Fix: a speaker every
one of whose lines the attributor wrote is exempt from the placeholder budget, and the watermark no
longer holds back attributor lines (grid-written lines keep both). Tests: an attributor speaker with
one 2.4 s line is numbered at once, also inside the watermark; a grid hypothesis with the same line
stays provisional; with the roster full, a new speaker's recent lines count. Each fails when its
exemption is undone. Not yet measured natively (the offline evaluator does not include the roster):
the next native run records the time from a new voice's first line to its own label.
Capabilities: no skill loaded; an independent reviewer before merge.

2026-09-30 — PR #447 review: changes required, all taken. (1) Exempting an attributor speaker from
being a "local hypothesis" also skipped the roster's one-way promotion memory, so a numbered
speaker went back to "Unknown speaker" — and was saved as provisional — as soon as a reader moved
one line onto it. The exemption is now a confirmation inside the budget, so a numbered speaker is
remembered like any other (regression test). (2) The exemption also let a group corroborated from
two sub-second fragments be numbered, and saved as a participant, at once; an attributor speaker
now needs 2 s of speech (the attributor's own founding amount) — a 2.4 s first line is still
numbered at once, two 0.4 s fragments wait (test, including the saved `match_source`). Native
check: none of the 10 driven-lane runs (6 with the first version, 4 without) saved an extra or a
provisional speaker (4–5 saved for 5 voices). (3) Correction to the note above: the watermark test did not
test the watermark before this round; with the 2 s floor it now fails when the watermark exemption
is removed. Undo checks run: no attributor confirmation fails 4 tests; no watermark exemption 2;
no floor 1; the exemption as first written 2. Grouping: the reviewer found no path from the roster
back into who is grouped with whom, and the A/B runs agree — voices A and C merged in 3 of 6 runs
with this change and 2 of 6 without (the look-alike pair of LUM-0300, not this change).
Measured natively (driven lane, synthetic five-voice fixture; the roster read by a temporary
per-pass diagnostic, never committed): run 11b with the first version of this change numbered 4
speakers 2.6–8.7 s after their first line (median 4.4 s); run 11d without it, the roster read only
when the app computed it, 5 speakers 2.2–10.1 s (median 8.8 s). The two read the roster
differently, so the comparison is indicative; the screen adds the recording window's 0.4 s poll,
and criterion 1 has not yet been read on screen.

2026-09-30 — PR #447 landed on main as commit 361eeaf9 under the recorded local-verification
protocol (`pnpm ci:parity` passed at the verified head, whose tree the squash commit matches; the
owner's written authorization is quoted on the PR). In Review: the code is in; what remains is
verification — criterion 1 read on screen in the real app, the benchmark measure of criterion 2, and
the read-only replay of criterion 3.
