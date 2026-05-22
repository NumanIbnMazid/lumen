#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# install-test-tools.sh
# Installs optional testing tools that are not bundled as npm/Cargo packages.
# Run once after cloning or when tools are missing.
# ---------------------------------------------------------------------------
set -euo pipefail

BOLD=$(tput bold 2>/dev/null || true)
RESET=$(tput sgr0 2>/dev/null || true)
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

info()    { echo -e "${GREEN}▸ $*${NC}"; }
warn()    { echo -e "${YELLOW}⚠ $*${NC}"; }
heading() { echo -e "\n${BOLD}$*${RESET}"; }

# ── Rust tools ──────────────────────────────────────────────────────────────
heading "Rust testing tools"

if ! command -v cargo-nextest &>/dev/null; then
  info "Installing cargo-nextest …"
  cargo install cargo-nextest --locked
else
  info "cargo-nextest already installed ($(cargo nextest --version))"
fi

if ! command -v cargo-audit &>/dev/null; then
  info "Installing cargo-audit …"
  cargo install cargo-audit --locked
else
  info "cargo-audit already installed ($(cargo audit --version))"
fi

if ! command -v tauri-driver &>/dev/null; then
  info "Installing tauri-driver (needed for native E2E via WebDriver) …"
  cargo install tauri-driver --locked
else
  info "tauri-driver already installed"
fi

# ── Node tools ──────────────────────────────────────────────────────────────
heading "Node / Playwright tools"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

cd "$ROOT/tests/e2e"
if [ ! -d node_modules ]; then
  info "Installing E2E test dependencies …"
  pnpm install
fi

info "Installing Playwright browsers …"
pnpm exec playwright install chromium --with-deps

# ── allure-commandline ───────────────────────────────────────────────────────
if ! command -v allure &>/dev/null; then
  info "Installing allure-commandline globally …"
  pnpm add -g allure-commandline
else
  info "allure already installed"
fi

echo ""
info "All test tools ready. Run 'bash scripts/audit.sh' for a full audit."
