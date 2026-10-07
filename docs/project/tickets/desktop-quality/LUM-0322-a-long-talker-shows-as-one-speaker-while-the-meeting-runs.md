# LUM-0322: A long talker shows as one speaker while the meeting runs

**Status:** In Progress
**Issue:** #509
**Created:** 2026-10-07
**Updated:** 2026-10-07
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0320, LUM-0311, LUM-0318

## Problem

LUM-0320 stopped one wrong call by the local turn model from splitting a long talker into two or
three speakers, but only at Stop. While the meeting runs, the live view can still show that person
as two or three speakers, and they are joined only when the meeting ends, so many of their lines
change speaker at once at Stop.

Measured on the app's own recording of a whole public meeting (AMI ES2004a, 17.5 minutes, four
people, nobody enrolled), replayed offline with the live rows the app showed: the live view had
74.9% of speech under the right speaker and 19.6% under a wrong one, and lines changed speaker on
screen 427 times.

Letting the turn model's same-speaker readings count in every live pass, with the plain majority
used at Stop, fixes that meeting (79.1% right, 15.5% wrong, 189 changes), but on the replay bench
7 of 72 runs got slightly worse: live wrong names rose in 6 (by at most 0.23 points) and name
changes rose in 5 (LUM-0320's bench). Asking for at least twice as many readings as separations
still left 4 runs worse; in those four, asking for at least five readings removed every change.

**User impact:** in real meetings, the person who talks most can show as two or three
"Speaker N" until Stop, and many lines then change speaker at once.

## Goals

The live view shows a long talker as one speaker once the turn model has clearly heard them as one,
without any run getting worse.

## Scope

### In scope

- A lab first (run-local, never merged): every-pass variants with a ratio, a minimum number of
  readings, or both, in every pass or only in live passes, measured on the replay bench, the
  library bench and the app's captured recordings.
- The chosen change: in live passes before Stop, the readings between two neighbourhoods also
  count, but only when there are at least ten of them (and, as at Stop, more than the separations).
  Files: `apps/desktop/src-tauri/src/speaker_engine/live_rows.rs`,
  `row_attribution.rs` (options), `row_attribution/local_separation.rs` (the minimum),
  `live_rows/eval.rs` (a replay switch), with tests.
- The live testing runbook bullet about long talkers.

### Out of scope

- The final pass at Stop and saved meetings: they keep the plain majority of LUM-0320, unchanged.
- The turn model itself and the mixer's gain control.

## Acceptance criteria

1. On the captured ES2004a meeting, the live view puts more speech under the right speaker and less
   under a wrong one than today, as in the lab (79.1% and 15.5%).
2. No replay run gets worse on any measure, with nobody, one person or everyone enrolled (the
   72-run replay bench and the library bench).
3. The captured ES2002a and TS3004a meetings improve or stay the same.
4. The final pass and saved meetings decide exactly as before (tests pin it).

## Verification

Replay and library benches (run-local), captured-audio legs from native runs, focused tests with
undo checks, an independent review, CI, a native check.

## Notes

2026-10-07: Opened under the owner's unattended delegation (decide by evidence) after the lab
below; LUM-0320 had left the every-pass choice to the owner because it cost slightly more live
wrong names in 6 runs, and the variant chosen here costs nothing measured.
Capabilities: the LRA replay harness with run-local lab switches, the app's own captured
recordings (decrypted in-process by the harness's production path, never copied), the replay and
library benches; an independent reviewer (a general-purpose agent briefed with
`.plumbline/agents/reviewer.md`) before any merge; the writing-for-humans skill for owner-facing
text.

- **Lab** (lab branch, never merged; four replay runs were sensitive to every-pass readings):
  - every pass, readings at least twice the separations: 7 of 72 runs worse; at least twice and at
    least three readings: 4 worse (live wrong up by at most 0.23 points, one more line first shown
    wrong, three more name changes on one run);
  - readings at least three times the separations, live passes only: the same 4 runs worse;
  - at least 5 readings alone, at least 10 alone, ten times the separations alone, three times and
    at least 5, ten times and at least 10: the 4 runs identical to today. The minimum number of
    readings is what matters.
- **Captured audio** (live rows, the app's own recordings): ES2004a live 74.9% right and 19.6%
  wrong today; 79.1% and 15.5% with any of the passing variants, first shown right 81.6% to 86.3%,
  name changes 427 to 189, final 78.2% to 78.3%. ES2002a and TS3004a: identical to today.
- **Replay bench** (nobody enrolled, 72 runs, live passes only): three times and at least 5, and
  ten times and at least 10: no run differs at all. At least 10 alone: running.
- **Library bench** (one person and everyone enrolled): running.
- **Chosen:** at least ten readings with the plain majority, in live passes only. It is the
  simplest variant that passed (one number, the same majority rule as at Stop), and ten is the
  stricter of the two minimums that passed.
