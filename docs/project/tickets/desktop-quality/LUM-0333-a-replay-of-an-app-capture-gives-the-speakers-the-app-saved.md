# LUM-0333: A replay of an app capture gives the speakers the app saved

**Status:** Done
**Issue:** #535
**Landed:** commit ba1009d8 (PR #543)
**Created:** 2026-10-12
**Updated:** 2026-10-13
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** test
**Related:** LUM-0328, LUM-0329

## Problem

Speaker fixes are chosen on a replay bench: recorded lines are fed through the speaker engine
outside the app and the result is scored against a public reference. Since LUM-0328 the bench
can also replay the lines the app itself saved for a meeting (a "capture"). That replay does not
end with the speakers the app saved for the same meeting.

Measured in LUM-0328 on public meetings played as the microphone into development builds. Each
figure is speech under the right speaker, a wrong one and nobody (percent), then speakers shown
for the four people present:

| Meeting | The app saved | A replay of its saved lines |
| --- | --- | --- |
| ES2004b, 39 min, quiet machine | 77.4 / 19.7 / 2.9, 4 shown | 79.9 / 14.3 / 5.9, 8 shown |
| ES2004 a to d, 132 min, busy machine | 72.1 / 24.4 / 3.5, 4 shown | 76.1 / 15.5 / 8.4, 9 shown |

On the 39-minute meeting, of the 1,563 seconds of speech the app labelled, the replay puts 1,272
under the same person, 220 under a different person and leaves 71 without a speaker. In all four
app runs so far the app showed 4 speakers for the 4 people, where replays of the lines of three
of them show 6 to 9. So on app lines the bench shows small extra speakers the app did not save,
or the app hides ones it should show, and it is not known which.

Known differences between the two, none of them measured one by one:

- The saved lines do not keep when each line arrived. The capture makes up an arrival 3 seconds
  after the line ends.
- The replay hears a voice for every unit from the audio file. The app takes each voice from
  the live audio as lines arrive, and a line that got no voice is named by its neighbours.
- The saved lines carry their final wording and timing. The engine worked on lines as the
  speech service first gave them.
- A development build's passes are about 30 times slower, so while recording it looks at fewer
  turns at a time than the replay does.

**User impact:** none directly. Every speaker fix is chosen on this bench, so a bench that
differs from the app on a fifth of the labelled speech can choose the wrong fix. LUM-0329 (extra
small speakers at Stop) rests on a replay result that the app's own saved meetings do not show.

## Goals

A capture holds what the engine was given, so a replay of it ends with the speakers the app
saved, and the bench can be trusted on app lines.

## Scope

### In scope

- A development-only switch that writes what the speaker engine held at Stop, for a meeting on
  a disposable test data root: each unit's lines, timing and arrival, whether it carried a
  voice and the voice itself, and what the speaker-change model heard. No transcript text.
- The replay harness (`apps/desktop/src-tauri/src/speaker_engine/live_rows/eval.rs`) reads that
  file in place of saved lines.
- A check on a public meeting longer than one window: the replay ends with the speakers the app
  saved. Where they still differ, the input that differs is found and recorded.

### Out of scope

- Any change to how speakers are decided.
- Private recordings. The switch is off unless set, works only on a test data root, and
  registered public fixtures are the only input.

## Plan

1. Write the engine's inputs at Stop behind the switch (`speaker_engine/live_rows/runtime.rs`).
2. Read them in the replay harness and compare the pass at Stop with the saved meeting.
3. Run it on ES2004b through the app; trace any difference to its input.
4. Record what it means for LUM-0329 and for acceptance criterion 5 of LUM-0328.

## Acceptance criteria

1. On a public meeting longer than one window played into the app, a replay of the capture puts
   every labelled second under the same speaker as the saved meeting, or each remaining
   difference is traced to a named cause.
2. The capture holds no transcript text, and the switch does nothing in a release build.
3. Acceptance criterion 5 of LUM-0328 (second half) is judged again with it and the result is
   recorded in that ticket.
4. Tests pin the capture format and an independent review approves.

## Verification

Focused tests for the capture format; the driven native lane on ES2004b in a development build
with the switch on; the replay harness on the file it writes; the full suite and both clippy
forms; `pnpm ci:parity`.

## Notes

2026-10-12: Opened from LUM-0328, whose acceptance criterion 5 asked that the saved speakers of
a long public meeting match a replay of the same capture. They do not, on a quiet machine
either, so the first guess (a busy machine) was wrong. The first half of that criterion (the
pass after Stop is no longer refused) is met. Capabilities: the driven native lane and the
replay harness; an independent reviewer at review time.

2026-10-12: Started. Read from the code first: the pass at Stop groups the whole meeting from
four inputs only (each unit's span and voice, what the speaker-change model heard between
units, the reader's decisions, the voice library), so what the lines showed before Stop cannot
change who is grouped with whom. The plan follows from that. The switch writes those inputs and
what the pass then put on the lines. The replay harness first repeats the pass on the file and
must get the same speakers, which proves the file is complete. It then swaps one input at a time
for what a replay of the saved lines would have been given (units cut from the saved lines,
voices heard from the audio file, speaker changes read from the audio file) and measures how far
each swap moves the result. Capabilities chosen again at the start: the replay harness and the
driven native lane; the writing-for-humans skill for owner-facing text; an independent reviewer
(a separate general-purpose agent given the reviewer brief, since the live catalogue has no
reviewer agent of its own) at review time. No other skill in the catalogue fits Rust test
tooling.

2026-10-12: Built, and checked against itself before any app run. A development build with
`LUMEN_TEST_SPEAKER_CAPTURE=1` on a live replay's data root writes
`speaker-engine-at-stop.json` after Stop has its answer: every unit's span and voice, every
line's span, unit and arrival, what the speaker-change model heard, and the speaker each line
showed before and after the pass (`speaker_engine/live_rows/stop_capture.rs`; the runbook says
how to use it). The harness reads that file in place of saved lines, and a new ignored test
(`the_pass_at_stop_from_an_engine_capture`) repeats the pass from it and swaps one input at a
time. A bench replay can write the same file for its own engine
(`LUMEN_LRA_ENGINE_CAPTURE_OUT`). Run on such a file from a replay of the 39-minute meeting's
saved lines, the test agrees with the replay on every arm (0 seconds of lines differ), the
voices match exactly, and shifting the audio by a tenth of a second already shows (the voices
are then 0.976 alike where 1.000 is identical). So the test reads a capture correctly and would
see a clock offset between the app and the audio file.

Two things the check turned up about how the two sides are counted, before any difference in
what they hear:

- "The app shows 4 speakers, the replay shows 8" compared two counting rules. The tool that
  scores a saved meeting counts a speaker as shown at 20 seconds of lines or more. The replay
  harness also counts the quiet speakers the pass reports (LUM-0326), which the app keeps too.
  By the 20-second rule alone the same replay shows 6, not 8: the four people and two extra
  groups of 31 and 27 seconds, where the app's leftovers hold at most 13 seconds each.
- The replay's printed score for that meeting (81.0% right, 13.1% wrong) is about one point
  kinder than the score read from its saved result (79.9%, 14.3%). It credits a line that still
  shows a speaker who was merged away to the speaker who absorbed them. In the app such a line
  is moved at the merge, and with the replay set to do the same
  (`LUMEN_LRA_APPLY_ABSORB=1`) both read 79.9% and 14.3%. The groups at Stop are the same
  either way.

What is still open is the difference in the grouping itself, which needs the app's own capture:
a two-hour public meeting through a development build with the switch on is queued behind a
short check run, and waits for the machine to be idle.

2026-10-12: Independent review of the code (a separate reviewer, no part in writing it):
approve with nits. It found nothing wrong in what the app does: no speaker decision changes,
a release build cannot write the file, and the capture adds nothing that matters to Stop's
wait. What it asked for, and what was done:

- A correction to the note of this morning. "What the lines showed before Stop cannot change
  who is grouped with whom" is true only of lines the pass can place. A line with no voice
  under it that its neighbours cannot place keeps the speaker it showed, and which group takes
  a speaker's name goes by the line time each group holds of each shown speaker. The app and
  a replay differ here too: the app gives a line that continues a turn that turn's speaker
  the moment it arrives, and a replay starts every line with nobody. The swap test now has an
  arm for it (the pass again with every uncorrected line showing nobody) and prints how much
  line time is carried over this way. On the bench-made file it is 6.2 seconds of 1,597.
- A whole replay of the app's capture did not provably cut the app's units. Lines that reached
  the engine together were put in order of their start, a line of no length was dropped, and
  nothing stopped the replay being run with another way of cutting units. It now keeps the
  app's order and every line, refuses any policy but the turn-key one, and fails unless the
  units it cut are exactly the app's. A test pins the three cases (a turn longer than 8
  seconds, two lines in one tick with the later one first, a line of no length).
- One input is not swapped by itself: the units. A replay of saved lines cuts its own, and
  only a whole replay shows what that changes. The plan of this morning named it as a third
  swap; it is not one.
- Smaller things: a test that read the environment now sets what it needs; the file records
  which voice model its voices came from, and the swap test refuses to compare two models; a
  recording that starts with the switch on removes a file an earlier one left; the reader's
  and the library's named speakers are kept by the floor when the result is scored; two tests
  that proved nothing are gone; the runbook says what the file holds (the voice library's
  voiceprints among it), when to trust it, and gives both commands whole.

Still to compare when the app run is in: the speakers the capture says the pass put on the
lines against the speakers the meeting saved. The transcript can refuse a change the pass
asked for, and the capture is the engine's side only.

2026-10-12: First capture from the app, a short check before the long run: the registered
synthetic five-voice clip (81 seconds) through a development build with the switch on. The pass
repeated from the app's file gives the app's speakers back on every line, so the file is
complete on a real run. The app showed 5 speakers for the 5 voices, 98.2% of speech under the
right one and none under a wrong one. Two differences between what the app heard and what the
bench hears from the audio file showed at once:

- The app's clock is about 0.2 seconds ahead of the audio file. The app's voices are most like
  the file's when the file is read 0.2 seconds earlier than the app's times say (0.983 alike,
  against 0.961 at the app's own times). A replay of saved lines reads the file at the app's
  times, so it hears every line 0.2 seconds late and scores it against a reference that is
  0.2 seconds off.
- Even so the two do not hear the same voice. Of the 25 units both heard, the middle one is
  0.954 alike and the lowest tenth 0.833, where two readings of the same audio give 1.000.
  The speaker-change model also differs: 16 pairs of units heard as two people on each side,
  12 of them the same pairs.

On this clip neither changes the result much (swapping in the file's voices moves half a second
of lines). Whether they explain the difference on a long meeting is what the two-hour run is
for.

2026-10-13: The two-hour run is in, and the answer is the clock.

The capture is complete on a long run too. The speakers it says the pass put on the lines are
the speakers the meeting saved, on all 4,524 lines (compared line by line with the saved lines
in the run's own data folder, by a script kept with the run), and the pass repeated from the
file gives them back exactly.

Two words used below. A unit is a stretch of audio the engine listens to as one: the lines of
one turn, at most 8 seconds. The live window is how many of the most recent units a pass
regroups while the meeting runs (700 in an optimised build, fewer when passes run slow).

What made a replay differ from the app is that the two did not read the audio at the same
place. In a driven run the app's line times are not the audio file's times:

- The app is already streaming while it loads the file, so every line sits later than its
  audio by the loading time: about 0.2 seconds for the 81 second clip, about 4 seconds for the 39 minute
  meeting, about 6 seconds for the two-hour one.
- The stream loses whatever the app drops while it waits to reconnect. Soniox ends a managed
  session after 60 minutes, the app waited about 14 seconds each time, and about 4 seconds of
  audio were dropped unsent. Lines after that sit that much earlier. This part is the app's
  own behaviour and a real fault; it has its own ticket, LUM-0335.

So on the two-hour run the app's clock ran 6.3 seconds ahead of the file in the first hour, 2.5
seconds in the second and 1.7 seconds behind after it. The bench read the file at the app's
times and heard whoever spoke a few seconds later; and every score compared the app's lines
with a reference that keeps the file's time.

How it showed: read at the app's times, the voice the app heard in a unit and the voice the
file gives for it were barely alike (0.507 at the middle, where the short clip gave 0.954).
Read on the file's clock they are 0.972 alike at the middle and 0.867 at the lowest tenth.

How the clock is measured, two ways that do not use each other:

- From the app's log and the reference's speech. The log gives when each vendor session ended
  and the rough lead (its own clock lines against the time since the file began to play). Each
  stretch's lead is then the shift at which the app's line time best covers the reference's
  speech time, whoever is speaking: 6.31, 2.51 and -1.72 seconds.
- From the voices alone. For every ten minutes, the lead at which the voices the app heard are
  most like the file's (`LUMEN_LRA_CLOCK_SCAN=1`): 6.35 to 6.50, 2.55 to 2.70 and -1.60
  seconds. At the best lead the voices are 0.984 to 0.999 alike on average in every stretch
  but one: the ten minutes that hold the second session end read 0.944, because no single
  lead fits a stretch with a step in it (with the clock above, which steps there, they read
  0.974).

The two agree within 0.2 seconds, and moving every lead by that much changes the scores below
by under one point.

Saved results of every long driven run, read again on the file's clock (speech under the right
speaker, a wrong one, nobody; speakers shown for the 4 people). Each run was scored by the same
run-local script as before, with its lines first moved by that run's own clock, fitted the
first way. A clock is written as the time on the app's clock from which a lead holds and the
lead, both in milliseconds:

| Run | As recorded before | On the file's clock | Clock used |
| --- | --- | --- | --- |
| Two hours, `main` (commit aa97f277) | 38.7 / 57.9 / 3.4, 4 shown | 42.4 / 52.9 / 4.6, 4 shown, one person without a speaker | `0:6100,3610300:2410,7220560:-2600` |
| Two hours, LUM-0328's code (commit d3130409) | 72.1 / 24.4 / 3.5, 4 shown | 88.9 / 6.2 / 4.9, 4 shown | `0:6500,3610560:2700,7220780:-1320` |
| Two hours, LUM-0328's head with this capture (commit dfa64f5f) | 71.9 / 24.0 / 4.1, 5 shown | 88.4 / 6.3 / 5.3, 5 shown | `0:6310,3610180:2510,7220380:-1720` |
| 39 minutes, `main` (commit aa97f277) | 77.2 / 20.3 / 2.5, 4 shown | 91.1 / 5.5 / 3.4, 4 shown | `0:3930` |
| 39 minutes, LUM-0328's branch (commit 88e8dfae) | 77.4 / 19.7 / 2.9, 4 shown | 91.1 / 5.2 / 3.6, 4 shown | `0:3810` |

With the clock given, the capture and the bench agree:

- The pass at Stop with the file's voices in place of the app's ends under the same speaker
  as the app on 98.1% of the line time (89.2% right, 6.1% wrong, 4 speakers shown). With the
  file's speaker changes instead: 99.8%. With both: 98.0%.
- A whole replay of the capture (the app's lines, when each arrived, the app's units, the
  file's audio) ends under the same speaker as the app on 96.3% of the line time: 179 of 4,892
  seconds differ. It shows 4 speakers for the 4 people, 87.6% right and 5.9% wrong, where the
  app has 88.4% and 6.3% with one extra speaker of 25 seconds.
- A replay of the saved lines moved onto the file's clock reads the same: 87.6% and 5.9%.

Where the last 179 seconds come from. A whole replay gives the pass at Stop four things: the
app's units, the file's voices, the file's speaker changes, and its own live history (what each
line showed before Stop). The first is the app's own. The others were put into the pass on the
app's capture one after another:

- The file's voices: 95 seconds differ from the app. The app's voices and the file's are close
  but not the same numbers: 0.972 alike at the middle with the clock above, and 0.986 with the
  leads the voices themselves point to (6.40, 2.55 and -1.60 seconds), where 89 seconds
  differ. Why they are not the same was not separated. What is left of the clock (one lead per
  stretch, fitted to about a tenth of a second) and the app's audio path (it mixes at 48 kHz
  and brings that down to 16 kHz, where the bench reads a 16 kHz file) are both candidates.
- The file's speaker changes as well: 96 seconds.
- The replay's live history as well: 179 seconds, and the pass then ends as the replay ended
  (0 of 4,524 lines differ). So nothing else differs between the two.

What the lines showed before Stop matters in two ways the review of 2026-10-12 named: a line
with no voice under it that the pass cannot place keeps the speaker it showed, and which group
takes which speaker goes by the line time each group holds of each shown speaker. The live
window is not what makes the histories differ at Stop: a replay with the window the app ended
with (257 units) and with the smallest window (120) ends like the app on the same 96.3%, and
its own result at Stop moves by one second of lines (5.9% to 6.0% wrong at the smallest
window), although its live view falls to 72.6% and 28.9% right.

That checks the replay itself as well. The voices a replay hears as its meeting goes by are
the voices the file gives for the same units (of 1,746, the lowest tenth is 1.000 alike and
none is under 0.9), and its speaker changes are the same 242 and 970 pairs.

Acceptance criterion 1 is met: the replay puts 96.3% of the line time under the app's speaker,
and the rest is traced to the two inputs that differ, the voices the pass is given and the live
history. Swapped in that order they account for 95 and then 84 of the 179 seconds; the split
depends on the order, the sum does not.

The live view is where the app and a replay still differ a lot. Just before Stop the app's
lines showed 14 speakers with 79.9% of speech right and 16.0% wrong; the replay's lines at the
same moment also showed 14 speakers, with 87.1% right and 7.3% wrong. The app's live window had
shrunk to 257 units by then and the replay's was 700. LUM-0330 looks at exactly that.

What follows from this:

- Every figure of a long driven run written down before today is on the wrong clock. The table
  above replaces them. LUM-0328's notes are corrected in that ticket.
- Bench runs on lines exported from an app run (the "app" shapes) heard the wrong audio and
  say nothing. The exports are made again on the file's clock under new names; LUM-0334's
  comparison on them has to be run again before it is used.
- The harness takes the clock as an input now (`LUMEN_LRA_CLOCK`), finds it from the voices
  (`LUMEN_LRA_CLOCK_SCAN=1`), and a whole replay of a capture says how far it ends like the
  app. The runbook explains when and why.
- The capture also keeps, about once a minute, what the lines showed while the meeting ran
  (speakers on lines, the window a pass was allowed, how long a pass took). It is built and
  tested, and this run was made before it existed, so the next run is the first to carry it.

One limit to know: the clock is fitted, not recorded. The app does not write down where the
file began on its clock or what it dropped. Two independent fits within 0.2 seconds are enough
for the figures here; if a later question needs better, the development build could record
both.

2026-10-13: What was added to the code for this, and how it was checked. All of it is
development-only or test-only; no speaker decision changes.

- The capture keeps a sample of the lines about once a minute while the meeting runs (speaker
  ids with their line time, the window a pass was allowed, how long the pass took). Nothing is
  sampled unless the capture switch is on.
- The harness takes the clock (`LUMEN_LRA_CLOCK`), finds it from the voices
  (`LUMEN_LRA_CLOCK_SCAN=1`), a whole replay of a capture says how far it ends like the app,
  and the swap test can be given the replay's own capture to account for the rest
  (`LUMEN_LRA_REPLAY_CAPTURE`).
- Tests: a clock holds each lead from its time until the next; a capture moved onto the file's
  clock keeps every length, also across a step, and what was heard before the file began ends
  at its start; a live pass leaves one sample a minute and none without the switch; the
  samples are in the file. Nine undo checks (the end of a unit moved by its own lead, no stop
  at the file's start, a lead that starts late, steps left unsorted, arrivals not moved,
  samples not moved, a sample at every pass, a sample without the switch, samples not written)
  each make a test fail.
- Gates on the branch: `cargo fmt --check` clean; `cargo clippy --workspace --all-targets` exit
  0 with the 26 warnings `main` has, none in a changed file; `cargo clippy -- -D warnings` exit
  0; `cargo nextest run --bin lumen`: "2297 tests run: 2297 passed, 78 skipped".

2026-10-13: Second independent review, on what was added since the first (a separate reviewer,
no part in writing it): two small changes asked for, and nothing wrong in what the app does.
It confirmed that no speaker decision changes, that a release build can neither write the file
nor take a sample, and that every first-review finding is answered in the code. What it asked
for, and what was done:

- Building the engine's session removed the capture file. That was my answer to the first
  review's point about a stale file, and twelve tests build a session, so a test run from a
  shell that still had the replay variables and the switch set would have deleted a capture a
  two-hour run had just made (the reviewer showed it with a stand-in file). The session is now
  built with nowhere to write, and the earlier file is removed where a recording really
  starts, before anything else the engine does.
- The notes above named the app's audio path as the reason its voices differ from the file's.
  Nothing measured that. The swap test was run again with the leads the voices themselves
  point to: the voices are then 0.986 alike at the middle and 89 seconds still differ, so the
  clock I used explains a little of it and not most. The cause is now recorded as not
  separated, with both candidates.
- Three limits of the tools. The clock scan's figure "at the clock given" used one lead for a
  whole ten minutes and so read low where the clock steps; it now takes each unit at its own
  lead. Moving a capture onto the file's clock is exact for one lead and an approximation at a
  step; the swap test now repeats the pass on the capture as written (the proof that the file
  is complete, which needs no clock) and again on the moved capture, and fails on either with
  the number of units and lines a step touches. A whole replay of a capture compared its
  speakers with the app's correctly only with one harness option set; it now refuses to run
  without it.
- Wording: figures that were rounder than what the tool printed are restated above as
  printed, the table of saved results gives each run's clock, the comparison of the live view
  is like for like, and the runbook lists the once-a-minute samples among what the file holds.

After these: the capture tests pass (12), the swap test passes on the two-hour capture with
both repeats at 0 seconds, `cargo fmt --check` clean, both clippy forms exit 0 with no warning
in a changed file, and `cargo nextest run --bin lumen`: "2297 tests run: 2297 passed, 78
skipped".

2026-10-13: Authorized. Asked about the open pull requests (#537 and #542 by number, this one
described as able to merge only after #537), the owner answered in writing: "Merge everything
to main." #537 merged as commit 2c587ee6 and #542 as commit 987f4905. This branch was replayed
onto `main` as it is after both (its own change is the same, checked line for line outside
the status board) and the local run of the CI gates and the speaker harness is repeated at the
new head before the merge, because the evidence has to be for the commit that merges.

2026-10-13: Done. Pull request #543 merged as commit ba1009d8 on the owner's written authorization of 2026-10-13 ("Merge everything to main.", given for #537, #542 and #543). Hosted CI could not
run (account billing), so the merge went through the recorded local verification of
`.rules/blocked-verification.mdc`: `pnpm ci:parity` gave `local-parity-pass` (2301 Rust tests
passed) and the speaker harness passed at the commit that merged. All four acceptance criteria
are met. The hosted runs are owed on the merge commit and are listed in LUM-0243 (#305).

One correction to this ticket's record: the verification comment first posted on #543 said its
head sat on the last commit of #537's branch. It sat on that branch as it was two ticket-only
commits earlier. The app code of the two is the same, and the evidence was run again on `main`
before the merge.
