#!/usr/bin/env bash
set -euo pipefail

DATA_DIR="${LUMEN_DATA_DIR:-$HOME/.lumen}"

echo "This will delete:"
echo "  - All Lumen data at: $DATA_DIR"
echo "  - All node_modules directories"
echo ""
read -rp "Proceed? [y/N] " confirm
if [[ ! "$confirm" =~ ^[Yy]$ ]]; then
  echo "Aborted."
  exit 0
fi

if [ -d "$DATA_DIR" ]; then
  rm -rf "$DATA_DIR"
  echo "Cleared $DATA_DIR"
fi

echo "Removing node_modules..."
find . -name "node_modules" -maxdepth 5 -type d -prune -exec rm -rf {} +

echo "Removing .turbo caches..."
find . -name ".turbo" -maxdepth 5 -type d -prune -exec rm -rf {} +

echo "Done. Run 'pnpm install' to restore."
