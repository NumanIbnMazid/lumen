#!/usr/bin/env bash
# Load repo .env files (root, then desktop overrides). Safe to source from other scripts.
#
# Does NOT use `source` on dotenv files — secrets often contain `$` (JWTs, passwords)
# which bash would expand. Works with `set -u` in the caller.

_load_one_dotenv_file() {
  local file=$1
  local line key value

  [[ -f "$file" ]] || return 0

  while IFS= read -r line || [[ -n "$line" ]]; do
    # Trim leading / trailing whitespace.
    line="${line#"${line%%[![:space:]]*}"}"
    line="${line%"${line##*[![:space:]]}"}"
    [[ -z "$line" || "$line" == \#* ]] && continue
    [[ "$line" == export\ * ]] && line="${line#export }"
    [[ "$line" != *=* ]] && continue

    # cut avoids `$` expansion in values (JWTs, random secrets).
    key=$(printf '%s' "$line" | cut -d= -f1)
    value=$(printf '%s' "$line" | cut -d= -f2-)
    key="${key#"${key%%[![:space:]]*}"}"
    key="${key%"${key##*[![:space:]]}"}"
    [[ "$key" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || continue

    value="${value#"${value%%[![:space:]]*}"}"
    value="${value%"${value##*[![:space:]]}"}"
    # Strip one pair of surrounding quotes.
    if [[ ${#value} -ge 2 && "$value" == \"*\" ]]; then
      value="${value:1:${#value}-2}"
    elif [[ ${#value} -ge 2 && "$value" == \'*\' ]]; then
      value="${value:1:${#value}-2}"
    fi

    printf -v "$key" '%s' "$value"
    export "$key"
  done <"$file"
}

load_lumen_dotenv() {
  local root="${1:?repo root required}"
  _load_one_dotenv_file "$root/.env"
  _load_one_dotenv_file "$root/apps/desktop/.env"
  _load_one_dotenv_file "$root/apps/desktop/src-tauri/.env"
}
