# LUM-0207 — One speaker's monologue shatters into many rows

**Status:** In Progress
<!-- Not In Review: both fixes below (4a8b320, f1dd186) are committed on this branch but not
     merged into `main`. `git merge-base --is-ancestor 4a8b320 main` fails, so the guard's own
     rule (a status of In Review/Done must name a commit reachable from the integration
     branch) is not satisfied yet. Setting this ticket to In Review would be the exact defect
     LUM-0147 exists to prevent. -->
**Landed:** <not merged — committed as 4a8b320 and f1dd186 on `feat/phase1-app-hardening`; `main` is at 95b44b8 and is not a descendant>
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-08-05
**Updated:** 2026-08-07
**Related:** LUM-0203 (lowered the character limit — made this worse), LUM-0191 (the rule itself)

## Problem

Reported with a real transcript. One person talking continuously renders as three rows, each
repeating the speaker's name and avatar:

```
00:00  GH  Gitlab Host:  Assignment is okay. We have committe coming up...
00:16  GH  Gitlab Host:  What kind of announcements do we make? Um, at GitLab...
00:41  GH  Gitlab Host:  So it takes a while. So if you look back over the past year...
```

The owner's question is the right one: *"wouldn't that be more user friendly if all comes in under
one until same speaker keeps talking?"*

**This is not vendor-specific and must not be fixed per vendor.** `opensNewTurn` is the single rule
both the live view and the committed transcript use, for every vendor.

## Cause

Two of the three clauses in `opensNewTurn` fire on a speaker who has not changed:

1. `LIVE_TURN_PAUSE_MS = 1500` — the same speaker resuming after 1.5 s starts a new row. A person
   thinking mid-sentence pauses longer than that routinely, so this fires constantly in real speech.
   The 16 s and 25 s gaps above are not pauses between *turns*; they are the row boundaries this
   rule created, and the timestamps are of the rows, not of silence.
2. `LIVE_TURN_MAX_CHARS` — a long turn splits at a sentence boundary once it passes the limit.

**LUM-0203 lowered that limit from 360 to 200 and made this materially worse**, roughly doubling how
often the length clause fires. That change was made to answer the opposite complaint — ElevenLabs
rendering twenty seconds as one wall of text — and it was measured against a single-speaker
20-second reader fixture, which cannot show what repeated speaker headers look like in a meeting.
Two reports, opposite directions, and the fixture used could only see one of them.

## What good looks like

A row ends when the **speaker changes**. That is the boundary a reader is actually tracking, and it
is the only one that carries meaning for them.

The two clauses to reconsider, in order:

1. **Pause.** Almost certainly wrong at 1.5 s for a speaker who has not changed. Either remove it
   for the same-speaker case or raise it far enough that it only fires across a genuine turn gap.
2. **Length.** Still needed — an unbounded row is the ElevenLabs complaint returning — but the limit
   should serve readability, not act as a turn boundary. A same-speaker length split should not
   repeat the speaker header, which is what makes the current output look like three separate turns.
   The design review of LUM-0203 recommended exactly this and it was not done:
   *"pair it with a presentation-only tweak that mutes the repeated header for same-speaker,
   length-only continuation rows."*

That recommendation is the key: separate **where the text breaks** from **where the speaker header
repeats**. They are currently the same decision, and they should not be.

## Acceptance criteria

1. A single speaker talking continuously renders as one turn, however long, with one header.
2. A length split inside one speaker's turn does not repeat the speaker header or avatar.
3. A speaker change always starts a new row with a header.
4. Live and committed agree, as LUM-0205 requires, so nothing moves.
5. Verified against a real multi-speaker meeting capture (AMI), not a single-reader fixture.

## Notes / updates

- 2026-08-05 — Filed from the owner's transcript. The lesson worth keeping: LUM-0203's fixture could
  not have shown this defect, and the number was tuned on it anyway.
- 2026-08-07 — Status corrected from In Review to In Progress: both fixes are written, tested, and
  committed on this branch, but neither has been merged into `main`, so they are not yet
  evidenced as landed.

## 2026-08-05 — first half landed; second half needs a different approach

**Landed:** the pause clause no longer ends a turn. That was the direct cause of the reported
00:00 / 00:16 / 00:41 split. A turn now ends only when somebody else starts talking.

**Attempted and reverted:** marking a length-split row as `continuesSpeaker` inside
`groupIntoSentencesWithSpans`, so the renderer could drop the repeated avatar and name.

It does not work as grouping state, and the reason is worth recording because it is not obvious.
The flag was computed from the loop-local `current` — "a row opened while the speaker did not
change". `regroupIncrementally` resumes from a sentence boundary with `current === null`, so the
first rebuilt row cannot tell whether it continues the row above it, and the incremental path and a
full regroup disagree on that row. Caught by the existing identity guard over 150 rows.

**The approach that works:** derive it at render time from the adjacent row, not in grouping. The
list has row `i-1` in hand; a row continues the previous speaker when
`row.speakerId === previous.speakerId` and the previous row did not end a turn. That is a property
of a *pair* of rows, which is why storing it on one of them fights the incremental grouper.

Where it goes: the parent that maps rows to `TranscriptSentenceRow` — `LiveTranscriptFinalsBlock`
and its `renderRow` callback, plus the session transcript list — passing a `continuesSpeaker` prop.
`TranscriptSentenceRow` then suppresses the voice tag, avatar and speaker control for it, keeping
the timestamp and the clip button, which are per-row and still useful.

## 2026-08-05 — closed

Both halves are in.

1. A pause no longer ends a turn. That was the direct cause of the reported 00:00 / 00:16 / 00:41
   split: 1.5 s is crossed constantly mid-thought, so a turn ended whenever the speaker paused to
   think. A turn ends when somebody else starts talking.
2. A row whose speaker is unchanged from the row above shows no tag, avatar or name.
   `markSpeakerContinuations` is a pure pass over the display list, applied after coalescing because
   coalescing changes which rows are adjacent. An unattributed row is never marked — claiming it
   continues the speaker above would assert an identity nothing established.

The approach matters as much as the result. Flagging the row during grouping was tried first and
reverted: `regroupIncrementally` resumes at a sentence boundary with no previous row in hand, so it
cannot tell whether the row continues the one above, and the incremental path then disagreed with a
full regroup on the first rebuilt row. It is a property of a *pair* of rows, so it belongs after
grouping, not inside it.

1109 desktop tests pass, gate green.

