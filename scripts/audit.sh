#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# audit.sh – comprehensive quality audit for the Lumen codebase.
#
# Runs every check layer and writes JSON artefacts to reports/ so that
# generate-audit-report.mjs can assemble a single HTML report.
#
# Usage:
#   bash scripts/audit.sh               # full audit
#   bash scripts/audit.sh --no-e2e      # skip Playwright (no dev server needed)
#   bash scripts/audit.sh --no-rust     # skip Rust checks (no Cargo toolchain needed)
#
# Outputs:
#   reports/coverage/      Vitest v8 coverage (HTML + JSON summary)
#   reports/junit/         JUnit XML from Vitest + Playwright
#   reports/clippy.json    Rust clippy diagnostics (JSON)
#   reports/audit-js.json  pnpm audit JSON
#   reports/audit-rs.json  cargo audit JSON (if cargo-audit is installed)
#   reports/audit.html     Master HTML report (generated last)
# ---------------------------------------------------------------------------
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
REPORTS="$ROOT/reports"

GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
BOLD=$(tput bold 2>/dev/null || true)
RESET=$(tput sgr0 2>/dev/null || true)
NC='\033[0m'

ok()      { echo -e "${GREEN}✔ $*${NC}"; }
warn()    { echo -e "${YELLOW}⚠ $*${NC}"; }
fail()    { echo -e "${RED}✘ $*${NC}"; }
heading() { echo -e "\n${BOLD}══ $* ══${RESET}"; }

RUN_E2E=true
RUN_RUST=true

for arg in "$@"; do
  case $arg in
    --no-e2e)  RUN_E2E=false ;;
    --no-rust) RUN_RUST=false ;;
  esac
done

mkdir -p "$REPORTS/coverage" "$REPORTS/junit"

# ── Metadata ────────────────────────────────────────────────────────────────
STARTED_AT=$(date -u +"%Y-%m-%dT%H:%M:%SZ")
GIT_BRANCH=$(git -C "$ROOT" rev-parse --abbrev-ref HEAD 2>/dev/null || echo "unknown")
GIT_SHA=$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo "unknown")

heading "1 / 6  TypeScript unit tests + coverage"
cd "$ROOT"
EXIT_TS=0
pnpm vitest run \
  --coverage \
  --coverage.reportsDirectory="$REPORTS/coverage" \
  --coverage.reporter=json-summary \
  --coverage.reporter=json \
  --coverage.reporter=html \
  --reporter=junit \
  --outputFile.junit="$REPORTS/junit/vitest.xml" \
  2>&1 | tee "$REPORTS/vitest.log" || EXIT_TS=$?

if [ $EXIT_TS -eq 0 ]; then ok "Unit tests passed"; else fail "Unit tests had failures (exit $EXIT_TS)"; fi

# ── Rust tests ───────────────────────────────────────────────────────────────
if [ "$RUN_RUST" = true ]; then
  heading "2 / 6  Rust tests (cargo nextest)"
  cd "$ROOT"
  EXIT_RS_TEST=0

  if command -v cargo-nextest &>/dev/null; then
    cargo nextest run \
      --manifest-path apps/desktop/src-tauri/Cargo.toml \
      --no-default-features \
      --features secure_token_storage \
      --no-fail-fast \
      2>&1 | tee "$REPORTS/nextest.log" || EXIT_RS_TEST=$?
    if [ $EXIT_RS_TEST -eq 0 ]; then ok "Rust tests passed"; else fail "Rust tests had failures"; fi
  else
    warn "cargo-nextest not installed — falling back to cargo test"
    cargo test \
      --manifest-path apps/desktop/src-tauri/Cargo.toml \
      --no-default-features \
      --features secure_token_storage \
      2>&1 | tee "$REPORTS/nextest.log" || EXIT_RS_TEST=$?
    if [ $EXIT_RS_TEST -eq 0 ]; then ok "Rust tests passed"; else fail "Rust tests had failures"; fi
  fi

  heading "3 / 6  Rust clippy"
  cargo clippy \
    --manifest-path apps/desktop/src-tauri/Cargo.toml \
    --no-default-features \
    --features secure_token_storage \
    --message-format=json \
    2>&1 | grep '^{' > "$REPORTS/clippy.json" || true
  CLIPPY_ISSUES=$(python3 -c "
import json, sys
total = 0
with open('$REPORTS/clippy.json') as f:
    for line in f:
        try:
            msg = json.loads(line)
            if msg.get('reason') == 'compiler-message':
                lvl = msg.get('message', {}).get('level', '')
                if lvl in ('warning', 'error'):
                    total += 1
        except: pass
print(total)
" 2>/dev/null || echo "?")
  ok "Clippy done — $CLIPPY_ISSUES diagnostic(s)"

  heading "4 / 6  Rust security audit"
  if command -v cargo-audit &>/dev/null; then
    cargo audit \
      --json \
      --file apps/desktop/src-tauri/Cargo.lock \
      > "$REPORTS/audit-rs.json" 2>&1 || true
    VULN_COUNT=$(python3 -c "
import json
data = json.load(open('$REPORTS/audit-rs.json'))
print(len(data.get('vulnerabilities', {}).get('list', [])))
" 2>/dev/null || echo "?")
    ok "cargo audit done — $VULN_COUNT Rust vulnerability/vulnerabilities"
  else
    warn "cargo-audit not installed — skipping Rust security audit"
    echo '{"vulnerabilities":{"list":[],"count":0},"_skipped":true}' > "$REPORTS/audit-rs.json"
  fi
else
  warn "Skipping Rust checks (--no-rust)"
  echo '{}' > "$REPORTS/clippy.json"
  echo '{"vulnerabilities":{"list":[],"count":0},"_skipped":true}' > "$REPORTS/audit-rs.json"
fi

# ── JS security audit ────────────────────────────────────────────────────────
heading "5 / 6  JS dependency audit"
cd "$ROOT"
pnpm audit --json > "$REPORTS/audit-js.json" 2>&1 || true
JS_VULNS=$(python3 -c "
import json
data = json.load(open('$REPORTS/audit-js.json'))
meta = data.get('metadata', {}).get('vulnerabilities', {})
total = sum(meta.values()) if isinstance(meta, dict) else '?'
print(total)
" 2>/dev/null || echo "?")
ok "pnpm audit done — $JS_VULNS JS vulnerability/vulnerabilities"

# ── E2E tests ────────────────────────────────────────────────────────────────
if [ "$RUN_E2E" = true ]; then
  heading "6 / 6  E2E tests (Playwright)"
  cd "$ROOT/tests/e2e"
  if [ ! -d node_modules ]; then
    warn "E2E deps not installed — run: bash scripts/install-test-tools.sh"
  else
    EXIT_E2E=0
    pnpm test 2>&1 | tee "$REPORTS/playwright.log" || EXIT_E2E=$?
    if [ $EXIT_E2E -eq 0 ]; then ok "E2E tests passed"; else fail "E2E tests had failures (exit $EXIT_E2E)"; fi
  fi
else
  warn "Skipping E2E tests (--no-e2e)"
fi

# ── Generate HTML report ─────────────────────────────────────────────────────
heading "Generating master audit report"
cd "$ROOT"
node scripts/generate-audit-report.mjs \
  --started-at "$STARTED_AT" \
  --branch "$GIT_BRANCH" \
  --sha "$GIT_SHA" \
  --output "$REPORTS/audit.html"

ok "Report written to $REPORTS/audit.html"
echo ""
echo "Open with:"
echo "  open $REPORTS/audit.html  (macOS)"
echo "  xdg-open $REPORTS/audit.html  (Linux)"
