#!/usr/bin/env bash
# LUM-0055 / LUM-0025 — acoustic speaker engine verification runbook.
#
# The 2026-07-09 agent session implemented the acoustic engine (fbank front
# end + ONNX embedder + engine authority + negative learning + persistence)
# in a sandbox that had NO Rust toolchain and NO vendor-API egress, so the
# Rust test suite and the vendor bakeoff must run on this machine. Everything
# here is one command:
#
#   bash scripts/verify-speaker-acoustic.sh
#
# Vendor bakeoff (separate, needs .env keys and registered public fixtures):
#   Populate the fixture cache per
#   docs/project/testing/labelled-audio-fixture-registry.md
#   set -a; source .env; set +a
#   node scripts/transcription-qa/compare.mjs --fixtures .qa-fixtures --limit 12 --out reports/vendor-compare.md
set -euo pipefail
cd "$(dirname "$0")/.."

echo "== 1/4 Rust: fmt + check =="
(cd apps/desktop/src-tauri && cargo fmt --check && cargo check)

echo "== 2/4 Rust: speaker engine + fbank + tap + buffer tests =="
(cd apps/desktop/src-tauri && cargo test --bin lumen -- \
  speaker_engine:: live_transcript_buffer::)

echo "== 3/4 Frontend: sticky Speaker-N numbering + Speaker Studio (legend + empty state) + typecheck =="
pnpm exec vitest run \
  apps/desktop/src/lib/speakerDisplay.test.ts \
  apps/desktop/src/components/SpeakerIdentityLegend.test.tsx \
  apps/desktop/src/components/SpeakerStudioEmptyState.test.tsx
(cd apps/desktop && pnpm exec tsc --noEmit)

echo "== 4/4 Transcription QA harness unit tests =="
pnpm transcription:qa:test

echo
echo "All green. First live run: start a recording — the embedding model"
echo "(~28 MB, CAM++ zh/en from the sherpa-onnx GitHub release) downloads"
echo "automatically to ~/.lumen/models/ and the log line"
echo "  [speaker-embedder] acoustic speaker engine active"
echo "confirms the acoustic engine is live. Then verify on a real 2-person"
echo "meeting: two people never merge into one label (D-SPK-1), and an"
echo "unknown similar voice shows as unnamed, never a wrong library name"
echo "(D-SPK-2). Correcting a wrong auto-name teaches the engine (LUM-0025):"
echo "the same voice can never re-match that profile."
