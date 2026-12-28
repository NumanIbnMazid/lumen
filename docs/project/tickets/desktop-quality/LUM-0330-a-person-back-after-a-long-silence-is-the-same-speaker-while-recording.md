# LUM-0330: A person back after a long silence is the same speaker while recording

**Status:** In Review
**Issue:** #532
**Landed:** fc61cd310c46ee0591d9c10ff7f4f611cc3a4dbd
**Created:** 2026-10-11
**Updated:** 2026-10-23
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0287, LUM-0322, LUM-0328, LUM-0333, LUM-0340, LUM-0341, LUM-0343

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

## Plan

1. `apps/desktop/src-tauri/src/speaker_engine/live_rows.rs`: each live pass takes a few earlier
   lines of every speaker shown before its window (`run`, `earlier_units`, `settle_pass`), with
   tests. Measure on the long legs.
2. The same file and `speaker_engine/row_attribution.rs` (`Opts`): the window a pass keeps once
   a meeting has outgrown one, chosen by measurement on the lines the app saves
   (`speaker_engine/live_rows/eval.rs` holds the bench switches).
3. Undo checks, the 72-run bench, the look-alike legs, the library bench, pass times.
4. `docs/guides/11-LIVE-DESKTOP-TESTING.md`: what an operator sees in a long meeting.
5. A driven run of a public meeting in a development build, before and after, read from the
   capture of LUM-0333 (`speaker_engine/live_rows/stop_capture.rs`).
6. Independent review, pull request stacked on LUM-0333.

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

2026-10-13: What was built, and why this form.

Each live pass used to regroup the most recent turns only, and a person whose lines had all
left that window was recognised again by one remembered average of their voice or not at all.
Now:

- Once a meeting no longer fits one pass, every live pass takes 120 turns in all (about four
  minutes of a meeting as a speech service cuts it): the most recent ones, and beside them a
  few earlier lines of every speaker shown before those. The earlier lines are up to six a
  speaker, the lines each was heard longest on, dealt one speaker at a time, and never more
  than a third of the pass, so a pass holds at least the 80 most recent turns. A returning
  person is grouped with their own earlier lines by the same grouping that decides everything
  else, and the speaker they had before keeps the group, so the lines of their return change
  and not the hour before them.
- A speaker with lines outside the pass and none of their earlier lines placed in it is never
  merged away by it. Two speakers the engine heard change from one to the other at least once
  are not merged on the strength of earlier lines, unless they were also heard as one person
  both more often and at least ten times, which is the rule a live pass already uses inside
  its window. Nor is a speaker the reader named merged away that way.
- A speaker who is in a pass only by their earlier lines keeps the name the voice library gave
  them and the voice the engine remembers for them: neither is decided again from six lines.
- A meeting that fits one pass (about 700 turns, about 24 minutes in an optimised build) is
  decided exactly as before. The pass at Stop is untouched.

Why a small window, when the first plan was only to add earlier lines to the window as it was.
Measured on the lines the app itself saved for a two-hour public meeting (ES2004 a to d, four
people; three captures) and a 39-minute one (two captures), replayed on the audio file's clock
(LUM-0333). "Today" is the live pass as it is on `main`; the number is how many turns a pass
may regroup: 700 in an optimised build, about 257 where a development build on an idle machine
ended its two-hour run, 120 the smallest it shrinks to on a busy one. Speech under the right
speaker and a wrong one while recording, and how many times a line changed speaker:

| Lines | Today, 700 | New, 700 | Today, 257 | New, 257 | Today, 120 | New, 120 |
| --- | --- | --- | --- | --- | --- | --- |
| Two hours, capture 1 | 87.4 / 6.6, 2,146 changes | 87.6 / 5.7, 699 | 72.8 / 21.0 | 87.8 / 5.3, 331 | 25.3 / 69.2 | 87.8 / 5.4, 312 |
| Two hours, capture 2 | 87.3 / 6.5, 1,518 | 87.3 / 5.9, 436 | 64.7 / 29.6 | 87.5 / 6.1, 370 | 38.3 / 55.8 | 87.9 / 5.7, 340 |
| Two hours, capture 3 | 88.1 / 6.5, 1,537 | 87.4 / 5.9, 528 | 42.2 / 52.4 | 87.8 / 5.7, 389 | 31.1 / 63.4 | 88.0 / 5.6, 375 |
| 39 minutes, capture 1 | 90.6 / 5.8, 160 | 92.3 / 4.4, 113 | 92.2 / 4.5 | 92.4 / 4.5, 87 | 75.4 / 21.2 | 92.4 / 4.5, 81 |
| 39 minutes, capture 2 | 91.4 / 4.2, 153 | 91.4 / 4.1, 129 | 91.9 / 4.5 | 92.1 / 4.3, 92 | 46.7 / 49.9 | 92.2 / 4.3, 93 |

What the table says:

- Today the live view depends entirely on the window. In the window of a development build a
  two-hour meeting shows 25% to 73% of speech under the right speaker while it records, and up
  to 28 speakers at one time or another for the 4 people. On `main`, where the pass at Stop is
  refused for a long meeting, that is also what was saved. This is the 2026-10-11 report.
- With the change the window no longer matters: 87% to 88% right on the two-hour lines and 91%
  to 92% on the 39-minute lines at every size, so a development build shows what an optimised
  one shows.
- In an optimised build wrong speech is lower on all five (by 0.1 to 1.4 points) and lines
  change speaker a third as often on the two-hour meetings. One capture goes the other way on
  right speech: capture 3 at 700, 88.1% to 87.4%, with the difference under nobody, not under
  a wrong speaker.
- What is saved at Stop is the same in every column.
- A pass over the small window costs about a tenth of a pass over 700 (1.9 ms against 17.7 ms
  in the middle, on a loaded machine).

The small window from the first minute, for every meeting, was measured too and not chosen. On
the two-hour lines it is the steadiest of all (312 line changes, 6 speakers ever shown), but on
the 18 short whole meetings of the replay bench 15 were worse than today on some measure (more
name changes on 12, up to 1.4 points more wrong speech on 7), and the rule for this ticket is
that no run gets worse. Switching to it only when a meeting outgrows a pass leaves every
meeting that fits one pass exactly as it is.

One thing a development build will show that it did not show before: on a short meeting where
the full window merges two people who sound alike, the small window now shows that merge too,
as an optimised build already does and as Stop saves it. Today's small window keeps such a
pair apart only because it splits everybody.

2026-10-13: Blocked. The build cache and the public evaluation audio this work is measured
with were removed from the machine while a run was in progress, together with the run's local
record and bench tools. Who removed them is not known; the owner has been asked. No code is
lost: the branch holds everything, including the answers to an independent review that asked
for changes (the last small commit is not compiled yet). What cannot be done until the cache
and the audio are back, and until the owner says how much disk may be used: building and
testing the last commit, the undo checks again, every bench again with the reviewed code (the
tables above were measured before the review's changes), the run through the app in a
development build, and the pull request. The review's own list of what the acceptance criteria
still ask for (the window before and after, the measure criterion 2 names, the look-alike legs
at a small window, the longest pass) is also still open.

2026-10-13 (later): No longer blocked. The removal was the owner's, to free a disk that the
agent's own build folders had filled (LUM-0339); the owner said to continue. LUM-0328, LUM-0333
and LUM-0335 have merged, and this branch now sits on `main` as it is after them (its own
change is the same, checked line for line outside the status board). The last commit compiles
and the speaker engine's tests pass on it ("752 tests run: 752 passed"). Still to do, in this
order: the undo checks on the reviewed code, the public evaluation audio back in the cache,
every bench again, the run through the app, the review's list on the acceptance criteria, a
second review, the gates, the pull request.

2026-10-13 (evening): Measured again with the reviewed code (commit 4e188788), as far as the
machine has been free. The owner was trying the app for most of the evening, and while their
app runs no bench of mine does.

Tests and undo checks. The speaker engine's tests pass on the reviewed code ("753 tests run:
753 passed"). Of the 36 small changes that each undo one rule, 35 made a test fail and one did
not: counting an earlier line the pass cannot place among the lines that stand for a speaker.
The test written for that rule never reached it. It took the voice away from the first
person's lines, and a line with no heard audio is never taken into a pass at all. A line is in
a pass and unplaced when the pass holds too little of it: a long line cut into units of which
the pass takes a minority. The new test builds exactly that, and with it all 36 make a test
fail.

The app's own lines, at four windows. Only one of the three two-hour captures survived the
removal of the cache (capture 1 above: 4,518 lines on the file's clock), so this is one run per
cell, not three. Speech under the right speaker, a wrong one and nobody while recording, then
how many times a line changed speaker:

| Window | Today | This change |
| --- | --- | --- |
| 700 | 87.9 / 5.8 / 6.3, 1,959 changes | 87.2 / 5.6 / 7.2, 621 |
| 257 | 63.3 / 30.2 / 6.6, 1,360 | 86.8 / 5.5 / 7.7, 364 |
| 120 | 21.2 / 72.8 / 6.1, 1,883 | 86.7 / 5.8 / 7.4, 343 |
| 60 | 25.0 / 68.4 / 6.6, 1,921 | 87.9 / 5.5 / 6.6, 166 |

At Stop all eight runs end the same: 87.3% right, 5.8% or 5.9% wrong, 4 speakers for the 4
people. The first speaker a line shows is the right one for 92.9%, 76.1%, 27.5% and 14.6% of
speech today, and for 93.1% to 93.4% with the change. These agree with the table measured
before the review's changes. One thing reads differently from the earlier table: at the full
window, right speech is 0.7 points lower with the change on this capture (87.9% to 87.2%), all
of it under nobody; wrong speech is lower.

Acceptance criterion 2, by its own measure, on the same eight runs: the minutes, of 133, in
which some person is shown as two speakers that each hold a minute or more of that person's
speech (in brackets, with a bar of 20 seconds):

| Window | Today | This change |
| --- | --- | --- |
| 700 | 1 (69) | 0 (6) |
| 257 | 4 (25) | 0 (0) |
| 120 | 91 (96) | 0 (0) |
| 60 | 110 (121) | 0 (0) |

Folds while recording (one speaker merged into another), and the lines they moved that no pass
had decided: 97 folds moving 214 lines today at the full window, 26 moving 12 with the change;
at 120, 79 moving 4,526 against 14 moving 4. So "lines change speaker a third as often" in the
earlier note holds when the lines moved by folds are counted too: 2,173 against 633 at the
full window.

Acceptance criterion 1, the part before. The run of today's live passes through the app on an
idle machine (a development build of commit 3227cdff, the 39-minute public meeting) was read
before its capture was lost with the cache: the window was 700 until minute 12, 393 at 16, 220
at 20 and 24, and 343 at the end; a pass took 65 ms in the middle and 123 ms at most; up to 10
speakers were on the lines at once; the saved meeting was 91.2% right and 5.2% wrong with 4
speakers shown. The run of the change has to be made again.

Still open, in this order: the reference-timed long legs at the full window and at 60 (seven
legs, three cuts; two legs are part done); the 72 short runs, of which 48 can run now and 24
need the vendor captures taken again (10.7 minutes of public audio through three vendors); a
pass time from one quiet single run, because the times above were taken with eight replays at
once; the run through the app; the review's list on how the acceptance criteria are worded;
a second review; the gates; the pull request.

2026-10-13 (night): A second review asked for changes, and it was right. A fresh reviewer read
the whole change without building it and wrote five tests for what it doubted. Run as
written on the reviewed code (commit 4e188788), three of them failed as it said they would:

- Two people who sound alike, one of them quiet. The quiet one's earlier lines stood for all
  of their history. Put in one group with the lines of the one who was talking, they took the
  group, and every line the talker said came up under the quiet one's speaker. A change of
  voice heard between the two only stopped the fold of one speaker into the other, not this
  vote. The existing test covered the case where the quiet one had said less than the talker.
- The same pair with both quiet, one of them coming back under a new speaker: the new speaker
  was folded into whichever of the two had said more, so the return could be put under the
  wrong person, where today's live view leaves it as a second speaker.
- One line of a return showing a speaker the reader had named was enough to make the
  returning person's earlier lines weigh only as themselves, so the speaker given on the
  return took the group and the forty lines before it changed speaker.

All three are a wrong speaker on a person's lines while recording, which is the error this
work exists to remove. What was done (commit 369dc2e7):

- Speakers the engine has heard change from one to the other are two people for every part
  of a live pass that takes earlier lines. A group that holds earlier lines of two of them is
  parted: each keeps their own earlier lines, and every other line of the group goes with the
  one whose earlier lines it sounds most like. A group the voice library named is left whole.
- In the vote for whose a group is, a speaker's earlier lines weigh only as themselves when
  the lines the pass decides in that group mostly show a speaker heard apart from theirs
  (four fifths of the line time that shows anybody). This covers the case where the talker
  has no earlier lines in the pass to part the group by. Those lines then keep the speaker
  they show, as they do today.
- The same share is asked of a name the reader gave before an unnamed speaker's earlier
  lines give way to it, so one stray line decides nothing.
- A fold between two speakers heard apart is still refused, from the same reading.

The cost, not yet measured: one person shown as two speakers, between whom the engine once
heard a change of voice by mistake, is no longer brought together line by line while
recording when one half has gone quiet. The pass at Stop still does it. The benches below
will show how often that happens. (A second cost was named by the third review, below.)

The review's smaller points are taken too: a test whose name claimed a case the code never
reaches is replaced by one in the shape the app builds (an earlier line the pass took and
placed nowhere); two missing size checks; three comments that said more than the test under
them; the two figures of 120 (the size of a pass after a meeting outgrows one, and the
smallest window a slow machine shrinks to) are now tied by a check at build time; the reasons
for two constants are written down, with the admission that neither was measured; the
runbook says a pass is 120 turns in all with at least 80 recent ones, that the switch holds
for the rest of the recording, and what look-alikes should show. Its reading of the other
claims found them sound: a meeting that fits one pass is decided as before, the pass at Stop
is untouched, the test switches cannot reach a shipped build, and nothing in a pass grows
faster than the meeting does.

Found on the way: the stricter lint (`cargo clippy -- -D warnings`) failed on this branch as
committed, on two over-long tuple types from the first commit. It had not been run here
since. Fixed with a small struct; both lint forms pass.

Tests after the fix: the reviewer's five are kept (one strengthened to say where the return
goes), with four more that pin each new rule by itself. The speaker engine's tests: "759
tests run: 759 passed". The whole suite: "2325 tests run: 2325 passed, 78 skipped". Undo
checks: 45 small changes that each undo one rule of this ticket, the new ones among them,
each make at least one test fail (36 before).

Every figure for "this change" in the notes above was measured before this fix and has to be
measured again. The bench queues were stopped and started again from nothing on the fixed
code: the short runs first (they hold the look-alike meetings), then the lines the app saved,
then the long legs. Still open after those: a pass time from one quiet single run; the 24
short runs that need vendor captures; the run through the app; a third reviewer on what
changed since the second, this time able to run the tests; the gates; the pull request.

2026-10-13 (late): The run through the app, and a third review that again asked for changes.

The run, for acceptance criterion 1. A development build, the registered public ES2004b (39
minutes), managed Soniox, nobody enrolled, an idle machine with nobody at it. "Before" is the
run of today's live passes recorded earlier (commit 3227cdff); "after" is the first fix
(commit 369dc2e7), 17:44Z to 18:23Z. Scores are on the audio file's clock (the app ran 3.2 s
ahead of it).

| | Before | After |
| --- | --- | --- |
| Window a pass may regroup | 700 until minute 12, 220 at the lowest, 343 at the end | 700 throughout |
| Lines a pass took | the window | up to 413, then 120 from minute 22 on |
| A pass took: median, nine in ten under, longest | 65, 93, 123 ms | 20, 74, 99 ms |
| Saved at Stop: right, wrong, speakers shown | 91.2%, 5.2%, 4 | 91.2%, 5.1%, 4 |
| The lines just before Stop: right, wrong | not kept | 90.2%, 6.7% |
| Most speakers on the lines at one time | 10 | 14 |

A development build on an idle machine no longer shrinks its window, because once a meeting
outgrows one pass a pass costs a fraction of what it did, and what was saved is unchanged.
The 14 speakers on the lines at the end are the 4 people and 10 that hold 1 to 7 seconds
each (33 seconds together), all under the bar for being listed. That is more small speakers
than before, and the third review found one way the first fix made them. The run has to be
made once more with the final code.

The third review read the first fix alone, again without building, and wrote six tests. Run
as written on commit 369dc2e7, five failed as it said:

- The parting of a group fired far too easily. It asked only that a group hold earlier lines
  of two speakers heard apart, and nearly every two people in a meeting have been heard
  apart. So one earlier line shown under the wrong speaker long ago, which a pass rightly
  groups with the voice it really is, was enough to part an ordinary talker's group and to
  make a speaker nobody is. In its test a speaker "S1" appeared although nobody new spoke.
- A line the reader had moved to another speaker made that speaker a party to the parting,
  with the first speaker's own turn as its voice.
- Two halves of one person, never heard apart from each other, were parted when both had been
  heard apart from a third speaker in the group.
- The rule in the vote gives up one case the change used to get right: a return that came up
  under a wrong speaker who has no group of their own in the pass stays there until Stop.
- The parting had only been tested on exact copies of two voices.

What was done:

- A group is parted only when it is home to two speakers heard apart: it holds four fifths of
  the line time of the earlier lines of each that the pass placed anywhere. A stray earlier
  line parts nothing, and a speaker whose earlier lines are scattered has no home.
- In a parted group a line that already shows one of the two stays with that one, whatever
  it sounds like. What a line shows was decided while the engine could hear the two apart;
  the pass cannot, so it has nothing better to go by. Only lines that show neither (a new
  speaker's, or nobody yet) are placed by voice. This also answers the last point: a talker's
  lines no longer depend on sounding closer to their own six earlier lines than to the other
  speaker's.
- A line the reader moved says nothing in the parting. Speakers not heard apart from each
  other share a part.
- In the vote, "mostly" is now four fifths of all the line time the pass decides in the
  group, not of the part of it that shows somebody, so a few lines among many that show
  nobody yet decide nothing.
- The case given up is kept as a test that says so: a return of which most lines show a
  wrong speaker heard apart from the right one, where that speaker has no earlier lines in
  the pass, keeps what it shows until Stop, as it does today. The pass cannot tell this from
  a look-alike who is talking, and a wrong name on the look-alike's lines is the worse error.
- The bench harness now counts the live passes that parted a group and the lines those put
  in a new group, so the benches say how often the rule acts on meetings with and without
  look-alikes.
Its smaller points are taken as well (comments that claimed more than the code does, a doc
line with a measurement that predates the fix, per-pass work that copied more than it
needed).

After this second fix: the speaker engine's tests, "766 tests run: 766 passed"; the whole
suite, "2332 tests run: 2332 passed, 78 skipped" (one of three runs marked an untouched test
of this file as leaky, which is not a failure; it did not come back and its cause is not
established); both lint forms pass; 48 undo changes, each failing at least one test. The
third reviewer's six tests are kept, the fifth the other way round as described.

Still open, in this order: the benches on this code, from nothing (the short runs with the
look-alike meetings at a small window among them, the lines the app saved, the long legs),
each with the count of parted groups; a fourth reviewer on what changed since the third, this
time running the tests; the run through the app once more; a pass time from one quiet single
run; the 24 short runs that need vendor captures; the gates; the pull request.

2026-10-13 (night, later): A fourth review, and the parting is gone.

The fourth reviewer read the second fix alone and wrote six tests. Run as written on that
fix (commit 044787d8), four failed as it said:

- One earlier line placed in a group counted as its speaker's home, being all of what the
  pass had placed for them. A person who only says short things, with one long line of
  somebody else's voice shown under their speaker, parted that somebody's group again.
- The parting acted before the vote and undid what the vote alone gets right. A new line of
  a talker, showing nobody yet, was placed by voice between two voices the model takes for
  one, and then kept there. And a part that held only a quiet speaker's earlier lines took
  that speaker's name off the lines they were saying elsewhere in the pass, which then got a
  new speaker.
- Asking four fifths of everything a pass decides in a group let a look-alike with three
  shown lines and one just said lose all four to the quiet one's history.

Four rounds had each found something real in a step added to answer the round before, so the
step was taken out instead of mended. What replaced it is one rule about when an earlier
line says anything (commit and tests below). An earlier line counts in the vote only when:

1. its group is its speaker's home: at least two of that speaker's earlier lines are there,
   holding four fifths of the line time of all the earlier lines the pass took for them;
2. that group is not also home to a speaker the engine has heard apart from its own;
3. the speaker that the window's lines in the group mostly show was not heard apart from
   its own.

Where an earlier line does not count, its group is decided on the lines of the window alone,
which is exactly what a pass does today. Nothing is split, no voices are compared outside the
grouping, and no speaker is made. So each way the rule can be wrong ends in what `main` shows
now, not in something new:

- A stray earlier line (shown under the wrong speaker long ago) says nothing anywhere, and
  costs the speaker whose group it is in nothing.
- Two people who sound alike, heard apart: a return of either that shows nobody yet, or a
  new speaker, is decided as today (it stays a second speaker until Stop). A test checks
  this line for line against a pass without earlier lines.
- A quiet speaker's earlier lines never take lines the window shows under a speaker heard
  apart from them, however few those lines are.

What is given up, said plainly: a return that came up under a wrong speaker heard apart from
the right one is not put right while recording, and one person shown as two speakers between
whom a change of voice was once heard by mistake is not brought together while recording.
Both are today's behaviour and both are put right at Stop; a test runs the first to Stop,
with and without earlier lines. The pass cannot tell either from the look-alike case, and a
wrong name on a look-alike's lines is the worse error.

Two protections stay, each now with a test of its own: a pass that took earlier lines never
folds two speakers heard apart into one, and a speaker whose earlier lines all say nothing
is not folded on the strength of their lines in the window. A name the reader gave takes a
group when four fifths of what its lines show is the reader's names; lines that show nobody
yet do not count against a name.

The bench harness prints, for every run, how many live passes had an earlier line that said
nothing and how many such lines in all.

After this: the speaker engine's tests, "768 tests run: 768 passed"; the whole suite, "2334
tests run: 2334 passed, 78 skipped"; both lint forms pass; 48 undo changes, each failing at
least one test. Every test written by the three reviewers passes; two of them, which
recorded behaviour the new rule gives up on purpose, now say what it does instead.

Measured so far on the code before this last change, and to be measured again: on the 48
short runs at the shipped window nothing differs from today, and today's passes with the two
new settings off are `main`'s passes run for run (0 of 48 differ against `main`'s own
binary). A single two-hour replay alone on a quiet machine: the longest live pass took 4.8
ms against a budget of 120 (median 1.1), which is acceptance criterion 4.

Still open, in this order: the benches on this code; a fifth reviewer on the rule as it now
stands; the run through the app once more; the 24 short runs that need vendor captures; the
gates; the pull request.

2026-10-13 (near midnight): A fifth review, of the rule as it stood and of the whole branch.

It asked for changes again and wrote six tests; run as written on the rule's first form
(commit eaedb26d), all six failed as it said. The points, and what was done:

- An earlier line that said nothing was still a line of the pass, so its speaker counted as
  present, and a speaker who is present is not looked for among the remembered voices. A
  return that showed nobody then got a new speaker where `main` brings the old one back. So
  "as today" was not true. Now a line that says nothing, like one the pass placed in no
  group, is left out of the pass altogether, and its audio out of its group's voice. Three
  of the reviewer's tests compare a pass with and without earlier lines and now pass.
- A look-alike with no home in the pass (too little said before the window to have earlier
  lines, or lines that are scattered), whose return shows nobody, was put under the quiet
  speaker whose home the group is. This is as old as the change itself. A fourth condition
  answers it: an earlier line says nothing when the window's lines in its group fit the
  voice the engine remembers for a speaker heard apart from the line's own. The reviewer's
  test could not pass as written, because its meeting gives the engine no remembered voice
  for the look-alike; with one, as the engine has for every speaker it has shown, the return
  is decided line for line as without earlier lines.
- "At least two lines" counted lines, and the lines of one turn share one piece of audio. A
  home now needs earlier lines over two turns.
- The voice remembered for a talker included the silent lines of somebody else in the same
  group. It no longer does.

So an earlier line counts when four things hold: it is in its speaker's home; that home is
not shared with a speaker heard apart; the window's lines there do not mostly show such a
speaker; and they do not fit such a speaker's remembered voice. The bench harness counts the
lines left out under each.

A first count, on the rule's first form and the two-hour public meeting (four people who do
not sound alike): no line was ever left out for a shared home or for the window's lines.
All that were left out had no home: about an eighth of the speakers a pass took earlier
lines for at the full window, a fifth at a window of 257, none at 60. Which speakers those
are is not known yet. The live figures did not move (86.7% right at 257).

After this: the speaker engine's tests, "776 tests run: 776 passed"; the whole suite, twice,
"2342 tests run: 2342 passed, 78 skipped"; both lint forms pass; 55 undo changes, each
failing at least one test. Every test written by the four reviewers passes, three of them
changed to say what the rule does on purpose.

Still open, in this order: the benches on this code; a sixth reviewer; the run through the
app once more; the 24 short runs that need vendor captures; the gates; the pull request.

2026-10-13 (midnight): A sixth review. Not ready, and the next step is a change of shape.

The sixth reviewer read the code as it stands (commit ba348de0) and wrote six tests; run as
written, all six failed as it said. What it found:

1. A fault brought in by the last answer: an earlier line the reader had fixed (every line a
   speaker has when the reader renames them) was exempt from the four conditions. It still
   voted, still made its speaker count as present, and stayed in its group's voice. A look-
   alike's return was put under a quiet speaker the reader had named.
2. Earlier lines that count can take their own speaker off the lines that speaker is saying.
   When a talker's earlier lines form a group apart from their lines in the window, that
   group weighs as the talker's whole history, the speaker goes to it, and the lines being
   said get a new speaker. No condition looks at this, because nobody else is involved. The
   fourth review had named it for the parting; the guard was never added.
3. The earlier lines come out of the window's share, so a pass with them decides up to a
   third fewer lines. A speaker whose last lines sit in that share is matched by those lines
   today; with earlier lines that are silent, only the remembered voice is left, and for two
   people who sound alike that cannot tell them apart. So "as today" is not exact.
4. The remembered-voice condition asks a higher score than the grouping asks before it puts
   a short line in a group, so a short first line of a returning look-alike can slip between
   the two.
5. The grouping and the library's names are made before any line is left out, with every
   earlier line in them. A line left out afterwards can still have joined two groups of the
   window, or changed which group a short line went to.

Its closing point is the one to act on. Six rounds have each found a way round a list of
exceptions to "earlier lines stand for a history". The property wanted (never worse than a
pass without earlier lines) holds by construction if the order is turned round: decide the
window first, exactly as today, and then let earlier lines do only two things:

- give a speaker to a group of the window that would otherwise be recalled by a remembered
  voice or get a new speaker;
- fold into an older speaker a speaker first shown after that older one went quiet.

A look-alike who was in the meeting while the quiet speaker still talked is never such a
speaker, so this needs no "heard apart" test at all, and no line that shows anybody can be
moved by an earlier line. It gives up joining two long-standing halves of one person while
recording, which the present conditions mostly give up as well.

That is a rewrite of how a pass with earlier lines settles its groups, and it is not
written. The branch as pushed (code at commit ba348de0) is NOT fit to merge: it has the five
open points above, the first of them a plain fault. No pull request is opened.

What the measurements on commit ba348de0 say all the same, because the redesign has to keep
them. The lines the app saved for the two-hour public meeting, on the file's clock; speech
under the right speaker, a wrong one and nobody while recording, and lines that changed
speaker:

| Window | Today | This code |
| --- | --- | --- |
| 700 | 87.9 / 5.8 / 6.3, 1,959 changes | 87.1 / 5.6 / 7.4, 634 |
| 257 | 63.3 / 30.2 / 6.6, 1,360 | 86.6 / 5.5 / 7.8, 449 |
| 120 | 21.2 / 72.8 / 6.1, 1,883 | 86.7 / 5.4 / 7.8, 432 |
| 60 | 25.0 / 68.4 / 6.6, 1,921 | 87.5 / 5.6 / 6.9, 230 |

Saved at Stop: 87.3% right and 4 speakers in all eight runs. Acceptance criterion 2 by its
own measure (minutes of 133 in which a person is shown as two speakers of a minute or more
each; in brackets with a bar of 20 seconds): today 1 (69), 4 (25), 91 (96) and 110 (121) at
the four windows; this code 0 (6), 0 (0), 0 (0) and 0 (2). Earlier lines left out, of 7,941
live passes at the full window: in 6,010 passes, 33,274 for no home and 42,162 for a rival's
remembered voice; never for a shared home or for the window's lines. So on four people who
do not sound alike the remembered-voice condition acts in three passes of four and costs
nothing that shows in these figures. Whose remembered voices set it off is not established.

The other long meetings finished after that paragraph was written, and they change the
picture. Seven public meetings with the reference's own line times, three cuts each (21
runs), live view while recording, means over the runs:

| | Right | Wrong | Lines that changed speaker |
| --- | --- | --- | --- |
| Today, window 700 | 59.6% | 26.2% | 2,594 |
| This code, window 700 | 60.6% | 24.5% | 1,141 |
| Today, window 60 | 49.0% | 39.1% | 900 |
| This code, window 60 | 64.8% | 21.2% | 729 |

What is saved at Stop is the same in all 21. But at the full window, which is what an
optimised build runs, this code shows MORE wrong speech than today on 6 of the 21 runs, and
not by little: 14.5% to 23.0% on the two-hour ES2004 meeting, 33.6% to 45.4% and 33.3% to
45.2% on two others. That breaks acceptance criterion 3 by itself.

It is the last answer that did it, not the idea. On the two of those runs that were also
measured on the form before it (commit eaedb26d), that form was better than today: 12.9%
wrong against 14.5%, and 19.6% against 33.6%. The difference between the two forms is that a
line left out is now left out of the pass altogether, so that its speaker can be brought
back by the remembered voice "as today". But "today" at the same pass size is today's SMALL
window, which is the bad case this ticket exists for: where many earlier lines are left out
(on these runs 55,000 to 118,000 for no home and 15,000 to 25,000 for a shared home), the
pass falls back to a window of about a hundred lines with recall, not to the 700 lines an
optimised build has today. The fifth review's demand was right as logic and wrong as a
fallback, and I did not run the long legs between the rounds, so nothing showed it until
now.

So the rewrite has two requirements, not one: what the sixth review asks (the window first,
earlier lines only for a group that would otherwise be recalled or new), and that the window
decided first is as large as the machine affords, as it is today, so that the floor is
today's optimised build and not today's slowest one. And every step of it is measured on
these 21 runs before the next review, not after.

Still open, in this order: the rewrite described above, keeping every test the six reviewers
wrote (those that record a behaviour given up on purpose stay as they are); its own review;
the benches on it, with a leg in which the reader renames a speaker, which no bench has; the
run through the app; the 24 short runs that need vendor captures; the gates; the pull
request.

2026-10-14: The measured form. What the long runs decided, and what the branch is now.

**In short.** The live view keeps the form the fourth review left (commit eaedb26d), with two
small fixes from the fifth and sixth reviews. The two rules the fifth and sixth reviews added
on top of it are out: each, measured on its own, put far more speech under a wrong speaker on
some long meetings. On the 21 long reference runs the form now gives exactly what the fourth
review's form gave, at each window the app can run and at the bench's stress window, and far
less wrong speech than today.

**First, a correction.** Earlier notes measured the live view at a window of 60 lines and
called it what a slow development build ends up with. That was wrong: the app never shrinks the
live window below 120 lines (`MIN_WINDOW_UNITS` in `live_rows/runtime.rs`, the same on `main`),
and on this branch every pass of a meeting that has outgrown one is 120 lines at any window of
120 or more. So 120 is the slowest case the app runs, 700 is an optimised build on a quiet
machine, and 60 is a stress setting of the bench, below anything the app does.

**The rule, written down before the numbers.** The base is the fourth review's form
(commit eaedb26d). A form is taken only if, on the 21 long runs at 700 and at 120 each, its mean
wrong speech is not above the base's by more than 0.3 points and no run is above the base's by more
than 1 point. At 60 the same is reported; a form that fails at 60 is taken only if no form passes at
all three windows (the base itself always does). Among the forms taken, the one that keeps more of
the reviewers' tests as they wrote them, then the one with fewer changes since the base.

**The form the lab chose at 700 failed at 60.** A lab at the full window chose the code of
commit ba348de0 with three changes (commit 7d5e7ef2). At 60 it was worse than the base on four
runs, one by 26.5 points (12.0% of the speech under a wrong speaker against 38.5%). It differs
from the base in four things, and each was switched off alone and in groups on the four runs it
lost (live wrong speech, %):

| Run | Base | That form | Only the voice rule | Only the voice mask | Only the other two |
| --- | --- | --- | --- | --- | --- |
| ES2002 abcd, cut 100 s, 2 | 12.0 | 38.5 | 52.4 | 38.3 | 12.0 |
| ES2004 abcd, cut 100 s, 1 | 19.5 | 26.1 | | | 19.5 |
| TS3004 abcd, no cut | 17.2 | 25.3 | | | 17.2 |
| TS3004 abcd, cut 100 s, 2 | 22.4 | 33.3 | | | 22.4 |

- The voice rule (the sixth review's answer to its finding 1): an earlier line said nothing when
  the window's lines in its group fitted the voice remembered for a speaker heard apart from its
  own better than its own. By itself it put 40 points more of the speech under a wrong speaker
  on the worst run.
- The voice mask: a group's remembered voice left out the audio of earlier lines that said
  nothing. By itself, 26 points more on the same run.
- The other two (an earlier line placed in no group counts with the lines outside the pass,
  the sixth review's last test; a home needs two units, not two lines, the fifth review's)
  changed nothing at all on any run.

**The form now** is the base with those two harmless fixes, and without the voice rule and the
voice mask. Live wrong speech (%), mean over the 21 long runs, and right speech in brackets:

| Window | The fourth review's form (base) | This form | The lab's choice | Today |
| --- | --- | --- | --- | --- |
| 700 lines (an optimised build) | 16.4% (68.6%) | 16.4% (68.6%) | 16.1% (68.8%) | 26.2% (59.6%) |
| 120 lines (the slowest the app runs) | 16.2% (69.3%) | 16.2% (69.3%) | not run (out at 60) | 30.3% (57.4%) |
| 60 lines (the bench's stress setting) | 15.7% (69.6%) | 15.7% (69.6%) | 18.4% (66.9%) | 39.1% (49.0%) |

At 700 this form is better than today on every one of the 21 runs. At 60 it is worse than today
on one run (TS3004 c, no cut: 21.2% against 18.4%), as the base was.

It equals the base on every one of the 21 runs at every window, run for run, flips included. On
the app's own lines of a two-hour meeting (the one run whose line times come from the app), the
base shows about 87% of the speech under the right speaker and 5.5% under a wrong one at 700, 120
and 60 lines alike, where today shows 5.8%, 72.8% and 68.4% under a wrong one; this form shows
5.5% under a wrong one at all three (87.5%, 87.0% and 87.9% under the right one).

**What it costs, by name.** Five reviewers' tests became records of what the form does, each
with the measurement that decided it; four tests of the removed rule's limits went with it:

- A look-alike who said too little before the window to have earlier lines of their own comes
  up under a quiet speaker's name until Stop (this note said "until a later pass or Stop"; the
  seventh review found no later live pass changes it)
  (`a_look_alike_with_no_home_shows_under_the_quiet_one_until_stop`), also when the reader named
  the quiet speaker (`a_look_alike_shows_under_a_quiet_speaker_the_reader_named_until_stop`, the
  sixth review's first test).
- A talker's remembered voice takes in some of a quiet look-alike's audio, 0.97 alike their own
  instead of 1.00 (`a_talkers_remembered_voice_takes_in_a_quiet_look_alikes_earlier_lines`,
  the fifth review's test; `a_talkers_remembered_voice_takes_in_a_quiet_speaker_the_reader_named`,
  the sixth review's fifth), and a group's voice takes every unit placed in it, also from a line
  placed nowhere (`a_groups_voice_takes_every_unit_placed_in_it_from_a_line_placed_nowhere_too`).

The 21 runs name nobody, so they cannot measure a rule for named speakers alone; that, and a
narrower form of either rule, is LUM-0340 (#548). (Corrected after the eighth review: this said
the bench cannot name a speaker. It can name one part way through, `LUMEN_LRA_RENAME_AT_MS`.)

**Checks on this form.** 781 speaker engine tests pass, twice; the 51 undo checks of this form
each fail a test; CI's clippy has no warning in the changed files; rustfmt and the privacy scan
are clean. The 48 short runs that can run give today's numbers at the shipped window (the next
note).

Still to do: the seventh review, the run through the app on the development build, the gate,
the pull request.

2026-10-14 (evening and night): The seventh, eighth and ninth reviews, the run through the app,
and each acceptance criterion counted.

**In short.** A seventh reviewer found two real faults in the measured form and asked for
changes. The second is fixed, with the smaller points (commit 798dd213). The fix for the first
put more speech under a wrong speaker on some long runs, so it came back out (commit bb34a374)
and the case is recorded as left. An eighth reviewer found that the second fix was not complete:
a name the reader gives a returning person soon after the return can still lose the person's
next lines while recording. Both fixes it offered were built and measured on long meetings where
the bench names a speaker (the one shown most, never a return's), and each put one run more than
a point further under a wrong speaker while recording, so neither is taken (commit 4541743b): the
case is recorded and the runbook says so. A ninth reviewer found the code right and this note
wrong in one place: what Stop saved on those runs is not the same for every form, and the first
fix saved a better meeting on two of the six. That, and three things the comments did not say,
are corrected (commit 15850ed5), its five tests are in, and LUM-0343 (#555) measures the case
where it happens, while recording and at Stop. Which vote to keep for a group a name leads is
the owner's decision. The run through the app with the final code saved what earlier runs
saved, 91.5% of the speech under the right speaker and four speakers for four people. Counted
criterion by criterion, the change is a large gain where the live view was worst, the 120-line
window a development build falls to on a busy machine. It does not meet two criteria in full: at
120 lines, 5 of the 21 long reference runs show more speech under a wrong speaker than today, and
some people are still shown as two speakers for a minute or more in some runs; on the 14 runs
with moved edges, at 120 lines, that adds up to more minutes than today (784 against 659). Those
cases are named below. Whether that is good enough to ship is the owner's decision.

**What the seventh review found, and what changed.**

1. A speaker heard on one unit before the window is still given an earlier line. One unit can
   never make a home, so that line never speaks. But it makes its speaker one the pass has, so
   their remembered voice is not tried when they come back, and they come back under a new
   speaker while recording. The fix asked for was built (commit 798dd213): a speaker is taken
   only when heard on two units or more, and the units go to at most half as many speakers.
   On the 21 long runs it put up to 9.3 points more of the speech under a wrong speaker at 60
   lines (ES2002 d, edges moved, seed 2: 11.8% to 21.1%; TS3004 abcd, reference edges: 17.3%
   to 25.8%) and up to 3.5 at 120 (TS3004 abcd, edges moved, seed 2: 17.8% to 21.4%), though
   the means hardly moved (15.7% to 15.8% at 60, 16.2% to 16.1% at 120). The rule set before
   measuring takes no form with a run more than a point worse at 120 or 700, so the fix came
   back out (commit bb34a374). Each half alone was measured only on three meetings at 60
   lines, where it made 3 and 6 of the 9 runs worse. My plan written before those runs went
   further than the rule: a narrower fix only if it left the runs unchanged. Under the rule
   itself the narrower half (leaving out only speakers heard on one unit, at most 0.7 points
   worse on those runs) is undecided, since it was never run at 120 or 700. The review's test
   is kept as a record of the case
   (`a_speaker_whose_one_earlier_line_can_never_be_a_home_is_not_looked_for_by_voice`), and
   LUM-0341 (#551) follows it up, the narrower half first.
2. A name the reader gave a returning speaker could lose that person's next lines to the old
   unnamed speaker, because a group counted as the name's only when named lines held four
   fifths of what it showed. The group became the name's when the reader's names hold the
   largest share of it (commit 798dd213). The review's test passes as written
   (`a_name_the_reader_gave_on_the_return_keeps_the_persons_next_lines`), and the test that
   pinned four fifths is now `a_name_the_reader_gave_takes_a_group_where_it_shows_the_most`.
   This note said that kept the runbook's promise that a speaker renamed during the meeting
   keeps their later lines. It did not, when the rename came early: see the eighth review.
3. The look-alike case is wider than the notes said. A look-alike whose earlier lines are
   scattered over several groups, not only one with no earlier lines, also comes up under the
   quiet speaker. No later live pass changes that; Stop does, or the reader. The record tests
   now end in `_until_stop`, the runbook says the same, the review's test is kept as a record
   (`a_look_alike_whose_earlier_lines_have_no_home_shows_under_the_quiet_one_until_stop`), and
   LUM-0340 covers the whole case. The behaviour is not changed without the look-alike legs,
   because the rule that covered it put up to 40 points more speech under a wrong speaker.
4. The live score cannot see this ticket's own defect. A person shown under a second speaker
   counts as right if that speaker is later folded into the first, and as wrong if its lines are
   moved one by one instead. The review's test is kept as a record of that
   (`a_second_speaker_for_one_person_scores_by_how_it_was_joined`), and criterion 2 is counted
   below straight from the saved runs instead.
5. Code comments cited "the table in the ticket" for a table that was only in the run's scratch
   files. It is copied below with its scope, and the comments name the table they cite (three
   were missed until the eighth review).
6. Smaller points. A pass with no earlier lines reports and remembers every group's voice again,
   as `main` does (`a_pass_over_the_whole_meeting_reports_every_groups_voice_as_main_does`).
   Same-speaker readings count only when the pass itself counts them
   (`with_same_speaker_readings_off_one_heard_change_keeps_two_speakers_apart`). Three doc
   comments now say what the code does.

**What the eighth review found, and what changed.** A fresh reviewer read commit bb34a374 and
asked for changes. Its three tests, run as written on that commit, failed as it said they would.

1. (Blocking.) A name the reader gives a returning person's speaker soon after the return can
   still lose the person's next lines while recording. In a group the name leads, the old
   unnamed speaker's earlier lines vote at their own line time, and up to six of them easily
   hold more than the few lines a rename fixes. In the review's meeting the reader renamed the
   return after three lines (9 s); the old speaker's five earlier lines held 15 s, so the next
   seven lines showed the old speaker, where today they show the name. The review offered two
   fixes: such lines say nothing in a group a name leads, or they vote with a token weight. The
   rule written before measuring took one only if, on long meetings where the bench names a
   speaker, its mean speech under a wrong speaker while recording was not above the code's by
   more than 0.3 points and no run was above by more than one, at 120 and at 700 lines. Both
   were built and measured at 120 (the rename runs below), where the bench renames the speaker
   shown most, not a return's: the case itself was never measured. The first (commit a27cdd0f)
   put one run from 15.5% to 17.1% of the speech under a wrong speaker, the second one run from
   21.0% to 22.1%, though both means were a little better (16.3% to 15.6% and to 16.2%). So neither is
   taken and the code keeps weighing those lines by their line time (commit 4541743b, which takes
   the first back out); the runs at 700 were not needed. The comment on the rule now says when
   the name wins. The review's two tests are turned round into records of what the code does:
   while recording the person's next lines show the old speaker, and at Stop every line of the
   person is saved under the name, exactly as without earlier lines
   (`a_name_the_reader_gave_early_on_the_return_shows_the_old_speaker_until_stop`); with the
   name only shown, not renamed, nothing is folded and Stop saves what it saves today
   (`a_name_the_window_shows_alone_keeps_the_meeting_as_today_at_stop`). Two older tests now
   say when the name wins (`a_name_the_reader_gave_on_the_return_takes_the_earlier_lines_too`,
   `a_name_the_reader_gave_takes_a_group_where_it_shows_the_most`). The runbook now says that a
   rename made within a few lines of a return can leave the next lines under the old speaker
   until Stop.
2. The bench can name a speaker: `LUMEN_LRA_RENAME_AT_MS` names the speaker shown on the most
   line time part way through and fixes their lines. This ticket and LUM-0340 said it could not;
   both are corrected. The 21 long runs name nobody, so none of the changes for named speakers
   could show there. The rules for named speakers were measured on the one rename the bench
   makes instead (the rename runs below); the case review 8 found, a return's speaker renamed, it
   does not make (LUM-0343).
3. This note said the rule set before measuring takes a narrower fix only if it leaves the runs
   unchanged. That was my plan, stricter than the rule; under the rule the narrower half of the
   seventh review's fix is undecided (item 1 above). LUM-0341 now says so, and names two more
   ways to the same loss (a speaker only one of whose units was heard; more than about twenty
   speakers before the window).
4. Smaller points. Same-speaker readings between two speakers now need as many as a live pass
   asks for, the larger of the two minimums (the review's third test, which changes nothing at
   the shipped settings). Three comments cited "the table in the ticket"; a doc comment still
   described the four fifths; two others said more than the code (the earlier lines of a group,
   and the 120-line pass keeping everybody as one speaker). The runbook now names LUM-0341's
   limit, and says what a rename on a return does until Stop.

**What the ninth review found, and what changed.** A fresh reviewer read commit 4541743b and
asked for changes to the documents only; it found the code right. Its five tests, run as written
on that commit, passed as it said they would, each showing a case the comments did not describe.

1. (Blocking, this note.) What Stop saved on the rename runs differs between the forms; the
   paragraph after the rename table now says how, run by run.
2. The old speaker's own lines of the return vote beside its earlier lines, so a name has to
   outweigh both, not the earlier lines alone
   (`a_name_holding_more_than_the_earlier_lines_loses_to_the_old_speakers_own_return_lines`).
   The comment on the vote and the runbook now say so.
3. The case the eighth review found was never measured, and nothing followed it up. LUM-0343
   (#555) does, and the runbook cites it.
4. The bar is line time, not a number of lines: a person whose early lines were long holds more
   (`a_rename_eight_lines_into_a_return_loses_to_long_earlier_lines`).
5. Lines that only show a name, not fixed by a rename, move to the old speaker once passes agree
   (`a_name_only_shown_on_the_return_loses_its_own_lines_while_recording`); the second record's
   comment says so.
6. At a tie, or with a line the reader moved to the name, a third speaker can take the group
   (`a_tie_between_the_names_and_an_unnamed_speaker_counts_as_led_by_the_name`); the comment says
   so, and an undo check now makes the tie strict.
7. Smaller points: the vote by line time holds for unnamed speakers' earlier lines only; Stop is
   checked on every line of the first record's meeting, also when it decides in stretches of 40
   (`after_an_early_rename_on_the_return_stop_saves_every_line_as_today_in_one_pass_or_in_stretches`);
   the runbook's exception comes besides the limits it lists just above.

**The long runs on the final code.** The final code decides every run of the bench as
commit bb34a374 does: what it adds to that code is comments, tests, and a minimum that the app
and the bench leave at zero. Commit bb34a374
in turn gives exactly what the form in the tables below gave, on every family: the 21 long runs
and the app's own lines at 700, 120 and 60 lines (22 runs at each) and the 48 short runs at the
shipped window and at 20, with no run differing on any measure. So those tables are the final
code's.

**Where a speaker is named: the rename runs.** The bench names the speaker shown on the most
line time ten minutes in and fixes their lines, as the app's rename does
(`LUMEN_LRA_RENAME_AT_MS`), on the three two-hour meetings (ES2002, ES2004 and TS3004, parts a to
d joined), each with the reference's edges and with every edge moved (seed 1), at 120 lines.
Speech under the right and under a wrong speaker while recording, mean of the six runs:

| | Right | Wrong | The run moved furthest under a wrong speaker |
| --- | --- | --- | --- |
| Today (no earlier lines, a sliding window) | 47.0% | 43.8% | |
| Final code | 71.4% | 16.3% | |
| Review 8's first fix: such lines say nothing | 71.9% | 15.6% | ES2002 abcd, edges moved: 15.5% to 17.1% |
| Review 8's second fix: a token weight | 71.5% | 16.2% | TS3004 abcd, reference edges: 21.0% to 22.1% |

Run by run, the first fix moved the six by -5.0, -1.3, +0.6 and +1.5 points (two unchanged), the
token weight by -2.0 and +1.2 (four unchanged). With a rename, the final code puts 27 points less
of the speech under a wrong speaker while recording than today.

What is saved at Stop is not the same for every form (this note said it was; the ninth review
found it was not). On four of the six runs all four agree within about 0.1 point. On TS3004 abcd
with every edge moved, the final code and the token weight saved one person as two speakers:
22.3% of the speech under a wrong speaker and 20 speakers, against 21.3% and 19 with the first
fix, 21.4% and 19 today, and 21.3% and 19 with the final code when nobody is named. Why is not
known. On ES2002 abcd with every edge moved, the first fix saved 28.2% and 12 speakers, the
others 28.6% and 13. Mean speech under a wrong speaker at Stop: the final code 23.6%, the first
fix 23.4%, the token weight 23.6%, today 23.5%. The rule written before measuring looked only at
the live view, so the decision stands under it. But at Stop the first fix was better on two runs
and worse on none, and with a rename the final code saved a worse meeting than today on one run.
Which to keep is the owner's call; LUM-0343 measures the case itself, live and at Stop, under a
rule written first that covers both. The same runs at 700 lines were not run, since both fixes
had already failed the rule at 120.

**Acceptance criterion 1, the window a development build ends with: recorded.** The run through
the app on the registered public ES2004b (39 minutes, four people, managed Soniox, nobody
enrolled), development build of commit ff9d116b (the code of commit bb34a374, which differs from
the final code only in a minimum the app leaves at zero), 15:37Z to 16:16Z.
Scores are on the audio file's clock (the app ran 3.9 s ahead of it). Unlike the earlier runs the
Mac was not idle throughout: somebody was using it from about minute 14 (none of my work ran).

| | Before (commit 3227cdff) | First fix (commit 369dc2e7) | Final code |
| --- | --- | --- | --- |
| Window a pass may regroup | 700 until minute 12, 220 at the lowest, 343 at the end | 700 throughout | 700, but 525 at minutes 21 and 22; 700 at the end |
| Lines a pass took | the window | up to 413, then 120 from minute 22 on | up to 350, then 120 from minute 23 on |
| A pass took: median, nine in ten under, longest | 65, 93, 123 ms | 20, 74, 99 ms | 25, 91, 101 ms |
| Saved at Stop: right, wrong, speakers shown | 91.2%, 5.2%, 4 | 91.2%, 5.1%, 4 | 91.5%, 5.6%, 4 |
| The lines just before Stop: right, wrong | not kept | 90.2%, 6.7% | 90.1%, 7.6% |
| Most speakers on the lines at one time | 10 | 14 | 18 |

A development build ends with the full window of 700, and from the minute a meeting outgrows one
pass every pass takes 120 units in a few tens of milliseconds. The window dipped once, while the
passes still took the whole meeting (up to 350 units, about 100 ms each) and the Mac was in use.
What was saved is the same as before the change. The 18 speakers on the lines at Stop are the
four people and 14 that hold 0 to 9 seconds each (45 seconds together), all under the bar for
being listed: more small speakers than before, the kind LUM-0329 (#531) rests while recording.
The record is in the run's evidence (`native/live-final-*-es2004b.samples.txt`).

**Acceptance criterion 3, no run gains wrong-named speech: not met at 120 lines.** Speech under
the right and under a wrong speaker while recording. The 21 long reference runs are seven public
meetings, each with the reference's own line edges and with every edge moved at random by up to
0.1 s (two seeds). The app's own lines are the lines the app saved for the two-hour meeting.

| Window | Today, 21 runs | This form, 21 runs | Today, app's lines | This form, app's lines |
| --- | --- | --- | --- | --- |
| 700 lines (optimised build) | 59.6% right, 26.2% wrong | 68.6%, 16.4% | 87.9%, 5.8% | 87.5%, 5.5% |
| 120 lines (the slowest the app runs) | 57.4%, 30.3% | 69.3%, 16.2% | 21.2%, 72.8% | 87.0%, 5.5% |
| 60 lines (the bench's stress setting) | 49.0%, 39.1% | 69.6%, 15.7% | 25.0%, 68.4% | 87.9%, 5.5% |

At 700 the form is better than today on all 21 runs. At 120 it is worse than today on five
(speech under a wrong speaker):

| Run | Today | This form |
| --- | --- | --- |
| ES2002 abc, edges moved, seed 2 | 14.2% | 17.6% |
| ES2004 b, edges moved, seed 1 | 14.6% | 20.3% |
| ES2004 b, edges moved, seed 2 | 15.0% | 27.7% |
| TS3004 c, reference edges | 16.7% | 18.1% |
| TS3004 c, edges moved, seed 2 | 16.9% | 17.9% |

At 60 it is worse on one (TS3004 c, reference edges: 18.4% against 21.2%). The fourth review's
form, the base of the rule, gives the same numbers on all six.

**Acceptance criterion 2, no person shown as two speakers holding a minute or more each: not
met.** Counted from the saved runs: for every minute of the meeting, is some person shown as two
speakers that each hold a minute or more of that person's speech so far, read from each line's
own history of what it showed. Minutes, summed over the runs of each group:

| Runs | Window | Today | This form |
| --- | --- | --- | --- |
| Reference edges, 7 runs, 651 minutes | 700 | 145, in 5 runs | 38, in 3 runs |
| | 120 | 254, in 6 runs | 147, in 3 runs |
| | 60 | 422, in 7 runs | 130, in 3 runs |
| The app's own lines, 133 minutes | 700 | 1 | 0 |
| | 120 | 91 | 0 |
| | 60 | 110 | 0 |
| Edges moved, 14 runs, 1,302 minutes | 700 | 960, in 14 runs | 826, in 13 runs |
| | 120 | 659, in 14 runs | 784, in 12 runs |
| | 60 | 725, in 12 runs | 631, in 12 runs |

The cases left on the reference edges, minutes with this form (today in brackets):

- At 700: ES2002 abcd 28 (17), TS3004 abcd 3 (101), TS3004 c 7 (8).
- At 120: ES2002 abcd 28 (59), TS3004 abcd 114 (106), TS3004 c 5 (1).
- At 60: ES2004 abcd 21 (121), TS3004 abcd 84 (121), TS3004 c 25 (4).

On the runs with moved edges, neighbouring lines can overlap, which no service does (the caveat
in LUM-0303). There people are split for much of the meeting by today's code and by this form
alike, and in the saved meeting too: at Stop both show 7 to 19 speakers for 4 people on those
runs, against 4 to 10 on the same meetings with the reference edges and 4 on the app's own
lines. (What is saved at Stop differs from today by at most 0.3 points on any run, with the same
number of speakers.) So most of those minutes are not the live window's doing,
and this ticket does not fix them. At 120 the form adds minutes on 8 of those 14 runs.

**The short runs.** The 48 short runs that can run never outgrow one pass, and at the shipped
window none differs from today. At a window of 20 lines, a stress setting far below the app's
floor, the family means improve (whole meetings with stamped lines, wrong speech while recording
46.4% to 26.4%; with turn lines 45.8% to 38.2%) and 12 runs are worse on some measure, most of
all ES2004 a with edges moved, seed 2: 41.1% to 55.4%. The 24 short runs that need vendor
captures were not run again: the captures were lost with the cache, and those meetings never
outgrow a pass either. The final code gives exactly the same on all 48, at both windows.

**The lab table the code comments cite.** Six runs: the two-hour ES2004 and TS3004 meetings,
each with the reference edges and with edges moved (seeds 1 and 2), at the full window of 700
lines. Speech under a wrong speaker while recording, mean of the six: the fourth review's form
17.1%, today 31.1%, the fifth review's form rebuilt in the lab 28.2%. Change against the fourth
review's form, in points:

| Variant | Mean | Its worst run | Outcome then |
| --- | --- | --- | --- |
| A silent line's audio stays out of its group's voice (the voice mask) | -0.6 | +0.4 | taken |
| An earlier line placed in no group counts with the lines outside the pass | 0.0 | 0.0 | taken |
| The remembered-voice condition, narrower ("fits better than its own") | 0.0 | +0.3 | taken |
| The three together | -0.3 | +0.4 | taken: 16.7% wrong |
| Speakers with lines outside the pass are kept from folds only in a pass that took earlier lines | 0.0 | 0.0 | not taken: changes no run and no test |
| A silent line leaves the pass, so its speaker can be recalled by voice | +0.4 | +2.6 | out |
| The same, with the voice mask | +2.4 | +11.2 | out |
| The same again, with the narrower remembered-voice condition | +2.1 | +11.5 | out |
| An earlier line says nothing when the window shows its speaker mostly in another group | +1.9 | +13.5 | out |
| Earlier lines beside the window, not out of its share | +1.1 | +5.6 | out |
| The three together, and an earlier line says nothing in a group with no line the pass decides | +2.5 | +14.8 | out |

Two of the rows taken then were taken out later that day, at the 60-line stress window: the voice
mask and the remembered-voice condition (the table of the note before this one, "Only the voice
rule" and "Only the voice mask"). The comments on those two rules cite that table as "the
60-line table of 2026-10-14"; the others cite this one as "the lab table of 2026-10-14".

**Checks on the final code (commit 15850ed5).** 795 speaker engine tests pass; the 55 undo checks of this form each fail a test (two of them new: the mirror's minimum, and the tie); CI's
clippy has no warning in the changed files; rustfmt, the privacy scan and the ticket checks are
clean. Run in one process, the app's whole test set fails 14 sync tests of
the database library, as it does on `main`; the gate runs each test in a process of its own, and
its result goes with the pull request.

**Still to do.** The gate and the speaker harness at the final commit; the pull request; and the
owner's decisions on the cases above, among them which vote to keep for a group a name leads.

The branch was rebased onto `main` (commit 015c839a) after this note was written, which changed
every commit's hash and no commit's content. The hashes in these notes are from before that. The
ones this note leans on are now:
commit 798dd213 is commit d3d1bc01;
commit bb34a374 is commit 52418d21;
commit ff9d116b is commit 6b54b526;
commit a27cdd0f is commit 9164215b;
commit 4541743b is commit 7c181bd1;
commit 15850ed5 is commit bf767439.
The run's records hold the whole map.

2026-10-23: Review resumed on the request to finalize and merge. Fresh independent reviewer found no new blocking defect and recommends the reviewed vote, with the existing regressions and LUM-0340/0341/0343 kept visible. Rebased onto PR #554; only status-board conflicts required resolution, and the speaker code and runbook are byte-identical to the reviewed commit b9989a27. Fresh current-head parity and full speaker harness are required before merge.

2026-10-23: PR #556 merged as commit fc61cd31 after fresh full local CI parity and the complete speaker harness passed at commit 60a641d0. The squash tree matches the verified tree. Independent correctness review found no new blocking defect. This is an incremental improvement: criteria 2 and 3 remain unmet, including five of 21 historical long runs regressing at the 120-line floor and the early-return rename limitation. LUM-0340, LUM-0341 and LUM-0343 remain open. No new native replay or repeat of the long-run comparison is claimed. Hosted CI ran zero steps because of billing; re-run is tracked in LUM-0243.
