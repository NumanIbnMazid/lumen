# LUM-0279 — A speaker label changes in the middle of a sentence

**Status:** Todo
**Track:** desktop-quality
**Priority:** P3
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-09-03
**Updated:** 2026-09-04
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/385
**Landed:**
**Related:** LUM-0278 (removed every break this does not cause), LUM-0233

## Problem — corrected 2026-09-04, and the correction inverts it

This ticket was opened on a claimed identity: that after LUM-0278, the count of
residual mid-sentence breaks **equals** the count of mid-sentence owner changes
(10=10, 19=19, 0=0), so every remaining break was a speaker label moving. That
was wrong, and it was wrong in a way worth recording.

The two quantities matched because they were counting the same events under two
names. The "owner change" tally treated a transition to or from an **unowned**
row as an owner change. Those are not label changes; they are holes.

Decomposed properly, on each vendor's terminal rows for the 120 s AMI meeting —
every mid-sentence break classified by what actually caused the fold to refuse:

| vendor | rows | lines | mid-sentence breaks | **caused by a hole** | caused by an owner change |
| --- | ---: | ---: | ---: | ---: | ---: |
| ElevenLabs | 60 | 25 | 10 | **9** | 1 |
| Soniox | 68 | 24 | 0 | 0 | 0 |
| Speechmatics | 266 | 50 | 24 | **20** | 4 |

**Roughly 90% of the residual fragmentation is rows nobody owns**, not a label
moving mid-sentence.

And the few genuine owner changes are not defects. Scored against the AMI turn
truth, every one of them is a **real** speaker change — 1 of 1 on ElevenLabs, 4
of 4 on Speechmatics, 0 spurious anywhere. The speakers genuinely changed there.
Suppressing those switches would improve this ticket's metric while making
attribution worse, which is the trap the four rejected proposals were walking
into.

The correlation that does hold is with unattributed rows: Soniox leaves 1 row
unowned and has 0 hole breaks; ElevenLabs leaves 5 and has 9; Speechmatics
leaves 15 and has 20.

## What this means

The owner-change defect this ticket is named for is **real but rare**, and on
the evidence it is not what the reader sees. The lever on the reported
fragmentation is **naming more rows**, not switching owners less often — which
is the refusal-versus-error trade already recorded across the legs (`live` 7
unnamed / 1 wrong against `live-paced` 1 unnamed / 3 wrong, and `conference` at
40% unnamed with 0 wrong).

That work belongs with the coverage tickets, not here. This ticket stays open
for the narrow case its title describes, at P3 rather than P1, with the
measured note that no instance of it observed so far has been an error.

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

## Corrected twice: the free legs could not measure this, and now can

An earlier revision of this ticket called `scripts/speaker-harness.sh live` "a
reproduction that costs nothing". That was wrong, and the correction matters
more than the original claim did.

The free legs synthesise their vendor finals in-script:

```python
"text": f"turn {i}",          # speaker-harness.sh:267, :357, :419, :506
"turn_key": f"t{i}",          # speaker-harness.sh:269, :359, :421, :508
```

No punctuation on any row, so `ends_sentence` is uniformly false and **every**
boundary between two named owners reads as mid-sentence. And a unique
`turn_key` per final means every export membership is exactly one row, so the
merge fold never merges anything. Measured after instrumenting: the `live` leg
reports **16** mid-sentence owner changes over 30 rows — which is simply its
count of named-owner changes, an upper bound, not the quantity this ticket is
about.

What that leg does show is real but narrower: a wrong row taking the **previous**
speaker's identity, attributed to the `local_first_window` writer. That is
evidence about the carry-over direction. It is not this metric, and tuning a
threshold against it would be measuring the wrong thing.

### Fixed, and the fixture's own claim held

The fixture generator carries a comment saying its text is *"a placeholder: this
leg scores who spoke, not what was said, and the buffer only needs a row to hang
the attribution on"*. That is a testable claim, so it was tested: punctuate on a
fixed cadence independent of the truth segmentation — every third row ends a
sentence — and change nothing else.

Every attribution number is unchanged, on all four legs, and every gate still
passes. The claim holds: row text does not influence attribution. What moved is
only the measurement:

| leg | correct / wrong / unnamed | covered | mid-sentence changes, before → after |
| --- | --- | --- | ---: |
| `live` | 22 / 1 / 7 | 4/4 | 16 → **10** |
| `live-paced` | 26 / 3 / 1 | 4/4 | 23 → **14** |
| `single-turn` | 26 / 2 / 3 | 5/5 | 23 → **15** |
| `conference` | 18 / 0 / 12 | 4/4 | 8 → **4** |

The drop is the point. Before, with no punctuation anywhere, every boundary
between two named owners read as mid-sentence and the number was just a count of
speaker turns. Now roughly a third of boundaries fall at a sentence end and stop
being counted, so what remains is the quantity this ticket is about.

Deliberately *not* changed: the `turn_key`, which stays unique per row. Grouping
rows into multi-row memberships would put two owners inside one `ExportTurn`,
where `append_segment` hands the whole membership a single owner by newest
repair — which could mask the very thing being measured. Unique keys mean every
row is its own membership, so the fold compares row N's sentence end against row
N+1's owner directly, which is exactly the definition.

So the free legs are now a genuine iteration loop for this ticket, at no vendor
cost. The three vendor meeting legs remain the scoreboard, because their audio is
real speech rather than a synthetic ledger.

## The instrument, and what it revealed

`export::mid_sentence_owner_changes` (LUM-0279, landed) counts merges the
re-flow refused **only** because two named owners differ. It is computed inside
the fold in `reflow_export_turns_counted`, not over its output, because that is
the only place the quantity is defined; `ends_sentence` and its punctuation
tables stay private so a second, drifting definition cannot grow elsewhere.
Holes and full-stop boundaries are deliberately excluded — the first is a
coverage defect with different repairs, the second is a break the rule wanted.

Instrumenting exposed a separate hole worth its own attention. `der_eval.rs`
computes `covered` — distinct readers actually covered — under the comment
*"the count a merge cannot hide: two readers folded into one cluster show up
here as one"*, and then **never asserted it**. The only count assertion was
`durable_speakers.len() >= truth`, a **cluster** count, which stays at four when
two readers fold together and something else splits. So acceptance criterion 3
below was assertable by any proposal without evidence. It is now gated per leg
at that leg's own truth count via `LUMEN_LIVE_REPLAY_MIN_COVERED`.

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
