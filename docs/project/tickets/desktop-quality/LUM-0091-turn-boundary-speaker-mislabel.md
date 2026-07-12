# LUM-0091 — New speaker's first seconds get attributed to the previous speaker

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0068 (pyannote segmentation), LUM-0069 (fork over-split hysteresis), LUM-0070
(consolidation/heal), LUM-0088 (live harness), `speaker_engine/segmentation.rs`,
`speaker_engine/embedding_worker.rs`, `live_transcript_buffer.rs`

## Symptom (owner report, 2026-07-12, live)

Speaker 1 talks and is labelled. Speaker 2 starts — but their first words are initially attributed to
**Speaker 1**, then after some seconds the engine corrects the label to Speaker 2. So there is a
lag/latency in the turn-boundary detection, and the transcript is briefly wrong before it heals.

## Analysis (from code; confirm on LUM-0088)

This is a diarization turn-boundary latency: the acoustic engine needs enough of speaker 2's audio to
(a) segment a new turn (pyannote) and (b) get an embedding confident enough to fork a new cluster
rather than extend the current one. Until then the incoming words ride the previous cluster. The
LUM-0069 hysteresis (2-consecutive-divergent before forking) deliberately trades boundary latency for
fewer spurious over-splits — so this is the expected tail of that tradeoff, but 8-9s-scale correction
(if it co-occurs with LUM-0090's latency) is too slow.

Likely levers: the segmentation window / hop size, the fork hysteresis count, and whether partial
(pre-final) words are attributed optimistically to the active cluster and only re-labelled on the
final. A late heal that rewrites already-shown words is jarring; attributing ambiguous leading words
to a provisional/"…" state until the fork resolves may read better than showing a confident wrong name.

## Partial fix landed (loopdriver iter 4) — confident single-observation heal

Reproduced the "briefly a separate/previous speaker, then corrects" behavior on the LUM-0094 headless
harness (`headless_cross_vendor_relabel_heals`): a voice under a new label / vendor stayed a **separate
identity for its first turn** because acoustic consolidation required **both** clusters at 2-observation
authority — so the heal only fired on the voice's *second* turn.

Fix (`speaker_engine::mod.rs` `find_consolidation_candidate`): allow the merge when one side is
authority-grade and the other is a fresh **1-observation** cluster, provided the cosine clears the
higher **single-obs floor (0.60)**. Same-voice cosine is ~0.69 and different-voice ~0.17, so 0.60
cleanly separates them; the 2-obs path is unchanged and the D-SPK-1 distinct-voice veto still applies.
The relabel now heals on the **first** turn. Verified on the harness (heals first turn) + distinct
voices still never merge + all 10 engine consolidation unit tests green. Cuts the mislabel window; the
residual boundary latency (segmentation/embedding turn granularity) is the remaining tail.

## Fix direction (once reproduced via LUM-0088)

Measure boundary-detection latency (turn start → correct label) on a 2-speaker clip. Tune the
segmentation hop + fork hysteresis for faster boundary response without reintroducing LUM-0069's
over-split, and consider holding a new turn's leading words as provisional until the cluster forks
instead of committing them to the prior speaker.

## Acceptance
- [ ] Boundary-detection latency measured on a labelled 2-speaker clip (LUM-0088 / der_eval).
- [ ] Turn-transition mislabel window materially reduced without increasing over-split (DER-gated).
- [ ] Owner live verify.
