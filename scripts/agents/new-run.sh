#!/usr/bin/env bash
# new-run.sh — bootstrap an agent run directory that matches
# AGENTIC-WORKFLOW.md §8 exactly, so no run hand-writes its own layout.
#
# Usage:
#   scripts/agents/new-run.sh <slug> [ticket-id] [goal...]
#
# Example:
#   scripts/agents/new-run.sh export-hardening LUM-0190 "Harden transcript export"
#
# Creates reports/agent-runs/<YYYYMMDD-slug>/ (gitignored) with:
#   manifest.json  checkpoint.md  journal.md  budget.jsonl
# ATTENTION.md is intentionally NOT created — its absence means nothing
# needs the owner (AGENTIC-WORKFLOW.md §10).
#
# Environment overrides (recorded into manifest.json):
#   RUN_MODE=M2           M0 | M1 | M2            (default M2)
#   MAX_COST_USD=25       spend ceiling
#   MAX_HOURS=8           wall-clock ceiling
#   MAX_ITERATIONS=40     loop/unit ceiling

set -euo pipefail

SLUG="${1:?usage: new-run.sh <slug> [ticket-id] [goal...]}"
TICKET="${2:-}"
shift || true; shift || true
GOAL="${*:-}"

case "$SLUG" in
  *[!a-z0-9-]*) echo "slug must be lowercase kebab-case" >&2; exit 1 ;;
esac

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
RUN_ID="$(date '+%Y%m%d')-$SLUG"
DIR="$ROOT/reports/agent-runs/$RUN_ID"

if [ -e "$DIR" ]; then
  echo "run directory already exists: $DIR" >&2
  exit 1
fi
mkdir -p "$DIR"

MODE="${RUN_MODE:-M2}"
NOW="$(date '+%Y-%m-%d %H:%M:%S')"

cat > "$DIR/manifest.json" <<EOF
{
  "runId": "$RUN_ID",
  "mode": "$MODE",
  "ticket": "$TICKET",
  "goal": "$GOAL",
  "started": "$NOW",
  "ceilings": {
    "maxCostUsd": ${MAX_COST_USD:-25},
    "maxHours": ${MAX_HOURS:-8},
    "maxIterations": ${MAX_ITERATIONS:-40}
  },
  "windDownAtPct": 80,
  "modelRouting": {
    "planningReview": "frontier",
    "implementation": "mid",
    "mechanical": "cheap"
  }
}
EOF

cat > "$DIR/checkpoint.md" <<EOF
## Goal
$GOAL${TICKET:+ ($TICKET)}

## Done
(nothing yet)

## In flight
(nothing yet)

## Not started
1. (ordered backlog — fill in during planning)

## Assumptions
(decisions made without the owner — keep current)

## Resume here
Read .rules/README.md reading order and AGENTIC-WORKFLOW.md, read the
ticket${TICKET:+ ($TICKET)}, then start on the first "Not started" item.
EOF

cat > "$DIR/journal.md" <<EOF
# Run journal — $RUN_ID
$NOW run created (mode $MODE)${TICKET:+, ticket $TICKET}
EOF

: > "$DIR/budget.jsonl"

echo "created $DIR"
WD="$(grep -E '^watchdog:' "$ROOT/.agent-mode" 2>/dev/null | awk '{print $2}')"
if [ "${WD:-on}" = "off" ]; then
  echo "watchdog is OFF in .agent-mode (owner opt-out) — unattended runs"
  echo "will stop at usage limits and wait for a manual restart."
else
  echo "watchdog is ON (.agent-mode) — unattended (M2) runs MUST start via:"
  echo "  scripts/agents/resume-watchdog.sh reports/agent-runs/$RUN_ID \"<initial prompt>\""
fi
