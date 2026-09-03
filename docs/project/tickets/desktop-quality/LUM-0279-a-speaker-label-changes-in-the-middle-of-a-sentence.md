# LUM-0279 — A speaker label changes in the middle of a sentence

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-09-03
**Updated:** 2026-09-03
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/385
**Landed:**
**Related:** LUM-0278 (removed every break this does not cause), LUM-0233

## Problem

A sentence is attributed to one speaker for its first half and another for its
second. The reader sees both symptoms the owner reported at once: words landing
under the wrong name, and one sentence broken across lines.

Measured 2026-09-03 on 120 s of AMI natural meeting audio, four speakers, on
each vendor's terminal rows — the state a reader keeps, after both stop-time
repairs — before and after LUM-0278's sentence rule:

| vendor | rows | chars/row | owner changes landing mid-sentence | mid-sentence breaks before | after LUM-0278 |
| --- | ---: | ---: | ---: | ---: | ---: |
| ElevenLabs | 60 | 32.2 | **10** | 45/59 (76%) | **10**/24 (42%) |
| Soniox | 68 | 30.6 | **0** | 42/67 (63%) | **0**/23 (**0%**) |
| Speechmatics | 266 | 7.0 | **19** | 225/265 (85%) | **19**/49 (39%) |

The last two columns are the whole ticket. After the sentence rule, the count of
remaining mid-sentence breaks **equals** the count of mid-sentence owner changes
— 10 and 10, 19 and 19, 0 and 0. A merge may never cross an owner change, so
each one forces exactly one break, and nothing else does.

So there is no remaining gain in the line rule, and 0% is not a target: Soniox
reaches it today on this fixture. What separates the other two from it is
attribution moving mid-sentence.

## Why this is not the same as "unattributed rows"

Distinguish two failures. A row nobody owns is a *hole*, and the stop-time
repairs already close most of them (1, 5 and 15 rows survive of 68, 60 and 266).
This ticket is the other one: two rows of one sentence carrying two **different
named** owners. That is not a coverage gap, it is a wrong answer, and it is what
makes a reader say a speaker was detected as somebody else.

## Scope

- Reduce owner changes that land mid-sentence, on the evidence the pipeline
  already has at the moment it decides.
- A sentence's own boundary is evidence. The engine currently decides row
  ownership without consulting whether the previous row's sentence had ended,
  and a mid-sentence boundary is much weaker prior evidence of a real speaker
  change than a boundary at a full stop.

## Out of scope

- The line rule. LUM-0278 is done and provably at its ceiling here.
- Vendor row granularity. Speechmatics emits 7.0 characters per row against
  ~31 for the others; that makes the defect more visible, not different. Soniox
  scores 0 with 30.6 and ElevenLabs scores 10 with 32.2, so granularity alone
  does not predict it.

## Acceptance criteria

1. Mid-sentence owner changes fall on all three vendors on this fixture, with
   ElevenLabs and Speechmatics moving toward Soniox's zero.
2. No regression in the offline legs: `meeting` keeps B3-F1 1.000 and 4=4,
   `ami` keeps its DER and B3-F1 bounds, `library` keeps 0 wrong names.
3. Durable speakers stay at 4/4 on all three vendors. A fix that buys sentence
   continuity by refusing to name people is not a fix.
4. A gate that fails on a rise. See LUM-0280 — the current vendor gates are
   one-sided in the direction where this defect hides.

## A reproduction that costs nothing

The vendor legs are the real signal and each run spends money. The live
row-binding leg reproduces the same shape for free, with no vendor in path:

```bash
bash scripts/speaker-harness.sh live
```

Measured 2026-09-03:

```
live row truth: rows=30 correct=22 (73.3%) wrong=1 (3.3%) unnamed=7 (23.3%)
                distinct-readers-covered=4/4
  median row length: correct=3500ms wrong=2000ms unnamed=1200ms
  wrong rows took: previous speaker=1 next=0 unrelated=0
  wrong rows by writer: {"local_first_window": 1}
```

Three things that leg hands you that the vendor legs do not. The wrong row took
the **previous** speaker, which is the carry-over direction this ticket is
about. It names the writer that made the call — `local_first_window`. And wrong
rows are short (median 2 000 ms against 3 500 ms for correct ones), so whatever
guard is added has to work where the evidence is thinnest.

One row in thirty is a thin signal to tune against, so treat this leg as the
fast loop and the three vendor legs as the scoreboard.

## Do not simply make switching harder

`local_first_window` already carries measured guards, and the measurements are
in the source beside them: `MAX_WORD_SLIVER_RUN_MS` exists because a row of
250 ms - 1 s sandwiched between one speaker really is that speaker only 81% of
the time in the 0.75-2 s neighbour band, and LUM-0193 records a widened rule
"dissolving a quiet participant into whoever they interrupted". Raising the bar
for a mid-sentence switch trades this defect for that one. Acceptance criterion
3 exists to catch the trade: durable speakers must stay at 4/4.

## Verification

- Re-run the three `*_meeting_attribution_of_turn_openings` legs and re-score
  the table above from each vendor's terminal rows.
- `bash scripts/speaker-harness.sh` for the offline legs.
