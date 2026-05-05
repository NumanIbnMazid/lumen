#!/usr/bin/env bash
# start.sh — start the sidecar in Docker, then open the native Lumen desktop app.
#
# The sidecar (Python AI backend) runs in a container on port 8765.
# The Tauri desktop app runs natively on the host OS and connects to it.
#
# Requirements: Docker, pnpm (for dev mode) or a pre-built binary (for prod).
set -euo pipefail

SIDECAR_PORT=8765

# ── Start sidecar ────────────────────────────────────────────────────────────
echo "[lumen] starting sidecar…"
docker compose up -d sidecar

echo "[lumen] waiting for sidecar to be healthy…"
docker compose wait sidecar 2>/dev/null || true
until curl -sf "http://localhost:${SIDECAR_PORT}/health" >/dev/null 2>&1; do
  sleep 2
done
echo "[lumen] sidecar ready on port ${SIDECAR_PORT}"

# ── Launch native desktop app ────────────────────────────────────────────────
# Skip subprocess sidecar launch; connect to the Docker one instead.
export LUMEN_SIDECAR_HOST=127.0.0.1
export LUMEN_SIDECAR_PORT=${SIDECAR_PORT}

# Prefer a pre-built release binary; fall back to dev mode.
BUILT_BIN="apps/desktop/src-tauri/target/release/lumen"
MACOS_APP="apps/desktop/src-tauri/target/release/bundle/macos/Lumen.app"

if [[ "$OSTYPE" == "darwin"* ]] && [[ -d "$MACOS_APP" ]]; then
  echo "[lumen] launching $MACOS_APP"
  open -a "$MACOS_APP"
elif [[ -f "$BUILT_BIN" ]]; then
  echo "[lumen] launching $BUILT_BIN"
  "$BUILT_BIN"
else
  echo "[lumen] no pre-built binary found — running in dev mode (pnpm dev)"
  cd apps/desktop && pnpm dev
fi
