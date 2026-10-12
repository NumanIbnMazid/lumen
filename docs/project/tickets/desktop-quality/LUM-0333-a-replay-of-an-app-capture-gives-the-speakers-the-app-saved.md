# LUM-0333: A replay of an app capture gives the speakers the app saved

**Status:** In Progress
**Issue:** #535
**Created:** 2026-10-12
**Updated:** 2026-10-12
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
