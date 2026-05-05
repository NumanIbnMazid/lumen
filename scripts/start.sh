#!/usr/bin/env bash
# start.sh — start the sidecar in Docker, then open the native Lumen desktop app.
#
# The sidecar (Python AI backend) runs in a container on port 8765.
# The Tauri desktop app runs natively on the host OS and connects to it.
#
# Requirements: Docker, pnpm (for dev mode) or a pre-built binary (for prod).
set -euo pipefail

SIDECAR_PORT=8765
HEALTH_URL="http://localhost:${SIDECAR_PORT}/health"
# Timeout in seconds. First run may download ~3-5 GB of model weights.
TIMEOUT=300

# ── Start sidecar ────────────────────────────────────────────────────────────
echo "[lumen] starting sidecar…"
docker compose up -d sidecar

# ── Wait for health ───────────────────────────────────────────────────────────
echo "[lumen] waiting for sidecar to be healthy (timeout: ${TIMEOUT}s)…"
echo "[lumen] tip: run 'docker compose logs -f sidecar' in another terminal to watch progress"

elapsed=0
interval=3
while ! curl -sf "${HEALTH_URL}" >/dev/null 2>&1; do
  if (( elapsed >= TIMEOUT )); then
    echo "[lumen] ERROR: sidecar did not become healthy within ${TIMEOUT}s"
    echo "[lumen] check logs with: docker compose logs sidecar"
    exit 1
  fi
  # Print a dot every 15 seconds so the terminal doesn't look frozen.
  if (( elapsed % 15 == 0 && elapsed > 0 )); then
    echo "[lumen] still waiting… (${elapsed}s elapsed)"
  fi
  sleep "${interval}"
  (( elapsed += interval ))
done

echo "[lumen] sidecar ready on port ${SIDECAR_PORT} (${elapsed}s)"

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
