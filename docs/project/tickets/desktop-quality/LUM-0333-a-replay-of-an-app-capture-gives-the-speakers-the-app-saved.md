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
