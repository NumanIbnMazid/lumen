#!/usr/bin/env bash
set -euo pipefail

echo "==> [0/6] Agent-run contract checks..."
node --test scripts/agents/agent-harness.test.mjs
node --test scripts/desktop-personal.test.mjs scripts/personal-vite.test.mjs scripts/release-updates.test.mjs

echo "==> [1/6] Biome lint + format check..."
pnpm biome check .

echo "==> [1b/6] App version manifests (package.json / Cargo / tauri.conf)…"
node scripts/sync-app-version.mjs --check

echo "==> [2/6] TypeScript typecheck..."
pnpm typecheck

echo "==> [3/6] TypeScript unit tests..."
pnpm test

echo "==> [4/6] Rust format check..."
cargo fmt --check

echo "==> [5/6] Rust Clippy..."
cargo clippy -- -D warnings

echo "==> [6/6] Rust tests..."
cargo nextest run

echo ""
echo "All checks passed."
