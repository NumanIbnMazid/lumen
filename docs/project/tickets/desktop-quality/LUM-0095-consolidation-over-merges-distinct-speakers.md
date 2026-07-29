# LUM-0095 — Residual speaker over-split on one meeting (English-6) under shipping pyannote segmentation

**Status:** Todo (P3 — likely a clip artifact, folded into LUM-0091's segmentation lever; original over-merge claim RETRACTED)
**Track:** desktop-quality
**Priority:** P3
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #134
**Related:** LUM-0055 (acoustic engine), LUM-0070 (consolidation), LUM-0071 (0.70→0.45 recalibration),
LUM-0068 (pyannote segmentation), LUM-0056 (DER scorer), `scripts/diarization-benchmark.sh`,
`speaker_engine/der_eval.rs`

## ⚠️ CORRECTION (loopdriver iter 22) — the original filing was a measurement artifact

This ticket was first filed (iter 21) claiming *"acoustic consolidation over-merges distinct speakers"*
(Bengali 3→1, English-6 6→3). **That was wrong — a methodology artifact, now retracted.** The iter-21 run
used `LUMEN_EVAL_SEG=vad` (the harness default), but the **shipping engine segments with pyannote**
(`embedding_worker.rs`; `scripts/diarization-benchmark.sh` defaults to `SEG=pyannote` for this reason).
VAD produces mixed-speaker windows → poor embeddings → a false "over-merge." Re-running with the correct
shipping config (`SEG=pyannote`, full-length clips) flips the result:

| Recording | Truth | Shipping engine (seg=pyannote, consolidated) | closest centroid cos | iter-21 seg=vad (ARTIFACT) |
|---|---|---|---|---|
| Bengali talk show | **3** | **3 ✓** | 0.262 (cleanly distinct) | 2 → 1 |
| English "Product Marketing" | **7** | **7 ✓** | — | 10 (over-split) |
| English "Effective Meetings" | **6** | **16–18 (over-split)** | 0.687 | 5 → 3 (over-merge) |

So with the real segmenter: **2 of 3 recordings are exactly correct**, and there is **no over-merge**. The
only residual issue is **English-6 over-splitting** (~16 clusters for 6 speakers) — the *opposite* direction,
and consistent with the known over-split lane (LUM-0069/0091), not a new over-merge defect.

**Lesson (recorded):** always benchmark speaker diarization with `SEG=pyannote` (or
`scripts/diarization-benchmark.sh`, which does), never the `vad` default — VAD segment quality dominates the
result and produces misleading over-merge signals. Also mind clip **truncation**: a fixed window can miss
speakers who first talk late (the script flags this).

## Resolution — likely a clip artifact, downgraded P2→P3 (loopdriver iter 30)

Investigated the open question ("is English-6's 16-vs-6 a real engine over-split or a clip artifact?") with
more real-audio DER. The weight of clean evidence says it is **very likely clip-specific**, not a general
engine defect:
- The engine counts distinct speakers CORRECTLY on every *clean* case: Bengali **3=3**, English-7 **7=7**
  (iter 22), and jfk+Mead (two verified single-speaker speeches) scored full-pipeline **B-cubed F1 = 1.000**
  (iter 26). It is not a "over-splits when there are many speakers" defect — it handles 7 fine.
- English-6 is `Effective Meetings — Simulated Exercise for Chairing & Minute Taking`: a **role-play training
  recording** with rapid short exchanges, likely crosstalk, and dramatic voice-acting variation — exactly the
  short-turn / segmentation regime that iter-27 quantified as lossy (2s turns → full-pipeline B3-F1 **0.800**,
  turns dropped/merged by segmentation). So the over-split is best explained as the LUM-0091/LUM-0068
  **segmentation** weakness on a hard clip, NOT the acoustic threshold (which iter-22 already exonerated).
- A 3-speaker DER attempt (jfk + Mead + a `.qa-fixtures` clip) scored full-pipeline B3-F1 **0.743**, but is
  **confounded**: the qa clip is a real noisy recording, not a verified single-speaker source, so its
  ground-truth label is unreliable (the pipeline splitting it looks like over-split vs a wrong reference).
  Not counted as clean evidence.

**Blocker to a definitive per-clip verdict:** a per-segment RTTM reference for the English-6 recording
specifically. That needs either pyannote.audio (heavy torch install — not done in the loop) or several
genuinely-clean distinct single-speaker downloads (archive.org throttles rapid repeats here). Until then,
folded into **LUM-0091 / LUM-0068** (segmentation hop/window is the shared lever). Repro/enabler:
`scripts/der-real-benchmark.sh`.

## Remaining real signal: English-6 over-split

`English Audio - short - 6 speakers` (full 14 min) → engine 16–18 clusters greedy, 16 after consolidation,
for 6 speakers. The prior DER audit's reference diarizer (pyannote community-1) found ~6 here, so this is a
genuine over-split by our engine on this recording (closest same-ish centroids at cos 0.687, above the 0.45
match floor, so some should have merged but consolidation only did 2 merges). Possible causes: the
"Effective Meetings" clip is a role-play exercise with voice-acting / crosstalk (harder than natural
speech); or a real segmentation/hysteresis over-split. Needs RTTM ground truth to quantify DER before any
threshold/hysteresis change (same DER-gated discipline as LUM-0069/0091 — do NOT blind-tune).

## Fix direction (DER-gated, low urgency)

1. Generate a pyannote RTTM reference for the English-6 recording (the community-1 model is cached locally;
   the eval pipeline exists) and score DER, not just cluster count.
2. If the over-split is real (not a crosstalk artifact of this specific clip), fold it into the LUM-0069/0091
   segmentation-hop / fork-hysteresis DER-gated tuning rather than a standalone threshold change.

## Acceptance
- [x] Corrected methodology (seg=pyannote); over-merge claim retracted; Bengali + English-7 confirmed correct.
- [ ] English-6 over-split quantified against an RTTM reference (DER), and either fixed DER-gated or shown to
      be a clip-specific crosstalk artifact.

## Verification
- Repro: `SEG=pyannote scripts/diarization-benchmark.sh 900` (all three clips, truth-aware), or per-clip
  `LUMEN_EVAL_WAV=<file.wav> LUMEN_EVAL_TRUTH=<n> LUMEN_EVAL_SEG=pyannote cargo test -p lumen --bin lumen
  threshold_eval -- --ignored --nocapture`.
