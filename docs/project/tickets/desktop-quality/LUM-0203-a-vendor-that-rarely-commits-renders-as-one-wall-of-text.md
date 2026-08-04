# LUM-0203 — A vendor that rarely commits renders as one wall of text

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-07-31
**Issue:** #264
**Landed:**
**Related:** LUM-0191 (live caption reflow), LUM-0202 (late attribution moves words)

## Problem

Reported from a real live session:

> ElevenLabs — Live transcription is slow and not runtime. Also transcription appears as bulk.

Measured on the registered 20 s fixture, ElevenLabs delivers **20 partials and exactly one final**.
The partials arrive steadily from 2447 ms, roughly one per second; the single final lands at
20704 ms — the end of the audio. Speechmatics produced 39 finals over the same waveform.

So the words *are* arriving at a normal cadence. What never arrives is a commit, and the transcript
is built out of commits.

Two consequences, and the second is the one that reads as "bulk":

1. Nothing settles until the end, so the whole meeting is one in-flight hypothesis.
2. That hypothesis grows without bound. A turn is split at `LIVE_TURN_MAX_CHARS` only when the
   current row `isComplete`, and completeness is derived from terminal punctuation on the segment
   that closed the row. A partial that is still growing never closes one, so the 360-character
   limit is never reached in a state where it can fire. Twenty seconds of speech render as a single
   line, then commit as a single block.

The limit is doing nothing precisely when it is most needed.

## Goals

- A long stretch of speech reads as several lines whether or not the vendor commits.
- The split falls at a sentence boundary, so no line begins mid-clause.
- Live and committed agree about where it falls, or this becomes LUM-0191 again.

## Non-goals

- Making ElevenLabs commit more often. Its commit-on-pause behaviour is a vendor property.
- Any change to how quickly words appear. Partials already arrive about once a second; the
  complaint that it is "not runtime" is about settling, not about text appearing.

## Approach

Split an over-long turn at sentence boundaries *within* a segment, not only between segments. The
rule stays one function so both paths use it: once a row exceeds the limit, break at the last
terminal punctuation at or before it, and carry the remainder into the next row.

Applying it in grouping as well as in the live view is what keeps the two in agreement — otherwise
the single giant final would re-merge everything the live view had split, which is the reflow this
work has spent its time removing.

## Acceptance criteria

1. A single segment carrying several sentences and exceeding the limit renders as several rows.
2. Every row starts at a sentence boundary; no row begins mid-clause.
3. The live view and the committed transcript place the breaks identically.
4. A short segment is untouched, and a long segment with no terminal punctuation is not broken
   mid-word.
5. Existing reflow guards still pass.

## Verification

- `pnpm --filter @lumen/desktop test`
- `pnpm verify`

## Risks / edge cases

- Languages without Latin terminal punctuation, and a run of speech with none at all: the row must
  be allowed to exceed the limit rather than break somewhere arbitrary.
- The split must be stable as the partial grows, or each new word re-cuts the paragraph.

## Progress

The splitting rule is written, tested, and **now wired into both sides**.

`TailViewState`'s `append` variant now carries `precedingRows`, and
`LiveTranscriptPartialLayer` renders them in the same block as the committed finals, above the
in-flight tail. `groupIntoSentencesWithSpans` applies the identical rule, so the live view and the
committed transcript place the breaks in the same positions **and give them the same ids** — the
first piece keeps the segment id, later pieces are suffixed.

That id convention was got wrong first: preceding rows were numbered from the front while grouping
numbered from the back, so the texts matched while every id differed. React would have re-keyed and
remounted the whole turn at commit — identical text, visible flash. A test compares ids, not only
text, for exactly this reason. A second test drives the hypothesis through four growth steps and
requires that a row already drawn is never re-cut.

### What this does not resolve

Measured, the reported ElevenLabs case does **not** reach the split. Twenty seconds of that speech
is **345 characters**, and `LIVE_TURN_MAX_CHARS` is 360 — so the first break would come at roughly
twenty-one seconds of uninterrupted speech, and the reported turn renders as one row exactly as
before.

That question is now answered with measurement rather than left open. Splitting the 20 s passage at
a range of limits:

| limit | rows | longest row | approx seconds per row |
| --- | --- | --- | --- |
| 120 | 3 | 136 | 6.7 |
| 200 | 3 | 136 | 6.7 |
| 240 | 2 | 208 | 10.0 |
| 320 | 2 | 270 | 10.0 |
| **360 (was)** | **1** | **345** | **20.0** |

At 360 the reported turn is a single row — the reported defect. At 200 it is three, one per
sentence. `git log -S` shows 360 was introduced as a round number alongside `LIVE_TURN_PAUSE_MS`
and never tuned against anything, so there was no deliberate choice to preserve.

`LIVE_TURN_MAX_CHARS` is now **200**. The whole desktop suite — 1082 tests including every reflow
guard — passes at that value. Shorter rows do not add movement: a break is sticky once drawn
(LUM-0202) and rows only ever end on sentence boundaries, so this chunks the paragraph without
introducing churn. It is one constant and trivially revertable if it reads as too aggressive in a
real meeting.

Also landed on the way: `groupIntoSentences` was a second, near-identical copy of the grouping loop
and now delegates to `groupIntoSentencesWithSpans`. Two copies of the boundary rule is how the live
view and the committed transcript drifted apart originally (LUM-0191); this removes the last one.

## Notes / updates

- 2026-07-31 — The measurement matters more than the report here: "slow" and "bulk" turned out to be
  one commit-cadence property and one bug of ours sitting behind it.
- 2026-07-31 — Half of this was implemented and then reverted rather than shipped. The committed
  side split cleanly and its tests passed, but it would have introduced a reflow at commit time. A
  fix for one complaint that recreates another is not a fix.
- 2026-07-31 — Wired in after the tail view learned to carry preceding rows. Recorded honestly: the
  measured ElevenLabs turn is below the split threshold, so this alone does not change what the
  reporter saw.
