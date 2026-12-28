# LUM-0068 — Speaker-aware segmentation front-end + vendor-independent live diarization

**Status:** Blocked (needs owner on-device verification — see the GitHub issue comment)
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-10
**Updated:** 2026-07-10
**Issue:** #108
> **2026-07-10 — segmentation built + offline-validated (94de85b).** `segmentation.rs`: pyannote-seg-3.0
> ONNX (token-free sherpa export) via `ort`, powerset decode → single-speaker turns; wired into der_eval
> (`LUMEN_EVAL_SEG=pyannote`) + a full-pipeline DER evaluator. **Our shippable pipeline (seg → ResNet34 →
> cluster) B3-F1 vs the reference-segment ceiling: Bengali 1.000 (=1.000), Eng-short 0.855 (vs 0.867),
> Eng-long 0.981 (>0.934)** — matches/beats the ceiling; count-splits are pure fragmentation, not confusion.
> **2026-07-10 — live wiring + production fetch LANDED (f42674c).** The embedding worker
> (`embedding_worker.rs`) now segments each vendor turn's PCM into single-speaker sub-turns
> (pyannote-seg) and embeds each with ResNet34, feeding the engine per sub-turn; label-less vendors bind the
> segment to the dominant sub-turn's cluster; degrade-not-fail to whole-turn. Added
> `ensure_segmentation_model_available()` — downloads the sherpa `.tar.bz2` + extracts via pure-Rust
> bzip2+tar (verified: removed model → auto fetch+extract → identical result). Production build clean,
> speaker_engine suite green.
> **Remaining:** (1) real-time latency measurement on-device (segmenter runs a 10 s-window inference per
> turn — async, but measure); (2) on-device live verify on ElevenLabs + Soniox (owner-in-the-loop);
> (3) optional: transcript-row split per sub-turn for full display fidelity (currently dominant-cluster
> binding preserves the segment model).
> **2026-07-11 — first owner live verify FAILED (over-splitting) → LUM-0069.** A 2-speaker meeting
> produced 4 identities: the live wiring fed every pyannote sub-turn under the vendor label, so a
> correctly-detected interjection tripped the single-turn fork gate and re-pointed the named label to
> "Speaker 3"/"Speaker 4". Fixed in LUM-0069 (dominant-sub-turn-only feeding + 2-consecutive-divergent
> fork hysteresis + punctuation-only finals dropped; commits 901c555/d89fcf8, regression-tested).
> Re-verify on-device before closing.
**Related:** LUM-0055, LUM-0056 (DER), LUM-0066 (acoustic clustering), LUM-0067 (embedder — co-ships), LUM-0063/0064

## Problem

DER measurement (`docs/audits/speaker-diarization-der-findings-2026-07-10.md`) proves **segmentation is the
#1 quality lever**. With clean single-speaker segments every embedder scores 0.81–1.00 B-cubed F1; with
speech-only VAD / vendor turn boundaries the same meetings shatter into 13–133 clusters. Today the engine has
**no speaker-aware segmentation** — it embeds whatever the vendor calls a "turn" (Speechmatics ok, Soniox
weak, ElevenLabs none). A segment that spans a turn exchange blends two voices into one embedding that no
threshold or clustering can rescue. This is the root cause of the owner-reported poor quality on Soniox/EL.

## Goal

Originate speaker-aware turn/overlap boundaries locally so identity quality is vendor-independent and matches
the clean-segment DER regime — good even when the vendor gives no/poor diarization.

## Fix direction

Build a Rust `ort` diarization front-end (no Python; pyannote is eval-only — see findings "Why not ship
pyannote"), run pseudo-online on a trailing buffer:

1. **Silero VAD v5** (already built: `speaker_engine/vad.rs`, MIT ONNX) as the speech gate.
2. **`pyannote-segmentation-3.0` ONNX** (token-free via the sherpa-onnx export, ~6 MB, MIT) for
   speaker-change + overlap boundaries within speech regions. New module `speaker_engine/segmentation.rs`
   mirroring the `SpeakerEmbedder` load/download pattern; confirm the exact ONNX I/O + powerset decoding.
3. Emit single-speaker turns → embed each (LUM-0067 ResNet34) → cluster via `assign_turn_acoustically` at the
   managed `acousticMatchThreshold` (~0.45).
4. **Wire into the live pipeline**: `audio/mod.rs` → `live_transcript_buffer` / `turn_audio` use these turns
   as the segmentation source instead of (or reconciled with) vendor turn boundaries. Keep late-binding /
   re-point machinery (LUM-0066) for turns committed before their embedding lands.

### In scope
- `segmentation.rs` (pyannote-seg ONNX) + Silero VAD gate; pseudo-online sliding-window driver.
- Live-path integration; ElevenLabs (label-less) and Soniox routed through local segmentation.
- DER regression fixture (der_eval RTTM + a live-path capture) proving ≥ clean-segment purity.

### Out of scope
- Embedder swap (LUM-0067, co-ships) and threshold value (managed config, shipped).
- Full streaming Sortformer / end-to-end diarizer (watch item; ONNX export not viable in 2026).

## Acceptance

- On ElevenLabs, a 2–3 person meeting shows distinct speakers (not one blob); on Soniox, local segmentation
  corrects obvious vendor over/under-merges.
- DER harness: live-path (VAD → pyannote-seg → ResNet34 → cluster) reaches B-cubed F1 within ~0.05 of the
  clean pyannote-reference numbers on the 3 labelled files.
- Real-time: added per-turn latency stays within the live budget on-device (measure; segmentation model is
  ~6 MB, CPU).
- `verify-speaker-acoustic.sh` green incl. new segmentation tests.

## Verification

`cargo test -p lumen speaker_engine` green; `der_eval` live-path mode vs pyannote reference; on-device live
smoke on ElevenLabs + Soniox with a real 2–3 person meeting; latency measured.

## Rollout / migration

Additive front-end; when the segmentation model is unavailable, fall back to today's vendor-turn behaviour
(no regression). Co-ships with LUM-0067 (embedder) as **one PR** — the owner wants a single ship with the
best result.

## Risk

Largest speaker slice — changes how turns are formed on the live path. Land behind the DER fixture; precision-
first (prefer "Speaker N" over a wrong split/merge). Confirm the pyannote-seg ONNX asset + overlap decoding
before wiring live.
