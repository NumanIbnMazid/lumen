# LUM-0119 — Make the real-audio speaker harness runnable from a clean clone

**Status:** Ready
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-21
**Updated:** 2026-09-26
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
- Their original inputs were machine-local, so a clean clone could not run them
  even manually. The delivered harness now uses only registered public-labelled
  data fetched from authoritative corpus endpoints or committed with redistribution
  permission.
- The one deterministic generator (`scripts/der-nspeaker-benchmark.sh`) writes to `${TMPDIR}` and is
  wired to nothing.
- Earlier tickets cited VoxConverse as a diarization regression set, but its
  owner no longer distributes the audio. The unofficial mirror previously
  used by this harness was rejected during provenance review and removed.

The fixture registry doc is a provenance/results ledger only; every result row in it was produced by
hand.

## Resolved design decisions

1. **Fixture distribution** — the clean 20-speaker LibriSpeech excerpts are
   committed with CC BY 4.0 attribution and checksums. The natural-meeting leg
   fetches AMI ES2004a audio and annotations from the corpus owner's endpoints,
   verifies exact SHA-256 values, and keeps the source assets in the ignored
   evaluation cache.
2. **Model provisioning in CI** — the token-free ONNX models are downloaded
   from pinned release URLs, checksum-verified, and cached by the dedicated
   workflow.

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
  regression, or — if the project opts against CI — a scripted local gate wired into the release
  checklist.
- A time-aligned DER assertion for at least one officially hosted natural
  meeting fixture.

### Out of scope
- New diarization/attribution behavior — this is runnability/regression plumbing only.
- Committing third-party audio whose licence does not permit redistribution.

## Acceptance criteria
- [x] A clean clone can produce the public DER-suite fixtures + models via one
      documented command (`scripts/speaker-harness.sh`).
- [x] At least one automated runner executes the harness (`.github/workflows/speaker-harness.yml` — dispatch + weekly cron + speaker-engine path trigger; the script doubles as the release-checklist gate).
- [x] An AMI ES2004a time-aligned DER bound is machine-asserted from the
      authoritative audio and manual annotation bundle.
- [x] At least one deliberately adverse official-source fixture is scored for
      overlap/noise/short-turn behavior and retains the failing baseline as
      regression evidence.
- [ ] A recorded 40s+ relay-lag trace has a deterministic red/green assertion
      covering transport backlog, audio loss, and vendor↔capture clock alignment.
- [x] `docs/project/status-board.md` reflects the current status.

## Notes / updates
- 2026-07-21 — Filed from the LUM-0023 coverage audit (gap #1 of 3). Gaps #2 (offline recap gate)
  and #3 (conflict-UI dispatch tests) were closed directly on LUM-0023's branch.
- 2026-07-25 — Reopened as P1 because public labelled and deliberately adverse
  fixtures plus a deterministic transport-trace gate were missing.
- 2026-07-25 — Replaced the misleading B3-only “full pipeline DER” output with
  true zero-collar, overlap-aware DER components. The corresponding
  unofficial-mirror result was later withdrawn during provenance review and is
  not acceptance evidence. Added an opt-in, read-only profile-library impostor
  test using public readers. Remaining runnability work was committed
  preparation tooling, a machine assertion rather than a hand-recorded
  baseline, and an automated runner.
- 2026-07-26 — **Runnability legs delivered → In Review.** (1) `LUMEN_EVAL_ASSERT_DER_MAX` /
  `LUMEN_EVAL_ASSERT_MIN_B3F1` machine gate in `threshold_eval` (pure-fn verdict, 4 unit tests).
  (2) 20 CC BY 4.0 LibriSpeech excerpts committed under `fixtures/audio/librispeech/` (4.9 MB,
  manifest + SHA-256 + ATTRIBUTION) — the 687 MB local corpus is no longer required. (3)
  `scripts/speaker-harness.sh`: models (token-free sherpa-onnx) → exact-ground-truth 20-speaker
  fixture → gated run. Verified end-to-end locally: nspk DER 15.95% ≤ 20%,
  B3-F1 0.980 ≥ 0.93. (4) CI lane `.github/workflows/speaker-harness.yml`
  (cached models/audio/cargo; billing-conscious). The unofficial VoxConverse
  mirror leg was removed during privacy/provenance review and is being replaced
  by authoritative AMI ES2004a. **Remaining (evidence-gated):** the 40 s+ relay-lag trace
  red/green assertion needs an instrumented live capture with the new relay counters — same
  evidence class as LUM-0108; pairs with the owner live-verification ask on LUM-0090.
- 2026-07-30 — **Authoritative natural-meeting gate verified; ticket returned
  to In Progress for the remaining transport-trace criterion.** The previous
  unofficial-mirror result is withdrawn. `scripts/speaker-harness.sh ami`
  now fetches exact-SHA AMI ES2004a audio plus manual annotations 1.6.2 from
  AMI owner endpoints, derives word-aligned truth, selects the deterministic
  720–840 s four-speaker window, and machine-asserts zero-collar,
  overlap-aware DER ≤ 38% and pipeline B3-F1 ≥ 0.90. The clean run passed at
  32.78% DER and 0.934 B3-F1. The ticket cannot remain In Review while its
  40 s+ relay-lag acceptance criterion is still open.

## Board sync — 2026-09-26

Ready: Nobody is working on this now, so it moves out of In Progress. 4 of 5 boxes done; one evidence-gated criterion remains, untouched for 8 weeks; valuable regression net for verifying the pending redesign
