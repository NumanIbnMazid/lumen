# LUM-0119 — Make the real-audio speaker harness runnable from a clean clone

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-21
**Related:** LUM-0023 (fixture audit that surfaced this), LUM-0056 (DER scorer), LUM-0088/0103
(live harness work), `docs/project/testing/labelled-audio-fixture-registry.md`

## Problem

The strongest speaker-identity regression net — the 8 real-audio/headless tests in
`apps/desktop/src-tauri/src/speaker_engine/der_eval.rs` (`real_audio_cross_session_identity`,
`headless_session_speaker_correctness`, `headless_cross_vendor_relabel_heals`, …) — is dead in
practice:

- All 8 are `#[ignore]`d and **no runner passes `--ignored`**: not `pr.yml`, not `audit.yml`, not
  `scripts/verify.sh`, not `scripts/audit.sh`. Zero automated executions.
- Their inputs are all gitignored (`.qa-fixtures/`, `.loopdriver/fixtures/voxconverse/`,
  `test-data/`) — a clean clone cannot run them even manually.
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
- A dedicated CI lane (scheduled or manual dispatch) that actually executes the harness and fails on
  regression, or — if the owner opts against CI — a scripted local gate wired into the release
  checklist.
- An RTTM-driven DER assertion for at least one VoxConverse fixture (bounded, e.g. DER ≤ recorded
  baseline + tolerance).

### Out of scope
- New diarization/attribution behavior — this is runnability/regression plumbing only.
- Committing third-party audio whose licence does not permit redistribution.

## Acceptance criteria
- [ ] A clean clone can produce every fixture the `#[ignore]`d tests need via one documented command.
- [ ] At least one automated runner (CI lane or release-checklist script) executes the harness.
- [ ] A VoxConverse RTTM-based DER bound is machine-asserted, not hand-recorded.
- [ ] `docs/project/status-board.md` reflects the current status.

## Notes / updates
- 2026-07-21 — Filed from the LUM-0023 coverage audit (gap #1 of 3). Gaps #2 (offline recap gate)
  and #3 (conflict-UI dispatch tests) were closed directly on LUM-0023's branch.
