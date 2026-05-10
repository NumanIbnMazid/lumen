#!/usr/bin/env bash
set -euo pipefail

echo "==> [1/7] Biome lint + format check..."
pnpm biome check .

echo "==> [1b/7] App version manifests (package.json / Cargo / tauri.conf)…"
node scripts/sync-app-version.mjs --check

echo "==> [2/7] TypeScript typecheck..."
pnpm typecheck

echo "==> [3/7] TypeScript unit tests..."
pnpm test

echo "==> [4/7] Rust format check..."
cargo fmt --check

echo "==> [5/7] Rust Clippy..."
cargo clippy -- -D warnings

echo "==> [6/7] Rust tests..."
cargo nextest run

echo "==> [7/7] Python lint + types + tests..."
(
  cd apps/sidecar
  uv run ruff check
  uv run mypy lumen_ai
  uv run pytest
)

echo ""
echo "All checks passed."
