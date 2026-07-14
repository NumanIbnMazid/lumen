#!/usr/bin/env bash
# stop-local.sh — stop Lumen's local development processes.
#
# Usage:
#   ./scripts/stop-local.sh
#   LUMEN_DEV_PORTS=8787,1440,1450,1420 ./scripts/stop-local.sh
#
# The script only stops listeners whose working directory is inside this
# checkout. This prevents a shared development port from taking down an
# unrelated project.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"
PORTS="${LUMEN_DEV_PORTS:-8787,1440,1450,1420,1421,5173}"
GRACE_SECONDS="${LUMEN_STOP_GRACE_SECONDS:-3}"

STOPPED_PIDS=" "
STOPPED_COUNT=0

belongs_to_lumen() {
  local pid="$1"
  local cwd
  cwd="$(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null | sed -n 's/^n//p' | head -n 1 || true)"
  [[ "$cwd" == "$ROOT" || "$cwd" == "$ROOT"/* ]]
}

stop_pid() {
  local pid="$1"
  local reason="$2"
  local command

  [[ "$STOPPED_PIDS" == *" $pid "* ]] && return
  kill -0 "$pid" 2>/dev/null || return

  command="$(ps -p "$pid" -o command= 2>/dev/null || true)"
  echo "[lumen:stop] stopping PID $pid ($reason): ${command:-unknown}"
  kill -TERM "$pid" 2>/dev/null || true
  STOPPED_PIDS+="$pid "
  STOPPED_COUNT=$((STOPPED_COUNT + 1))
}

IFS=',' read -r -a port_list <<<"$PORTS"
for port in "${port_list[@]}"; do
  port="${port//[[:space:]]/}"
  [[ -n "$port" ]] || continue

  while IFS= read -r pid; do
    [[ -n "$pid" ]] || continue
    if belongs_to_lumen "$pid"; then
      stop_pid "$pid" "listener on :$port"
    else
      echo "[lumen:stop] leaving PID $pid on :$port (not running from this checkout)"
    fi
  done < <(lsof -nP -t -iTCP:"$port" -sTCP:LISTEN 2>/dev/null || true)
done

# The packaged/debug desktop app does not listen on an HTTP port. Its executable
# path is unique to this checkout, so it can be stopped safely as well.
while read -r pid command; do
  if [[ "$command" == *"$ROOT/apps/desktop/src-tauri/target/"*"/Lumen.app/"* ]] || \
     [[ "$command" == *"$ROOT/apps/desktop/src-tauri/target/"*"/lumen"* ]]; then
    stop_pid "$pid" "desktop app"
  fi
done < <(ps -ax -o pid= -o command=)

if ((STOPPED_COUNT == 0)); then
  echo "[lumen:stop] no Lumen local processes are running."
  exit 0
fi

for ((second = 0; second < GRACE_SECONDS; second++)); do
  alive=0
  for pid in $STOPPED_PIDS; do
    kill -0 "$pid" 2>/dev/null && alive=1
  done
  ((alive == 0)) && break
  sleep 1
done

for pid in $STOPPED_PIDS; do
  if kill -0 "$pid" 2>/dev/null; then
    echo "[lumen:stop] force-stopping PID $pid after ${GRACE_SECONDS}s grace period"
    kill -KILL "$pid" 2>/dev/null || true
  fi
done

echo "[lumen:stop] local cleanup complete."
