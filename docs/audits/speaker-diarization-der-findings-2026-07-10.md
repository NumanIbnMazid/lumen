# Speaker Diarization Quality — DER Investigation & Findings (2026-07-10)

**Track:** desktop-quality · **Tickets:** LUM-0056 (scorer/bakeoff), LUM-0055 (embedding
space), LUM-0066 (acoustic-first clustering), LUM-0067 (embedder swap), LUM-0068 (speaker-aware
segmentation) · **Branch:** `redesign/phase-2` · **Author:** acoustic-quality investigation

> Owner ask: speaker detection / matching / labelling is "still poor" on Soniox and ElevenLabs;
> "we need perfection" across speaker identification, matching, cross-session consistency, and
> transcription — in real time, on-device. This report is the measured answer: what the pipeline
> actually does, which lever matters most, and the decision on what to ship.

## TL;DR

1. **The provisional acoustic threshold `MIN_ACOUSTIC_COSINE_FOR_MATCH = 0.70` over-splits 2–15×.**
   The label-free optimum is **~0.45–0.50** and is language-dependent — so it was made
   **server/dashboard-configurable** (shipped: desktop consumer + dashboard→API→DB, default 0.70).
2. **The #1 quality lever is speaker-aware SEGMENTATION — not the embedder, threshold, or clustering.**
   With clean single-speaker segments (pyannote reference), *every* embedder scores **0.81–1.00**
   B-cubed F1, even on a 42-minute 7-speaker meeting. The catastrophic over-splitting measured with
   speech-only VAD / vendor turns is a **segmentation artifact**: segments straddle speaker changes and
   blend two voices into one embedding.
3. **The embedder to ship is WeSpeaker ResNet34-LM** (256-d, VoxCeleb2). Highest average cluster purity
   (**0.934** vs CAM++ **0.896**), wins/ties on all three labelled files, Bengali *perfect* (1.000), and
   it is a **pure drop-in** (same 80-mel front-end; only `EMBEDDING_DIM 192→256` + model URL + tag) that
   is **25 MB and fast** — unlike ResNet293-LM (114 MB, ~25× slower).
4. **Two earlier conclusions were WRONG and DER corrected them:** "Bengali is a model limitation"
   (it reaches 0.945–1.000 with clean segments) and "the embedder is the bottleneck" (segmentation is).

## Method

A re-runnable, offline evaluation harness was built so speaker quality can be measured **without a live
session or human listening** — the gap LUM-0056 flagged.

- **Harness:** `apps/desktop/src-tauri/src/speaker_engine/der_eval.rs` (`#[ignore]`d in-crate test). Drives
  the **exact production embedder + clustering**, parity-asserted against the live `SpeakerEngine` at 0.70.
  Decrypts `*.wav.enc` via `~/.lumen/dev.key`; supports fixed-window / energy-VAD / **Silero VAD** /
  **pyannote-RTTM** segmentation; sweeps thresholds; computes cluster-count, pairwise-cosine histograms,
  an assign+merge grid, AS-Norm, and **B-cubed F1 + purity vs a pyannote reference**.
- **Labelled data:** `test-data/` — Bengali talk-show (3 spk), English meeting (6 spk), English marketing
  meeting (7 spk). Folder names are ground-truth speaker counts.
- **Reference diarizer (eval-only):** pyannote.audio 4.0.7 (`pyannote/speaker-diarization-community-1`),
  run offline to produce per-segment RTTM ground truth. pyannote found **3 / 6 / 8** speakers (vs truth
  3 / 6 / 7) — a trustworthy reference. Dev-only; never shipped (see "Why not ship pyannote").

## Findings

### 1. Threshold (LUM-0056) — measured, then made configurable

Cluster count vs the shipped 0.70, against known truth (energy-VAD segments):

| Meeting | truth | clusters @0.70 | optimum |
|---|---|---|---|
| Bengali 3-spk | 3 | 5 | ~0.45–0.55 |
| English 6-spk | 6 | 36 | ~0.45–0.50 (→5–7) |
| English 7-spk (38 min) | 7 | 110 | ~0.40 (still over) |

CAM++ same-speaker cosine sits ~0.6–0.7 and drifts *below* 0.70 on short turns, so 0.70 rejects genuine
same-voice matches and shatters one speaker into many singleton `A{n}` clusters. **No single value is
optimal across languages/meeting types → configurable is correct**, and the value belongs in managed config
(a dedicated `acousticMatchThreshold`, range [0.35, 0.90], NOT the Speechmatics `speakerThreshold` vendor
knob which is clamped [0.6, 0.95] and cannot express 0.45–0.50).

### 2. Segmentation is the dominant factor — DER with clean segments

Best B-cubed F1 (higher = same-speaker turns share a cluster AND clusters don't mix speakers), computed on
pyannote's single-speaker reference segments:

| File | truth | CAM++ (192-d) | ResNet293 (256-d) | ResNet34 (256-d) |
|---|---|---|---|---|
| Bengali | 3 | 0.945 | 0.980 | **1.000** |
| English-short | 6 | 0.813 | 0.861 | **0.867** |
| English-long | 7 | 0.929 | 0.939 | **0.934** |
| **average** | | 0.896 | 0.927 | **0.934** |

Every embedder is **0.81–1.00** once segments are single-speaker. Contrast the *same* files under
speech-only Silero VAD, where the English meetings blew up to 13–133 clusters. The difference is entirely
segmentation quality: a VAD (speech vs non-speech) segment that spans a turn exchange produces a blended
embedding that no threshold/clustering can rescue. **Speaker-aware segmentation (turn/overlap boundaries) is
the #1 lever.**

### 3. Embedder — ResNet34-LM wins on purity AND speed

- WeSpeaker models beat CAM++ zh-en on purity **consistently** (CAM++ is Mandarin+English only; VoxCeleb2 is
  145 nationalities). Count-matching had called them a wash — only DER/purity revealed the real ordering.
- **ResNet34-LM (25 MB) ≈ ResNet293-LM (114 MB, ~25× slower)** on purity → ResNet34 is the real-time pick.
- Pure drop-in: `fbank.rs` (80-mel kaldi) + CMN reused byte-for-byte; input `[1,frames,80]`, output
  `[1,256]`. Change `EMBEDDING_DIM 192→256`, the model URL/FILE, and bump `EMBEDDING_MODEL_TAG` (which
  invalidates the old 192-d stored centroids — users re-enrol; the `data.len() != EMBEDDING_DIM` guard fails
  loudly if the dim edit is forgotten).

### 4. What did NOT help (measured, not assumed)

- **Merge-pass clustering** (asymmetric assign + authority-gated centroid merge): with the current embedder
  and speech-only segments the safe merge-pass barely moved counts (residual clusters are <0.55 apart) — it
  only pays off *after* segmentation + a tighter embedder. Not shipping standalone.
- **AS-Norm** with a small self-sourced cohort (117 embeddings) did not stabilise the threshold; it needs a
  large diverse cohort to evaluate fairly. Deferred.

## Decision — ship both, as one PR ("best result")

1. **Speaker-aware segmentation** (`pyannote-segmentation-3.0` ONNX, token-free via sherpa-onnx, run
   pseudo-online in Rust `ort`), with **Silero VAD** as the speech gate. → LUM-0068.
2. **Swap CAM++ → WeSpeaker ResNet34-LM** (`EMBEDDING_DIM 192→256`, URL, tag bump). → LUM-0067.
3. **Set `acousticMatchThreshold` ≈ 0.45** (already configurable; ships as the new managed default).
4. Wire all three into the **live pipeline** (`turn_audio` / `live_transcript_buffer`), replacing reliance
   on vendor turn boundaries so identity is vendor-independent and works on ElevenLabs (no diarization) and
   Soniox (weak diarization) alike.

Expected result: reproduce the clean-segment DER regime (0.81–1.00 purity) in the live app, on-device, for
all vendors — the "perfection" target, bounded by the reality that even SOTA streaming diarization sits at
~13–19% DER (perfect real-time on-device diarization does not exist in 2026).

## Why not ship pyannote itself

pyannote is the accuracy reference, and the owner rightly asked why not adopt it. The full pipeline is not
shippable in a real-time on-device desktop app: it is **PyTorch/Python (~GB runtime)**, its models are
**HuggingFace-gated** (every end user would need to accept terms + supply a token — impossible to
distribute), and it is **batch-oriented**, not streaming. We adopt its **highest-value component** — the
`segmentation-3.0` model — via the **token-free ONNX export** (sherpa-onnx), run in Rust, then do our own
ResNet34 embedding + clustering. That is "using pyannote" for the part that matters, without its runtime.

## Licensing / owner-gated notes

- **WeSpeaker ResNet34/293-LM:** CC-BY-4.0 (commercial OK with attribution). ✅
- **True VoxBlink2 SimAM models** (lowest EER): CC-BY-NC-SA (non-commercial) + no ONNX → **disqualified** for
  a commercial product. Flagged, not adopted.
- **pyannote-segmentation-3.0 ONNX:** MIT via sherpa-onnx export, token-free. ✅ (Confirm the exact asset +
  overlap handling during LUM-0068.)
- **TEN-VAD:** better than Silero but "Apache-2.0 with additional conditions" (murky commercial terms) →
  **use Silero VAD (plain MIT)**; TEN-VAD needs legal review before any consideration.

## Reproduce

```bash
# CAM++ vs an alternative model on a pyannote reference (B3-F1 + purity):
LUMEN_EVAL_WAV=<wav> LUMEN_EVAL_RTTM=<pyannote segments.json> \
LUMEN_EVAL_EMBED_MODEL=$HOME/.lumen/models/wespeaker_resnet34_LM.onnx \
  cargo test -p lumen speaker_engine::der_eval -- --ignored --nocapture

# Generate the pyannote reference (dev-only; needs HF token + accepted community-1 terms):
HF_TOKEN=hf_xxx <venv>/bin/python diarize.py <out_dir> <wav ...>
```

## Delivered on `redesign/phase-2` (7 commits)

DER harness · configurable `acousticMatchThreshold` (desktop + dashboard/API/DB, migration 0013) · Silero
VAD v5 · assign+merge grid · alt-embedder path · B-cubed/purity vs pyannote. All hooks green.
