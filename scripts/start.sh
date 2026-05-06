#!/usr/bin/env bash
# start.sh — launch the Lumen desktop app in dev mode.
#
# The Rust host spawns the sidecar itself, picking the first of:
#   1. apps/sidecar/dist/lumen-sidecar/lumen-sidecar   (PyInstaller bundle)
#   2. apps/sidecar/.venv/bin/python -m lumen_ai.main  (dev venv fallback)
#
# This script just verifies one of those is present and runs `pnpm tauri dev`.
# Set LUMEN_SIDECAR_PORT to point at an external sidecar (e.g. dockerised) and
# subprocess launch is skipped entirely.

set -euo pipefail
cd "$(dirname "$0")/.."

bundle="apps/sidecar/dist/lumen-sidecar/lumen-sidecar"
venv_py="apps/sidecar/.venv/bin/python"

if [[ -n "${LUMEN_SIDECAR_PORT:-}" ]]; then
  echo "[lumen] using external sidecar at ${LUMEN_SIDECAR_HOST:-127.0.0.1}:${LUMEN_SIDECAR_PORT}"
elif [[ -x "$bundle" ]]; then
  echo "[lumen] sidecar source: bundled binary ($bundle)"
elif [[ -x "$venv_py" ]]; then
  echo "[lumen] sidecar source: venv python ($venv_py)"
else
  cat >&2 <<'EOF'
[lumen] no sidecar found. Install one of:
  • Dev venv (fast):  cd apps/sidecar && uv sync           (recommended)
  • Bundled binary:   cd apps/sidecar && ./scripts/build-sidecar.sh
  • External:         set LUMEN_SIDECAR_PORT to an already-running sidecar
EOF
  exit 1
fi

# Install JS deps once.
if [[ ! -d apps/desktop/node_modules ]]; then
  echo "[lumen] installing JS dependencies…"
  pnpm install
fi

cd apps/desktop && exec pnpm dev
