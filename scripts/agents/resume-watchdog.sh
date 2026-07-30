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
#   scripts/agents/resume-watchdog.sh <run-dir> -- <agent command...>
#
#   run-dir  must be a valid directory created by new-run.sh
#   command  receives the prompt on standard input so it is not exposed in
#            process arguments. Its unattended permission policy must be
#            configured explicitly by the owner.
#
# Environment overrides:
#   MAX_RESTARTS   limit-triggered relaunches before giving up (default 5)
#   RESET_MARGIN   seconds to wait past the parsed reset time (default 300)
#   DEFAULT_BACKOFF seconds to wait when no reset time can be parsed
#                  (default 3600)
#   RESET_JITTER_MAX maximum random reset jitter in seconds (default 240)
#   WATCHDOG_SLEEP_SLICE_SECONDS recheck cadence while waiting (default 60)
#   AGENT_ATTENTION_NOTIFY=off disables GitHub issue attention comments
#
# Dry-run check: bash -n scripts/agents/resume-watchdog.sh
#
# Exit codes: 0 durable completion; 2 ceiling/restart exhaustion;
#             3 non-limit failure; 4 invalid/duplicate/incomplete run.

set -uo pipefail

RUN_DIR="${1:?usage: resume-watchdog.sh <run-dir> -- <agent command...>}"
shift || true
if [ "$#" -gt 0 ] && [ "$1" = "--" ]; then
  shift
  [ "$#" -gt 0 ] || {
    echo "an agent command is required after --" >&2
    exit 4
  }
  AGENT_COMMAND=("$@")
else
  echo "an explicit agent command is required after --" >&2
  exit 4
fi

MAX_RESTARTS="${MAX_RESTARTS:-5}"
RESET_MARGIN="${RESET_MARGIN:-300}"
DEFAULT_BACKOFF="${DEFAULT_BACKOFF:-3600}"
RESET_JITTER_MAX="${RESET_JITTER_MAX:-240}"
WATCHDOG_SLEEP_SLICE_SECONDS="${WATCHDOG_SLEEP_SLICE_SECONDS:-60}"

for VALUE in "$MAX_RESTARTS" "$RESET_MARGIN" "$DEFAULT_BACKOFF" "$RESET_JITTER_MAX" "$WATCHDOG_SLEEP_SLICE_SECONDS"; do
  if [[ ! "$VALUE" =~ ^[0-9]+$ ]]; then
    echo "watchdog numeric settings must be non-negative integers" >&2
    exit 4
  fi
done
if [ "$WATCHDOG_SLEEP_SLICE_SECONDS" -eq 0 ]; then
  echo "WATCHDOG_SLEEP_SLICE_SECONDS must be greater than zero" >&2
  exit 4
fi

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
STATE_TOOL="$ROOT/scripts/agents/run-state.mjs"
ATTEMPT_TOOL="$ROOT/scripts/agents/run-attempt.mjs"
cd "$ROOT" || {
  echo "cannot enter repository root: $ROOT" >&2
  exit 4
}
case "$RUN_DIR" in
  /*) ;;
  *) RUN_DIR="$ROOT/$RUN_DIR" ;;
esac
if [ ! -d "$RUN_DIR" ]; then
  echo "run directory does not exist; create it with scripts/agents/new-run.sh" >&2
  exit 4
fi
RUN_DIR="$(cd "$RUN_DIR" && pwd -P)"

if ! VALIDATION="$(node "$STATE_TOOL" validate "$RUN_DIR")"; then
  printf '%s\n' "$VALIDATION" >&2
  exit 4
fi

RUN_COMPLETE="$(
  printf '%s' "$VALIDATION" |
    node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).run.complete)))'
)"
RUN_ATTENTION="$(
  printf '%s' "$VALIDATION" |
    node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).run.attention)))'
)"
RUN_PENDING_SYNC="$(
  printf '%s' "$VALIDATION" |
    node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).run.pendingStatusSync)))'
)"
RUN_TICKET_STATUS="$(
  printf '%s' "$VALIDATION" |
    node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).run.ticketStatus)))'
)"
RUN_ID="$(node -e 'const m=require(process.argv[1]); process.stdout.write(m.runId)' "$RUN_DIR/manifest.json")"
RUN_TICKET="$(node -e 'const m=require(process.argv[1]); process.stdout.write(m.ticket)' "$RUN_DIR/manifest.json")"
RUN_REPOSITORY="$(node -e 'const m=require(process.argv[1]); process.stdout.write(m.issue.repository)' "$RUN_DIR/manifest.json")"
RUN_ISSUE="$(node -e 'const m=require(process.argv[1]); process.stdout.write(String(m.issue.number))' "$RUN_DIR/manifest.json")"
if [ "$RUN_COMPLETE" = "true" ]; then
  echo "run already has validated durable completion evidence" >&2
  exit 0
fi
if [ "$RUN_ATTENTION" = "true" ] || [ "$RUN_PENDING_SYNC" = "true" ]; then
  echo "run is parked for owner attention or pending status reconciliation" >&2
  exit 4
fi
if [ "$RUN_TICKET_STATUS" != "In Progress" ]; then
  echo "unattended launch requires synchronized ticket status In Progress (found $RUN_TICKET_STATUS)" >&2
  exit 4
fi
if ! SYNC_CHECK="$(node "$STATE_TOOL" sync-check "$RUN_DIR")"; then
  printf '%s\n' "$SYNC_CHECK" >&2
  echo "unattended launch requires synchronized ticket, status-board, issue, and Project records" >&2
  exit 4
fi

MODE="$(node -e 'const m=JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")); process.stdout.write(m.mode)' "$RUN_DIR/manifest.json")"
if [ "$MODE" = "M0" ]; then
  echo "M0 runs cannot be launched through the unattended watchdog" >&2
  exit 4
fi
if ! command -v "${AGENT_COMMAND[0]}" >/dev/null 2>&1; then
  echo "agent command not found: ${AGENT_COMMAND[0]}" >&2
  exit 4
fi
PERMISSION_POLICY="${AGENT_PERMISSION_POLICY:-}"
if [ -z "$PERMISSION_POLICY" ]; then
  echo "AGENT_PERMISSION_POLICY must describe the owner-approved scoped permission policy" >&2
  exit 4
fi
if [[ "$PERMISSION_POLICY" =~ ([Bb]ypass|[Uu]nrestricted|[Dd]angerous) ]]; then
  echo "AGENT_PERMISSION_POLICY cannot describe a bypass or unrestricted policy" >&2
  exit 4
fi
AGENT_EXECUTABLE="${AGENT_COMMAND[0]##*/}"
PREVIOUS_ARGUMENT=""
for ARGUMENT in "${AGENT_COMMAND[@]}"; do
  case "$ARGUMENT" in
    *--dangerously-skip-permissions*|*--dangerously-bypass-approvals-and-sandbox*|*--allow-dangerously-skip-permissions*|*bypassPermissions*|*--allow-all*|*--yolo*|*danger-full-access*)
      echo "unsafe unattended permission bypass is forbidden: $ARGUMENT" >&2
      exit 4
      ;;
  esac
  if [ "$PREVIOUS_ARGUMENT" = "--permission-mode" ] && [ "$ARGUMENT" = "bypassPermissions" ]; then
    echo "Claude bypassPermissions mode is forbidden for unattended runs" >&2
    exit 4
  fi
  PREVIOUS_ARGUMENT="$ARGUMENT"
done
case "$AGENT_EXECUTABLE" in
  sh|bash|zsh|fish|env)
    echo "shell and env wrappers are forbidden; pass the agent executable and arguments directly" >&2
    exit 4
    ;;
esac

mkdir -p "$RUN_DIR/attempts"
LOG="$RUN_DIR/watchdog.log"
OUT="$RUN_DIR/agent-output.log"

log() { printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*" | tee -a "$LOG" >&2; }
log "permission policy: $PERMISSION_POLICY"

attention() { # attention <level> <question> <why> <needed>
  if ! node "$STATE_TOOL" attention "$RUN_DIR" \
    --level "$1" \
    --question "$2" \
    --why "$3" \
    --recommendation "Inspect the current checkpoint and latest attempt log before deciding whether to relaunch." \
    --alternatives "Resume from the checkpoint after correcting the cause, or defer the run and keep its evidence." \
    --needed "$4" \
    --parked "This unattended run and any dependent work units." \
    --continuing "Nothing in this watchdog; independent tickets may continue elsewhere." \
    --notify issue \
    --scrubbed yes \
    --ticket-blocked yes \
    >>"$LOG" 2>&1; then
    log "typed attention writer failed; the run remains stopped and requires manual inspection"
    return 1
  fi
  return 0
}

emergency_attention() {
  if ! node "$STATE_TOOL" emergency-attention "$RUN_DIR" \
    --run-id "$RUN_ID" \
    --ticket "$RUN_TICKET" \
    --repository "$RUN_REPOSITORY" \
    --issue "$RUN_ISSUE" \
    >>"$LOG" 2>&1; then
    log "emergency attention writer failed; preserve the run directory and do not retry"
    return 1
  fi
  return 0
}

resume_prompt() {
  printf 'Resume run %s: read initial-prompt.md and checkpoint.md, re-read .agent-mode, the complete .rules/README.md reading order, AGENTIC-WORKFLOW.md, and the ticket. Verify the repo state matches the checkpoint (git status and branches), reconcile safely, and continue from "Resume here". Maintain checkpoint.md, journal.md, and budget.jsonl. Before a successful exit, clear all work from "In flight" and "Not started", resolve ATTENTION.md, synchronize the ticket/issue/Project, and create completion.json with scripts/agents/run-state.mjs complete.' "$RUN_DIR"
}

parse_reset_epoch() {
  node - "$1" <<'NODE'
const fs = require('node:fs');
const text = fs.readFileSync(process.argv[2], 'utf8').slice(-4000).toLowerCase();
const now = new Date();
const iso = [
  ...text.matchAll(
    /(?:resets?(?: at)?|try again(?: at)?)\s+(\d{4}-\d{2}-\d{2}[t ][0-9:.]+(?:z|[+-]\d{2}:?\d{2})?)/g,
  ),
].at(-1);
if (iso) {
  const parsed = Date.parse(iso[1]);
  if (!Number.isNaN(parsed) && parsed > now.getTime()) {
    process.stdout.write(String(Math.floor(parsed / 1000)));
    process.exit(0);
  }
}
const relative = [
  ...text.matchAll(/(?:resets?|retry|try again)(?: after| in)\s+(\d+)\s*(second|minute|hour)s?/g),
].at(-1);
if (relative) {
  const multiplier = relative[2] === 'hour' ? 60 * 60 : relative[2] === 'minute' ? 60 : 1;
  process.stdout.write(String(Math.floor(now.getTime() / 1000) + Number(relative[1]) * multiplier));
  process.exit(0);
}
const matches = [
  ...text.matchAll(/resets?(?: at)?\s+(\d{1,2})(?::(\d{2}))?\s*(am|pm)?/g),
];
const match = matches.at(-1);
if (!match) process.exit(0);
let hour = Number(match[1]);
const minute = Number(match[2] ?? 0);
const meridiem = match[3];
if (minute > 59 || hour > (meridiem ? 12 : 23) || (meridiem && hour === 0)) process.exit(0);
if (meridiem === 'am' && hour === 12) hour = 0;
if (meridiem === 'pm' && hour !== 12) hour += 12;
const reset = new Date(now);
reset.setHours(hour, minute, 0, 0);
if (reset <= now) reset.setDate(reset.getDate() + 1);
process.stdout.write(String(Math.floor(reset.getTime() / 1000)));
NODE
}

is_limit_exit() {
  tail -c 4000 "$1" 2>/dev/null |
    grep -qiE 'usage limit|rate limit|limit reached|out of (usage|quota)|quota exceeded|resource[_ ]exhausted|too many requests|http (status )?429'
}

LOCK_FILE="$RUN_DIR/.watchdog.lock"
LOCK_TOKEN="$$-$(date '+%s')-${RANDOM}"
claim_lock() {
  (set -o noclobber; printf '%s\n' "$LOCK_TOKEN" >"$LOCK_FILE") 2>/dev/null
}

if ! claim_lock; then
  HOLDER_TOKEN="$(sed -n '1p' "$LOCK_FILE" 2>/dev/null || true)"
  HOLDER="${HOLDER_TOKEN%%-*}"
  HOLDER_COMMAND=""
  if [[ "$HOLDER" =~ ^[0-9]+$ ]]; then
    HOLDER_COMMAND="$(ps -p "$HOLDER" -o command= 2>/dev/null || true)"
  fi
  if [[ "$HOLDER_COMMAND" == *resume-watchdog.sh* ]]; then
    echo "watchdog already active for this run (pid $HOLDER)" >&2
    exit 4
  fi
  STALE_LOCK="$RUN_DIR/watchdog.lock.stale.$(date '+%Y%m%d%H%M%S').$$"
  if ! mv "$LOCK_FILE" "$STALE_LOCK" 2>/dev/null; then
    echo "watchdog lock changed while checking its owner; retry later" >&2
    exit 4
  fi
  if ! claim_lock; then
    echo "another watchdog acquired the run while a stale lock was archived" >&2
    exit 4
  fi
  log "moved stale watchdog lock to $(basename "$STALE_LOCK")"
fi
release_lock() {
  CURRENT_OWNER="$(sed -n '1p' "$LOCK_FILE" 2>/dev/null || true)"
  if [ "$CURRENT_OWNER" = "$LOCK_TOKEN" ]; then
    rm -f "$LOCK_FILE"
  fi
}
ATTEMPT_SUPERVISOR_PID=""
CURRENT_ATTEMPT_PROMPT=""
stop_supervisor() {
  if [[ "$ATTEMPT_SUPERVISOR_PID" =~ ^[0-9]+$ ]]; then
    kill -TERM "$ATTEMPT_SUPERVISOR_PID" 2>/dev/null || true
    wait "$ATTEMPT_SUPERVISOR_PID" 2>/dev/null || true
  fi
  if [ -n "$CURRENT_ATTEMPT_PROMPT" ]; then
    rm -f "$CURRENT_ATTEMPT_PROMPT"
    CURRENT_ATTEMPT_PROMPT=""
  fi
}
trap release_lock EXIT
trap 'stop_supervisor; release_lock; exit 130' INT TERM

auto_resume_enabled() {
  AGENT_MODE_WATCHDOG="$(grep -E '^watchdog:' "$ROOT/.agent-mode" 2>/dev/null | awk '{print $2}')"
  [ "${AGENT_MODE_WATCHDOG:-on}" != "off" ]
}

prelaunch_gate() {
  if ! GATE_VALIDATION="$(node "$STATE_TOOL" validate "$RUN_DIR")"; then
    log "run contract became invalid before launch"
    emergency_attention
    return 4
  fi
  GATE_COMPLETE="$(
    printf '%s' "$GATE_VALIDATION" |
      node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).run.complete)))'
  )"
  if [ "$GATE_COMPLETE" = "true" ]; then
    log "durable completion evidence appeared before launch"
    return 20
  fi
  GATE_PARKED="$(
    printf '%s' "$GATE_VALIDATION" |
      node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>{const r=JSON.parse(s).run;process.stdout.write(String(r.attention||r.pendingStatusSync))})'
  )"
  if [ "$GATE_PARKED" = "true" ]; then
    log "run was parked before launch; refusing to start another attempt"
    return 4
  fi
  GATE_TICKET_STATUS="$(
    printf '%s' "$GATE_VALIDATION" |
      node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).run.ticketStatus)))'
  )"
  if [ "$GATE_TICKET_STATUS" != "In Progress" ]; then
    log "launch gate requires ticket status In Progress (found $GATE_TICKET_STATUS)"
    return 4
  fi
  if ! node "$STATE_TOOL" sync-check "$RUN_DIR" >>"$LOG" 2>&1; then
    log "ticket, issue, status-board, or Project state drifted before launch"
    return 4
  fi
  return 0
}

refresh_budget() {
  BUDGET_OUTPUT="$(node "$STATE_TOOL" budget "$RUN_DIR")"
  BUDGET_CODE=$?
  if [ "$BUDGET_CODE" -eq 0 ] || [ "$BUDGET_CODE" -eq 10 ]; then
    REMAINING_WALL_SECONDS="$(
      printf '%s' "$BUDGET_OUTPUT" |
        node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).budget.remainingWallSeconds)))'
    )"
  fi
  return "$BUDGET_CODE"
}

budget_before_launch() {
  refresh_budget
  BUDGET_CODE=$?
  if [ "$BUDGET_CODE" -eq 0 ]; then
    return 0
  fi
  if [ "$BUDGET_CODE" -eq 10 ]; then
    log "budget wind-down threshold reached; refusing a new attempt"
    attention A1 \
      "Should this run receive a larger budget or remain parked?" \
      "The run reached its 80% wind-down threshold, so another agent attempt would violate the declared ceiling." \
      "Review the ledger and either approve a new run budget or leave this run parked."
    return 2
  fi
  log "hard budget ceiling or invalid ledger; refusing a new attempt"
  attention A2 \
    "Should this run be replaced after its budget or ledger failure?" \
    "The watchdog cannot safely launch when a hard ceiling is reached or budget evidence is invalid." \
    "Inspect budget.jsonl and the manifest, then create a corrected run rather than retrying unchanged."
  return 2
}

run_attempt() {
  ATTEMPT_NUMBER=$((ATTEMPT_NUMBER + 1))
  ATTEMPT_LOG="$RUN_DIR/attempts/attempt-$(printf '%04d' "$ATTEMPT_NUMBER").log"
  ATTEMPT_STDOUT="$RUN_DIR/attempts/attempt-$(printf '%04d' "$ATTEMPT_NUMBER").stdout.log"
  ATTEMPT_STDERR="$RUN_DIR/attempts/attempt-$(printf '%04d' "$ATTEMPT_NUMBER").stderr.log"
  ATTEMPT_STATUS="$RUN_DIR/attempts/attempt-$(printf '%04d' "$ATTEMPT_NUMBER").status.json"
  ATTEMPT_PROMPT="$RUN_DIR/attempts/attempt-$(printf '%04d' "$ATTEMPT_NUMBER").prompt"
  CURRENT_ATTEMPT_PROMPT="$ATTEMPT_PROMPT"
  : >"$ATTEMPT_LOG"
  (umask 077; printf '%s' "$PROMPT" >"$ATTEMPT_PROMPT")
  printf -v COMMAND_LABEL '%q ' "${AGENT_COMMAND[@]}"
  log "launching attempt $ATTEMPT_NUMBER: ${COMMAND_LABEL}<prompt via stdin>"
  node "$ATTEMPT_TOOL" \
    --timeout-seconds "$REMAINING_WALL_SECONDS" \
    --stdin "$ATTEMPT_PROMPT" \
    --stdout "$ATTEMPT_STDOUT" \
    --stderr "$ATTEMPT_STDERR" \
    --status "$ATTEMPT_STATUS" \
    -- "${AGENT_COMMAND[@]}" &
  ATTEMPT_SUPERVISOR_PID=$!
  wait "$ATTEMPT_SUPERVISOR_PID"
  AGENT_STATUS=$?
  ATTEMPT_SUPERVISOR_PID=""
  rm -f "$ATTEMPT_PROMPT"
  CURRENT_ATTEMPT_PROMPT=""
  TIMED_OUT="$(
    node -e 'const s=JSON.parse(require("fs").readFileSync(process.argv[1],"utf8")); process.stdout.write(s.timedOut ? "1" : "0")' "$ATTEMPT_STATUS" 2>/dev/null ||
      printf '0'
  )"
  if [ "$TIMED_OUT" -eq 1 ]; then
    log "attempt $ATTEMPT_NUMBER reached the manifest wall-clock ceiling; its process group was stopped"
  fi
  {
    printf '===== STDOUT =====\n'
    cat "$ATTEMPT_STDOUT"
    printf '\n===== STDERR =====\n'
    cat "$ATTEMPT_STDERR"
  } >"$ATTEMPT_LOG"
  {
    printf '\n===== attempt %04d =====\n' "$ATTEMPT_NUMBER"
    cat "$ATTEMPT_LOG"
  } >>"$OUT"
}

wait_with_controls() {
  WAIT_REMAINING="$1"
  while [ "$WAIT_REMAINING" -gt 0 ]; do
    if ! auto_resume_enabled; then
      log "watchdog auto-resume was disabled in .agent-mode while waiting"
      return 12
    fi
    refresh_budget
    WAIT_BUDGET_CODE=$?
    if [ "$WAIT_BUDGET_CODE" -ne 0 ]; then
      return "$WAIT_BUDGET_CODE"
    fi
    if [ "$WAIT_REMAINING" -ge "$REMAINING_WALL_SECONDS" ]; then
      return 11
    fi
    SLICE="$WATCHDOG_SLEEP_SLICE_SECONDS"
    if [ "$SLICE" -gt "$WAIT_REMAINING" ]; then SLICE="$WAIT_REMAINING"; fi
    sleep "$SLICE"
    WAIT_REMAINING=$((WAIT_REMAINING - SLICE))
  done
  if ! auto_resume_enabled; then return 12; fi
  refresh_budget
  return $?
}

restarts=0
crash_retried=0
ATTEMPT_NUMBER=0
PROMPT="$(cat "$RUN_DIR/initial-prompt.md")"
if [ -z "$PROMPT" ]; then
  log "initial-prompt.md is empty"
  attention A2 \
    "What goal should this unattended run execute?" \
    "An empty initial prompt leaves the agent without a durable scope." \
    "Fill initial-prompt.md from the synchronized ticket, then relaunch."
  exit 4
fi

while :; do
  budget_before_launch || exit 2
  prelaunch_gate
  PRELAUNCH_STATUS=$?
  if [ "$PRELAUNCH_STATUS" -eq 20 ]; then
    exit 0
  fi
  if [ "$PRELAUNCH_STATUS" -ne 0 ]; then
    exit 4
  fi
  run_attempt

  if ! VALIDATION="$(node "$STATE_TOOL" validate "$RUN_DIR")"; then
    log "run contract became invalid after attempt $ATTEMPT_NUMBER"
    emergency_attention
    exit 4
  fi
  COMPLETE="$(
    printf '%s' "$VALIDATION" |
      node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).run.complete)))'
  )"
  if [ "$COMPLETE" = "true" ]; then
    log "durable completion evidence accepted"
    exit 0
  fi
  POST_ATTENTION="$(
    printf '%s' "$VALIDATION" |
      node -e 'let s=""; process.stdin.on("data",d=>s+=d); process.stdin.on("end",()=>process.stdout.write(String(JSON.parse(s).run.attention||JSON.parse(s).run.pendingStatusSync)))'
  )"
  if [ "$POST_ATTENTION" = "true" ]; then
    log "agent parked the run for owner attention; refusing any relaunch"
    exit 4
  fi

  refresh_budget
  POST_BUDGET_CODE=$?

  if [ "$TIMED_OUT" -eq 1 ]; then
    attention A2 \
      "Should this run continue under a new wall-clock budget?" \
      "The active attempt reached the declared hard duration ceiling and was stopped by its owning watchdog." \
      "Review the checkpoint and create a new bounded run if more time is justified."
    exit 2
  fi
  if [ "$POST_BUDGET_CODE" -eq 10 ]; then
    log "budget wind-down threshold was reached during the attempt"
    attention A1 \
      "Should this run receive a larger budget or remain parked?" \
      "The run crossed its 80% wind-down threshold during the latest attempt, so another launch would violate the declared ceiling." \
      "Review the ledger and checkpoint, then approve a new bounded run or leave this work parked."
    exit 2
  fi
  if [ "$POST_BUDGET_CODE" -ne 0 ]; then
    log "hard budget ceiling or invalid ledger was reached during the attempt"
    attention A2 \
      "Should this run be replaced after its budget or ledger failure?" \
      "The latest attempt exhausted a hard ceiling or left invalid budget evidence." \
      "Inspect the ledger and checkpoint, then create a corrected bounded run."
    exit 2
  fi

  if [ "$AGENT_STATUS" -eq 0 ]; then
    log "agent exited cleanly without completion.json; refusing to claim completion"
    attention A1 \
      "Is this run complete, or should it resume from its checkpoint?" \
      "Exit code 0 proves only that the CLI stopped; it does not prove acceptance criteria or verification passed." \
      "Review the checkpoint. If complete, record verification with run-state.mjs complete; otherwise relaunch from Resume here."
    exit 4
  fi

  if is_limit_exit "$ATTEMPT_STDERR"; then
    if ! auto_resume_enabled; then
      log "usage limit hit; auto-resume disabled by owner switch"
      attention A1 \
        "Should this run be restarted after the usage window resets?" \
        "The owner disabled automatic watchdog resume, so the limited attempt is parked with its checkpoint." \
        "Relaunch the watchdog manually after the provider resets."
      exit 2
    fi
    restarts=$((restarts + 1))
    if [ "$restarts" -gt "$MAX_RESTARTS" ]; then
      log "gave up after $MAX_RESTARTS limit-triggered restarts"
      attention A2 \
        "Should this repeatedly limited run be restarted?" \
        "The watchdog exhausted MAX_RESTARTS=$MAX_RESTARTS without durable completion." \
        "Review provider capacity and the checkpoint before authorizing a replacement run."
      exit 2
    fi
    RESET_EPOCH="$(parse_reset_epoch "$ATTEMPT_STDERR")"
    NOW="$(date '+%s')"
    if [ -n "$RESET_EPOCH" ]; then
      WAIT_SECONDS=$((RESET_EPOCH - NOW + RESET_MARGIN))
    else
      WAIT_SECONDS="$DEFAULT_BACKOFF"
      log "no reset time parsed; using DEFAULT_BACKOFF=${DEFAULT_BACKOFF}s"
    fi
    if [ "$WAIT_SECONDS" -lt 0 ]; then WAIT_SECONDS=0; fi
    if [ "$RESET_JITTER_MAX" -gt 0 ]; then
      WAIT_SECONDS=$((WAIT_SECONDS + RANDOM % (RESET_JITTER_MAX + 1)))
    fi
    refresh_budget
    WAIT_BUDGET_CODE=$?
    if [ "$WAIT_BUDGET_CODE" -ne 0 ]; then
      log "budget no longer permits waiting for a provider reset"
      attention A1 \
        "Should this run receive a new budget after the provider reset?" \
        "The run reached its budget wind-down or ceiling before the retry wait could start." \
        "Create a new bounded run after reset, using this checkpoint as the handoff."
      exit 2
    fi
    if [ "$WAIT_SECONDS" -ge "$REMAINING_WALL_SECONDS" ]; then
      log "provider reset falls beyond the remaining wall-clock ceiling"
      attention A1 \
        "Should this run receive a new time budget after the provider reset?" \
        "The next available usage window begins after this run's declared wall-clock ceiling." \
        "Create a new bounded run after reset, using this checkpoint as the handoff."
      exit 2
    fi
    log "usage limit hit; sleeping ${WAIT_SECONDS}s before resume $restarts/$MAX_RESTARTS"
    wait_with_controls "$WAIT_SECONDS"
    WAIT_STATUS=$?
    if [ "$WAIT_STATUS" -ne 0 ]; then
      if [ "$WAIT_STATUS" -eq 12 ]; then
        attention A1 \
          "Should this run be restarted manually after the usage window resets?" \
          "The owner disabled automatic watchdog resume while the provider retry was waiting." \
          "Relaunch explicitly after reviewing the checkpoint and current budget."
      else
        attention A1 \
          "Should this run receive a new bounded budget after the provider reset?" \
          "The budget wind-down or wall-clock ceiling was reached while waiting for provider capacity." \
          "Create a new bounded run after reset, using this checkpoint as the handoff."
      fi
      exit 2
    fi
    PROMPT="$(resume_prompt)"
    continue
  fi

  if [ "$crash_retried" -eq 0 ] && [ "$AGENT_STATUS" -ne 126 ] && [ "$AGENT_STATUS" -ne 127 ]; then
    crash_retried=1
    log "agent exited status=$AGENT_STATUS (not a usage limit); one checkpointed crash-retry"
    PROMPT="$(resume_prompt)"
    continue
  fi
  log "non-limit failure cannot be retried safely (status=$AGENT_STATUS)"
  attention A2 \
    "How should the repeated agent failure be corrected?" \
    "The agent failed outside a usage-limit condition, and another unchanged retry would violate the circuit breaker." \
    "Inspect attempts/attempt-$(printf '%04d' "$ATTEMPT_NUMBER").log, fix the root cause, and then relaunch."
  exit 3
done
