# LUM-0067 — Swap speaker embedder CAM++ zh-en → WeSpeaker ResNet34-LM (DER-validated)

**Status:** Blocked (needs owner on-device verification — see the GitHub issue comment)
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-10
**Updated:** 2026-07-10
**Issue:** #107
> **2026-07-10 — code landed (75a399b).** embedder.rs swapped to WeSpeaker ResNet34-LM (256-d), same 80-mel
> front end; EMBEDDING_DIM 192→256, URL/FILE, tag `wespeaker-resnet34-lm-v1`. Production DER on the pyannote
> Bengali reference: B3-F1 1.000. speaker_engine suite 66 green. **Remaining:** co-ship with LUM-0068 in one
> PR; on-device live verify; regression fixture.
**Related:** LUM-0055 (embedding space), LUM-0056 (DER scorer), LUM-0066 (acoustic clustering), LUM-0068 (segmentation — co-ships)

## Problem

The local speaker-embedding model is 3D-Speaker CAM++ "zh-en" (192-d), trained on Mandarin+English only.
DER measurement (LUM-0056 harness, `docs/audits/speaker-diarization-der-findings-2026-07-10.md`) shows it
has the lowest cluster purity of the commercially-usable candidates and separates multilingual/Bengali
voices worst. Its zh-en tuning is a direct cause of the poor same-speaker cosine on non-CJK/English audio.

## Goal

Ship the DER-validated embedder that maximises cluster purity while staying real-time on-device.

## Decision (measured)

Best-average B-cubed F1 vs a pyannote reference (clean single-speaker segments):

| File | CAM++ 192-d | ResNet293 256-d | **ResNet34 256-d** |
|---|---|---|---|
| Bengali 3-spk | 0.945 | 0.980 | **1.000** |
| English 6-spk | 0.813 | 0.861 | **0.867** |
| English 7-spk | 0.929 | 0.939 | **0.934** |
| **avg** | 0.896 | 0.927 | **0.934** |

**WeSpeaker ResNet34-LM** (`wespeaker_en_voxceleb_resnet34_LM.onnx`, 256-d, VoxCeleb2/145 nationalities,
CC-BY-4.0, ~25 MB) — best average purity AND fast (ResNet293 is 114 MB / ~25× slower for no purity gain).

## Fix direction

Pure drop-in — the current `fbank.rs` (80-mel kaldi) + `apply_cmn` + `[1,frames,80]` input are byte-for-byte
what WeSpeaker expects; output is `[1,256]` (we L2-normalise ourselves). In `embedder.rs`:

1. `EMBEDDING_DIM: 192 → 256`.
2. `EMBEDDING_MODEL_FILE` / `EMBEDDING_MODEL_URL` → the ResNet34-LM asset in the k2-fsa/sherpa-onnx
   `speaker-recongition-models` release.
3. `EMBEDDING_MODEL_TAG` → e.g. `wespeaker-resnet34-lm-v1` (invalidates old 192-d stored centroids).

### Out of scope
- Segmentation front-end (LUM-0068) and threshold value (managed config, already shipped).
- ResNet293 / VoxBlink2 (293 = no purity gain at 4× size; VoxBlink2 SimAM = non-commercial licence).

## Acceptance

- Live sessions embed with ResNet34-LM (256-d); `verify-speaker-acoustic.sh` green.
- DER harness on the 3 labelled files shows purity ≥ CAM++ at matched thresholds (regression fixture).
- Model auto-downloads on first run (mirrors CAM++ download); dim-guard fails loudly on mismatch.

## Verification

`cargo test -p lumen speaker_engine` green; run `der_eval` RTTM mode with the new default model and confirm
B3-F1 matches the numbers above (±0.01).

## Rollout / migration

Tag bump re-embeds every stored voice-library centroid on next session (existing enrolments re-derive; the
tag-mismatch invalidation is the LUM-0055 mechanism). **Outward-facing:** users' enrolled voices re-recognise
after one session. Download size ~25 MB (≈ current CAM++ 27 MB) — no footprint regression.

## Risk

Low — reversible constant change, DER-validated, same front-end. Co-ships with LUM-0068 as one PR so the
re-enrolment happens once.
