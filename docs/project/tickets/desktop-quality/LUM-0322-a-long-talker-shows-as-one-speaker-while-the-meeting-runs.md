# LUM-0322: A long talker shows as one speaker while the meeting runs

**Status:** Done
**Landed:** commit 1255d60aa1926072e2354834c9941de8b8dc4f43 (PR #510)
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
still left 7 runs worse, and 4 when at least three readings were also required; in those four,
asking for at least five readings removed every change.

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

- The rule at Stop and in saved meetings: they keep the plain majority of LUM-0320.
- The turn model itself and the mixer's gain control.

## Acceptance criteria

1. On the captured ES2004a meeting, the live view puts more speech under the right speaker and less
   under a wrong one than today, as in the lab (79.1% and 15.5%).
2. No replay run gets worse on any measure, with nobody, one person or everyone enrolled (the
   72-run replay bench and the library bench).
3. The captured ES2002a and TS3004a meetings improve or stay the same.
4. The final pass and saved meetings use the same rule as before (tests pin it).

## Verification

Replay and library benches (run-local), captured-audio legs from native runs, focused tests with
undo checks, an independent review, CI, a native check.

## Notes

2026-10-07: Opened under the owner's unattended delegation (decide by evidence) after the lab
below; LUM-0320 had left the every-pass choice to the owner because it cost slightly more live
wrong names in 6 runs, and the variant chosen here made no replay or library run worse.
Capabilities: the LRA replay harness with run-local lab switches, the app's own captured
recordings (decrypted in-process by the harness's production path, never copied), the replay and
library benches; an independent reviewer (a general-purpose agent briefed with
`.plumbline/agents/reviewer.md`) before any merge; the writing-for-humans skill for owner-facing
text.

- **Lab** (lab branch, never merged; four replay runs stayed worse under the stricter every-pass
  rules):
  - every pass, readings at least twice the separations: 7 of 72 runs worse; at least twice and at
    least three readings: 4 worse (live wrong up by at most 0.23 points, one more line first shown
    wrong, three more name changes on one run);
  - readings at least three times the separations, live passes only: the same 4 runs worse;
  - at least 5 readings alone, at least 10 alone, ten times the separations alone, three times and
    at least 5, ten times and at least 10: the 4 runs identical to today. The minimum number of
    readings is what matters.
- **Captured audio** (live rows, the app's own recordings): ES2004a live 74.9% right and 19.6%
  wrong today; 79.1% and 15.5% with any of the passing variants, first shown right 81.6% to 86.3%,
  name changes 427 to 189. At Stop: 78.25% to 78.27% under the right speaker, 15.70% to 15.72%
  under a wrong one, 6.05% to 6.01% unlabelled. Only two lines differ at Stop, both 60 ms
  fragments with no voice to judge. With the change, a live pass names them from their neighbours
  (the main talker's lines on both sides) and the pass at Stop keeps that; today they stay
  unlabelled. The main talker is speaking in both; in one, two other people talk at the same
  moment, so the scorer counts part of it as wrong. The rule at Stop is the same; the live
  history decides those two fragments. ES2002a and TS3004a: identical to today.
- **Replay bench** (nobody enrolled, 72 runs, live passes only): three times and at least 5, ten
  times and at least 10, and at least 10 alone (the chosen rule): no run differs at all, on the lab
  build and again on this branch's build.
- **Library bench** (this branch's build): no run differs at all, with everyone enrolled (48 runs)
  or one person enrolled (54 runs). The six everyone-enrolled TS3004a runs cannot run in either
  arm, because one of its speakers cannot be enrolled.
- **Chosen:** at least ten readings with the plain majority, in live passes only. It is the
  simplest variant that passed (one number, the same majority rule as at Stop), and ten is the
  stricter of the two minimums that passed.

2026-10-07: Built, measured and reviewed.

- **Gates** on the first review head: `cargo fmt --check` clean; `cargo nextest run --bin lumen`
  2166 passed, 77 skipped; both clippy forms exit 0 with no finding in a changed file.
- **Undo checks:** 9 on a copy of that head, each caught: the minimum ignored, off by one, a
  minimum replacing the majority, live passes ignoring the readings again, live passes using any
  majority, the final pass asking for the live minimum, the off switch still counting live
  readings, no live minimum by default, and the minimum applied everywhere by default.
- **Independent review** (request changes, all small), all addressed:
  - the Problem sentence about twice as many readings left out the 7 worse runs (now fixed here
    and in the issue), and the bench lines still said "running";
  - acceptance criterion 4, the out-of-scope line and "costs nothing measured" overstated how
    unchanged the saved result is: the rule at Stop is the same, but the live history can change
    what is saved (the two fragments above), so they now say so;
  - nothing tested that the app's own live pass hands the readings on (the reviewer removed that
    hand-off and every test still passed): a runtime test now covers it and fails without it;
  - nits: the test helper says which synthetic voices keep the halves apart, why the separated
    pair is left out of the readings, a test pins that `turn_agreements: false` keeps the readings
    out of every pass, and "a live pass sees fewer readings" is now marked as the likely reason,
    not a measured one.

2026-10-07: Landed and closed.

- PR #510 merged on main as commit 1255d60a, a squash of the reviewed and checked head (its tree
  is the head's tree), after an independent review (request changes, all small, all addressed),
  an approving delta review whose three wording fixes are in, CI 14 of 14 green including the DER
  regression gate, and a native check.
- **Native check** (driven native core lane, background variant, a build of commit dc9f4c4f, whose
  app code is the merged code; the two later commits changed comments and this ticket only): the
  registered five-voice fixture as the microphone, managed Soniox, nobody enrolled, a fresh
  disposable data root, launched after the Mac had been idle for 609 s. 5 saved speakers for 5
  voices, each speaker one voice (5 of 32 lines unnamed); the final pass decided every row; the
  recap saved 30 s after Stop with no banner. The single-instance check listed a second process id
  that was gone a minute later; every count came from this run's own database and log.
- **Gates** on commit dc9f4c4f: the first full test run on a busy machine failed one unrelated
  timing test (`persisted_timing_identifies_runtime_head_of_line_starvation`, drain 0.68x against a
  0.6 bar); it passed 3 of 3 alone and the full rerun passed 2168 of 2168. Follow-up: LUM-0323.
- **Acceptance criteria met.** (1) On the captured ES2004a meeting the live view puts 79.1% of
  speech under the right speaker instead of 74.9%, and 15.5% under a wrong one instead of 19.6%.
  (2) No replay or library run changed at all. (3) ES2002a and TS3004a are identical to before.
  (4) The final pass and saved meetings use the same rule as before; tests pin it.
- **Status: Done.**
