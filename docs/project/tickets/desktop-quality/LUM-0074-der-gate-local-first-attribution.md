# LUM-0074 — DER regression gate for local-first attribution (Track A4)

**Status:** Todo
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-11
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
