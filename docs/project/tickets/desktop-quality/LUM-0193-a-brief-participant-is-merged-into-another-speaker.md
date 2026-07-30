# LUM-0193 — A brief participant is merged into another speaker

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-07-31
**Issue:** #254
**Landed:**
**Related:** LUM-0192 (short turns never get a speaker), LUM-0128/LUM-0129 (a provisional cluster
is not a person), LUM-0119 (speaker harness)

## Problem

Someone who only ever says short things — "yeah", "agreed", "wait, which one?" — does not appear
in the meeting at all. Their words are not marked unknown. They are handed to whichever other
participant the engine thought was talking, under that person's name, with no sign anything went
wrong.

That is worse than the "Unknown speaker" problem LUM-0192 describes. An unknown row is visibly
uncertain and a user can correct it. A row confidently attributed to the wrong person is a quote
put in somebody's mouth, and nothing on screen suggests checking it.

Reproduced deterministically on a new labelled fixture
(`PROFILE=brief-speaker scripts/der-meeting-turn-benchmark.sh`): a four-person call, 105 s, where
speaker D contributes four remarks totalling **4.0 s**, all of them about a second long. Everyone
else speaks 24–38 s.

Replayed through the production local-first worker
(`captured_live_local_first_replay`), both at `e44b59f` and at `0bda9a9`:

```
truth=4  distinct transcript owners=3  local hypotheses=3  durable speakers=3
visible-unidentified = 0/30 (0.0%)
```

Three clusters for four people, and a zero unknown rate — because D's rows were given away rather
than left open. The harness's own assertion fails with
`captured 4-speaker session over/under-detected`. **The two commits behave identically, so this is
not a regression from the short-turn recovery work; that work is what made the fixture worth
building.**

The offline pipeline does separate D: the same audio scores four clusters at threshold 0.40 with
B³-F1 1.000 and DER 18.10%. So the acoustic evidence is sufficient and the loss happens later —
in how a short turn's evidence is allowed to become, or join, an identity.

Two mechanisms are candidates and this ticket must distinguish them by measurement, not by
argument:

1. **The recovered turn matches an existing cluster.** Since `0bda9a9`, a turn whose embedding
   window had to be padded may recognise an existing voice but may never originate a new one
   (`SpeakerEngine::attribute_turn_to_known_voice`, added under LUM-0192). If D's padded embedding
   clears `MIN_ACOUSTIC_COSINE_FOR_MATCH` (0.45) against a neighbour, D is absorbed by
   construction. At `e44b59f` the same rows had no embedding at all and fell to
   `local_speaker_at`'s max-overlap lookup, which would hand them to whichever rolling context
   covered that time — a different route to the same wrong answer.
2. **The promotion gate.** `MIN_CONFIRMED_LOCAL_SPEECH_MS` (5 s) with `MIN_CONFIRMED_LOCAL_FINALS`
   (3), or `MIN_SUSTAINED_LOCAL_SPEECH_MS` (8 s) contiguous. D's 4.0 s across four turns clears
   the final count and fails every duration bar, so even a correctly separated D cluster would
   render as `Unknown speaker` rather than as a person.

## Goals

- A participant who speaks only briefly is either named or visibly unknown — never silently
  attributed to somebody else.
- The four-speaker brief-speaker fixture detects four speakers.
- No new phantom participants: the bar for originating an identity stays strict where the evidence
  is ambiguous.

## Non-goals

- Changing the embedding or segmentation model.
- Caption layout (LUM-0191) and vendor latency.
- Overlapped-speech separation.

## Scope

In scope: `apps/desktop/src-tauri/src/speaker_engine/mod.rs` (origination rules),
`apps/desktop/src-tauri/src/live_transcript_buffer.rs` (promotion gate),
`apps/desktop/src-tauri/src/speaker_engine/embedding_worker.rs`, and
`scripts/der-meeting-turn-benchmark.sh` as the measurement of record.

Out of scope: vendor adapters, cloud routing, the recap and Assistant paths.

## Implementation plan

1. **Measure which mechanism fires.** Print the cosine between D's turn embeddings and each
   existing cluster in the replay, and confirm whether D is absorbed at match time or separated
   and then suppressed at promotion time. Fix what the measurement names, not what seems likely.
2. **If absorbed at match time:** allow evidence that is *clearly distinct* from every existing
   cluster to originate an identity even when its embedding window was padded, while continuing
   to refuse the ambiguous middle band. "Below the match threshold" is not the same as "clearly a
   different voice", and only the second is safe grounds for creating a person.
3. **If suppressed at promotion:** separate the question "is this a distinct voice?" from "has
   this voice spoken enough?". A cluster that is acoustically well separated from every other
   cluster is a person regardless of how little they said; a marginal one is not.
4. **Re-measure both fixture profiles and both harness legs after each step.** A step that fixes
   the brief speaker but regresses `balanced`, LibriSpeech or AMI is reverted.

## Data model / migrations

None expected.

## Acceptance criteria

1. `PROFILE=brief-speaker` replayed through `captured_live_local_first_replay` reports four
   durable speakers against a truth of four, with a regression test that fails before the change.
2. D's rows are attributed to D, or left explicitly unknown — never to another participant.
3. `PROFILE=balanced` does not regress on miss%, conf% or DER.
4. `scripts/speaker-harness.sh` passes both legs within existing bounds.
5. No new durable speaker appears on any fixture where one did not appear before.

## Verification

- `PROFILE=brief-speaker scripts/der-meeting-turn-benchmark.sh` and the matching live replay
- `PROFILE=balanced scripts/der-meeting-turn-benchmark.sh` and its replay
- `scripts/speaker-harness.sh` (both legs)
- `pnpm verify` before publication

## Risks / edge cases

- Loosening origination is exactly how phantom participants appear. Criterion 5 exists to catch
  that, and the ambiguous band must stay refused rather than guessed.
- A brief speaker who genuinely sounds like another participant may be unrecoverable from acoustic
  evidence alone. In that case the honest outcome is an unknown row, not a confident wrong name.

## Notes / updates

- 2026-07-31 — **Two candidate causes ruled out by measurement, and the search narrowed to the
  online clustering itself.**

  Sweeping the acoustic match threshold on the brief-speaker replay:

  | `LUMEN_LIVE_REPLAY_MATCH_THRESHOLD` | owners | hypotheses | durable | unknown rows |
  | --- | --- | --- | --- | --- |
  | 0.45 (shipping) | 3 | 3 | 3 | 0/30 |
  | 0.50 | 3 | 3 | 3 | 1/30 |
  | 0.55 | 3 | 3 | 3 | 1/30 |
  | 0.60 | 4 | 4 | 3 | 2/30 |

  The fourth cluster at 0.60 is not D. Its cosine to an existing cluster is **0.672**, which is a
  real speaker split in two, not a new voice found — and the three clusters at the shipping
  threshold sit at 0.13–0.41 from each other, so they are already well separated and D is *inside*
  one of them rather than hovering near a boundary. **Raising the threshold cannot fix this**; it
  fragments a participant who was correct before.

  Sweeping the local acoustic context length, on the theory that a one-second remark is hard to
  isolate inside a 4 s context zero-padded into a 10 s segmentation model:

  | `LUMEN_LIVE_REPLAY_CADENCE_MS` | turns embedded | durable speakers |
  | --- | --- | --- |
  | 4000 (shipping) | 27 | 3 |
  | 6000 | 18 | 3 |
  | 8000 | 14 | 3 |

  Longer contexts embed fewer turns and find no more speakers. **Context length is not the cause
  either.**

  What that leaves is the difference between the two clustering paths. The offline pipeline scores
  this exact audio at four clusters with B³-F1 1.000 using an order-independent agglomerative pass
  over every embedding at once. The live path uses the engine's online greedy assignment: each
  turn is compared to the current centroids and, on a match, folded into one. D's first remark
  merging into a neighbour is therefore unrecoverable — the merge moves that centroid toward D,
  which makes every later D remark match it more strongly. `assign_turn_acoustically` has no
  equivalent of the divergence fork the labelled-vendor path uses
  (`MIN_CONSECUTIVE_DIVERGENT_TURNS_FOR_FORK`), so nothing ever revisits the decision.

  **The next measurement to take**, and the one this ticket should not proceed without: the actual
  cosine between each of D's turn embeddings and the centroid it was merged into.

- 2026-07-31 — **That measurement was taken. A third cause is ruled out, and the real one is now
  located.**

  The engine's online clustering left no trace of its decisions, so
  `speaker_engine::AssignmentTrace` was added — test-only, no product path changed — recording for
  every turn the cosine to the nearest existing centroid and whether the turn matched, originated
  or was refused. The replay prints the distribution.

  On the brief-speaker fixture:

  ```
  38 turns — 31 matched, 3 originated, 4 refused (padded, no match)
  matched cosines:  min 0.488  p25 0.676  median 0.808  max 0.980
  refused cosines:  0.294, 0.174, 0.226, 0.266   (distinct bar 0.30)
  originated with best-cosine: -1.000, 0.065, 0.275
  ```

  D is **not** being merged into somebody at a marginal cosine. D's four remarks are the four
  *refused* turns, and every one sits below `MAX_ACOUSTIC_COSINE_FOR_DISTINCT` — as distinct from
  every known voice as the clusters the engine already originates from clean evidence (0.065,
  0.275). Matched turns cluster around 0.808, nowhere near. The acoustic evidence for a fourth
  person is unambiguous and present.

  **So the obvious fix was tried: let padded evidence originate when it is clearly distinct, while
  keeping the ambiguous 0.30–0.45 band refused. Measured, it was rejected.**

  | fixture | before | with distinct-origination |
  | --- | --- | --- |
  | brief-speaker: owners / durable | 3 / 3 | 3 / 3 (**unchanged**) |
  | brief-speaker: turns refused | 4 | 0 |
  | balanced: owners / durable | 4 / 4 | **5** / 4 |
  | balanced: unknown rows | 0/30 | **2/30** |
  | balanced offline DER | 14.87% | 14.87% |
  | LibriSpeech / AMI harness | PASS | PASS (identical) |

  It recovered nobody and cost a phantom hypothesis plus two unattributed rows. Reverted. The
  rejection is recorded in `attribute_turn_to_known_voice` so the next reader does not spend the
  same measurement discovering it again.

  **What that proves.** D's clusters *were* created under that rule — five originated, none
  refused — and still only three owners survived. The loss is therefore not in whether an identity
  is created. It is downstream, where committed transcript rows are pointed at a local acoustic
  cluster.

  `LiveTranscriptBuffer::local_speaker_evidence` picks the cluster with the greatest **absolute**
  time overlap of the row's span, breaking ties toward the most recently recorded observation. A
  one-second remark produces a one-second acoustic span; a neighbour's rolling four-second context
  overlapping the same row can equal or exceed that, so D loses their own row to whoever was
  talking around them. That is consistent with everything measured: the identity exists, the rows
  go elsewhere, and no threshold or origination rule touches it.

  **The next step is a rule change in row attribution, not in clustering.** Candidates, in the
  order they should be measured: prefer the observation covering the greatest *fraction* of the
  row rather than the greatest absolute overlap; and prefer an observation *contained* within the
  row over one that merely straddles it. Both must be measured against `balanced`,
  `brief-speaker`, and both harness legs — LUM-0163 chose the current tie-break deliberately, and
  the AMI leg has only 0.005 of B³-F1 margin.

- 2026-07-31 — Opened from the reproduction above. The `brief-speaker` fixture profile was added
  to `scripts/der-meeting-turn-benchmark.sh` in the same change so the defect is reproducible from
  a clean clone with no private data. Capabilities selected: the repository's own DER and live
  replay harnesses supplied the evidence; independent review is delegated to a separate reviewer
  context at the publication boundary.
