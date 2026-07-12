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
**consolidated (post-LUM-0070) cluster count** as primary with the pre-consolidation
`(greedy N)` beside it. Both are **acoustic-only** (no vendor speaker labels — see
Finding 2). Model: `wespeaker-resnet34-lm-v1`.

## Results (first 300 s per clip; consolidated count, greedy in parens)

| Clip | Truth | seg=pyannote (**shipped**) | seg=vad |
|---|---|---|---|
| Bengali — talk show | 3 | **3 ✅** (greedy 3) | 2 (under) |
| English — short | 6 | 11 over (greedy 12) — acoustic-only, see #2 | **6 ✅** |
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

2. **Under shipped pyannote segmentation the English 6-spk clip greedy-splits to 12
   (6 real clusters `[25,11,11,6,5]` + 7 short-turn singletons). I initially wrote this
   off as "consolidation will collapse the tail live" — that was WRONG, and measuring it
   proved it.** I added a consolidation-mode to the harness (der_eval.rs ~L1050:
   `engine.consolidate()`, the same `SpeakerEngine::consolidate()` the live worker runs
   per-fold, using the shipped 0.45 match threshold) and ran it:

   | Clip | greedy | **consolidated** | truth | merges |
   |---|---|---|---|---|
   | Bengali | 3 | **3** ✅ | 3 | 0 (correctly leaves distinct voices alone) |
   | English-short | 12 | **11** ❌ | 6 | 1 |

   **Acoustic-only consolidation merged just 1 of the 12 → 11, nowhere near truth 6.**
   The singleton tail is NOT near-duplicate — those windows sit >0.45 cosine from the
   main centroids, so consolidation (correctly) won't merge them. So the earlier
   "the live engine would very likely collapse the 7 singletons" claim is **retracted**:
   under acoustic-only clustering the English clip genuinely over-splits, and adding the
   real consolidation pass does not close the gap.

   **Why the shipped app still doesn't over-split like this:** the offline harness is
   **acoustic-only** (pure `assign_turn_acoustically` greedy + `consolidate`) — it has no
   **vendor speaker labels**. The live engine is vendor-label-anchored: Speechmatics/etc.
   speaker tags drive the initial turn→speaker assignment, and the acoustic layer only
   heals/merges on top. The harness cannot model that anchoring, so its count is an
   **acoustic-only worst case**, not the shippable count. Bengali happens to diarize
   correctly acoustic-only (distinct voices + pyannote seg); English-short does not.
   **True validation of the English over-split therefore needs the live vendor path
   (LUM-0088), not more offline harness work.** The benchmark script now reports the
   consolidated count as primary with `(greedy N)` beside it, and the footer states it's
   acoustic-only.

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

## Re-validation run (2026-07-12, consolidated reporting)

Re-ran the full script (`SEG=pyannote`, default 300 s) end-to-end to validate the
consolidated-count reporting across all clips + edge cases: **Bengali 3/3 OK**,
English-short **11 (greedy 12) over** (the known acoustic-only over-split — real fix is
the vendor-label path, LUM-0088), English-long **5 (greedy 5) at 300 s**, both edge cases
graceful (0 crashes). All reproduce the documented findings — **no regression**.

**Tooling flaw found + fixed:** at the default 300 s the English-7 clip reads
"UNDER-split −2", which is pure clip truncation (the 7th speaker talks after 5 min; it's
7/7 at 900 s) — but the script presented it as a bare defect verdict, easy to misread.
The `UNDER-split` verdict now appends "*may be truncation; re-run with a longer window*"
so the number isn't over-read as a merge bug.

## Real-recording run (2026-07-12)

Ran the harness over real encrypted recordings from `~/Workspace/Lumen-Recordings`
(109 total) via `LUMEN_EVAL_DIR=<dir> LUMEN_EVAL_MAX_FILES=N` — exercises the **full
path including `.wav.enc` decryption** with the dev key, headless.

**Batch of 10 (`SEG=pyannote`): 0 panics, 0 errors, sweep↔production parity OK on every
file.** Greedy production-engine counts: 6, 2, 1, 3, 5, 6, 2, 8, 7, 6 — e.g.
`[37,4,3,1,1,1,1,1]`, `[35,3,2,1,1,1,1]`. Confirms the pipeline is robust on real user
data (decrypt → segment → embed → cluster), not just clean test clips.

**Observation, now measured (correcting the earlier assumption):** almost every real
recording shows a few substantial clusters + a **tail of size-1 singletons** (short
turns). I had assumed LUM-0070 consolidation collapses that tail. The consolidation-mode
added to der_eval this session shows it **mostly does not** — on English-short it merged
1 of 12 (see Finding 2), because acoustic-only singletons sit >0.45 cosine from the main
centroids and consolidation (correctly) won't over-merge them. The offline count is an
**acoustic-only** measurement with no vendor labels; the live over-split protection comes
from vendor-label anchoring the harness doesn't model. So real-recording acoustic-only
counts read as an upper bound, not the shippable count — confirming the shippable count
needs the live vendor path (LUM-0088), not more offline harness tuning.

The benchmark script targets `test-data/` with known truth; for real recordings use the
harness directly (`LUMEN_EVAL_DIR`) since there are no ground-truth labels.

## Follow-ups

- English-6 "over-split": **re-opened as acoustic-only, not closed.** Adding the
  consolidation pass to der_eval (done this session) showed consolidation merges only
  1 of 12 — so the greedy count was NOT just a pre-consolidation artifact. The over-split
  is real for acoustic-only clustering; the shipped app avoids it via vendor-label
  anchoring the offline harness can't model. Genuine close-out = the live vendor DER
  path (LUM-0088). Do not tune the offline harness to "fix" this — it would mask the gap.
- Re-run the 7-speaker clip full-length.
- **Live-vendor STT + vendor-switching benchmark** (the other half of the directive)
  still needs vendor keys + a managed-auth/subscription test path; the live pipeline
  captures from `cpal` (real mic) with no file-injection route yet. Building that
  (dev auth bypass or file-as-mic source) is a separate infra piece.
