#!/usr/bin/env bash
# Reset the local Lumen SQLite library and let the app recreate schema on next launch.
#
# Default: deletes only lumen.db (+ WAL sidecars). Recordings, config.json, and cloud
# sign-in tokens are kept unless you pass --full or other flags.
#
# Usage:
#   ./scripts/reset-local-db.sh              # interactive confirm + backup
#   ./scripts/reset-local-db.sh --yes        # skip confirm
#   ./scripts/reset-local-db.sh --full       # wipe entire ~/.lumen (recordings too)
#   ./scripts/reset-local-db.sh --include-config --include-auth
#
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DATA_DIR="${LUMEN_DATA_DIR:-$HOME/.lumen}"
DB_PATH="${LUMEN_DB_PATH:-$DATA_DIR/lumen.db}"
YES=0
BACKUP=1
FULL=0
INCLUDE_CONFIG=0
INCLUDE_AUTH=0

usage() {
  cat <<EOF
Usage: $(basename "$0") [options]

Options:
  -y, --yes              Skip confirmation prompt
  --no-backup            Do not copy lumen.db to *.bak before delete
  --db-path PATH         Override SQLite path (default: ~/.lumen/lumen.db)
  --data-dir PATH        Override Lumen data directory (default: ~/.lumen)
  --include-config       Also remove ~/.lumen/config.json
  --include-auth         Also remove Supabase refresh token (app data dir)
  --full                 Delete the entire data directory (includes recordings)
  -h, --help             Show this help

Quit Lumen before running. On next launch the app applies the current local schema
(LUMEN_SCHEMA_VERSION) to a fresh database file.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -y | --yes) YES=1 ;;
    --no-backup) BACKUP=0 ;;
    --db-path)
      DB_PATH="$2"
      shift
      ;;
    --data-dir)
      DATA_DIR="$2"
      DB_PATH="$DATA_DIR/lumen.db"
      shift
      ;;
    --include-config) INCLUDE_CONFIG=1 ;;
    --include-auth) INCLUDE_AUTH=1 ;;
    --full) FULL=1 ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
  shift
done

if pgrep -x lumen >/dev/null 2>&1 \
  || pgrep -f 'Lumen.app/Contents/MacOS/lumen' >/dev/null 2>&1 \
  || pgrep -f 'target/debug/lumen' >/dev/null 2>&1 \
  || pgrep -f 'target/release/lumen' >/dev/null 2>&1; then
  echo "Error: Lumen appears to be running. Quit the app, then rerun this script." >&2
  exit 1
fi

echo "Local database reset"
echo "  Data dir:  $DATA_DIR"
if [[ "$FULL" -eq 1 ]]; then
  echo "  Mode:      FULL (entire data directory)"
else
  echo "  Database:  $DB_PATH"
  [[ "$INCLUDE_CONFIG" -eq 1 ]] && echo "  Also:      config.json"
  [[ "$INCLUDE_AUTH" -eq 1 ]] && echo "  Also:      Supabase refresh token"
fi
echo ""
echo "This removes local sessions, transcripts, sync queue, and voice library metadata."
echo "Cloud data is unchanged. After restart, sign in to push local data back up (if any"
echo "other device still has a copy) or start with an empty library."
echo ""

if [[ "$YES" -ne 1 ]]; then
  read -rp "Proceed? [y/N] " confirm
  if [[ ! "$confirm" =~ ^[Yy]$ ]]; then
    echo "Aborted."
    exit 0
  fi
fi

if [[ "$FULL" -eq 1 ]]; then
  if [[ -d "$DATA_DIR" ]]; then
    if [[ "$BACKUP" -eq 1 && -f "$DB_PATH" ]]; then
      ts="$(date +%s)"
      cp "$DB_PATH" "${DB_PATH}.pre-reset-${ts}.bak"
      echo "Backed up database to ${DB_PATH}.pre-reset-${ts}.bak"
    fi
    rm -rf "$DATA_DIR"
    echo "Removed $DATA_DIR"
  else
    echo "Nothing to do — $DATA_DIR does not exist."
  fi
else
  if [[ "$BACKUP" -eq 1 && -f "$DB_PATH" ]]; then
    ts="$(date +%s)"
    cp "$DB_PATH" "${DB_PATH}.pre-reset-${ts}.bak"
    echo "Backed up database to ${DB_PATH}.pre-reset-${ts}.bak"
  fi
  if [[ -f "$DB_PATH" ]]; then
    rm -f "$DB_PATH"
    echo "Removed $DB_PATH"
  fi
  db_name="$(basename "$DB_PATH")"
  for ext in -wal -shm -journal; do
    sidecar="$(dirname "$DB_PATH")/${db_name}${ext}"
    if [[ -f "$sidecar" ]]; then
      rm -f "$sidecar"
      echo "Removed $sidecar"
    fi
  done
  if [[ "$INCLUDE_CONFIG" -eq 1 && -f "$DATA_DIR/config.json" ]]; then
    rm -f "$DATA_DIR/config.json"
    echo "Removed $DATA_DIR/config.json"
  fi
fi

if [[ "$INCLUDE_AUTH" -eq 1 ]]; then
  auth_removed=0
  if [[ "$(uname -s)" == "Darwin" ]]; then
    token_dir="$HOME/Library/Application Support/app.lumen.desktop"
  elif [[ "$(uname -s)" == "Linux" ]]; then
    token_dir="${XDG_DATA_HOME:-$HOME/.local/share}/app.lumen.desktop"
  else
    token_dir="${LOCALAPPDATA:-$HOME/AppData/Local}/app.lumen.desktop"
  fi
  if [[ -f "$token_dir/supabase_refresh_token.json" ]]; then
    rm -f "$token_dir/supabase_refresh_token.json"
    echo "Removed $token_dir/supabase_refresh_token.json"
    auth_removed=1
  fi
  if [[ "$auth_removed" -eq 0 ]]; then
    echo "No Supabase refresh token file found under app.lumen.desktop"
  fi
fi

echo ""
echo "Done. Launch Lumen to create a fresh local database."
