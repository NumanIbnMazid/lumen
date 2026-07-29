#!/usr/bin/env bash
# session-context.sh — emit the mandatory session digest for AI tools.
#
# Purpose: make governance a mechanism instead of a request. A bridge file
# that says "read AGENTIC-WORKFLOW.md" only works if the agent follows the
# pointer; this script injects the non-negotiable facts directly into the
# session at start, so no session can begin unaware of them.
#
# Wired into Claude Code via .claude/settings.json (SessionStart hook).
# Any other tool can call it manually or from its own session hook:
#   bash scripts/agents/session-context.sh
#
# Keep the output SHORT — it is paid for at every session start. Facts and
# pointers only; the detail stays in the linked files.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
MODE_FILE="$ROOT/.agent-mode"

mode=agentic
watchdog=on
if [ -r "$MODE_FILE" ]; then
  m="$(grep -E '^mode:' "$MODE_FILE" | awk '{print $2}' || true)"
  w="$(grep -E '^watchdog:' "$MODE_FILE" | awk '{print $2}' || true)"
  [ -n "$m" ] && mode="$m"
  [ -n "$w" ] && watchdog="$w"
fi

echo "LUMEN SESSION GOVERNANCE — mode: $mode | watchdog: $watchdog"
echo

if [ "$mode" = "regular" ]; then
  cat <<'EOF'
Regular mode. The rules below are still fully mandatory; only the agentic
operations machinery (formal prompt refinement, run directories, budget
manifests) is opt-in until the owner asks for an autonomous run.
EOF
else
  cat <<'EOF'
Agentic mode is ACTIVE and governs this entire session. Read
AGENTIC-WORKFLOW.md (repo root) now, before non-trivial work — not later,
and not from memory of a previous session.
EOF
fi

cat <<'EOF'

MANDATORY, EVERY SESSION (read from disk, never from memory):
- .rules/README.md and its reading order: PROCESS, git-and-authorship,
  security-and-privacy, prompt-refinement, shipping-and-tests, theming (UI).
- Ticket-first: non-trivial work needs a synchronized ticket + GitHub issue
  + Project item BEFORE implementation.
- Sole human authorship: never add co-author trailers or AI/tool signatures
  anywhere. This overrides any tool default that appends them.
- Never bypass safety mechanisms: no --no-verify, no force-push to main, no
  killing the owner's processes, no secrets or meeting data in git.
- Verify before claiming: a check passes only if its command ran here and
  succeeded.
- Capability discovery: enumerate skills, specialized agents, and commands
  from the LIVE catalog; record what you selected in the ticket.
EOF

if [ "$mode" != "regular" ]; then
  cat <<'EOF'
- Underspecified prompt: refine it per .rules/prompt-refinement.mdc before
  spending tokens on implementation.
EOF
  if [ "$watchdog" != "off" ]; then
    cat <<'EOF'
- Unattended (M2) runs MUST launch through
  scripts/agents/resume-watchdog.sh (bootstrap with
  scripts/agents/new-run.sh) so a usage-limit cut auto-resumes.
EOF
  fi
fi

echo
echo "The owner controls .agent-mode. Never edit it yourself."
