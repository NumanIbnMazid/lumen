#!/usr/bin/env bash
# Load repo .env files (root, then desktop overrides). Safe to source from other scripts.
load_lumen_dotenv() {
  local root="${1:?repo root required}"
  local f
  for f in \
    "$root/.env" \
    "$root/apps/desktop/.env" \
    "$root/apps/desktop/src-tauri/.env"
  do
    if [[ -f "$f" ]]; then
      set -a
      # shellcheck disable=SC1090
      source "$f"
      set +a
    fi
  done
}
