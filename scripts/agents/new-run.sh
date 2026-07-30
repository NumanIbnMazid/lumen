#!/usr/bin/env bash
# new-run.sh — bootstrap an agent run directory that matches
# AGENTIC-WORKFLOW.md §8 exactly, so no run hand-writes its own layout.
#
# Usage:
#   scripts/agents/new-run.sh <slug> <ticket-id> <goal...>
#
# Example:
#   scripts/agents/new-run.sh export-hardening LUM-0190 "Harden transcript export"
#
# Creates reports/agent-runs/<YYYYMMDD-slug>/ (gitignored) with:
#   manifest.json  initial-prompt.md  checkpoint.md  journal.md  budget.jsonl
#   verification.jsonl
# ATTENTION.md, status-sync-pending.json, and completion.json are intentionally
# absent until attention or validated completion exists (§8 and §10).
#
# Environment overrides (validated and recorded into manifest.json):
#   RUN_MODE=M2            M0 | M1 | M2 (default M2)
#   MAX_COST_USD=25        approximate spend ceiling; empty disables
#   MAX_TOKENS=             optional token ceiling
#   MAX_HOURS=8            wall-clock ceiling
#   MAX_ITERATIONS=40      completed unit/iteration ceiling
#   REQUIRED_VERIFICATION_JSON='[["pnpm","verify"]]'
#                           exact non-shell command arrays required for done
#   AGENT_RUNS_ROOT=...    isolated test/alternate runs root

set -euo pipefail

SLUG="${1:?usage: new-run.sh <slug> <ticket-id> <goal...>}"
TICKET="${2:?usage: new-run.sh <slug> <ticket-id> <goal...>}"
shift 2
GOAL="${*:?usage: new-run.sh <slug> <ticket-id> <goal...>}"

if [[ ! "$SLUG" =~ ^[a-z0-9]+(-[a-z0-9]+)*$ ]]; then
  echo "slug must be lowercase kebab-case" >&2
  exit 1
fi

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
RUN_ID="$(date '+%Y%m%d')-$SLUG"
RUNS_ROOT="${AGENT_RUNS_ROOT:-$ROOT/reports/agent-runs}"
DIR="$RUNS_ROOT/$RUN_ID"
MODE="${RUN_MODE:-M2}"
MAX_COST="${MAX_COST_USD-25}"

if ! INIT_RESULT="$(
  node "$ROOT/scripts/agents/run-state.mjs" init \
    --directory "$DIR" \
    --runs-root "$RUNS_ROOT" \
    --run-id "$RUN_ID" \
    --mode "$MODE" \
    --ticket "$TICKET" \
    --goal "$GOAL" \
    --max-cost-usd "$MAX_COST" \
    --max-tokens "${MAX_TOKENS:-}" \
    --max-hours "${MAX_HOURS:-8}" \
    --max-iterations "${MAX_ITERATIONS:-40}" \
    --required-verification-json "${REQUIRED_VERIFICATION_JSON:-[[\"pnpm\",\"verify\"]]}"
)"; then
  printf '%s\n' "$INIT_RESULT" >&2
  exit 1
fi

printf '%s\n' "$INIT_RESULT"
if [ "$RUNS_ROOT" = "$ROOT/reports/agent-runs" ]; then
  DISPLAY_DIR="reports/agent-runs/$RUN_ID"
else
  DISPLAY_DIR="$DIR"
fi

WD="$(grep -E '^watchdog:' "$ROOT/.agent-mode" 2>/dev/null | awk '{print $2}')"
if [ "$MODE" != "M2" ]; then
  echo "mode $MODE does not require the watchdog; the run contract still applies."
elif [ "${WD:-on}" = "off" ]; then
  echo "watchdog is OFF in .agent-mode (owner opt-out) — unattended runs"
  echo "will stop at usage limits and wait for a manual restart."
else
  echo "watchdog is ON (.agent-mode) — unattended (M2) runs MUST start via:"
  echo "  AGENT_PERMISSION_POLICY=\"<owner-approved scoped policy>\" \\"
  echo "    scripts/agents/resume-watchdog.sh $DISPLAY_DIR -- <agent command...>"
  echo "example (keep the CLI's own sandbox/approval configuration scoped):"
  echo "  AGENT_PERMISSION_POLICY=\"Codex workspace-write sandbox\" \\"
  echo "    scripts/agents/resume-watchdog.sh $DISPLAY_DIR -- codex exec"
fi
