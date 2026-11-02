#!/usr/bin/env bash
# dev-cloud.sh — local Lumen cloud stack for developers.
#
# Generates (once) an Ed25519 signing keypair, writes desktop .env snippets,
# and starts apps/api + apps/dashboard together.
#
# Usage (from repo root):
#   ./scripts/dev-cloud.sh
#   pnpm dev:cloud
#
# After first run, restart the desktop app so it picks up apps/desktop/.env.
# For sign-in + managed mode, set LUMEN_SUPABASE_URL and LUMEN_SUPABASE_ANON_KEY
# in the repo root .env (see .env.example).

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DEV_DIR="$ROOT/.dev/cloud"
PRIVATE_PEM="$DEV_DIR/signing-private.pem"
PUBLIC_PEM="$DEV_DIR/signing-public.pem"
DESKTOP_ENV="$ROOT/apps/desktop/.env"
API_PORT="${PORT:-8787}"
DASHBOARD_PORT=1440
LANDING_PORT=1450
API_URL="http://127.0.0.1:${API_PORT}"

# shellcheck source=scripts/lib/load-dotenv.sh
source "$ROOT/scripts/lib/load-dotenv.sh"
load_lumen_dotenv "$ROOT"

mkdir -p "$DEV_DIR"
chmod 700 "$DEV_DIR"

if [[ ! -f "$PRIVATE_PEM" ]]; then
  echo "[dev-cloud] generating Ed25519 signing keypair in .dev/cloud/ …"
  node - "$PRIVATE_PEM" "$PUBLIC_PEM" <<'NODE'
const { generateKeyPairSync } = require('node:crypto');
const fs = require('node:fs');
const [privatePath, publicPath] = process.argv.slice(2);
const { privateKey, publicKey } = generateKeyPairSync('ed25519');
fs.writeFileSync(
  privatePath,
  privateKey.export({ type: 'pkcs8', format: 'pem' }),
  { mode: 0o600 }
);
fs.writeFileSync(
  publicPath,
  publicKey.export({ type: 'spki', format: 'pem' }),
  { mode: 0o644 }
);
NODE
else
  echo "[dev-cloud] reusing existing signing keys (.dev/cloud/)"
fi

# Single-line PEM for dotenv files (desktop reads this at startup).
pem_dotenv_value() {
  python3 - "$1" <<'PY'
import pathlib, sys
print(pathlib.Path(sys.argv[1]).read_text().replace("\n", "\\n"))
PY
}

upsert_env() {
  local file=$1 key=$2 value=$3
  touch "$file"
  if grep -q "^${key}=" "$file" 2>/dev/null; then
    if [[ "$(uname -s)" == Darwin ]]; then
      sed -i '' "/^${key}=/d" "$file"
    else
      sed -i "/^${key}=/d" "$file"
    fi
  fi
  printf '%s=%s\n' "$key" "$value" >>"$file"
}

PUBLIC_ESCAPED="$(pem_dotenv_value "$PUBLIC_PEM")"
upsert_env "$DESKTOP_ENV" "LUMEN_API_URL" "$API_URL"
upsert_env "$DESKTOP_ENV" "LUMEN_ENTITLEMENT_PUBLIC_KEY" "\"${PUBLIC_ESCAPED}\""

DASHBOARD_ENV="$ROOT/apps/dashboard/.env"
upsert_env "$DASHBOARD_ENV" "VITE_LUMEN_API_URL" "$API_URL"
upsert_env "$DASHBOARD_ENV" "VITE_LUMEN_ADMIN_TOKEN" "tok-admin"
[[ -n "${LUMEN_SUPABASE_URL:-}" ]] && upsert_env "$DASHBOARD_ENV" "VITE_LUMEN_SUPABASE_URL" "${LUMEN_SUPABASE_URL}"
[[ -n "${LUMEN_SUPABASE_ANON_KEY:-}" ]] && upsert_env "$DASHBOARD_ENV" "VITE_LUMEN_SUPABASE_ANON_KEY" "${LUMEN_SUPABASE_ANON_KEY}"
upsert_env "$DASHBOARD_ENV" "VITE_LUMEN_OAUTH_PROVIDERS" "${VITE_LUMEN_OAUTH_PROVIDERS:-google}"

LANDING_ENV="$ROOT/apps/landing/.env"
upsert_env "$LANDING_ENV" "VITE_LUMEN_API_URL" "$API_URL"
[[ -n "${LUMEN_SUPABASE_URL:-}" ]] && upsert_env "$LANDING_ENV" "VITE_LUMEN_SUPABASE_URL" "${LUMEN_SUPABASE_URL}"
[[ -n "${LUMEN_SUPABASE_ANON_KEY:-}" ]] && upsert_env "$LANDING_ENV" "VITE_LUMEN_SUPABASE_ANON_KEY" "${LUMEN_SUPABASE_ANON_KEY}"

echo "[dev-cloud] updated $DESKTOP_ENV (LUMEN_API_URL, LUMEN_ENTITLEMENT_PUBLIC_KEY)"
echo "[dev-cloud] updated $DASHBOARD_ENV (VITE_LUMEN_API_URL, VITE_LUMEN_ADMIN_TOKEN=tok-admin)"

if [[ ! -d node_modules ]]; then
  echo "[dev-cloud] installing JS dependencies …"
  pnpm install
fi

export PORT="$API_PORT"
export LUMEN_SIGNING_PRIVATE_KEY
LUMEN_SIGNING_PRIVATE_KEY="$(<"$PRIVATE_PEM")"
export LUMEN_SIGNING_KEY_ID="${LUMEN_SIGNING_KEY_ID:-dev}"
export LUMEN_PRICING_MONITOR_INTERVAL_MS="${LUMEN_PRICING_MONITOR_INTERVAL_MS:-86400000}"

if [[ -n "${LUMEN_SUPABASE_URL:-}" ]]; then
  base="${LUMEN_SUPABASE_URL%/}"
  export LUMEN_SUPABASE_JWKS_URL="${LUMEN_SUPABASE_JWKS_URL:-${base}/auth/v1/.well-known/jwks.json}"
  export LUMEN_SUPABASE_JWT_ISSUER="${LUMEN_SUPABASE_JWT_ISSUER:-${base}/auth/v1}"
  echo "[dev-cloud] Supabase JWT verification enabled (from root .env)"
  echo "[dev-cloud] dashboard admin token tok-admin still works in local dev (composite auth)"
  echo "[dev-cloud] add http://127.0.0.1:${DASHBOARD_PORT}/** to Supabase Auth redirect URLs for SSO admin login"
else
  echo "[dev-cloud] note: no LUMEN_SUPABASE_URL — add it to repo .env for desktop sign-in + API auth"
fi

# Optional real vendors (otherwise API uses safe fakes). These stay in the
# API process environment only; never write them into desktop/dashboard/landing
# env files. Every server-proxy live vendor must be forwarded here or the
# dashboard can route traffic to a relay whose upstream has no credential.
[[ -n "${LUMEN_SPEECHMATICS_API_KEY:-}" ]] && export LUMEN_SPEECHMATICS_API_KEY
[[ -n "${LUMEN_SONIOX_API_KEY:-}" ]] && export LUMEN_SONIOX_API_KEY
[[ -n "${LUMEN_ELEVENLABS_API_KEY:-}" ]] && export LUMEN_ELEVENLABS_API_KEY
[[ -n "${LUMEN_ASSEMBLYAI_API_KEY:-}" ]] && export LUMEN_ASSEMBLYAI_API_KEY
[[ -n "${LUMEN_META_API_KEY:-}" ]] && export LUMEN_META_API_KEY

# Paddle (checkout + webhooks) — must be on the API process, not landing/dashboard .env alone.
[[ -n "${LUMEN_PADDLE_CLIENT_TOKEN:-}" ]] && export LUMEN_PADDLE_CLIENT_TOKEN
[[ -n "${LUMEN_PADDLE_WEBHOOK_SECRET:-}" ]] && export LUMEN_PADDLE_WEBHOOK_SECRET
[[ -n "${LUMEN_PADDLE_PRICES_JSON:-}" ]] && export LUMEN_PADDLE_PRICES_JSON
export LUMEN_PADDLE_ENV="${LUMEN_PADDLE_ENV:-sandbox}"
export LUMEN_CHECKOUT_DEFAULT_URL="${LUMEN_CHECKOUT_DEFAULT_URL:-http://127.0.0.1:${LANDING_PORT}/checkout?plan=starter}"
if [[ -n "${LUMEN_PADDLE_CLIENT_TOKEN:-}" ]]; then
  echo "[dev-cloud] Paddle client token loaded (${LUMEN_PADDLE_CLIENT_TOKEN:0:8}…, env=${LUMEN_PADDLE_ENV})"
  echo "[dev-cloud] Paddle Default payment link → paste in Checkout settings:"
  echo "[dev-cloud]   ${LUMEN_CHECKOUT_DEFAULT_URL}"
else
  echo "[dev-cloud] Paddle: no LUMEN_PADDLE_CLIENT_TOKEN in repo .env — checkout will show “not configured”"
  echo "[dev-cloud]   Add to $ROOT/.env (sandbox token test_… from sandbox-vendors.paddle.com) and restart"
fi

# Local stack uses in-memory API storage unless explicitly opted in — keeps
# dev:cloud working when DATABASE_URL is set for deploy but unreachable locally.
if [[ "${LUMEN_DEV_USE_POSTGRES:-}" == "1" ]]; then
  echo "[dev-cloud] postgres enabled (LUMEN_DEV_USE_POSTGRES=1)"
else
  unset DATABASE_URL LUMEN_DATABASE_URL
  echo "[dev-cloud] API store: in-memory (set LUMEN_DEV_USE_POSTGRES=1 to use DATABASE_URL)"
fi

cleanup() {
  local code=$?
  if [[ -n "${API_PID:-}" ]] && kill -0 "$API_PID" 2>/dev/null; then
    kill "$API_PID" 2>/dev/null || true
  fi
  if [[ -n "${DASH_PID:-}" ]] && kill -0 "$DASH_PID" 2>/dev/null; then
    kill "$DASH_PID" 2>/dev/null || true
  fi
  if [[ -n "${LAND_PID:-}" ]] && kill -0 "$LAND_PID" 2>/dev/null; then
    kill "$LAND_PID" 2>/dev/null || true
  fi
  wait 2>/dev/null || true
  exit "$code"
}
trap cleanup EXIT INT TERM

echo "[dev-cloud] starting API on ${API_URL} …"
pnpm --filter @lumen/api dev &
API_PID=$!

echo "[dev-cloud] starting admin dashboard on http://127.0.0.1:${DASHBOARD_PORT} …"
pnpm --filter @lumen/dashboard dev &
DASH_PID=$!

echo "[dev-cloud] starting landing site on http://127.0.0.1:${LANDING_PORT} …"
pnpm --filter @lumen/landing dev &
LAND_PID=$!

cat <<EOF

────────────────────────────────────────────────────────────
  Lumen cloud (local dev)

  API:        ${API_URL}
  Dashboard:  http://127.0.0.1:${DASHBOARD_PORT}
  Landing:    http://127.0.0.1:${LANDING_PORT}

  Desktop:    restart pnpm dev:managed-desktop (or apps/desktop pnpm dev)
              after the first run so Settings hides BYOK keys.

  Keys:       ${DEV_DIR}/  (gitignored via .dev/)
────────────────────────────────────────────────────────────
  Press Ctrl+C to stop API + dashboard + landing.

EOF

wait "$API_PID" "$DASH_PID" "$LAND_PID"
