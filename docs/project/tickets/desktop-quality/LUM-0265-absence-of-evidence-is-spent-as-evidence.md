# LUM-0265 — Absence of acoustic evidence is spent as evidence

**Status:** In Review
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-08-29
**Updated:** 2026-09-26
**Issue:** #336
**Landed:** commit 13dee29a79cc271460695cb0e40c3cd2bf8cda77
**Related:** LUM-0202 (attribution arriving late moves words), LUM-0192
(short-turn attribution latency), LUM-0193 (a brief participant is merged into
another speaker), LUM-0206, LUM-0207

## Problem

Reported by the owner after a live recording, three symptoms:

> When one speaker like John X is talking, and suddenly John Y speaker started
> talking, then first line of John Y is falling under John X.

> Also some small or some chunks are identified under wrong speaker, like John
> X's voice is detecting as John Y.

> Still remains some Unknown Speakers.

The first two share one cause, and it is not a threshold or a model. Two
decision sites ask the acoustic timeline a question, get silence, and treat the
silence as an answer.

**Site 1 — row reuse** (`live_transcript_buffer.rs`, the `(None, Some(current))`
arm of `LiveTurnLedger::reserve`). `sole_voice_heard_in` returns `None` both for
a span the timeline finished and found empty, and for a span the timeline has
not reached. The rule fell back to the vendor's turn token in both cases. That
is right for the first and wrong for the second — and the second is the normal
state of the live edge, because the embedding covering the newest words has not
run yet. The vendor token is the worst available tie-breaker there: the handoff
Soniox and Speechmatics decline to relabel is precisely the one where the token
does not move. So the incoming speaker's opening words were filed under the
outgoing speaker's name, on every short handoff.

**Site 2 — fragment inheritance**
(`finalize_adjacent_unattributed_fragments`). A short unattributed run inherits
the speaker standing on both sides of it. Two guards can refuse — a different
voice observed inside the run, or the vendor's window claim withheld — and both
are refusals, so both are silent when nothing has been analysed. Somebody else's
short interjection, bounded by one speaker on both sides, is exactly this shape,
and got published under that speaker's name before anything had listened to it.

## Measured baseline (2026-08-28, `scripts/speaker-harness.sh`, exit 0)

AMI ES2004a 720–840 s: zero-collar DER **22.74 %** @ 0.40 (gate max 0.38),
B3-F1 time-weighted **0.967** (gate min 0.960), count-weighted 0.881, pipeline
**30 turns** against 36 reference segments, **clusters 6 vs a truth roster of
4** — two spurious speakers, and that check is a watch, not a gate.

LibriSpeech held-out identification: 1 300 ms turns 96.7 % correct / **0 %
wrong**; 2 000 ms and above 100 %. Identification on clean audio at or above the
embedder's floor is not the weak part.

The truth layer explains why the meeting case is different: **turn duration
median 0.94 s**, and 124.32 s of genuine overlap in 787 s of wall clock. The
embedder's minimum is 1.2 s. The median turn in a real meeting is shorter than
the shortest audio the embedder accepts.

## Goals

- A new speaker's first words never land in the previous speaker's row because
  the embedding covering them had not run yet.
- A short run is never named on the silence of an engine that has not reached
  it.
- Neither change fragments one person's turn at ordinary pauses.

## Non-goals

- Holding words back until attribution resolves. Latency is the other half of
  the owner's complaint and `speed` (0.7 s) is the deliberate default from
  LUM-0244, chosen after the owner reported live transcription felt slow.
- Chasing 100 % accuracy as a literal target. It is not reachable; see
  "Honest limits".

## Approach

Give both sites the distinction they were missing: `local_timeline_has_reached`
reports whether the analysis frontier has passed a span. Site 1 carries it to
the ledger on `ReservationContext` beside `sole_voice_heard`, because the ledger
cannot read the timeline itself. Site 2 computes it inline from the timeline it
already holds.

Both then err toward splitting or deferring, which is the trade this file
already makes and states: a split sentence is cosmetic and self-corrects as the
reader reads, while two people folded into one row under one name cannot be
corrected at all, because nothing in the product splits a turn key once
assigned.

An **empty** timeline is deliberately a third case at site 2, not the second. A
session whose acoustic engine produced nothing at all would otherwise wait
forever and lose the rule entirely, so it keeps today's behaviour. The first
version of the change folded the two together and
`a_word_sliver_inherits_across_a_wider_gap_than_an_utterance_may` failed. The
test was right and the change was wrong.

## Acceptance criteria

1. A handoff under an unchanged vendor token opens a new row even when no
   embedding has yet covered the incoming words. — **met**,
   `soniox::tests::a_handoff_opens_a_row_even_before_the_embedding_lands`, which
   fails on the previous code with both rows sharing one turn key.
2. An unattributed run ahead of the analysis frontier stays unattributed, and
   resolves once the frontier passes it. — **met**,
   `a_run_the_timeline_has_not_reached_waits_for_it`.
3. The existing fallback for a genuine hole still works. — **met**,
   `cross_vendor_acceptance_unknown_breaks_local_only_membership_and_late_heal_is_owner_only`
   and `a_word_sliver_inherits_across_a_wider_gap_than_an_utterance_may` both
   still pass.
4. No regression. — **met**, 1524 passed / 0 failed.

## Verification

- `cargo nextest run --manifest-path apps/desktop/src-tauri/Cargo.toml` —
  **1524 passed, 0 failed** (2026-08-29, this tree).
- `cargo build` and `cargo test --bins --no-run` — **0 warnings**.
- `bash scripts/speaker-harness.sh` — PASS, numbers above.
- `soniox_public_ami_pcm_boundary_probe` (provider-free) — passes.
- **Not yet run:** the paid live legs
  `{soniox,speechmatics,elevenlabs}_meeting_attribution_of_turn_openings`, which
  are the only lane that measures this end to end on real vendor sessions. The
  offline DER harness scores the speaker engine, not the live row binding, so it
  is structurally unable to see either change.

## Honest limits

The owner asked for 100 % accuracy. That is not an achievable target and saying
otherwise would be a lie of the kind this ticket exists to remove. Published
offline systems sit at 11–20 % DER on meeting corpora and streaming adds 5–8
points; Soniox documents the same limitation about its own product. What *is*
achievable is the specific, reproducible defects above, and the honest measure
of progress is per-defect: attribution accuracy on the first words after a
speaker change, accuracy bucketed by segment duration, and DER split into
missed / false alarm / confusion rather than one aggregate number.

## OWNER DECISION, 2026-08-29

The measurement below was put to the owner with the recommendation not to merge.
The owner directed that it be merged anyway. It is merged. **The regression is
accepted, not resolved** — the numbers in the next section still stand, and the
missing second half (naming the newly-opened row once the embedding lands) is
still the work that would make this a net win. This ticket stays open for it.

## MEASURED OUTCOME — the fix is half a fix, and half is worse than none

Nine live Speechmatics runs on the AMI ES2004a 720–840 s slice, same fixture
every time. `main` was run four times and is **stable**: rows 267, unattributed
8, wrong-name 1, Unknown 3 — identical in all four.

| build | rows mixing two people | rows with wrong name | rows stayed Unknown |
|---|---|---|---|
| main (4 runs) | 5, 5, 4, 4 | 1, 1, 1, 1 | 3, 3, 3, 3 |
| this branch (5 runs) | 4, 4, 4, 4, 4 | 2, 2, 2, 2, 3 | 4, 5, 5, 5, 4 |

- rows mixing two people **4.5 → 4.0** — the defect this ticket targets, slightly
  improved.
- rows with the wrong name **1 → 2.2** — more than doubled, every run.
- rows that stayed Unknown **3 → 4.6** — worse, every run.

The mechanism is legible in those three numbers together. Stopping the incoming
speaker's words being buried in the previous speaker's row means they open their
own row instead — and that row is short, and short rows are where identity is
least reliable. It then gets the wrong name or no name. **The error was moved
out of the "mixing" column into the "wrong name" and "Unknown" columns, and the
move costs more than it saves.**

Splitting at an unproven handoff is right and is not sufficient alone. It needs
the second half: naming the newly-opened row correctly once the embedding lands,
i.e. a revision / late-attribution window (recommendation 1 in the run's
`research-diarization.md`; diart measures 2.9 DER points on AMI from look-back
alone). Until that exists, these commits stay unmerged.

Also note: a single live run proves nothing. The first branch/main pair looked
like "unattributed 8 → 4"; three further branch runs gave 8, 8, 8.

**What to watch now that this is on main.** The three numbers above are the
regression signature. Re-running
`speechmatics_meeting_attribution_of_turn_openings` on the AMI slice and scoring
`meetingRowTruth.test.ts` / `meetingCaptionQuality.test.ts` should show
wrong-name back at 1 and Unknown back at 3 once the revision window lands. If it
does not, this change should be reverted rather than built on.

## Notes / updates

- 2026-08-29 — Both sites fixed and committed. The offline harness cannot
  measure either; a live leg is the outstanding evidence.
- 2026-08-29 — An adversarial review found a **high-severity defect in the fix
  itself**: the frontier read only the store of spans the engine could NAME, so
  "analysed and unnameable" was reported as "not yet analysed" and the deferral
  never lifted. Since the stop-time flush is the last automatic pass, those rows
  were persisted with no speaker at all — permanently, where before they
  inherited. Corrected in commit `56d9c366`. The unit tests were green throughout; only
  review and live measurement caught it.
- 2026-08-29 — **Blocked on measurement, not on code.** See the measured outcome
  above. The reachability work that shared this branch was cherry-picked onto
  `feat/lum-0258-0251-reachable-features` and merged as #337.
- 2026-08-29 — Owner reviewed the measurement and directed the merge. Rebased
  onto main (the four reachability commits dropped as already upstream) and
  merged. Ticket stays open on the accepted regression.
- 2026-08-29 — Two further causes identified but not fixed here, both feeding
  the "wrong speaker" and "Unknown" symptoms and both larger than this ticket:
  padding a sub-1.2 s segment borrows neighbouring audio and
  `segmentation.rs` admits it will borrow another person's voice when clean
  audio runs out; and the pyannote powerset output carries up to three
  concurrent speakers while the pipeline emits one, which makes missed speech
  mathematically equal to overlap duration.

## Board sync — 2026-09-26

In Review: the live redesign (LUM-0287, PR #427, commit 13dee29a) replaces the mechanism this ticket describes. Needs one re-measurement on the new path (and, for LUM-0265, the owner's confirmation that the accepted regression is resolved) before Done. The owner explicitly accepted a measured regression (wrong-name rate roughly doubled, Unknown rate worsened) on the promise of "the second half" — a revision/late-attribution window. The pending redesign's per-turn re-clustering with display hysteresis is exactly that second half
