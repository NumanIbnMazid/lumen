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
| English — long | 7 | 5 (−2) | 6 (−1) |

## Findings

1. **Segmentation is the dominant, language-dependent lever — bigger than the
   embedder.** Swapping VAD↔pyannote flips which language works, while swapping the
   embedder barely moved the needle: on Bengali, `wespeaker-resnet293-lm` (the larger
   model, also in `~/.lumen/models`) gave the *same* 2-cluster under-split as
   resnet34 under VAD (nearest-centroid cos only 0.364→0.421). So the Bengali issue
   was **segmentation, not embedder** — pyannote segmentation alone fixes it to 3/3
   (inter-centroid cos 0.262, confidently distinct). This matches the owner's own
   "segmentation is the #1 lever" note.

2. **Under the shipped pyannote segmentation, the English 6-speaker clip
   over-splits to 12** (6 real clusters `[25,11,11,6,5]` + **7 singleton clusters of
   size 1**). The singletons — short turns that never merged — are the smell. This is
   a *lead, not a verdict*: the offline `threshold_eval` harness may not apply the
   full live heal/hysteresis/consolidation passes (LUM-0069/0070), so the live engine
   may consolidate these. **Needs the owner's live DER gate to confirm** whether
   short-turn singletons survive in production. Surfaced for the owner-led speaker
   track (LUM-0055/0056/0067–0071) — not changed here.

3. English 7-spk under-counts (5–6 of 7), but I only ran the first 5 min of a longer
   meeting, so not all 7 speakers had necessarily spoken — treat as inconclusive
   until re-run full-length.

## Follow-ups

- Confirm the English-6 over-split (singletons) against the **live** engine / DER
  gate — if real, the short-turn consolidation needs a look; if the offline harness
  just lacks the live merge pass, close it.
- Re-run the 7-speaker clip full-length.
- **Live-vendor STT + vendor-switching benchmark** (the other half of the directive)
  still needs vendor keys + a managed-auth/subscription test path; the live pipeline
  captures from `cpal` (real mic) with no file-injection route yet. Building that
  (dev auth bypass or file-as-mic source) is a separate infra piece.
