# LUM-0119 — Make the real-audio speaker harness runnable from a clean clone

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-21
**Updated:** 2026-07-25
**Issue:** #151
**Related:** LUM-0023 (fixture audit that surfaced this), LUM-0056 (DER scorer), LUM-0088/0103
(live harness work), `docs/project/testing/labelled-audio-fixture-registry.md`

## Problem

The strongest speaker-identity regression net — the 8 real-audio/headless tests in
`apps/desktop/src-tauri/src/speaker_engine/der_eval.rs` (`real_audio_cross_session_identity`,
`headless_session_speaker_correctness`, `headless_cross_vendor_relabel_heals`, …) — is dead in
practice:

- All 8 are `#[ignore]`d and **no runner passes `--ignored`**: not `pr.yml`, not `audit.yml`, not
  `scripts/verify.sh`, not `scripts/audit.sh`. Zero automated executions.
- Their original inputs were all machine-local (`.qa-fixtures/`,
  `test-data/`, and retired loopdriver fixture state), so a clean clone could
  not run them even manually. The delivered harness now fetches the
  checksum-pinned public VoxConverse audio into
  `${XDG_CACHE_HOME:-~/.cache}/lumen/eval`; retired automation data is never
  a runtime input.
- The one deterministic generator (`scripts/der-nspeaker-benchmark.sh`) writes to `${TMPDIR}` and is
  wired to nothing.
- VoxConverse is cited across LUM-0089/0090/0103 as the diarization regression set but no test loads
  an RTTM and asserts a DER bound.

The fixture registry doc is a provenance/results ledger only; every result row in it was produced by
hand.

## Owner decisions needed (blocking scope choices, not the ticket itself)

1. **Fixture distribution** — commit small derived WAV excerpts (LibriSpeech is CC BY 4.0; a
   ~60–120 s derived fixture is redistributable with attribution) vs. a checked-in *manifest +
   download/generate script* (keeps the repo clean; needs network on first run). VoxConverse audio
   redistribution needs a licence check.
2. **Model provisioning in CI** — the tests need the on-disk ONNX embedder. Options: a cached CI
   download step, a smaller test-only model, or keeping these local-only behind a documented
   `--ignored` lane with a required pre-release checklist item.

## Scope

### In scope
- A deterministic, documented path from clean clone → runnable `--ignored` suite (fetch/generate
  fixtures + model, then `cargo test -p lumen -- --ignored der_eval`).
- Official-source, time-aligned fixtures that cover clean turns plus adverse
  overlap, background noise/reverberation, short turns, high speaker count, and
  multilingual speech. Source audio remains local/ignored unless redistribution
  is explicitly permitted.
- Machine-readable speaker and transcript references with DER/JER and WER/CER
  output; fixture manifests record source URL, licence, checksum, selected
  subset, and expected failure mode.
- A captured relay-progress trace fixture that asserts live transport does not
  silently turn bounded backpressure into tens of seconds of stale captions or
  misaligned acoustic windows.
- A dedicated CI lane (scheduled or manual dispatch) that actually executes the harness and fails on
  regression, or — if the owner opts against CI — a scripted local gate wired into the release
  checklist.
- An RTTM-driven DER assertion for at least one VoxConverse fixture (bounded, e.g. DER ≤ recorded
  baseline + tolerance).

### Out of scope
- New diarization/attribution behavior — this is runnability/regression plumbing only.
- Committing third-party audio whose licence does not permit redistribution.

## Acceptance criteria
- [x] A clean clone can produce the DER-suite fixtures + models via one documented command (`scripts/speaker-harness.sh`; owner-recording/profile-DB tests remain inherently local).
- [x] At least one automated runner executes the harness (`.github/workflows/speaker-harness.yml` — dispatch + weekly cron + speaker-engine path trigger; the script doubles as the release-checklist gate).
- [x] A VoxConverse RTTM-based DER bound is machine-asserted (`LUMEN_EVAL_ASSERT_DER_MAX=0.16` vs the committed official `cqfmj.rttm`; run reproduces the 12.34% baseline exactly).
- [x] At least one deliberately adverse official-source fixture is scored for
      overlap/noise/short-turn behavior and retains the failing baseline as
      regression evidence.
- [ ] A recorded 40s+ relay-lag trace has a deterministic red/green assertion
      covering transport backlog, audio loss, and vendor↔capture clock alignment.
- [x] `docs/project/status-board.md` reflects the current status.

## Notes / updates
- 2026-07-21 — Filed from the LUM-0023 coverage audit (gap #1 of 3). Gaps #2 (offline recap gate)
  and #3 (conflict-UI dispatch tests) were closed directly on LUM-0023's branch.
- 2026-07-25 — Reopened as P1 for the owner-reported speaker/live-transcription
  audit. The live session reached 44.4 s arrival/acoustic lag with 104 embedded
  turns and 18 enrolled voices loaded. The captured relay clocks show upstream
  send progress stalling, bounded buffers filling, audio being discarded, and
  transcript audio ending 32 s before the saved recording. Public labeled and
  deliberately adverse fixtures plus a deterministic transport-trace gate are
  now explicitly in scope.
- 2026-07-25 — Replaced the misleading B3-only “full pipeline DER” output with
  true zero-collar, overlap-aware DER components. The clean `cqfmj` result is
  12.34%, not the former apparent 1.000; deterministic clipping, narrowband,
  low-level, and 0 dB SNR variants are recorded in
  `docs/project/audits/2026-07-25-speaker-identification-live-transcription-labelled-audit.md`.
  Added an opt-in, read-only profile-library impostor test; 20 clean and noisy
  public readers produced zero false accepts against 18 loaded profiles.
  Remaining runnability work is unchanged: committed preparation tooling,
  a machine assertion rather than a hand-recorded baseline, and an automated
  runner.
- 2026-07-26 — **Runnability legs delivered → In Review.** (1) `LUMEN_EVAL_ASSERT_DER_MAX` /
  `LUMEN_EVAL_ASSERT_MIN_B3F1` machine gate in `threshold_eval` (pure-fn verdict, 4 unit tests).
  (2) 20 CC BY 4.0 LibriSpeech excerpts committed under `fixtures/audio/librispeech/` (4.9 MB,
  manifest + SHA-256 + ATTRIBUTION) — the 687 MB local corpus is no longer required. (3)
  `scripts/speaker-harness.sh`: models (token-free sherpa-onnx) → exact-ground-truth 20-speaker
  fixture → gated run; VoxConverse leg fetches `cqfmj.wav` (SHA-pinned, mirror verified
  byte-identical to the official copy; audio never committed) and scores against the committed
  official RTTM. Verified end-to-end locally: nspk DER 15.95% ≤ 20%, B3-F1 0.980 ≥ 0.93; cqfmj
  DER 12.34% ≤ 16% — PASS. (4) CI lane `.github/workflows/speaker-harness.yml` (cached models/
  audio/cargo; billing-conscious). **Remaining (evidence-gated):** the 40 s+ relay-lag trace
  red/green assertion needs an instrumented live capture with the new relay counters — same
  evidence class as LUM-0108; pairs with the owner live-verification ask on LUM-0090.
