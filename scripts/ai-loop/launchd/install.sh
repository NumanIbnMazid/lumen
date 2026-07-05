#!/usr/bin/env bash
# Install/reload the Lumen AI Loop LaunchAgent (macOS). Fills the template with
# this machine's node path + repo path and loads it. Idempotent.
#
#   scripts/ai-loop/launchd/install.sh            # install + load (starts scheduling)
#   scripts/ai-loop/launchd/install.sh uninstall  # unload + remove
set -euo pipefail

LABEL="com.lumen.ailoop"
REPO="$(cd "$(dirname "$0")/../../.." && pwd)"
PLIST_DIR="$HOME/Library/LaunchAgents"
PLIST="$PLIST_DIR/${LABEL}.plist"
TEMPLATE="$REPO/scripts/ai-loop/launchd/${LABEL}.plist.template"

if [ "${1:-}" = "uninstall" ]; then
  launchctl bootout "gui/$(id -u)/${LABEL}" 2>/dev/null || launchctl unload "$PLIST" 2>/dev/null || true
  rm -f "$PLIST"
  echo "Uninstalled ${LABEL}."
  exit 0
fi

NODE="$(command -v node)"
NODE_DIR="$(dirname "$NODE")"
[ -n "$NODE" ] || { echo "node not found on PATH" >&2; exit 1; }

mkdir -p "$PLIST_DIR" "$REPO/docs/project/redesign/loop-runs"
sed -e "s#__NODE__#${NODE}#g" \
    -e "s#__NODE_DIR__#${NODE_DIR}#g" \
    -e "s#__REPO__#${REPO}#g" \
    "$TEMPLATE" > "$PLIST"

# Reload cleanly.
launchctl bootout "gui/$(id -u)/${LABEL}" 2>/dev/null || launchctl unload "$PLIST" 2>/dev/null || true
launchctl bootstrap "gui/$(id -u)" "$PLIST" 2>/dev/null || launchctl load "$PLIST"

echo "Installed ${LABEL} → runs the loop every 30 min (green-only, gates red)."
echo "  Status:  launchctl print gui/$(id -u)/${LABEL} | grep state"
echo "  Logs:    docs/project/redesign/loop-runs/launchd.{out,err}.log"
echo "  Stop:    scripts/ai-loop/launchd/install.sh uninstall"
