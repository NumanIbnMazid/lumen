# LUM-0329: A long meeting does not keep early extra speakers on screen

**Status:** In Progress
**Issue:** #531
**Created:** 2026-10-11
**Updated:** 2026-10-12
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

2026-10-13: Correction to the notes of 2026-10-12 above. The replays of app captures they quote
(extra small speakers at Stop: 9 shown for 4 people on one capture, 6 to 9 on others) heard the
wrong audio: the app's line times run a few seconds ahead of the audio file, and the replays
read the file at the app's times (LUM-0333). Replayed on the file's clock, all five captures
end with 4 speakers shown for the 4 people. So there is no evidence left here of extra
speakers at Stop after LUM-0328. What remains is the live view: on the same captures the list
on screen grows from 7 to between 9 and 12 while a two-hour meeting records, and the app
itself had 14 speakers on its lines just before Stop.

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
