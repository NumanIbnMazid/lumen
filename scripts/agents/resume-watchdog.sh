#!/usr/bin/env bash
# resume-watchdog.sh — keep an unattended agent run alive across usage-limit
# resets (AGENTIC-WORKFLOW.md §9).
#
# The agent cannot reschedule itself once its CLI refuses to run, so this
# watchdog lives OUTSIDE the agent: it launches the run, watches how it
# exits, and when the exit was a usage/rate limit it waits for the reset and
# relaunches with a cold-start resume prompt that reads the run's
# checkpoint.md. All state lives in the run directory as plain files, so a
# resumed session needs no memory of the previous one.
#
# Usage:
#   scripts/agents/resume-watchdog.sh <run-dir> [initial prompt...]
#
#   run-dir  reports/agent-runs/<YYYYMMDD-slug>  (created if missing)
#   prompt   used for the FIRST launch only; resumes always use the
#            standard resume prompt. Omit to start in resume mode.
#
# Environment overrides:
#   AGENT_CMD      command template; the prompt is appended as the final
#                  argument. Default: claude -p
#                  Headless runs usually need pre-approved permissions;
#                  prefer allowlists in .claude/settings.json. Flags that
#                  skip permission checks entirely are the owner's explicit
#                  choice via AGENT_CMD, never a default here.
#   MAX_RESTARTS   limit-triggered relaunches before giving up (default 5)
#   RESET_MARGIN   seconds to wait past the parsed reset time (default 300)
#   DEFAULT_BACKOFF seconds to wait when no reset time can be parsed
#                  (default 3600)
#
# Dry-run check: bash -n scripts/agents/resume-watchdog.sh
#
# Exit codes: 0 run completed; 2 gave up (see <run-dir>/ATTENTION.md);
#             3 non-limit failure after one crash-retry.

set -u

RUN_DIR="${1:?usage: resume-watchdog.sh <run-dir> [prompt...]}"
shift || true
INITIAL_PROMPT="${*:-}"

AGENT_CMD="${AGENT_CMD:-claude -p}"
MAX_RESTARTS="${MAX_RESTARTS:-5}"
RESET_MARGIN="${RESET_MARGIN:-300}"
DEFAULT_BACKOFF="${DEFAULT_BACKOFF:-3600}"

mkdir -p "$RUN_DIR"
LOG="$RUN_DIR/watchdog.log"
OUT="$RUN_DIR/agent-output.log"

log() { printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*" | tee -a "$LOG" >&2; }

attention() { # attention <level> <message>
  {
    printf '\n## [%s] %s   %s\n' "$1" "$2" "$(date '+%Y-%m-%d %H:%M:%S')"
    printf 'WHY IT MATTERS: unattended run needs the owner to restart or review.\n'
    printf 'NEEDED FROM YOU: inspect %s and relaunch the watchdog if appropriate.\n' "$RUN_DIR"
  } >> "$RUN_DIR/ATTENTION.md"
}

resume_prompt() {
  printf 'Resume run %s: read %s/checkpoint.md, re-read .rules/README.md reading order and AGENTIC-WORKFLOW.md, verify repo state matches the checkpoint (git status, branches) and reconcile safely, then continue from the "Resume here" section. Maintain checkpoint.md, journal.md, budget.jsonl and ATTENTION.md as AGENTIC-WORKFLOW.md sections 7-10 require.' "$RUN_DIR" "$RUN_DIR"
}

# Parse a reset moment from a usage-limit message in the output tail.
# Handles "resets 3pm", "resets at 15:30", "resets 3:30pm". Prints epoch
# seconds, or nothing when unparseable.
parse_reset_epoch() {
  local tail_text m
  tail_text="$(tail -c 4000 "$OUT" 2>/dev/null | tr '[:upper:]' '[:lower:]')"
  m="$(printf '%s' "$tail_text" | grep -oE 'resets( at)? [0-9]{1,2}(:[0-9]{2})?[ ]?(am|pm)?' | tail -1)"
  [ -n "$m" ] || return 0
  m="$(printf '%s' "$m" | sed -E 's/^resets( at)? //')"
  local t
  # macOS (BSD date) first, then GNU date.
  for fmt in '%I:%M%p' '%I%p' '%H:%M'; do
    t="$(date -j -f "$fmt" "$m" '+%s' 2>/dev/null)" && break
    t="$(date -d "$m" '+%s' 2>/dev/null)" && break
  done
  [ -n "${t:-}" ] || return 0
  # A parsed time earlier than now means it is tomorrow.
  local now; now="$(date '+%s')"
  if [ "$t" -le "$now" ]; then t=$((t + 86400)); fi
  printf '%s' "$t"
}

is_limit_exit() {
  tail -c 4000 "$OUT" 2>/dev/null | grep -qiE 'usage limit|rate limit|limit reached|out of (usage|quota)'
}

restarts=0
crash_retried=0
prompt="${INITIAL_PROMPT:-$(resume_prompt)}"

while :; do
  log "launching agent (restart #$restarts): $AGENT_CMD <prompt>"
  # shellcheck disable=SC2086 — AGENT_CMD is a deliberate command template.
  $AGENT_CMD "$prompt" >>"$OUT" 2>&1
  status=$?

  if [ "$status" -eq 0 ]; then
    log "agent exited cleanly; run complete"
    exit 0
  fi

  if is_limit_exit; then
    restarts=$((restarts + 1))
    if [ "$restarts" -gt "$MAX_RESTARTS" ]; then
      log "gave up after $MAX_RESTARTS limit-triggered restarts"
      attention A2 "watchdog exhausted MAX_RESTARTS=$MAX_RESTARTS on usage limits"
      exit 2
    fi
    reset_epoch="$(parse_reset_epoch)"
    now="$(date '+%s')"
    if [ -n "$reset_epoch" ]; then
      wait_s=$((reset_epoch - now + RESET_MARGIN))
    else
      wait_s="$DEFAULT_BACKOFF"
      log "no reset time parsed; using DEFAULT_BACKOFF=${DEFAULT_BACKOFF}s"
    fi
    # Jitter up to 4 minutes so parallel watchdogs do not stampede a reset.
    wait_s=$((wait_s + RANDOM % 240))
    log "usage limit hit; sleeping ${wait_s}s before resume $restarts/$MAX_RESTARTS"
    sleep "$wait_s"
    prompt="$(resume_prompt)"
    continue
  fi

  # Non-limit failure: one crash-retry with the resume prompt, then stop —
  # repeating an unknown failure unattended is how bad nights get worse.
  if [ "$crash_retried" -eq 0 ]; then
    crash_retried=1
    log "agent exited status=$status (not a usage limit); one crash-retry"
    prompt="$(resume_prompt)"
    continue
  fi
  log "second non-limit failure (status=$status); stopping"
  attention A2 "agent failed twice with a non-limit error (exit $status); see agent-output.log"
  exit 3
done
