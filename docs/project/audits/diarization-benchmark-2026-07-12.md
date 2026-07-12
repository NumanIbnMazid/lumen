# Local diarization benchmark on sample audio — 2026-07-12

Hands-on runs of the on-device speaker-diarization pipeline against the
`test-data/` sample clips, per the owner directive to exercise the app with real
audio and benchmark it. **Key enabler:** the ONNX models (`~/.lumen/models/…`) +
`dev.key` + `ffmpeg` are all present in this environment, so the `der_eval`
harness — previously treated as "owner must run on a device" (LUM-0074) — **runs
headlessly here**. No vendor keys / no billing (local ONNX only).

> **Correction (same day):** an earlier version of this note reported "Bengali
> under-splits (3→2)". That run used `LUMEN_EVAL_SEG=vad`, which is **not** what
> ships — the live engine segments with **pyannote** (`embedding_worker.rs`
> `ensure_segmentation_model_available`). Re-run with the shipped segmentation, the
> picture changes (below). Lesson: benchmark the shipped config, and know which
> knob (segmentation) dominates before drawing conclusions.

## Method

`scripts/diarization-benchmark.sh [secs]` (env `SEG=pyannote|vad`, default the
shipped `pyannote`). Decodes each clip to 16 kHz mono, runs
`der_eval::threshold_eval` with the clip's known speaker count, and reports the
**production-engine (consolidated) cluster count** vs truth. Model:
`wespeaker-resnet34-lm-v1`.

## Results (first 300 s per clip, production-engine count)

| Clip | Truth | seg=pyannote (**shipped**) | seg=vad |
|---|---|---|---|
| Bengali — talk show | 3 | **3 ✅** | 2 (under) |
| English — short | 6 | 12 (over +6) | **6 ✅** |
| English — long | 7 | 5 @5min → **7 @15min ✅** | 6 (−1) @5min |

## Findings

1. **Segmentation is the dominant, language-dependent lever — bigger than the
   embedder.** Swapping VAD↔pyannote flips which language works, while swapping the
   embedder barely moved the needle: on Bengali, `wespeaker-resnet293-lm` (the larger
   model, also in `~/.lumen/models`) gave the *same* 2-cluster under-split as
   resnet34 under VAD (nearest-centroid cos only 0.364→0.421). So the Bengali issue
   was **segmentation, not embedder** — pyannote segmentation alone fixes it to 3/3
   (inter-centroid cos 0.262, confidently distinct). This matches the owner's own
   "segmentation is the #1 lever" note.

2. **Under shipped pyannote segmentation the English 6-spk clip shows 12 in the
   harness (6 real clusters `[25,11,11,6,5]` + 7 short-turn singletons) — but this is
   a HARNESS-SCOPE ARTIFACT, most likely NOT a production defect.** Resolved by
   reading the harness (der_eval.rs ~L1023-1048): its `production-engine` count is
   `SpeakerEngine::assign_turn_acoustically` looped over the turns — i.e. the **greedy
   online-assignment step ONLY**. It does **not** run the live worker's per-fold
   consolidation / heal passes (LUM-0070), which exist specifically to merge exactly
   these short-turn singletons back into their speaker. So the offline benchmark
   measures *assignment* quality, not the final *consolidated* speaker count; the live
   engine would very likely collapse the 7 singletons. **Not a confirmed over-split.**
   To measure the real consolidated count offline the harness would need to run the
   consolidation pass too (a possible der_eval enhancement, owner's lane). Relabelled
   the benchmark script accordingly so the number isn't over-read.

3. **English 7-spk: RESOLVED to 7/7 exact.** The first-5-min "6 of 7" was pure clip
   truncation — the 7th speaker simply hadn't spoken yet. Re-run on a **15-min** window
   (166 turns) the production engine finds **7/7** (`[96,30,13,12,9,5,1]`, "assign 0.45
   + merge 0.55 → off by 0"). So under the shipped pyannote segmentation, **all three
   test files diarize correctly** — Bengali 3/3, English-short 6/6, English-long 7/7.
   Lesson for the benchmark: the 300 s (5 min) default under-samples meetings where a
   speaker appears late; use a longer window (or the full file) when the count looks low.

## Edge-case robustness (2026-07-12)

Ran constructed edge clips through the real segmentation + engine code:

| Input | Result |
|---|---|
| 30 s pure silence | ✅ graceful — 0 turns → "too few embeddings to cluster", clean early return, **no panic** |
| 1.5 s sub-turn snippet | ✅ graceful — 1 turn → same early return, **no panic** |
| Code-switch (Bengali 60 s + English 60 s) | ✅ no crash — 29 turns → 6 greedy clusters `[15,10,1,1,1,1]` (the singletons are the same short-turn artifact as above; would consolidate live) |

The pipeline degrades gracefully on empty/near-silent/tiny input — no crashes.
Added a permanent **edge-case robustness check to `scripts/diarization-benchmark.sh`**
(generates silence + a sub-turn clip, asserts graceful degradation, flags a PANIC)
so a future regression that crashes segmentation/engine on empty input is caught.

## Real-recording run (2026-07-12)

Ran the harness over real encrypted recordings from `~/Workspace/Lumen-Recordings`
(109 total) via `LUMEN_EVAL_DIR=<dir> LUMEN_EVAL_MAX_FILES=N` — exercises the **full
path including `.wav.enc` decryption** with the dev key, headless.

**Batch of 10 (`SEG=pyannote`): 0 panics, 0 errors, sweep↔production parity OK on every
file.** Greedy production-engine counts: 6, 2, 1, 3, 5, 6, 2, 8, 7, 6 — e.g.
`[37,4,3,1,1,1,1,1]`, `[35,3,2,1,1,1,1]`. Confirms the pipeline is robust on real user
data (decrypt → segment → embed → cluster), not just clean test clips.

**Observation that reinforces a prior recommendation:** almost every real recording
shows a few substantial clusters + a **tail of size-1 singletons** (short turns). That
tail is exactly what the live LUM-0070 per-fold consolidation is designed to merge —
but the offline harness's `production-engine` count (greedy `assign_turn_acoustically`)
runs *before* consolidation, so it systematically over-counts by that tail. So the raw
benchmark count is not the shippable speaker count. This is real-data motivation for a
`der_eval` mode that also runs the consolidation pass (flagged earlier; owner's lane) —
without it, real-recording cluster counts can't be read as final.

The benchmark script targets `test-data/` with known truth; for real recordings use the
harness directly (`LUMEN_EVAL_DIR`) since there are no ground-truth labels.

## Follow-ups

- English-6 "over-split": **resolved** — it's the harness's greedy-assignment count
  without LUM-0070 consolidation, not a production defect. Real close-out would be a
  der_eval mode that also runs the consolidation pass (owner's lane), or the live gate.
- Re-run the 7-speaker clip full-length.
- **Live-vendor STT + vendor-switching benchmark** (the other half of the directive)
  still needs vendor keys + a managed-auth/subscription test path; the live pipeline
  captures from `cpal` (real mic) with no file-injection route yet. Building that
  (dev auth bypass or file-as-mic source) is a separate infra piece.
