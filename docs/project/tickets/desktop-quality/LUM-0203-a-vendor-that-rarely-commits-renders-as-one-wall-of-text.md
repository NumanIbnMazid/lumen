# LUM-0203 — A vendor that rarely commits renders as one wall of text

**Status:** In Progress — nothing external blocks this. The splitting rule and its unit tests are committed but unreferenced; the wiring was reverted on 2026-08-04 after independent review found four defects.
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-08-19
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

## 2026-08-04 — the split was wired in, reviewed independently, and reverted

Three independent reviewers were run on this session's work because the rule requires it and I had
been reviewing my own changes. The caption reviewer returned **DEFECTIVE**, with four findings, and
the first was verified here directly before acting:

1. **A long final that split was permanently duplicated.** The per-piece loop pushed the same
   segment index once per piece, breaking the strictly-increasing `firstSegmentIndex` invariant that
   `regroupIncrementally`'s resume point depends on. Reproduced: one 550-character final plus one
   appended final yields row ids `[L, L#0, L#1, L, L#0, L#1, L#2, N]` — duplicate React keys, ~500
   duplicated characters, and it never heals.
2. **The live tail never split once a single final existed.** `withOutgrownRows` was reachable only
   through the `!last` branch, so with one committed final a 335-character hypothesis was one live
   row and three committed rows. The test certifying the two agreed passed `[]` as the finals list —
   the one input that takes the delegating path. A vacuous test, again.
3. Where the split did fire, the tail re-rendered the outgrown rows' words.
4. The two splitters split different units — per segment versus per accumulated turn — so a
   220-character hypothesis was 2 live rows and committed as 1. That is the reported defect, caused
   by the fix for a different one.

**Reverted.** `splitOverlongTurnText` and its unit tests stay: the rule itself was checked for
termination and integrity across every edge input and is sound. Nothing calls it. `LIVE_TURN_MAX_CHARS`
stays at 200, which acts through the between-segment rule and is unaffected by this revert.

The blocking lesson: the whole thing shipped with `tsc` clean and 1088 tests green. None of the four
defects had coverage, and the one test written to prove the two paths agreed exercised the only
input where one of them delegates.

**To do this properly** the two splitters must operate on the same unit — the accumulated turn, not
the segment — and `firstSegmentIndex` needs to stop being a per-row parallel array before a row can
exist that does not begin a segment.


## Status audit — 2026-08-19

- Status corrected from `Blocked` to `In Progress`. The ticket named no blocker and no action
  needing anyone outside this repository. What it actually records is engineering work that was
  reverted and has a known next step, already written down above: make both splitters operate on
  the accumulated turn rather than on the segment, and stop `firstSegmentIndex` being a per-row
  parallel array before a row can exist that does not begin a segment. That is In Progress.
