#!/usr/bin/env bash
# Report row counts for tables users often inspect in DB browsers.
# Does NOT drop anything — several "empty" tables are required by the app.
set -euo pipefail

DB="${1:-${HOME}/.lumen/lumen.db}"
if [[ ! -f "${DB}" ]]; then
  echo "No database at ${DB}" >&2
  exit 1
fi

TABLES=(
  voice_profile
  voice_profile_identifier
  voice_embedding
  speaker
  speaker_embedding
  summary
  summary_section
  summary_action_item
  summary_timestamp
  summary_document
  transcript_document
  meeting_search
)

echo "Database: ${DB}"
echo ""
for t in "${TABLES[@]}"; do
  n="$(sqlite3 "${DB}" "SELECT COUNT(*) FROM ${t};" 2>/dev/null || echo "missing")"
  printf "  %-28s %s\n" "${t}" "${n}"
done
echo ""
echo "Note: voice_profile_identifier may be empty until you name speakers or correct"
echo "transcript lines (Speechmatics enrollment ids). summary_section rows require"
echo "a parent summary row (check summary count vs orphaned sections)."
