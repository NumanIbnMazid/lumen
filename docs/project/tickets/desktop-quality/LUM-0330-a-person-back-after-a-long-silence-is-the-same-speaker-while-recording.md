# LUM-0330: A person back after a long silence is the same speaker while recording

**Status:** In Progress
**Issue:** #532
**Created:** 2026-10-11
**Updated:** 2026-10-12
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0287, LUM-0322, LUM-0328, LUM-0333

## Problem

In a long meeting a person who has been quiet for a while can come back as a new speaker, and
stays one for the rest of the meeting.

Each live pass regroups the most recent turns only: 700 in an optimised build, fewer when passes
run slow. A person whose every line has left that window is recognised again only by one
remembered average of their voice, at the moment their first new line arrives, when the engine
has heard the least of them (`recall` in
`apps/desktop/src-tauri/src/speaker_engine/live_rows.rs`). If that one test misses, they get a new
speaker, and no later live pass compares the two again.

The smaller the window, the more often people leave it. A development build, the one run from
source, takes about 30 times longer per pass than an optimised one (measured on a public
meeting: 309 ms against 10 ms for a window of 700 turns, about 390 of which carried a voice), and
a slow pass shrinks the window (`PASS_BUDGET` and `MIN_WINDOW_UNITS` in
`speaker_engine/live_rows/runtime.rs`): to about 400 to 525 turns on an idle machine, and toward
the 120-turn minimum on one that is also running a call.

Measured on public meetings replayed with a live window of 60 turns (about five minutes of these
recordings): in two of three single sessions one of the four people was shown as two speakers,
each holding one to three minutes of their speech (177 s and 125 s; 273 s and 113 s), and wrong
speech rose by 4 to 5 points. With the full window the same sessions kept every person as one
speaker.

On the long meetings the damage is larger. With the same 60-turn window, four sessions of one
group joined into a meeting of over two hours showed 17% to 45% of speech under the right speaker
while recording, against 69% to 80% with the full window.

After LUM-0328 the pass at Stop decides the whole meeting again, so the saved meeting does not
depend on how small the live window was. The live view still shows the damage until Stop.

**User impact:** while a long meeting runs, a returning person shows as "Speaker N+1", the list
grows, and lines sit under what looks like the wrong speaker. It is most visible in the build
people test with.

## Goals

A person who comes back after any silence is shown under their own speaker while the meeting
runs, in a development build as well as an optimised one.

## Scope

### In scope

- The window a development build keeps: measure the pass time at each optimisation level and
  choose between a pass budget that fits an unoptimised build and building the engine's inner
  loops optimised in development.
- Recognising a returning person by their own earlier lines: each live pass also takes a few of
  the longest lines of every speaker who has left the window, so the pass's own grouping decides,
  and a second speaker given too early is absorbed once the evidence is in. Measure against
  retrying the remembered-voice test as the new group grows.
- Tests and the live testing runbook.

### Out of scope

- The pass at Stop (LUM-0328), the speaker bar while recording (LUM-0329), and any recognition
  threshold.

## Acceptance criteria

1. The window a development build ends with, before and after, is recorded for an idle machine.
2. On the long legs, with the full window and with a 60-turn window: no person is shown as two
   speakers holding a minute or more each while recording, or the cases left are named.
3. No replay run gains wrong-named speech; two people who sound alike stay two on the look-alike
   legs.
4. A live pass stays inside its time budget in an optimised build.
5. Tests pin the behaviour, an independent review approves, and the runbook says what an operator
   will see.

## Verification

The long legs at both window sizes, the 72-run replay bench and the library bench; focused tests
with undo checks; the full suite and both clippy forms; `pnpm ci:parity`; a native check on a long
public meeting in the development build.

## Notes

2026-10-11: Opened from the measurements of LUM-0328. Capabilities: the replay harness with the
long legs and its live-window setting, an independent reviewer at review time, the
writing-for-humans skill for owner-facing text.

2026-10-11: First measurements, one run each, with test-only settings that are not on `main`.
Speech under the right and the wrong speaker while recording:

- Live window of 60 turns, today: ES2004b 72.9% right and 23.4% wrong; TS3004c 76.6% and 18.4%;
  ES2004 joined (132 minutes) 41.9% and 54.2%; TS3004 joined (155 minutes) 16.7% and 72.7%.
- The same window when each live pass also takes six of the longest lines of every speaker shown
  before it: 84.5% and 11.9%; 78.1% and 15.0%; 80.1% and 13.5%; 68.7% and 16.4%. That is what
  the full window shows.
- Full window with eight such lines against none: within two points either way on all four.
- Only refusing to merge away a speaker who has lines outside the pass helps less: 84.4% and
  10.5%; 73.4% and 20.3%; 68.2% and 26.5%; 27.5% and 58.9%.

The pass at Stop in a development build, on the 143-minute meeting with the machine busy: 7.4
seconds unoptimised, 0.94 seconds with only the voice comparison loops built optimised, 0.17
seconds with the application built at the first optimisation level, 0.14 seconds fully optimised.
The cost of each option to an incremental build is not measured yet.

2026-10-12: Started, on a branch stacked on LUM-0333 (which is stacked on LUM-0328), because the
replay harness there can replay the app's own lines as the engine got them. The order of work:
first the earlier lines of every speaker in each live pass (the first measurement's lead), built
on the current code with tests, then measured on the long legs at the full window and at 60
turns over three cuts each, on the 72-run bench and on the library bench; then the window a
development build keeps, where the choice is between building the application at the first
optimisation level in development, building only the voice comparison loops optimised, and a
pass budget that fits an unoptimised build, decided on pass time and on what each costs an
incremental build. Capabilities chosen at the start: the replay harness with the long legs and
its live-window setting, the driven native lane for the check in a development build, the
writing-for-humans skill for owner-facing text, and an independent reviewer (a separate
general-purpose agent given the reviewer brief) at review time.
