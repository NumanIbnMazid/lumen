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

The splitting rule is written and tested (`splitOverlongTurnText`, in the shared
`transcriptTurns.ts`), and is **deliberately not yet wired into grouping**.

Splitting the committed side alone would make the two sides disagree. `TailViewState` returns a
single `sentence`, so an over-long hypothesis renders as one live row; if grouping split the final
it becomes, every word after the first break would jump to a new line the moment it committed —
which is the reflow the rest of this work exists to remove, reintroduced by the fix for a different
complaint.

**What is needed first:** `TailViewState`'s `append` variant must be able to carry the rows that
precede the tail (`precedingRows: Sentence[]` or equivalent), and `LiveTranscriptPartialLayer` must
render them between the committed finals and the in-flight row. Once the live view can show a split
hypothesis, the same rule goes into `groupIntoSentencesWithSpans` and both sides agree by
construction.

Also landed on the way: `groupIntoSentences` was a second, near-identical copy of the grouping loop
and now delegates to `groupIntoSentencesWithSpans`. Two copies of the boundary rule is how the live
view and the committed transcript drifted apart originally (LUM-0191); this removes the last one.

## Notes / updates

- 2026-07-31 — The measurement matters more than the report here: "slow" and "bulk" turned out to be
  one commit-cadence property and one bug of ours sitting behind it.
- 2026-07-31 — Half of this was implemented and then reverted rather than shipped. The committed
  side split cleanly and its tests passed, but it would have introduced a reflow at commit time. A
  fix for one complaint that recreates another is not a fix.
