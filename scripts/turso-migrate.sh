#!/usr/bin/env bash
# Thin wrapper: run Turso migrations using .env (see scripts/turso_migrate.py).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
exec python3 "$ROOT/scripts/turso_migrate.py" "$@"
