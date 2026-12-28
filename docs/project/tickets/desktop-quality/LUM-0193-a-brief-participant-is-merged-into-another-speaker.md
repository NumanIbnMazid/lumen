# LUM-0193 — A brief participant is merged into another speaker

**Status:** Deferred (superseded by LUM-0287, 2026-09-26)
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-09-26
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
(`captured_live_local_first_replay`), both at `5870fc9` and at `7cf9117`:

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

1. **The recovered turn matches an existing cluster.** Since `7cf9117`, a turn whose embedding
   window had to be padded may recognise an existing voice but may never originate a new one
   (`SpeakerEngine::attribute_turn_to_known_voice`, added under LUM-0192). If D's padded embedding
   clears `MIN_ACOUSTIC_COSINE_FOR_MATCH` (0.45) against a neighbour, D is absorbed by
   construction. At `5870fc9` the same rows had no embedding at all and fell to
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

  **That next step was taken too, and it also failed.**

  `local_speaker_evidence`'s tie-break was changed from recency to containment: on equal overlap,
  prefer the observation the row consumes the most of, so a one-second span entirely about this
  row beats a four-second rolling context that merely passes through it. Measured alone, nothing
  moved — with the shipping rule the brief speaker's turns are refused, so no cluster of theirs
  exists to win any tie. Measured together with distinct-origination, so that the clusters do
  exist:

  | fixture | shipping | distinct-origination + containment tie-break |
  | --- | --- | --- |
  | brief-speaker: owners / durable | 3 / 3 | 3 / 3 (**unchanged**) |
  | balanced: owners / durable | 4 / 4 | **5** / 4 |
  | balanced: unknown rows | 0/30 | **2/30** |

  Both changes reverted. The tree is back to what is committed, verified by re-running the
  balanced replay (4 / 4 / 4, zero unknown rows).

## Where this stands

**Four hypotheses have now been falsified by measurement**, and each one is recorded above with
its numbers so nobody repeats them:

1. The acoustic match threshold is too low — no; raising it splits a real speaker (cosine 0.672)
   before it finds the missing one.
2. The 4 s local acoustic context is too short to isolate a one-second remark — no; longer
   contexts embed fewer turns and find no more speakers.
3. Padded evidence is refused when it should originate a voice — no; admitting clearly distinct
   padded evidence creates the clusters and still yields three owners, while costing a phantom
   hypothesis and two unattributed rows on the balanced fixture.
4. Row attribution's recency tie-break gives a brief speaker's row to a neighbour — no; the
   containment tie-break changes nothing, alone or combined with (3).

The evidence is consistent and narrow: **the acoustic evidence for the fourth person exists and is
unambiguous** (four turns, all below the distinctness bar, against matches clustering at 0.808),
**a cluster can be created for them**, and **their rows still end up elsewhere**. Something between
cluster creation and the speaker projection is consolidating or discarding them.

The two places left to look, neither yet examined:

- the consolidation paths that merge clusters after creation — `print_overlap_consolidation`,
  `acoustic_relabel_heal`, and the local-first re-attribution sweep that rewrites already-committed
  rows when a newer window disagrees;
- `snapshot_speakers_for_ui`, which marks low-evidence clusters `provisional` and applies a
  visible-speaker cap. Five clusters existed and three survived into the projection under the
  origination experiment, so the loss may be entirely in this projection rather than in the engine.

Two more attempts were made and both failed, but reading the code they touched narrowed the search
much further than the measurements did.

5. **The repair veto is too strict.** `reattribute_rows_for_local_window` will only revise an
   already-assigned row on a single observation when the winning acoustic span *fully covers* the
   row and no other cluster's span does. A recovered one-second remark can never satisfy that: its
   own span is slightly narrower than the vendor's text row, while a neighbour's four-second
   rolling context always covers the row completely. Limiting the competitor test to observations
   no more than twice the row's length — a long context is describing the conversation around a
   row, not the row — changed nothing on its own, and nothing when combined with
   distinct-origination either.

6. **What the failure of (5) exposed.** With origination enabled, five clusters exist and only
   three reach the speaker projection, and the two that vanish own **zero rows**.
   `snapshot_speakers_for_ui_limited` builds its projection from
   `snapshot_rows_with_evidence(&evidence)`, where `evidence` is the set of speaker ids actually
   present on committed segments — so a cluster that never wins a row is not merged away, it is
   simply invisible. The question is therefore entirely "why does the brief speaker never win
   their own row", and the answer is not in clustering, thresholds, tie-breaks or the repair veto.

   The strongest remaining lead, from the same reading: the sweep **skips any row whose assignment
   reason is not `local_first_window`**, treating every other reason as terminal ownership. The
   surviving clusters on this fixture carry `finalize_adjacent` as well as `local_first_window`.
   If the brief speaker's rows were claimed by `finalize_adjacent` before their acoustic evidence
   landed, no later evidence can ever move them — which fits every measurement taken, including
   why relaxing the veto had no effect.

**Resolved — see the entry below. The stop recorded here was lifted when the owner raised the
cost ceiling, and the seventh attempt succeeded.**

**This investigation was stopped here rather than continued, deliberately.** Six candidate
fixes have now been implemented, measured and reverted. Plumbline's rule for repeated unexplained
failure is to stop rather than keep cycling, and the pattern is clear: each attempt costs a full
measurement pass and the last four have all failed for the same underlying reason — the defect is
not where the knob is.

**What the next session should do first, before touching any code:** instrument row *ownership*,
not clustering. Record, for every committed row on the brief-speaker fixture, which cluster
claimed it, under which reason, at what time, and every later attempt to revise it together with
the branch that refused. That trace will name the mechanism outright. The `finalize_adjacent`
terminality above is the hypothesis it should test first.

- 2026-07-31 — Opened from the reproduction above. The `brief-speaker` fixture profile was added
  to `scripts/der-meeting-turn-benchmark.sh` in the same change so the defect is reproducible from
  a clean clone with no private data. Capabilities selected: the repository's own DER and live
  replay harnesses supplied the evidence; independent review is delegated to a separate reviewer
  context at the publication boundary.

- 2026-07-31 — **Fixed. Both fixtures now report four speakers and zero unknown rows.**

  The chain, end to end, is what made this hard: every earlier attempt was upstream or downstream
  of a different link, so each one changed nothing.

  1. A brief participant's remarks are about a second long, so every embedding window is padded.
  2. Padded turns could match a known voice but never create one, so no cluster was ever made.
  3. With no cluster their rows stayed unattributed.
  4. `finalize_adjacent` then took the short unattributed run and, because the rows on both sides
     shared a speaker, assigned the whole run to that speaker. It consulted text adjacency and
     duration only, never the acoustic timeline. A brief participant's interjection has exactly
     that shape.
  5. Even with a cluster, the speaker projection marks it `provisional` — 3 s of speech fails every
     duration bar — so it would have rendered as `Unknown speaker` anyway.

  Four changes, which only work together:

  - **Padded evidence may create a voice when it is clearly distinct *and* corroborated.** Distinct
    means below `MAX_ACOUSTIC_COSINE_FOR_DISTINCT` from every known voice; corroborated means a
    second unmatched window resembling the first. One odd window is noise — a bad boundary, a
    cough, music — and admitting it invents a participant. A person who is really in the room
    speaks more than once. The pending set is bounded at `MAX_PENDING_VOICES`.
  - **`finalize_adjacent` refuses to inherit** a run when the acoustic timeline names a different
    voice for any row in it. The refusal uses the strict `unambiguous_local_speaker_at` lookup, not
    max-overlap: overruling a textual inheritance needs evidence that stands on its own, and a
    max-overlap guess vetoed inheritances that were right. The guard only ever refuses — it can
    never create or rename a speaker.
  - **A cluster unlike every other voice is promoted regardless of duration**, provided it has been
    observed at least `MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY` times. Duration is the wrong proxy
    for "is this a real person" when the person only ever says short things; distinctness answers
    the question directly, and the observation bar is what stops one odd window being promoted.
  - The tie-break and repair-veto experiments from the previous entry stayed reverted. They were
    not part of the fix.

  **Measured on the live replay through the production worker:**

  | | before | after |
  | --- | --- | --- |
  | brief-speaker: durable speakers / truth | 3 / 4 | **4 / 4** |
  | brief-speaker: unknown rows | 0/30 (given away) | **0/30 (correctly named)** |
  | balanced: durable speakers / truth | 4 / 4 | **4 / 4** |
  | balanced: unknown rows | 0/30 | **0/30** |

  **Everything else is unchanged, which is the point.** Both offline DER profiles are identical to
  before (balanced 14.87% DER / 11.71% miss / 1.08% conf; brief-speaker 18.10% / 14.27% / 1.12%;
  B³-F1 1.000 on both), and `scripts/speaker-harness.sh` passes both legs with identical numbers
  (LibriSpeech DER 14.37% / B³-F1 0.967; AMI DER 27.65% / B³-F1 0.905). The changes are confined to
  the live path.

  **Regression tests.** `padded_evidence_needs_a_second_sighting_before_it_becomes_a_person` and
  `padded_evidence_that_resembles_a_known_voice_never_originates` cover the origination rule, and
  both were verified to fail without it. `finalize_still_inherits_a_run_no_acoustic_evidence_contradicts`
  guards the original purpose of `finalize_adjacent`, so the new veto cannot quietly disable
  inheritance for a speaker's own filler.

  The veto now has its own test too —
  `finalize_does_not_inherit_a_provisional_run_the_acoustics_assign_elsewhere` — verified to pass
  with the veto and fail without it.

  **Getting there took two wrong tests, and both were wrong in the same instructive way: they
  passed for reasons that had nothing to do with the veto.** The first asserted that an
  *unattributed* row with contradicting acoustic evidence is not inherited, but strict evidence on
  an unattributed row is consumed by the earlier `finalize_local_timeline` step, so the inheritance
  path is unreachable and the assertion measured nothing. The second fixed that by putting the row
  on a provisional cluster, but pushed the segments out of time order — the run walk reads the
  segment array in order, so the interjection had no following neighbour and there was nothing to
  inherit from either way. Both were caught only by removing the veto and checking the test still
  failed. A regression test that has not been watched to fail is not yet a regression test.

  **What is still not proven.** These fixtures build a brief participant from a LibriSpeech reader
  who sounds nothing like the others. A real brief participant who genuinely resembles someone else
  in the room may still be unrecoverable from acoustic evidence alone; the honest outcome there is
  an unknown row, which the veto now guarantees, rather than a confident wrong name.

- 2026-08-09 — **Reopened against registered real-meeting vendor evidence; the synthetic replay is
  necessary but not sufficient.** At published HEAD `f89a3fb9`, the focused AMI ES2004a meeting-row
  gate was run twice and reproduced identically. Speechmatics heard both scoreable 1–3 s
  interjections, Soniox heard both, and ElevenLabs heard one of two; the rendered row recall was
  nevertheless **0/2, 0/2, and 0/1**. Every heard interjection remained inside a row whose majority
  words belonged to another person. The final rendered rows mixing two people's words were
  **5 / 2 / 1**, and one Speechmatics row also displayed the wrong named speaker.

  This does not invalidate the four-link local replay repair above: that fixture still proves a
  clearly distinct brief voice can become durable without inventing a participant on the balanced
  control. It does invalidate treating that result as closure of the user-facing vendor path. The
  current failure occurs after ASR has supplied the interjection's words and before the reader gets
  a separate, correctly attributed row.

  **Repair-forward scope.** Preserve the corroborated acoustic origination and promotion rules.
  Replace the frontend's frozen-capture-fitted seam word-count guess with ownership established by
  the Rust live path, where provider-label correlation, word timing, and the local acoustic timeline
  are available. A brief turn may remain visibly unidentified while evidence settles, but its words
  must not be silently printed under a neighbour's name or later migrate between rows. Fresh paid
  captures for Speechmatics, Soniox, and ElevenLabs are required because stored row snapshots cannot
  re-run changed Rust ownership logic.

  **Current acceptance addition:** on each fresh registered AMI vendor capture, every scoreable
  interjection whose words the vendor emitted has its own stable row with a non-null, truth-consistent
  speaker identity; no regression to the balanced brief-speaker replay, the LibriSpeech/AMI speaker
  harness floors, or settled-caption row stability. Private meeting recordings may inform read-only
  aggregate diagnosis only and must not become fixtures or run artifacts.

## Board sync — 2026-09-26

Deferred: Superseded by the live redesign (LUM-0287, PR #427, commit 8ffcfed6): each turn is judged from its own audio, and the brief-speaker shape now scores 100% on the harness. Reopen if a real capture still absorbs a brief speaker.
