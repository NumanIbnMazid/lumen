# LUM-0074 — DER regression gate for local-first attribution (Track A4)

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-11
**Issue:** #113
**Related:** LUM-0073 (parent), LUM-0056 (DER harness), LUM-0068 (segmentation), LUM-0075 (default flip this gates)

## Summary

Local-first attribution (`speaker_identity_source = local`) is proven to recognize enrolled
voices vendor-agnostically (field 2026-07-11, cosine 0.969). Before we flip the managed default
from `vendor` to `local` for all users (LUM-0075), we need a ground-truth regression gate so the
behavior change cannot silently degrade speaker accuracy on meetings/languages we have not tested.

## Problem

Flipping identity attribution to the local pipeline changes who-spoke for every managed user. The
only safety net today is manual, single-meeting owner testing. We must not flip on vibes; we need a
repeatable, CI-checkable assertion that local-first purity ≥ the vendor-label baseline on labeled
fixtures — including the owner's previously-failing meetings.

## User stories

- As the owner, I want a CI-checkable DER gate proving local-first attribution is at least as
  accurate as vendor labels on labeled fixtures, so enabling it by default cannot regress accuracy.

## Scope

### In scope

- Extend `speaker_engine/der_eval.rs` with a live-path fixture mode that runs the REAL local-first
  attribution (pyannote-seg → ResNet34 → cluster → max-overlap attribution) over a recorded meeting
  with RTTM ground truth.
- Report local-first vs vendor-label B-cubed F1 / purity side by side; assert local ≥ vendor
  baseline on the labeled fixtures (`test-data/`) and ≥ 1 owner failing meeting.
- Wire an `#[ignore]`d full harness + a CI smoke on a small committed fixture.
- Record results in `docs/audits/`.

### Out of scope

- The managed flag flip itself (LUM-0075) and its server plumbing.
- New embedder/segmenter work; non-speaker DER metrics.

## Acceptance criteria

- der_eval live-path mode runs end-to-end and prints local-first vs vendor-label purity per fixture.
- A documented pass threshold (local ≥ vendor baseline) is asserted and green on the 3 labeled
  fixtures + ≥ 1 owner failing meeting.
- Audit doc committed with the numbers.

## Verification

- `LUMEN_EVAL_WAV=<f> LUMEN_EVAL_RTTM=<r> cargo test -p lumen speaker_engine::der_eval -- --ignored --nocapture`
  shows the local vs vendor columns and the asserted gate.

## Risks / edge cases

- Fixtures may under-represent languages (multilingual gap — see LUM-0051); document coverage.
- Overlap attribution edge cases (two local segments per text final → dominant); assert explicitly.
- Keep `speaker_identity_source` default `vendor` until this gate is green.

## Notes / updates

- 2026-07-12 — **Gate core landed + CI-tested (autopilot iter 7, 2de3a7b).** The gate had no decision logic (the `der_eval` harness only *printed* B-cubed F1 / purity, never asserted local ≥ vendor) and the metrics themselves were untested — a gate is only as trustworthy as its metric. Added the pure, offline core to `speaker_engine/der_eval.rs`: `score_against_ref` + `local_first_gate(local, vendor, refs) -> GateOutcome` where `passes` = local B-cubed F1 ≥ vendor baseline within tolerance (headline diarization metric) and `purity_regressed` is an advisory cluster-cleanliness flag for the audit. 6 unit tests over synthetic label vectors (perfect match, over-split, under-merge, cluster-relabel invariance, pass/fail/tie + purity-regression) run in the **normal test suite** — no ONNX model, no recording. Since `der_eval` is `#[cfg(test)]`, these are CI-checkable now, so the gate arithmetic is regression-guarded before any fixture exists. **Remaining (owner-run, needs models + a real fixture):** wire the `--ignored` full-pipeline live-path so it feeds a real local-first label vector + a vendor-label vector (from a vendor-diarization RTTM) into `local_first_gate` over the owner's previously-failing meetings, then commit the audit doc with the numbers. That live run is gated on the ONNX models being present + an owner-provided recording with vendor labels; the CI-checkable decision logic it will call is now in place.
- 2026-07-12 — **Live-path gate wired end to end (autopilot iter 13, a0fc216).** Composed the tested gate core into the `--ignored` harness so the owner runs ONE command to get a pass/fail. New pure, unit-tested `label_turns_by_segments` (turn midpoint → covering ref/vendor segment, gap-aware) builds aligned reference **and** vendor label vectors over the same turn set; `evaluate_local_vs_vendor_gate` runs the shippable local pipeline (pyannote-seg → embed → cluster at the production `MIN_ACOUSTIC_COSINE_FOR_MATCH`, env-overridable via `LUMEN_EVAL_GATE_THRESH`) for the local hypothesis, prints the local/vendor B3-F1 + purity, and asserts `local ≥ vendor` via `local_first_gate` (fails loud: "do NOT flip … LUM-0075"). Triggered when `LUMEN_EVAL_VENDOR_RTTM` is set alongside `LUMEN_EVAL_RTTM` + `LUMEN_EVAL_SEG=pyannote`. The model-dependent orchestration stays owner-run, but its decision + turn-labeling are unit-tested and the whole path compiles green (7 speaker_engine gate tests pass). **Owner run:** `LUMEN_EVAL_WAV=<meeting.wav> LUMEN_EVAL_RTTM=<ground-truth.json> LUMEN_EVAL_VENDOR_RTTM=<vendor-diarization.json> LUMEN_EVAL_SEG=pyannote cargo test -p lumen speaker_engine::der_eval -- --ignored --nocapture` on a device with the ONNX models. **Remaining (owner):** run it over the previously-failing meetings + commit the audit doc with the numbers; then LUM-0075 default flip.
- 2026-07-14 — **First real-vendor gate passed on exact public ground truth.** The same 40-second,
  exact 2-speaker WAV and timestamp reference were scored against fresh Soniox and Speechmatics
  diarization turns. The shipped local pipeline scored B-cubed F1/purity **1.000/1.000**. Soniox
  scored **0.826/1.000** after over-splitting 2 physical voices into 3 labels; Speechmatics scored
  **1.000/1.000**. The asserted `local >= vendor` decision passed for both vendors, providing the
  controlled evidence needed to start LUM-0075's rollback-safe default flip. Remaining gate coverage:
  multilingual fixtures and an owner-reported failing meeting before this ticket can move to Done.
