# LUM-0095 — Acoustic consolidation over-merges distinct speakers on real multi-speaker meetings

**Status:** Todo (reproduced + measured; fix is DER-gated, needs ground-truth RTTM — not blind-tunable)
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0055 (acoustic engine), LUM-0070 (consolidation/heal), LUM-0071 (0.70→0.45 recalibration),
LUM-0056 (DER scorer + bakeoff), LUM-0068 (segmentation), `speaker_engine/{mod.rs,gates.rs,der_eval.rs}`

## Symptom (reproduced, loopdriver iter 21, real labelled recordings)

Ran the production acoustic engine (threshold_eval harness, VAD segmentation, ResNet34-LM embedder) over
the three committed labelled recordings in `test-data/` (converted MP3→16 kHz mono WAV; folder name = truth):

| Recording | Truth | Engine clusters (pre-consolidation) | After LUM-0070 consolidation | Closest 2 centroids (cos) |
|---|---|---|---|---|
| Bengali talk show | **3** | 2 (under) | **1** (over-merged) | 0.481 |
| English "Effective Meetings" | **6** | 5 (under) | **3** (over-merged) | 0.633 |
| English "Product Marketing" | **7** | 10 (**over-split**) | 10 (no merge) | 0.546 |

Two failure modes, both real:
- **Over-merge (Bengali, English-6):** LUM-0070 consolidation collapses distinct speakers — 3 people → **1**
  identity, 6 people → **3**. The `production-engine` vs `sweep-copy` counts have parity (the engine matches
  the offline reference implementation), so this is not an engine/sweep divergence — it is the *threshold*.
- **Over-split (English-7):** segmentation/clustering yields 10 clusters for 7 people; consolidation does not
  help (0 merges).

## Root-cause hypothesis

The **closest inter-speaker centroid cosines on real audio are 0.48–0.63** — *above* the shipped
`MIN_ACOUSTIC_COSINE_FOR_MATCH = 0.45` (which consolidation reuses as its merge floor). So consolidation,
whose job is to heal one voice split across vendor labels (LUM-0070), instead merges *different* voices whose
centroids happen to sit within 0.45. This is the flip side of LUM-0071: 0.45 was chosen because ResNet34-LM
*same*-speaker cosine is ~0.45–0.55, but on these recordings the *different*-speaker distribution overlaps
that range, so no single global threshold cleanly separates same-vs-different for every voice set (esp.
same-language / similar-timbre speakers like the Bengali talk show). Segmentation granularity is the other
lever (English-7 over-split; consistent with LUM-0068's "segmentation is the #1 DER lever" finding).

Caveat: threshold_eval clusters **pure-acoustically** off VAD segments, *without* the live vendor's turn
labels as a prior. Live behavior also carries vendor diarization, so the on-device count may differ — but a
consolidation merge floor (0.45) that is below the real inter-speaker cosine floor (~0.48) is a genuine
over-merge risk regardless.

## Why NOT blind-fixed here

Raising the consolidation/match threshold to stop the over-merge would risk (a) re-introducing the
cross-vendor split LUM-0070 exists to heal, and (b) the LUM-0071 over-split on voices whose same-speaker
cosine is ~0.45–0.55. Picking a safe threshold needs the **per-segment same-vs-different ground truth**
(RTTM) for these recordings to measure the actual same/different separation and DER at each candidate
threshold — which we do not have yet (the `test-data/` files ship as MP3 with no diarization reference). A
blind bump to the owner's no-compromise speaker lane is exactly what the standing rule forbids.

## Fix direction (DER-gated)

1. **Enabler:** generate a pyannote (or equivalent) RTTM/segments reference for each `test-data/` recording
   (LUM-0056 territory), commit as fixtures. Then `der_eval` can score DER + same/different separation per
   threshold, not just raw cluster counts.
2. Sweep the consolidation/match threshold (and a per-recording AS-Norm cohort) against DER across all three
   recordings; pick the value (or an adaptive/again-normalised rule) that minimises DER without re-splitting.
   Consider decoupling the *consolidation merge* floor from the *recognition match* floor (they need not be
   equal — merge should likely be stricter than recognise).
3. Address English-7 over-split via segmentation hop/window (LUM-0068) in the same DER-gated pass.

## Acceptance
- [ ] RTTM references committed for the three `test-data/` recordings; `der_eval` reports DER per threshold.
- [ ] Consolidation no longer collapses the Bengali (3) / English-6 (6) recordings to 1 / 3 identities, and
      English-7 no longer over-splits, DER-gated (no regression on jfk same/different separation).
- [ ] Owner on-device live re-verify.

## Verification
- Repro command (any labelled WAV): `LUMEN_EVAL_WAV=<file.wav> cargo test -p lumen --bin lumen
  speaker_engine::der_eval::threshold_eval -- --ignored --nocapture` → compare `clusters: production-engine`
  and `consolidated(LUM-0070)` to the true speaker count.
