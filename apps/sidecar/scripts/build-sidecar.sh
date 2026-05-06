#!/usr/bin/env bash
# Build the per-platform `lumen-sidecar` PyInstaller bundle (brief 0006).
#
# Output layout (one-dir):
#   dist/lumen-sidecar/lumen-sidecar          ← entry-point binary
#   dist/lumen-sidecar/_internal/…            ← Python runtime + libs + models
#
# CI then renames the directory to include the target triple
# (e.g. `lumen-sidecar-aarch64-apple-darwin`) and copies it into
# `apps/desktop/src-tauri/binaries/` for Tauri to pick up via
# `bundle.externalBin`.

set -euo pipefail

cd "$(dirname "$0")/.."

if [[ ! -d .venv ]]; then
  echo "[build-sidecar] no .venv; run 'uv venv && uv pip install -e .[package]' first" >&2
  exit 1
fi

# Install build extras into the venv if pyinstaller isn't there yet.
if ! .venv/bin/python -c "import PyInstaller" 2>/dev/null; then
  echo "[build-sidecar] installing build extras…"
  .venv/bin/pip install --quiet 'pyinstaller>=6.10.0'
fi

rm -rf build dist
.venv/bin/pyinstaller --noconfirm --log-level=WARN lumen-sidecar.spec

echo
echo "[build-sidecar] ✓ built: dist/lumen-sidecar/lumen-sidecar"
du -sh dist/lumen-sidecar | awk '{print "[build-sidecar]   bundle size: " $1}'
