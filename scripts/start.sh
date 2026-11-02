#!/usr/bin/env bash
# start.sh — launch the Lumen desktop app in dev mode.
#
# Lumen is a pure Rust + TypeScript Tauri app. There is no Python sidecar —
# live transcription, diarization, and summarization all run through
# Speechmatics / AssemblyAI APIs directly from the Rust host.

set -euo pipefail
cd "$(dirname "$0")/.."

# Install JS deps once.
if [[ ! -d apps/desktop/node_modules ]]; then
  echo "[lumen] installing JS dependencies…"
  pnpm install --frozen-lockfile
fi

exec pnpm start
