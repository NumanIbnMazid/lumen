#!/usr/bin/env bash
# Reset the Turso / libSQL cloud database and re-apply baseline DDL.
#
# Uses the same database token as the desktop app (HTTP /v2/pipeline) — no `turso auth login`
# required. Falls back to `turso db shell` when platform login is available.
#
# Requires in repo .env:
#   LUMEN_CLOUD_SYNC_URL
#   LUMEN_CLOUD_SYNC_AUTH_TOKEN
# Optional:
#   LUMEN_TURSO_DB          — for turso CLI fallback only
#   LUMEN_TURSO_PIPELINE_URL — override pipeline endpoint
#
# Usage:
#   ./scripts/reset-cloud-db.sh
#   ./scripts/reset-cloud-db.sh --yes
#   ./scripts/reset-cloud-db.sh --flush-only
#
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/lib/load-dotenv.sh
source "$ROOT/scripts/lib/load-dotenv.sh"
load_lumen_dotenv "$ROOT"

YES=0
FLUSH_ONLY=0
DB_NAME="${LUMEN_TURSO_DB:-}"
PIPELINE_PY="$ROOT/scripts/lib/turso-pipeline-exec.py"

usage() {
  cat <<EOF
Usage: $(basename "$0") [options]

Options:
  -y, --yes              Skip confirmation prompt
  --db-name NAME         Turso database name (turso CLI fallback only)
  --flush-only           Drop replicated tables only; skip baseline DDL
  -h, --help             Show this help

Primary path: HTTP pipeline with LUMEN_CLOUD_SYNC_URL + LUMEN_CLOUD_SYNC_AUTH_TOKEN.
Fallback: turso db shell (requires turso auth login + --db-name / LUMEN_TURSO_DB).
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -y | --yes) YES=1 ;;
    --db-name)
      DB_NAME="$2"
      shift
      ;;
    --flush-only) FLUSH_ONLY=1 ;;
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

url="${LUMEN_CLOUD_SYNC_URL:-}"
token="${LUMEN_CLOUD_SYNC_AUTH_TOKEN:-}"
url="$(echo "$url" | tr -d '[:space:]')"
token="$(echo "$token" | tr -d '[:space:]')"

FLUSH_SQL="$ROOT/docs/sql/turso-flush-replicated-tables.sql"
BASELINE_SQL="$ROOT/docs/sql/turso-baseline-schema.sql"

for f in "$FLUSH_SQL" "$BASELINE_SQL"; do
  if [[ ! -f "$f" ]]; then
    echo "Error: missing $f" >&2
    exit 1
  fi
done

use_pipeline=0
if [[ -n "$url" && -n "$token" && -f "$PIPELINE_PY" ]]; then
  use_pipeline=1
fi

use_turso_cli=0
if [[ "$use_pipeline" -eq 0 ]]; then
  if command -v turso >/dev/null 2>&1 \
    && turso auth whoami >/dev/null 2>&1 \
    && [[ -n "$DB_NAME" ]]; then
    use_turso_cli=1
  fi
fi

if [[ "$use_pipeline" -eq 0 && "$use_turso_cli" -eq 0 ]]; then
  echo "Error: cannot run cloud reset." >&2
  if [[ -z "$url" || -z "$token" ]]; then
    echo "Set LUMEN_CLOUD_SYNC_URL and LUMEN_CLOUD_SYNC_AUTH_TOKEN in .env (recommended)." >&2
  fi
  if ! command -v turso >/dev/null 2>&1; then
    echo "Or install turso CLI and run: turso auth login" >&2
  elif ! turso auth whoami >/dev/null 2>&1; then
    echo "Or run: turso auth login  (and set LUMEN_TURSO_DB for CLI fallback)" >&2
  elif [[ -z "$DB_NAME" ]]; then
    echo "Or set LUMEN_TURSO_DB for turso CLI fallback." >&2
  fi
  exit 1
fi

echo "Cloud database reset (DESTRUCTIVE)"
if [[ "$use_pipeline" -eq 1 ]]; then
  echo "  Transport: HTTP pipeline (database token)"
  echo "  URL:       $url"
else
  echo "  Transport: turso db shell (platform login)"
  echo "  Turso DB:  $DB_NAME"
fi
if [[ "$FLUSH_ONLY" -eq 1 ]]; then
  echo "  Steps:     flush only"
else
  echo "  Steps:     flush + baseline DDL"
fi
echo ""
echo "All replicated meetings, transcripts, recaps, templates, and preferences in Turso"
echo "will be removed. Other devices keep their local copies until you sync again."
echo ""

if [[ "$YES" -ne 1 ]]; then
  read -rp "Proceed? [y/N] " confirm
  if [[ ! "$confirm" =~ ^[Yy]$ ]]; then
    echo "Aborted."
    exit 0
  fi
fi

run_sql_file() {
  local label="$1"
  local file="$2"
  echo "→ $label ($(basename "$file"))"
  if [[ "$use_pipeline" -eq 1 ]]; then
    python3 "$PIPELINE_PY" --file "$file"
  else
    turso db shell "$DB_NAME" <"$file"
  fi
}

run_sql_file "Flush replicated tables" "$FLUSH_SQL"
if [[ "$FLUSH_ONLY" -eq 0 ]]; then
  run_sql_file "Apply baseline schema" "$BASELINE_SQL"
fi

echo ""
echo "Cloud reset complete."
echo "Launch Lumen, sign in, and sync to repush from this device or pull from another."
