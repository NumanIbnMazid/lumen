# LUM-0334: A sliver split off a person does not keep them as two speakers at Stop

**Status:** Todo
**Issue:** #536
**Created:** 2026-10-12
**Updated:** 2026-10-12
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Related:** LUM-0328, LUM-0329

## Problem

In a meeting longer than one stretch (about 24 minutes), Stop decides the meeting in overlapping
windows and one more pass, the tying pass, joins the pieces of a person heard in distant parts
(LUM-0328). A window sometimes splits a few seconds off a person into a group of its own, with
a change of speaker heard beside it. Under the speaker bar (3% of line time, at most 20 seconds)
such a group is a leftover: it is not shown as a speaker.

The tying pass is told to keep that leftover from the person. When the person's later speech
sounds a little nearer the leftover than their early speech does, the pass puts the later
speech with the leftover and bars that group from the early speech. The person is saved as two
speakers, and the leftover becomes the speaker holding their later speech.

Measured in LUM-0328 on 56 runs of long public meetings, the shipped rule (told about every
pair kept apart) against telling the tying pass only about two real speakers:

- No run loses more than 0.3 points of right or wrong speech; ten runs show fewer speakers and
  none more.
- Four runs gain more than a point of speech under the right speaker: 47.5% to 61.2%, 62.6%
  to 66.6% and 50.8% to 52.2% (three runs on reference-timed lines) and 81.8% to 84.2%
  (ES2004 a to d, sequential lines with timing noise).
- The pass over a saved recording of ES2004 a to d goes from 83.2% right with 6 groups of 20
  seconds or more to 83.7% with 5.

It was not shipped because the same leftover is also the only evidence in a different case.
When somebody who sounds like another speaker says less than the bar early on, their few lines
are a leftover kept apart from that speaker. Told nothing about it, the tying pass joins that
person's later speech to the other speaker: two people shown as one. The sixth review of
LUM-0328 measured it on made-up meetings at the shipped window: the later speech ended under
the wrong person in 8 and 10 of 12 meetings with three early lines (3 and 3 with the shipped
rule) and in 6 and 9 of 12 with five (0 and 0). One pass over a meeting small enough for it
keeps the two apart in 11 or 12 of 12 at those settings; where few changes of speaker are
heard it joins them in 5 to 9 of 12, and so does the shipped rule. No real-audio run has such
a pair, so how often a real meeting reaches that case is not known. The made-up figures need
the two voices to be heard as quite alike: the effect is full at a likeness of 0.62 and above
and absent at 0.58.

Nothing the pass holds today tells the two cases apart: in both, the leftover and the person
are different, the later speech is nearer the leftover, and nothing was heard between the later
speech and the person.

**User impact:** in some long meetings one person is saved as two speakers after Stop, the
second one a new speaker holding their later speech. Nobody gets a wrong name.

## Goals

At Stop a person whose later speech is a little nearer a sliver split off them is one speaker,
and somebody who said little early and sounds like another speaker still keeps their own later
speech.

## Scope

### In scope

- A long public fixture for the look-alike case, built from registered public audio: two people
  the voice model hears as alike, one of them saying less than 20 seconds early and talking at
  length more than a window later.
- Measure, on that fixture, the long legs of LUM-0328 and the sixth review's made-up meetings:
  - how much nearer the later speech is to the leftover than to the person in each case, read
    with the margins the engine already uses for "clearly nearer" (LUM-0300, LUM-0324);
  - what keeps the leftover apart in each case (a heard change, a refusal) and whether the
    two cases differ in it;
  - telling the tying pass only about two real speakers, as measured here.
- The made-up look-alike meetings as an ignored test in the repository. They are three parts
  of 750 lines at the shipped window: three people talk in the first, and a fourth who sounds
  like one of them says three or five lines right after lines of that person; two of the
  others talk through the second; the fourth talks with them in the third. Twelve meetings
  each with every change of speaker heard and with half of them heard.
- Build what separates the two in
  `apps/desktop/src-tauri/src/speaker_engine/row_attribution/long_meeting.rs`, with tests.

### Out of scope

- How one pass groups lines, and any recognition threshold of the ordinary pass.
- Extra small speakers shown at Stop (LUM-0329) and replays that differ from the app
  (LUM-0333).

## Acceptance criteria

1. The look-alike fixture exists and both rules are measured on it.
2. The gains listed above are kept on the long legs, and on the fixture and the made-up
   meetings the later speech is not joined to the other person more often than with the
   shipped rule.
3. No run of the replay, library or long benches gains wrong-named speech.
4. Tests pin the rule and an independent review approves.

## Verification

The long legs, the new fixture and the review's made-up meetings; focused tests with undo
checks; the full suite and both clippy forms; `pnpm ci:parity`.

## Notes

2026-10-12: Opened from LUM-0328. Leaving leftovers out of the telling was built there, measured
on every real-audio run and committed; the sixth review then showed its price on made-up
look-alike meetings, and the stricter rule was put back before the merge. The change itself is
one filter in `attribute` on the pairs the tying pass is told about: both speakers must hold
the speaker bar (`holds_the_floor`). It is also on the local branch
`spike/lum-0334-leftovers-not-told`, which the merge leaves out of `main`. The reviews'
generator for the made-up meetings is with the run's records (`lab/lum-0334` in the run
directory), not in the repository. Both measurements are in LUM-0328's Notes. The existing test
`a_leftover_is_told_apart_too_so_a_look_alike_keeps_their_later_speech` pins both sides: the
look-alike kept apart, and the person left in two. Capabilities: the replay harness and the
long legs; the fixture registry; an independent reviewer at review time.
