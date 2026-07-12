# Local diarization benchmark on sample audio — 2026-07-12

First hands-on run of the on-device speaker-diarization pipeline against the
`test-data/` sample clips, per the owner directive to exercise the app with real
audio and benchmark it. **Key enabler:** the ONNX models (`~/.lumen/models/…`) +
`dev.key` + `ffmpeg` are all present in this environment, so the `der_eval`
harness — previously treated as "owner must run on a device" (LUM-0074) — **runs
headlessly here**. No vendor keys / no billing (local ONNX only).

## Method

`scripts/diarization-benchmark.sh [secs]` — decodes each clip to 16 kHz mono, runs
`der_eval::threshold_eval` with the clip's known speaker count, reports found-vs-truth
at the shipped threshold (MATCH 0.45 / online-greedy). Model: `wespeaker-resnet34-lm-v1`.

## Results (first 300 s per clip)

| Clip | Truth | Found (shipped 0.45) | Verdict |
|---|---|---|---|
| English — short | 6 | **6** | ✅ exact |
| English — long | 7 | 6 | under −1 (likely clip artifact — see below) |
| Bengali — talk show | 3 | 2 | ⚠️ **under −1, and no threshold recovers 3** |

## Findings

1. **English diarization is strong.** The 6-speaker clip is nailed exactly (6/6);
   cluster sizes `[16, 9, 5, 3, 3, 1]`, closest-centroid cos 0.562. The 7-speaker
   clip found 6 — but I only ran the **first 5 min of a longer meeting**, so the 7th
   speaker likely hadn't spoken yet; not necessarily a defect (re-run on the full
   file to confirm). Closest-centroid cos 0.214 = confidently distinct.

2. **⚠️ Bengali under-splits — a genuine multilingual embedder gap.** The 3-speaker
   talk show collapses to **2 clusters** (`[45, 2]`), and critically **no threshold
   in the 0.40–0.60 sweep yields 3** (0.65+ over-splits into 8/12 singletons instead).
   The two nearest centroids sit at cos 0.364 — inside the unsure band `[0.45, 0.70)`
   — i.e. two of the three Bengali voices are not linearly separable by
   `wespeaker-resnet34-lm` at any single threshold. Within-cluster cohesion is high
   (0.816), so it's not noise; the embedder just doesn't spread Bengali speakers
   apart the way it does English. (A talk-show host dominating the airtime also
   contributes to the `[45, 2]` imbalance.)

   **Why it matters:** Bengali is a *required* language for Lumen (multilingual-first),
   so an embedder that can't separate Bengali speakers is a real quality risk for a
   core market. This is data for the owner's active speaker/DER track
   (LUM-0055 / 0056 / 0067–0071) — **not changed here** (that track is DER-driven and
   owner-led); surfaced as a finding.

## Follow-ups

- Re-run the 7-speaker clip full-length to rule out the truncation artifact.
- Bengali track: consider a multilingual-trained embedder (e.g. WeSpeaker
  ResNet293-LM — already present in `~/.lumen/models/`) or per-language threshold /
  segmentation tuning; validate with a proper pyannote reference (RTTM) so DER,
  not just cluster-count, can be measured.
- **Live-vendor STT + vendor-switching benchmark** (the other half of the directive)
  still needs vendor keys + a managed-auth/subscription test path — the live pipeline
  captures from `cpal` (real mic) with no file-injection route yet. Enabling that
  (dev auth bypass or file-as-mic source) is a separate, larger infra piece.
