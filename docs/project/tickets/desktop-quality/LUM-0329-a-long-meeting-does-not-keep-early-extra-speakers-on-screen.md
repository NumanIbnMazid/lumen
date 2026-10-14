# LUM-0329: A long meeting does not keep early extra speakers on screen

**Status:** Done
**Issue:** #531
**Landed:** commit e5efc24c (PR #547)
**Created:** 2026-10-11
**Updated:** 2026-10-14
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0318, LUM-0324, LUM-0326, LUM-0328, LUM-0330, LUM-0333

## Problem

While a meeting runs, the speaker list shows far more speakers than there are people, and it
stays that way until Stop.

A speaker gets a number once their lines hold 3% of all the speech so far, at least 2 seconds and
at most 20 (LUM-0318), and keeps the number until Stop. In the first minutes that bar is only 2 to
9 seconds, so short fragments get numbers. They then stay on screen for the whole meeting, however
long it runs and however little they hold. Stop checks the bar again over the whole meeting and
most of them go, but by then the reader has watched them for an hour.

Measured on long public meetings replayed through the engine (four people each; speakers on
screen every ten minutes, counted after the bar):

- ES2004, four sessions joined, 132 minutes: 9 9 10 9 10 12 11 11 11 10 10 11 12, and 7 at Stop.
  About five of those on screen hold less than the bar as it stands at that moment.
- TS3004, four sessions joined, 155 minutes: 10 to 11 for the first 80 minutes, then up to 19,
  and 11 at Stop.
- TS3004c alone, 50 minutes: 8 7 9 14, and 5 at Stop.
- ES2002, four sessions joined, 143 minutes: 5 to 9, and 9 at Stop.

LUM-0318 was chosen on meetings of at most 22 minutes, and its closing note named this as the
condition to look again: "about nine different speakers over a long meeting of four".

**User impact:** during any meeting longer than a few minutes the list and the lines show
speakers who are fragments of the real people, so the live view reads as "lots of extra speakers"
even when the saved meeting is right.

## Goals

While a long meeting runs, the speakers on screen stay close to the people who are talking, and a
real newcomer still gets a number as quickly as today.

## Scope

### In scope

- Measure on the long legs of LUM-0328 and on the 72-run replay bench:
  - checking the bar again while recording for a numbered speaker who has not spoken for a while
    and holds less than the bar as it stands now (they read "Unknown speaker" until they hold it);
  - joining such a group, while recording, to the shown speaker its voice clearly matches (the
    rule Stop already applies, LUM-0324).
- The bar at Stop in a long meeting: whether it should keep to its 3% of line time instead of
  stopping at 20 seconds, so that small groups the pass at Stop splits off a person are not
  shown as speakers (measured on 2026-10-12, see the Notes).
- Build what the numbers support in `apps/desktop/src-tauri/src/live_transcript_buffer.rs` (the
  roster gate) and, for the join, the live passes; tests; the live testing runbook.

### Out of scope

- How the pass at Stop groups lines (LUM-0328) and any recognition threshold.
- Short replies that show no speaker (LUM-0305).

## Acceptance criteria

1. The numbers for each option are recorded: speakers on screen through the meeting, speech under
   the right and the wrong speaker while recording, and how long a real newcomer waits for a
   number.
2. On the long legs the speakers on screen stay within two of the people present after the first
   ten minutes, or the reason they cannot is recorded.
3. No replay run gains wrong-named speech, and a newcomer's wait for a number does not grow on the
   72-run bench.
4. Tests pin the rule, an independent review approves, and the runbook says what an operator will
   see.

## Verification

The long legs and the 72-run replay bench with the harness's floor scoring; focused tests with
undo checks; the full suite and both clippy forms; `pnpm ci:parity`; a native check on a long
public meeting.

## Notes

2026-10-11: Opened from the measurements of LUM-0328. Capabilities: the replay harness's floor
scoring (it already models "numbered once, kept until Stop"), the long legs, an independent
reviewer at review time, the writing-for-humans skill for owner-facing text.

2026-10-11: A first measurement, one run each, with a test-only setting that is not on `main`:
a numbered speaker who holds less than the bar as it stands and has not spoken for two minutes
stops being shown until they hold it. ES2004b (39 minutes, four people), speakers on screen at
10, 20 and 30 minutes: 8 9 8 today, 3 4 4 with the rule; wrong speech while recording 11.3%
down to 9.0%, unlabelled speech 5.4% up to 7.7%, right speech unchanged at 83.3%. TS3004c at 10
to 40 minutes: 8 7 9 14 today, 4 4 7 9 with the rule. The saved meeting does not change. The cost
seen: at 10 minutes ES2004b shows 3 speakers for 4 people, so a real quiet person is hidden while
silent and under the bar. Three design points follow: protect a quiet person whose voice is
clearly their own (the test LUM-0326 uses at Stop), consider joining a small silent group to the
speaker it clearly matches instead of only hiding it, and keep the other speakers' numbers from
shifting when one is hidden (the list numbers speakers by position).

2026-10-12: From a real capture of a public meeting of 132 minutes through the app (LUM-0328),
replayed with the full live window: at Stop the meeting of four shows 6 speakers on `main` and 9
with LUM-0328. The five extras with LUM-0328 hold 68, 33, 23, 21 and 20 seconds, 9 to 65 lines
each; three of them are mostly one person's lines. All five appear only at Stop: just before it
those lines showed that person's main speaker. While recording, a line changes speaker only when
several passes in a row agree, so a small group that one fresh pass splits off a person never
reaches the screen. The pass at Stop is applied at once, and LUM-0328 decides the whole meeting
again at Stop, so it exposes about one such group per stretch of the meeting. `main` ends the
same capture with two extras of its own (98 and 37 seconds) that built up while recording. None
of LUM-0328's keep-apart rules plays a part: with each switched off the capture still ends with 9
speakers.

2026-10-12: What a higher bar at Stop would hide, read from the saved results of LUM-0328's bench
with no engine run (results of commit 670237c2; its rules for these runs are the head's). The bar
is 3% of all line time but never more than 20 seconds, which is 0.4% of that capture's line time.
Every speaker under a bar was treated as hidden (its lines show nobody); joining a hidden group
to the speaker it matches (LUM-0324) cannot be modelled this way, so right speech is a lower
bound.

| Bar | Capture: shown for 4 people, right / wrong / nobody | 22 long runs: mean shown, right / wrong / nobody |
| --- | --- | --- |
| Today's, at most 20 s | 9, 76.1 / 15.5 / 8.4 | 5.5, 75.2 / 12.6 / 12.1 |
| At most 60 s | 5, 76.1 / 13.5 / 10.5 | 4.2, 75.2 / 11.6 / 13.1 |
| At most 120 s | 4, 76.1 / 12.8 / 11.1 | 4.1, 75.2 / 11.5 / 13.2 |
| 3% with no cap | 4, 76.1 / 12.8 / 11.1 | 4.05, 75.2 / 11.4 / 13.3 |

The smallest real person in these meetings holds 360 to 585 seconds, 5% to 12% of line time, so
these fixtures cannot show what a higher bar costs a real quiet person. That needs the
quiet-person rule (LUM-0326) read and a meeting made for it. The 20-second cap is there so a
newcomer gets a number quickly while recording; at Stop nobody is waiting. The plan for the
Stop part of this ticket: let the bar at Stop keep to its 3% however long the meeting is, with
the small-group join and the quiet-person rule as they are, and measure it on the long legs,
the capture and a quiet-person meeting.

2026-10-12: What the app itself saved, which changes how to read the two notes above. In all four
app runs of LUM-0328 (a 39-minute and a 132-minute public meeting, each through a development
build of `main` and of the branch) the saved meeting shows 4 speakers for the 4 people, with 2 to
6 leftovers under the bar holding at most 13 seconds each. Replays of the lines three of those
runs saved show 6 to 9 speakers at Stop: on the second two-hour capture (lines the `main` build
saved) 6 with `main`'s behaviour and 8 with LUM-0328, the extras holding 82, 66, 21 and 20
seconds. So the extra small speakers at Stop have been seen in replays only, never in a meeting
the app saved. A replay is given the saved lines with made-up arrival times and hears a voice for
every unit, and which of the two is nearer a real meeting is not known (LUM-0333). The Stop part
of this ticket waits for LUM-0333. The part about speakers on screen while recording does not: it
is the 2026-10-11 report as the reader saw it.

2026-10-12: Started, with the part about speakers on screen while recording, on a branch stacked
on LUM-0330. LUM-0330's first results say why this ticket is still needed: giving each live pass
the speakers' earlier lines brings speech under the right speaker back, and does not lower the
number of speakers on screen (8 through a 39-minute meeting of four, 9 to 14 through the
two-hour ones). The first step is a measurement with no engine run: the bench already saved, for
every line of every long run, each speaker the line showed and when. From that the options in
scope can be played back exactly, because the rule under study only decides which speakers are
shown and changes nothing the engine does. Capabilities chosen at the start: the saved bench
runs of LUM-0330 and LUM-0328, the replay harness's floor scoring for the build that follows, an
independent reviewer at review time, the writing-for-humans skill for owner-facing text.

2026-10-12: The options played back from saved bench runs, one cut each, no engine run. The runs
are LUM-0330's (each live pass also takes the speakers' earlier lines), at the full live window
and at a small one (60 lines of the bench's shape, about four minutes). The playback was checked
against the bench first: for today's rule it gives the bench's own figures to a tenth of a point.

The rule played back: a shown speaker whose lines hold less than the bar as it stands now, and
who has had no new line for two minutes, is not shown. Two forms of it. "Until the bar": the
speaker stays hidden until its lines hold the bar. "Until they speak": a new line under the
speaker shows it again at once, so it is hidden only while it is both under the bar and silent.

Speakers on screen for the four people, averaged over the meeting, then speech under the right
speaker, a wrong one and nobody while recording (percent):

| Meeting, live window | Today | Until the bar | Until they speak |
| --- | --- | --- | --- |
| ES2004b, 39 min, full | 8.3; 83.6 / 10.6 / 5.8 | 4.0; 83.0 / 8.6 / 8.4 | 4.5; 83.1 / 8.8 / 8.0 |
| ES2004b, small | 7.8; 84.5 / 10.6 / 4.9 | 4.1; 84.1 / 9.6 / 6.4 | 4.2; 84.1 / 9.6 / 6.3 |
| TS3004c, 50 min, small | 7.9; 76.6 / 16.7 / 6.7 | 4.1; 76.6 / 14.6 / 8.8 | 4.6; 76.6 / 15.0 / 8.4 |
| ES2004 joined, 132 min, small | 9.5; 80.5 / 13.1 / 6.4 | 4.7; 80.5 / 12.4 / 7.1 | 4.7; 80.5 / 12.4 / 7.1 |
| TS3004 joined, 155 min, full | 17.0; 66.4 / 18.6 / 15.0 | 8.9; 66.2 / 17.5 / 16.3 | 9.2; 66.2 / 17.5 / 16.2 |
| TS3004 joined, small | 12.4; 68.9 / 16.4 / 14.7 | 5.5; 68.7 / 15.5 / 15.8 | 5.7; 68.7 / 15.6 / 15.7 |

What it says:

- Either form about halves the speakers on screen. With the small live window the count stays
  within two of the people present on every meeting (4.1 to 5.7 for four people).
- It costs at most half a point of speech under the right speaker, and takes 0.7 to 2 points
  off the speech under a wrong one. Those lines read "Unknown speaker" instead.
- The two forms differ little in the counts. "Until they speak" leaves a real person without a
  speaker on screen less often (on the longest meeting, of the people who have said ten seconds
  or more, 0.18 on average have no speaker shown, against 0.22; today it is 0.15), because a
  quiet person is shown again the moment they speak, and not only once they have said twenty
  seconds.
- Waiting five minutes in place of two shows about half a speaker more and changes the speech
  figures by a few tenths. One minute is no better than two.
- Letting the bar keep to its 3% with no 20-second cap gets nearer four speakers still, and
  hides more: on the longest meeting at the full window, nobody rises from 15.0 to 21.7 and 0.9
  points of right speech are hidden.

So the lead for the part while recording is "until they speak", at two minutes, with today's bar.
Two things the playback cannot answer, to settle in the build: how a quiet real person reads
(their earlier lines would turn to "Unknown speaker" two minutes after they stop, and back when
they speak; the test LUM-0326 uses at Stop for a voice that is clearly its own could spare them),
and that the other speakers keep their numbers when one is hidden. The other option in scope,
joining a small silent group to the speaker its voice matches, needs the voices and an engine
run. The playback tool and its outputs are in the run's evidence folder.

2026-10-13: Correction to the notes of 2026-10-12 above. The replays of app captures they quote
(extra small speakers at Stop: 9 shown for 4 people on one capture, 6 to 9 on others) heard the
wrong audio: the app's line times run a few seconds ahead of the audio file, and the replays
read the file at the app's times (LUM-0333). Replayed on the file's clock, all five captures
end with 4 speakers shown for the 4 people. So there is no evidence left here of extra
speakers at Stop after LUM-0328. What remains is the live view: on the same captures the list
on screen grows from 7 to between 9 and 12 while a two-hour meeting records, and the app
itself had 14 speakers on its lines just before Stop.

2026-10-13: Blocked with LUM-0330. The build cache and the public evaluation audio were
removed from the machine while a run was in progress, and this ticket's build sits on top of
that one's. The owner has been asked how much disk may be used to rebuild. Measured since the
last note, on the lines the app saved for a two-hour public meeting (LUM-0333's clock applied):
hiding a speaker who is under the bar and has been silent for two minutes, and showing them
again when they speak, brings the list on screen from 6 to 8 speakers to the 4 people for most
of the meeting, at a cost of 0.2 to 0.4 points of speech under the right speaker. Nothing is
built yet.

2026-10-13 (later): No longer blocked: the owner said to continue, and LUM-0330's branch, which
this one sits on, is back on `main` and being measured again. The rule for the list while
recording is built in the gate that decides which speakers the views show
(`live_transcript_buffer.rs`): a speaker nobody named or corrected that holds less than the
floor as it stands and has had no line for two minutes is not shown, and its next line shows it
again at once. Tests pin it, with the two-minute edge to the millisecond, the speakers it must
never hide (one that holds the floor, one the library named, one a reader corrected), and what
the open views are told at Stop. Still to do: the list numbers speakers by their place among
those shown, so hiding one renumbers the rest and a returning one gets a new number; the
numbering has to hold a resting speaker's place. Then the bench, a run through the app, the
runbook, a review.

2026-10-13 (evening): The numbering is built, so the rule can be used. What had to be decided:
the views cannot tell a resting speaker from one hidden for good at Stop by looking at the list
(both are "provisional" there, and the views still read the live list after Stop), so the
backend marks a resting speaker with its own value, `resting`, only while the meeting runs and
only for a speaker that had a number. Everything that keeps a provisional speaker off a list or
out of a count treats a resting one the same way (the two older repair paths, the cap on shown
speakers, the recap's and the assistant's speaker labels, the two filters over saved speakers).
In the app, the one hook that reads a meeting's speaker list publishes the order the numbers
run over, the shown speakers and the resting ones, and all six views number from it, whatever
speakers they were handed; before, each view built the order from the speakers on show, two of
them from a list passed down to them, and all six share one order. A resting speaker reads
`Unknown speaker` and keeps its place and colour; one hidden at Stop is not resting, so the
numbers close up at Stop as they do today.

Tests: in Rust, the group of the live buffer, the recap labels, the assistant labels and the
database: 573 pass. In the app, the four test files touched: 98 pass, one of them through the
real hooks (the second of three speakers rests, returns, and is then hidden for good). The
desktop app typechecks. The whole suites have not been run yet: the owner was using the machine
to try the app. The runbook says what an operator sees and what counts as a defect.

Still to do: the measurements of acceptance criterion 1 with the built rule, a run through the
app on a long public meeting, an independent review, the gates.

2026-10-13 (midnight): This ticket now stands on `main` by itself. It was built on top of
LUM-0330 because its first measurements were made on that work's runs, but none of its code
uses it: the rule is in the gate that decides which speakers the views show
(`live_transcript_buffer.rs`), with the `resting` marker and the numbering in the app.
LUM-0330 went through six reviews and is not fit to merge yet (its ticket says why), and a
shorter list while recording does not have to wait for it. The branch is the same eight
commits replayed onto `main`; the code is unchanged. On `main` alone: the Rust tests in the
groups touched, "573 tests run: 573 passed"; the app tests in the three files touched, 56
passed; the desktop app typechecks.

Acceptance criterion 1 on `main`'s own live passes. The rule decides only which speakers are
shown, so it can be played back exactly from what each line showed in a saved bench run.
Today's passes on seven long public meetings with the reference's line times, three cuts
each, and the two-hour meeting's app lines (22 runs), averaged over the minutes of each
meeting and then over the runs; four people speak in every one:

| Live window | Speakers on screen, today | With the rule | Right speech hidden | Wrong speech hidden |
| --- | --- | --- | --- | --- |
| 700 lines (an optimised build) | 10.3 | 7.5 | 0.10 points | 0.89 points |
| 60 lines (a slow build at its worst) | 7.0 | 5.8 | 0.03 points | 0.24 points |

Speech under the right speaker while recording goes from 60.9% to 60.7% at 700 and from 48.3%
to 48.2% at 60; under a wrong one from 25.2% to 24.3% and from 40.0% to 39.7%. So the rule
takes about three speakers off the list of an optimised build for a tenth of a point of
right speech, and nothing it hides was a person nobody else stood for: the number of people
with no speaker on screen at all is 0.20 before and 0.21 after.

Acceptance criterion 2 (within two of the people present after the first ten minutes) is
not met by this rule alone, and the reason is recorded here as the criterion allows: 7.5 on
screen for 4 people. The speakers that stay are not small and silent. They hold the bar for
being listed, because today's live passes give a person's lines to several speakers. That is
LUM-0330's to remove. In a slow build with a small window the rule changes almost nothing for
the same reason (one two-hour run at a window of 120: 6.1 against 6.0 on screen, with 72% of
speech under a wrong speaker either way).

Still to do: the whole suites and the gates on `main`; the newcomer's wait on the short runs
(criterion 3; the rule only hides a speaker that already had a number, so it should not
move); a run through the app on a long public meeting; an independent review; the pull
request.

2026-10-13 (after midnight): An independent review of this form, and its answers. A fresh
reviewer read the change against `main` without building it and wrote six tests. Run as
written on what it read (commit 2bd563c4), five failed as it said and the sixth, which
guards a rule that was already right, passed. What it found and what was done:

- A second reader of the same meeting's speakers blanked every number. The hook that reads
  the list published its order while rendering, also on its first render, when it has loaded
  nothing: an empty order replaced the one another reader had published, and every unnamed
  speaker read "Unknown speaker" until something rendered again. That happens when a
  recording finishes with the transcript open, because the header's avatars then mount with
  a reader of their own. Now a reader publishes only a list it has loaded, and an order is
  kept for as long as the meeting has a reader and forgotten with the last one. (The limit of
  four remembered meetings is gone with that: the sessions list mounts a reader for each
  row.)
- `resting` could be saved. When Stop does not get the last speaker pass back in time it
  saves what it has, and it read the same list the views read. The save, and the two older
  repair paths, now read the list without the resting state, so what is saved is what was
  saved before this ticket. Resting is a state of the live views only.
- The meeting assistant numbered speakers differently from the screen: a resting speaker
  took no place there but keeps its place in the app, so "Speaker 3" on screen was "speaker
  2" to the assistant. A resting speaker now keeps its place there too, without a number.
- Over the cap on listed speakers a resting speaker could lose its place to a fragment that
  never had a number. A resting speaker is drawn nowhere, so it now needs no slot.
- Nothing told the open views when a resting speaker was hidden for good at Stop, so some
  views kept the gap in the numbering. They are told now.
- The avatars counted speakers they cannot draw in their "+N". They no longer do.

Two things the reviewer noted about the rule itself, not as faults, recorded here because
an operator will see them. The two minutes run on the meeting's lines: after a pause of two
minutes or more, the first line from anybody rests every small speaker at once, also one who
spoke just before the pause. And a person who says a second every three minutes is shown for
two minutes and rested for one, through the whole meeting.

After the answers, on `main` alone: the Rust tests in the groups touched, "578 tests run:
578 passed"; the whole Rust suite, "2310 tests run: 2310 passed, 78 skipped"; both lint forms
pass; the app tests in the three files touched, 58 passed; the desktop app typechecks. Each
of the reviewer's five failing tests passes, and none was changed.

Still to do: the gates on `main` (`pnpm ci:parity`); the newcomer's wait on the short runs; a
run through the app on a long public meeting, which also has to show when a view learns that
a speaker rests (no event is sent for it; the next speaker event carries it); a second
reviewer on these answers; the pull request.

2026-10-13 (later after midnight): A second reviewer, on the answers and on the whole change
again: approve, with small points. It checked each of the six answers on the code and found
them sound, and wrote six tests; five were expected to pass and pass as written (they are in
the code), the sixth records a limit that is now in the runbook instead. Its points:

- A rest reached the screen only with the next speaker event, and nothing sends an event
  for a rest: it begins when two minutes run out, on nobody's line. While one person talked
  on in a single turn the chip of a rested speaker stayed until somebody else spoke, which
  is the very case this ticket is for. Taken: the recording loop, which already looks at the
  speakers every ten seconds, now tells the views when the set of resting speakers changed.
  A chip outlives its rest by ten seconds at most. Pinned by a test.
- When Stop saves before the last speaker pass comes back, the save is right but the open
  views are not told. Left as it is, and recorded: the page reads the saved speakers when it
  is opened again.
- Over a full cap on listed speakers a small speaker that comes back can lose its place. Not
  a step back from `main`, which cut the same speaker earlier. The runbook says so.
- Corners of publishing the order while rendering, none of which it could make visible.
  The comment in the source says what can happen with two readers.

Its view of the two notes on the rule (a pause, and a person who says a second every few
minutes): neither should hold the change back; the second is worth counting on a real run.
Both are in the runbook as things an operator will see.

Now: the Rust tests in the groups touched, "586 tests run: 586 passed"; the app tests in the
three files, 60 passed. The gates and the run through the app come next, on this head.

2026-10-14: The run through the app, the views in the app, and acceptance criterion 3.

The run. A development build of this branch (commit cb591c9a) recorded a public meeting of 39
minutes and four people on an idle machine, with nothing else running, and stopped by itself.
The rule acts on the lines the transcription service really sends: the recording loop told the
views ten times that the set of resting speakers had changed, the first at 4 minutes 48
seconds. Read from the engine's once-a-minute samples of the same run:

| | Speakers listed, a number once given kept (`main`) | With the rule |
| --- | --- | --- |
| Mean over the meeting | 5.2 | 3.8 |
| After the first ten minutes | 5.5 | 4.1 |
| Most at any minute | 7 | 6 |

Every speaker that rested held 2 to 4 seconds. Every person who had said ten seconds kept a
listed speaker in every sample, as without the rule. So in this run acceptance criterion 2
holds: after the first ten minutes the list is the four people, with a fifth speaker now and
then. The 7.5 for four people in the note of 2026-10-13 is the mean over replays of long
meetings with the reference's line times, where today's live passes give one person several
speakers that each hold the bar; that part is LUM-0330's.

Saved at Stop: four speakers shown for the four people, 91.5% of speech under the right
speaker and 5.8% under a wrong one; two more speakers under the bar, hidden; none saved as
resting. No refused pass and nothing in the log that should not be there. Live passes took 61
ms at the median and 113 ms at most, as on `main` (65 and 123 in the run of 2026-10-13).

That run cannot show the views: a fresh data folder opens on the set-up page, so no page that
lists speakers was open. A second run did. The same build and meeting for 13 minutes, the
set-up page marked as passed in the fresh folder, the session's Transcript tab opened through
accessibility presses, and the page read from the accessibility tree every 15 seconds (the
speaker chips in page order, and how many lines carry each label):

- At 4:49 and 4:59 of the recording three small speakers rest. The list goes from six chips to
  `Speaker 1`, `Speaker 3`, `Speaker 5` within one reading of each log line. The other chips
  keep their numbers, and the resting speakers' lines read `Unknown speaker`.
- At 9:58 one of them speaks again and is back within one reading as `Speaker 6`, the number
  it had, in the place it had in the list.
- A speaker new a minute later is `Speaker 7`. It does not take a resting speaker's number.
- At 12:17 `Speaker 6` rests again and its chip goes within one reading.
- Twice the set of resting speakers changed and no chip moved: lines of two resting speakers
  went to speakers that were shown.
- After Stop the list reads `Speaker 1` to `Speaker 4`: the numbers close up, four speakers
  for the four people, and nothing is saved as resting.

No number of a shown speaker changed at any reading. The records of both runs are in the run's
evidence folder.

Acceptance criterion 3. The rule cannot add speech under a wrong speaker: it only stops
showing a speaker, and those lines read `Unknown speaker`. For a newcomer's wait there is now
a test in place of an argument. A scripted meeting of twenty minutes (a host, three people who
say little, a fragment that never holds the bar, a newcomer from minute twelve) is read after
every line as the views read it and as it is saved, which is the same list without the rule:
every speaker gets its first number on the same line either way, a speaker rests only after
it had a number, and the fragment is never marked resting. Undone on purpose (a speaker that
never had a number may rest), the test fails. The short replay runs cannot differ at all:
the engine is untouched, and the harness scores a number once given as kept.

Where the criteria stand: 1 recorded (2026-10-13); 2 met in the run through the app and not on
the long replays, for the reason above; 3 as just described; 4 two reviews, the tests of both
in the code, and the runbook.

The Rust tests in the groups touched (the live buffer, the recording loop, the recap labels,
the assistant labels, the database): "587 tests run: 587 passed". With `pnpm ci:parity` the
gates passed at commit cb591c9a, the one before this note and its test: "2314 tests run: 2314
passed, 78 skipped" in Rust and 3,116 app tests. They run again on the head before the pull
request.

2026-10-14 (evening): Done. Pull request #547 merged as commit e5efc24c on the owner's written
authorization of 2026-10-14 ("Verify , observe and merge as needed.", given for #546, #547, #549
and #550). Hosted CI could not run (account billing), so the merge went through the recorded
local verification of `.rules/blocked-verification.mdc`: after #546 had merged, the branch was
rebased onto `main` (the status board only) and `pnpm ci:parity` gave `local-parity-pass` at the
commit that merged ("2315 tests run: 2315 passed, 78 skipped" in Rust, 3,116 app tests). The
criteria stand as the note above says: criterion 2 is met in the run through the app and not on
the long replays, for the reason recorded, which is LUM-0330's ground. The hosted run is owed on
the merge commit and is listed in LUM-0243 (#305).
