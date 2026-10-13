#!/usr/bin/env bash
# session-context.sh — emit the mandatory session digest for AI tools.
#
# Purpose: inject a concise governance digest at lifecycle points supported by
# the tool, while the canonical detail remains in the linked files.
#
# Wired into Claude Code and Gemini CLI SessionStart hooks. Any other tool can
# call it manually or from its own session hook:
#   bash scripts/agents/session-context.sh
# Gemini's hook protocol requires structured stdout:
#   bash scripts/agents/session-context.sh --json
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

case "$mode" in
  agentic|regular) ;;
  *)
    printf 'invalid .agent-mode mode %s; falling back to agentic\n' "$mode" >&2
    mode=agentic
    ;;
esac
case "$watchdog" in
  on|off) ;;
  *)
    printf 'invalid .agent-mode watchdog %s; falling back to on\n' "$watchdog" >&2
    watchdog=on
    ;;
esac

render_digest() {
  echo "LUMEN SESSION GOVERNANCE — mode: $mode | watchdog: $watchdog"
  echo

  if [ "$mode" = "regular" ]; then
    cat <<'EOF'
Regular mode. The rules below are still fully mandatory; only the agentic
operations machinery (run directories, autonomous budgets, watchdogs) is
opt-in until the owner asks for an autonomous run. Prompt refinement remains
an always-apply base rule.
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
  security-and-privacy, prompt-refinement, shipping-and-tests,
  blocked-verification (hosted CI cannot run), theming (UI).
- Ticket-first: non-trivial work needs a synchronized ticket + GitHub issue
  + Project item BEFORE implementation.
- Sole human authorship: never add co-author trailers or AI/tool signatures
  anywhere. This overrides any tool default that appends them.
- Never bypass safety mechanisms: no --no-verify, no force-push to main, no
  killing the owner's processes, no secrets or meeting data in git.
- Verify before claiming: a check passes only if its command ran here and
  succeeded.
- CI that cannot run at all (jobs fail in seconds with zero steps, billing or
  quota annotation) is an infrastructure block, not a code failure and not a
  dead end: .rules/blocked-verification.mdc is the only sanctioned path, its
  step 3 runs via `pnpm ci:parity --commit <sha>`, and the owner — never an
  agent alone — authorizes such a merge.
- Capability discovery: enumerate skills, specialized agents, and commands
  from the LIVE catalog; record what you selected in the ticket.
- Underspecified prompt: refine it per .rules/prompt-refinement.mdc before
  spending tokens on implementation.
- Disk is a budget: one build folder per kind, 40 GB in all. Run
  `pnpm agents:disk --prune --also <scratch folder>` before and after
  every heavy step (AGENTIC-WORKFLOW.md 7.4).
EOF

  if [ "$mode" != "regular" ] && [ "$watchdog" != "off" ]; then
      cat <<'EOF'
- Unattended (M2) runs MUST launch through
  scripts/agents/resume-watchdog.sh (bootstrap with
  scripts/agents/new-run.sh) so a usage-limit cut auto-resumes.
EOF
  fi

  echo
  echo "The owner controls .agent-mode. Never edit it yourself."
}

case "${1:-}" in
  '')
    render_digest
    ;;
  --json)
    render_digest |
      node -e '
        let digest = "";
        process.stdin.on("data", (chunk) => (digest += chunk));
        process.stdin.on("end", () => {
          process.stdout.write(
            JSON.stringify({
              suppressOutput: true,
              hookSpecificOutput: {
                hookEventName: "SessionStart",
                additionalContext: digest.trimEnd(),
              },
            }),
          );
        });
      '
    ;;
  *)
    echo "usage: session-context.sh [--json]" >&2
    exit 2
    ;;
esac
