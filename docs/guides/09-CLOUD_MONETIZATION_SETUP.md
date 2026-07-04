# Cloud monetization platform — operator setup (brief 0025)

Step-by-step guide for everything **you must configure yourself**: Supabase,
Postgres, admin accounts, Paddle, vendor keys, and release builds. The code
cannot invent these values.

**Related docs**

- Program brief: `briefs/0025-cloud-monetization-platform.md`
- Control-plane schema: `supabase/README.md`, `supabase/migrations/`
- Desktop cloud sync (Turso, separate from billing): `docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`
- Launch checklist: `docs/phase3/03-LAUNCH-CHECKLIST-AND-PLAN-NUMBERS.md`

---

## 0. Mental model

| Layer | What it does | Where secrets live |
|--------|----------------|-------------------|
| **Supabase Auth** | End-user + admin sign-in (email/password, MFA) | Anon key in desktop/landing/dashboard `.env`; **never** service_role in clients |
| **Postgres (Supabase DB)** | Plans, subscriptions, usage, config, audit | `DATABASE_URL` on **API only** (service role connection string) |
| **`apps/api`** | Entitlements, session tokens, AI proxy, Paddle webhooks | Server env / secret store |
| **`apps/dashboard`** | Operator console (plans, users, pricing inbox) | Supabase admin JWT **or** dev token `tok-admin` |
| **`apps/landing`** | Marketing + Paddle checkout | Supabase anon + public Paddle client token |
| **Desktop app** | Managed mode (no BYOK) | `LUMEN_API_URL` + public signing key baked at release |

**Local dev without any of the above:** run `pnpm dev:cloud`. That uses an
in-memory store, generated Ed25519 keys, and admin token `tok-admin`.

---

## 1. Quick local dev (no vendor accounts)

From the repo root:

```bash
pnpm dev:cloud
```

This:

1. Generates signing keys in `.dev/cloud/` (gitignored).
2. Writes `apps/desktop/.env`, `apps/dashboard/.env`, `apps/landing/.env`.
3. Starts API (`http://127.0.0.1:8787`), dashboard (`:1440`), landing (`:1450`).

| URL | Purpose |
|-----|---------|
| http://127.0.0.1:1440 | Admin dashboard — auth: `Bearer tok-admin` (automatic) |
| http://127.0.0.1:1450 | Marketing / pricing (plans from API; checkout needs Paddle) |
| http://127.0.0.1:8787 | Control-plane API |

Restart the **desktop app** after the first run so it picks up `LUMEN_API_URL`
and `LUMEN_ENTITLEMENT_PUBLIC_KEY`.

---

## 2. Supabase project (Auth + Postgres)

Use one Supabase project for **Auth** and the **control-plane Postgres** database.

### 2.1 Create the project

1. Open [https://supabase.com/dashboard](https://supabase.com/dashboard).
2. **New project** → pick org, name, **database password**, region → Create.
3. Wait until provisioning finishes.

Save the database password somewhere safe — you need it for direct `psql` access.

### 2.2 Copy API keys (anon only for clients)

1. **Project Settings** (gear) → **API**.
2. Copy **Project URL** → `LUMEN_SUPABASE_URL`  
   Example: `https://abcdefghijklmnop.supabase.co`
3. Copy **anon public** key → `LUMEN_SUPABASE_ANON_KEY`.  
   **Do not** copy the **service_role** key into the desktop app, landing, or dashboard.

Put these in the **repo root `.env`** (see `.env.example`). `pnpm dev:cloud`
copies them into dashboard and landing `.env` files when present.

### 2.3 Apply control-plane schema

**Option A — Supabase CLI (recommended)**

```bash
# Link your project once
supabase link --project-ref YOUR_PROJECT_REF

# Apply migrations (0001 + 0002)
supabase db push

# Seed plan ladder + rate cards
psql "$DATABASE_URL" -f supabase/seed.sql
```

**Option B — SQL editor**

1. Supabase dashboard → **SQL** → New query.
2. Paste and run `supabase/migrations/0001_control_plane.sql`, then `0002_control_plane_extend.sql`.
3. Run `supabase/seed.sql`.

**Option C — Local Supabase**

```bash
supabase start
supabase db reset   # applies migrations + you can add seed manually
```

### 2.4 Database URL for the API

The API needs a **Postgres connection string** with write access.

1. **Project Settings** → **Database** → **Connection string** → **URI**.
2. Choose **Session mode** or **Transaction mode** (pooler) for serverless; for a
   long-running API process, direct connection or pooler both work.
3. Replace `[YOUR-PASSWORD]` with your DB password.

Set on the **API host only** (never commit):

```bash
DATABASE_URL=postgresql://postgres.[ref]:[password]@aws-0-[region].pooler.supabase.com:6543/postgres
# or
LUMEN_DATABASE_URL=...
```

Without `DATABASE_URL`, the API uses an **in-memory store** (dev only).

---

## 3. Admin access (SSO, password, and MFA)

Production admin access uses **Supabase Auth**, not `tok-admin`.

Most Lumen desktop users sign in with **Google (or Apple) SSO** — they do not have a
password. The admin dashboard supports the same OAuth providers plus optional
email/password for break-glass accounts.

### 3.1 How admin is detected

The API and dashboard treat a user as admin when the Supabase JWT contains:

```json
"app_metadata": { "role": "admin" }
```

This is checked in `apps/api/src/auth/verifier.ts` (`readAdminClaim`).

### 3.2 Promote an existing SSO user to admin (your case)

If you already use the app with **Continue with Google** (or Apple), you do **not**
need a password. Grant admin on that same Supabase user:

1. Supabase → **Authentication** → **Users**.
2. Find your user (same email as in the desktop app).
3. Open the user → **Raw JSON** / edit metadata.
4. Set **App metadata** (`app_metadata`):

```json
{
  "role": "admin"
}
```

Or run in **SQL Editor** (replace email):

```sql
update auth.users
set raw_app_meta_data = coalesce(raw_app_meta_data, '{}'::jsonb) || '{"role":"admin"}'::jsonb
where email = 'you@gmail.com';
```

The user must **sign out and sign in again** (desktop or dashboard) so the access
JWT picks up the new `app_metadata`.

### 3.3 Configure OAuth redirect URLs for the dashboard

The dashboard uses Supabase **PKCE OAuth** in the browser (same project as the desktop).

1. Supabase → **Authentication** → **URL Configuration**.
2. Set **Site URL** (dev example): `http://127.0.0.1:1440`
3. Under **Redirect URLs**, add (one per line):

```
http://127.0.0.1:1440/**
http://localhost:1440/**
https://admin.yourdomain.com/**
```

4. Ensure your SSO provider is enabled under **Authentication** → **Providers**
   (e.g. **Google** — same client ID/secret you use for the desktop app).

5. Restart `pnpm dev:cloud` after changing root `.env` so dashboard gets Supabase vars.

### 3.4 Sign in to the admin dashboard (SSO)

1. Open http://127.0.0.1:1440 (or your production admin URL).
2. Click **Continue with Google** (or Apple if enabled — see §3.8).
3. Complete Google sign-in in the browser (same account you promoted in §3.2).
4. If MFA is required, enter your authenticator code on the next screen.
5. You should land in the admin console. The sidebar shows your email and **Sign out**.

If you see **Access denied**, the JWT does not have `app_metadata.role = admin` yet —
repeat §3.2 and sign out/in again.

**Optional:** email + password still works for dedicated admin accounts (§3.5).

### 3.5 Create a password-based admin (optional)

1. Supabase → **Authentication** → **Users** → **Add user**.
2. Enter **Email** and **Password**; enable **Auto confirm** in dev.
3. Set `app_metadata.role = admin` as in §3.2.
4. On the dashboard sign-in screen, use **Sign in with password** at the bottom.

### 3.6 Enable email sign-in

1. **Authentication** → **Providers** → **Email**.
2. Enable **Email** provider.
3. For local dev, you may disable **Confirm email** under provider settings.
4. For production, keep confirmation on and configure SMTP (Supabase → **Project Settings** → **Auth** → SMTP).

### 3.7 Enroll MFA (required for production admin)

The dashboard prompts for a TOTP code when MFA is required (`aal2`).

**Project level**

1. **Authentication** → **Multi-Factor** (or **MFA**).
2. Enable **TOTP (authenticator app)**.

**Per admin user**

1. Sign in to the dashboard via **SSO or password** (once Supabase env is set).
2. If MFA is enforced, the UI asks for a 6-digit code.
3. Alternatively, enroll from Supabase → **Authentication** → **Users** → user → MFA factors.

**First-time enrollment**

If the user has no factor yet, enroll via Supabase dashboard. Until MFA is enrolled,
some projects allow `aal1` only — treat MFA as mandatory before exposing the admin
dashboard on the public internet.

### 3.8 OAuth providers on the dashboard

By default the sign-in screen shows **Continue with Google**. To also show Apple
(or Google only), set in `apps/dashboard/.env`:

```bash
# Default when unset: google
VITE_LUMEN_OAUTH_PROVIDERS=google,apple
```

Apple must be enabled under Supabase → **Authentication** → **Providers** → **Apple**.

### 3.9 Wire the dashboard to Supabase

Ensure `apps/dashboard/.env` contains (written by `dev-cloud` from root `.env`):

```bash
VITE_LUMEN_API_URL=http://127.0.0.1:8787
VITE_LUMEN_SUPABASE_URL=https://YOUR_PROJECT_REF.supabase.co
VITE_LUMEN_SUPABASE_ANON_KEY=eyJ...
VITE_LUMEN_OAUTH_PROVIDERS=google
```

Restart the dashboard dev server after changing `.env`.

**Sign-in flow**

1. Open http://127.0.0.1:1440.
2. **Continue with Google** (SSO) **or** email + password at the bottom.
3. Complete MFA if prompted.
4. The dashboard sends `Authorization: Bearer <supabase_access_jwt>` to the API.

**Dev fallback:** if `VITE_LUMEN_SUPABASE_URL` is **unset**, the dashboard skips
login and uses `VITE_LUMEN_ADMIN_TOKEN` (default `tok-admin`).

### 3.10 Wire the API to verify Supabase JWTs

On the **API** process environment:

```bash
LUMEN_SUPABASE_JWKS_URL=https://YOUR_PROJECT_REF.supabase.co/auth/v1/.well-known/jwks.json
LUMEN_SUPABASE_JWT_ISSUER=https://YOUR_PROJECT_REF.supabase.co/auth/v1
```

`pnpm dev:cloud` sets these automatically when `LUMEN_SUPABASE_URL` is in root `.env`.

In **non-production**, `tok-admin` still works alongside JWTs (composite auth).

---

## 4. API secrets (server only)

Set these on the machine or platform that runs `apps/api` (Fly.io, Railway, etc.).
**Never** put them in the desktop app, landing, or dashboard client bundles.

| Variable | How to obtain | Required when |
|----------|----------------|---------------|
| `DATABASE_URL` | §2.4 | Production |
| `LUMEN_SIGNING_PRIVATE_KEY` | PEM Ed25519 private key | Production (dev: auto-generated by `dev-cloud`) |
| `LUMEN_SIGNING_KEY_ID` | Your label, e.g. `prod-2026-06` | Production |
| `LUMEN_SUPABASE_JWKS_URL` | `{SUPABASE_URL}/auth/v1/.well-known/jwks.json` | User auth enabled |
| `LUMEN_SUPABASE_JWT_ISSUER` | `{SUPABASE_URL}/auth/v1` | User auth enabled |
| `LUMEN_SPEECHMATICS_API_KEY` | [Speechmatics portal](https://portal.speechmatics.com/) → API keys | Live STT / batch tokens |
| `LUMEN_ASSEMBLYAI_API_KEY` | [AssemblyAI dashboard](https://www.assemblyai.com/) | Recap + chat proxy |
| `LUMEN_PADDLE_WEBHOOK_SECRET` | Paddle → Developer tools → Notifications | Billing webhooks |
| `LUMEN_PADDLE_CLIENT_TOKEN` | Paddle → Developer tools → Authentication | Checkout overlay |
| `LUMEN_PADDLE_PRICES_JSON` | Paddle → Catalog → copy Price IDs | Checkout (see §5) |
| `LUMEN_PADDLE_ENV` | `sandbox` or `production` | Paddle environment |
| `LUMEN_CORS_ORIGINS` | Comma-separated browser origins | Custom dashboard/landing URLs |

### 4.1 Signing keypair (entitlements)

Entitlements and managed config are **Ed25519-signed**. The desktop holds the
**public** key; the API holds the **private** key.

**Local dev:** `pnpm dev:cloud` writes keys to `.dev/cloud/` and updates
`apps/desktop/.env` with `LUMEN_ENTITLEMENT_PUBLIC_KEY`.

**Production — generate once:**

```bash
node -e "
const { generateKeyPairSync } = require('crypto');
const fs = require('fs');
const { privateKey, publicKey } = generateKeyPairSync('ed25519');
fs.writeFileSync('signing-private.pem', privateKey.export({ type: 'pkcs8', format: 'pem' }), { mode: 0o600 });
fs.writeFileSync('signing-public.pem', publicKey.export({ type: 'spki', format: 'pem' }));
console.log('Wrote signing-private.pem and signing-public.pem');
"
```

- API: set `LUMEN_SIGNING_PRIVATE_KEY` to the **full PEM** (multiline env var).
- Desktop release: set `LUMEN_ENTITLEMENT_PUBLIC_KEY` to the **public PEM** (see §7).

---

## 5. Paddle (checkout + webhooks)

Paddle is the Merchant of Record. You need a [Paddle](https://www.paddle.com/) account.

### 5.1 Sandbox first

1. Sign up / log in to Paddle **Sandbox** (separate from live).
2. **Catalog** → **Products** → create products matching your plans (Starter, Pro, Team).
3. For each product, create a **Price** (recurring, USD, monthly).
4. Copy each **Price ID** (starts with `pri_`).

Map price IDs to **plan revision IDs** from `packages/billing-core/src/catalog.ts`
(e.g. `rev_starter_1`, `rev_pro_1`, `rev_team_1`):

```bash
LUMEN_PADDLE_PRICES_JSON='{"rev_starter_1":"pri_01...","rev_pro_1":"pri_01...","rev_team_1":"pri_01..."}'
```

### 5.2 Client token (checkout overlay)

1. Paddle → **Developer tools** → **Authentication**.
2. Create or copy a **Client-side token**.
3. API env: `LUMEN_PADDLE_CLIENT_TOKEN=test_...`
4. Landing reads checkout config from `GET /billing/checkout-config` (token is public).

**Server API key (account page — saved cards + billing portal):**

1. Paddle Sandbox → **Developer tools** → **Authentication** → create an **API key**.
2. Root `.env`: `LUMEN_PADDLE_API_KEY=<your sandbox API key>` (sandbox keys contain `_sdbx`).
3. Restart `pnpm dev:cloud`. Signed-in users open http://127.0.0.1:1450/account for plan,
   usage, saved cards, and Paddle portal links (invoices, update card, cancel).

**Default payment link (required, even in Sandbox):**

1. Paddle Sandbox → **Checkout** → **Checkout settings**.
2. Set **Default payment link** to the full URL (not the Website approval screen):

   `http://127.0.0.1:1450/checkout?plan=starter`

   (`pnpm dev:cloud` prints this on startup as `LUMEN_CHECKOUT_DEFAULT_URL`.)

**Website approval (Sandbox — skip):**

The Website approval form only accepts real domains (`example.com`). It rejects
`localhost` and `127.0.0.1` with “Invalid domain name”. That is expected. Paddle
Sandbox does **not** require website approval for local dev — only the Default
payment link above.

If checkout still returns `checkout_domain_not_approved`, tunnel the landing app
with ngrok, add the ngrok subdomain under Website approval (domain only, e.g.
`abc123.ngrok-free.app`), and set Default payment link to the ngrok checkout URL.

### 5.3 Webhook

1. Paddle → **Developer tools** → **Notifications** (or **Webhooks**).
2. Add destination URL: `https://YOUR_API_HOST/billing/webhook`
3. Subscribe to subscription lifecycle events (e.g. `subscription.created`, `subscription.updated`).
4. Copy the **endpoint secret** → `LUMEN_PADDLE_WEBHOOK_SECRET`.

Checkout must pass `custom_data` with `user_id` and `plan_revision_id` (landing
checkout page does this when Paddle.js opens).

### 5.4 Test checkout end-to-end

1. Root `.env` has Supabase URL + anon key; API has Paddle vars.
2. `pnpm dev:cloud` → open http://127.0.0.1:1450/checkout?plan=starter
3. Sign in / sign up with email + password.
4. Complete Paddle sandbox checkout.
5. Confirm API logs webhook → `subscription` row in Postgres (or admin dashboard → Users).

---

## 6. Vendor STT / LLM keys

| Provider | Variable | Get it from |
|----------|----------|-------------|
| Speechmatics | `LUMEN_SPEECHMATICS_API_KEY` | Speechmatics customer portal → API keys |
| AssemblyAI | `LUMEN_ASSEMBLYAI_API_KEY` | AssemblyAI console → API key |

Without these, the API uses **safe fakes** (dev only). Managed transcription and
AI will not work against real vendors until keys are set.

Keys stay on the API host only — they never appear in Postgres, desktop settings,
or client bundles.

---

## 7. Desktop managed release (no user `.env`)

End users should not paste API keys. Release builds embed cloud config at **build time**.

### 7.1 GitHub Actions (release workflow)

In your GitHub repo, configure:

| Type | Name | Example |
|------|------|---------|
| Variable | `LUMEN_API_URL` | `https://api.lumen.app` |
| Secret | `LUMEN_ENTITLEMENT_PUBLIC_KEY` | Full SPKI PEM (public half of signing pair) |

The release workflow (`.github/workflows/release.yml`) passes these into `pnpm tauri build` along with `LUMEN_MANAGED_RELEASE=1`.

### 7.2 Local release-style build

```bash
export LUMEN_API_URL=https://api.lumen.app
export LUMEN_ENTITLEMENT_PUBLIC_KEY="$(cat signing-public.pem)"
export LUMEN_MANAGED_RELEASE=1
cd apps/desktop && pnpm tauri build
```

Effects:

- Rust reads compile-time `LUMEN_API_URL` / public key (`option_env!`).
- React hides BYOK fields when `VITE_LUMEN_MANAGED_RELEASE=true`.

### 7.3 Content Security Policy

Add your production API origin to `apps/desktop/src-tauri/tauri.conf.json`
`connect-src` (and `apps/desktop/index.html` CSP meta if used) before shipping.

---

## 8. Environment file cheat sheet

### Repo root `.env` (shared)

```bash
# Supabase (clients + dev-cloud propagation)
LUMEN_SUPABASE_URL=https://YOUR_PROJECT_REF.supabase.co
LUMEN_SUPABASE_ANON_KEY=eyJ...

# Optional: Turso cloud sync (separate guide — docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md)
```

### API host (production)

```bash
PORT=8787
DATABASE_URL=postgresql://...

LUMEN_SIGNING_PRIVATE_KEY="-----BEGIN PRIVATE KEY-----..."
LUMEN_SIGNING_KEY_ID=prod-1

LUMEN_SUPABASE_JWKS_URL=https://YOUR_PROJECT_REF.supabase.co/auth/v1/.well-known/jwks.json
LUMEN_SUPABASE_JWT_ISSUER=https://YOUR_PROJECT_REF.supabase.co/auth/v1

LUMEN_SPEECHMATICS_API_KEY=...
LUMEN_ASSEMBLYAI_API_KEY=...

LUMEN_PADDLE_WEBHOOK_SECRET=...
LUMEN_PADDLE_CLIENT_TOKEN=...
LUMEN_PADDLE_PRICES_JSON={"rev_starter_1":"pri_...","rev_pro_1":"pri_...","rev_team_1":"pri_..."}
LUMEN_PADDLE_ENV=sandbox

LUMEN_CORS_ORIGINS=https://admin.lumen.app,https://lumen.app
```

### Desktop (`apps/desktop/.env` — dev only)

Written by `pnpm dev:cloud`:

```bash
LUMEN_API_URL=http://127.0.0.1:8787
LUMEN_ENTITLEMENT_PUBLIC_KEY="-----BEGIN PUBLIC KEY-----..."
LUMEN_SUPABASE_URL=...
LUMEN_SUPABASE_ANON_KEY=...
```

---

## 9. Verification checklist

Use this after configuration:

- [ ] `supabase db push` (or equivalent) applied; `seed.sql` loaded
- [ ] API starts with `store=postgres` in logs when `DATABASE_URL` is set
- [ ] `curl http://127.0.0.1:8787/plans` returns public plan revisions
- [ ] Admin user has `app_metadata.role = admin`
- [ ] Admin MFA enrolled (production)
- [ ] Dashboard sign-in works; `/admin/plans` returns 200 (not 401/403)
- [ ] Desktop sign-in under Settings → Cloud & sync; managed config panel visible
- [ ] `/me/entitlements` returns signed payload verifiable with public key
- [ ] Paddle sandbox checkout completes; webhook creates subscription
- [ ] `LUMEN_SPEECHMATICS_API_KEY` set; live session token mint succeeds
- [ ] Release build has `LUMEN_API_URL` embedded; BYOK hidden in Settings
- [ ] `pnpm smoke:launch` writes a current report under `reports/launch-smoke/`

### 9.1 Repeatable launch smoke script

After `pnpm dev:cloud` is running, execute the local smoke from the repo root:

```bash
pnpm smoke:launch
```

The default run is safe for local development: missing Paddle/vendor keys become
warnings unless strict flags are enabled. The report path is printed at the end
and `reports/launch-smoke/latest.json` is overwritten with the newest evidence.

For staging or launch gating, make missing vendor/Paddle configuration fail and
exercise mutating paths:

```bash
LUMEN_SMOKE_API_URL=https://api.staging.lumen.app \
LUMEN_SMOKE_DASHBOARD_URL=https://admin.staging.lumen.app \
LUMEN_SMOKE_LANDING_URL=https://staging.lumen.app \
LUMEN_SMOKE_ADMIN_TOKEN="$ADMIN_JWT" \
LUMEN_SMOKE_USER_TOKEN="$PAID_USER_JWT" \
LUMEN_SMOKE_TRIAL_TOKEN="$DISPOSABLE_TRIAL_USER_JWT" \
LUMEN_SMOKE_REQUIRE_ENTITLED=1 \
LUMEN_SMOKE_REQUIRE_VENDOR=1 \
LUMEN_SMOKE_REQUIRE_PADDLE=1 \
LUMEN_SMOKE_MUTATING=1 \
pnpm smoke:launch
```

Use only sandbox/staging accounts for the mutating mode, and make
`LUMEN_SMOKE_USER_TOKEN` a paid/active entitlement. Mutating mode posts a
one-second usage event to validate idempotent ledger writes and may claim a
trial for the disposable user token.

---

## 10. Troubleshooting

| Symptom | Likely cause | Fix |
|---------|----------------|-----|
| Dashboard `/admin/plans` **401** | No/invalid bearer token | Dev: use `tok-admin` / restart `dev-cloud`. Prod: sign in via Supabase. |
| Dashboard **403** | User is not admin | Set `app_metadata.role = admin`; sign out and sign in again so JWT refreshes. |
| Dashboard **Access denied** after Google | Admin role not on JWT yet | §3.2 — update metadata, then sign out/in (not just refresh). |
| OAuth redirect error | Dashboard URL not allowlisted | §3.3 — add `http://127.0.0.1:1440/**` to Supabase redirect URLs. |
| MFA loop | Factor not enrolled | Enroll TOTP in Supabase for that user. |
| Checkout “Something went wrong” (Paddle overlay) | Live account not verified, wrong env (live token + sandbox price), or missing Default payment link | Sandbox: `test_…` token + sandbox `pri_…`. Set **Default payment link** only (Checkout settings) — do **not** use Website approval for localhost. Live: finish onboarding + approve your real domain. |
| Checkout “Paddle not configured” | Missing client token | Set `LUMEN_PADDLE_CLIENT_TOKEN` on API; restart API. |
| Checkout “No Paddle price mapped” | Missing price JSON | Set `LUMEN_PADDLE_PRICES_JSON` with correct `rev_*` keys. |
| Webhook ignored | Bad signature or secret | Match `LUMEN_PADDLE_WEBHOOK_SECRET` to Paddle notification secret. |
| Desktop still shows API keys | Cloud URL not loaded | Restart desktop after `dev-cloud`; or use managed release build. |
| Entitlements verify fails | Public key mismatch | Same keypair: private on API, public on desktop. |

---

## 11. What stays optional / later

- **Turso meeting sync** — same Supabase project can back Auth; billing Postgres is separate from Turso transcript sync (`docs/guides/03-CLOUD_SYNC_SUPABASE_AND_TURSO.md`).
- **Custom admin domain** — point DNS at dashboard/landing; add origins to `LUMEN_CORS_ORIGINS`.
- **Legal pages** — landing ships summaries; publish counsel-reviewed text from `docs/legal/` before GA.
- **Desktop trial claim API** — `POST /trial/claim` exists on the API; desktop device fingerprint wiring is a follow-up.

For questions on economics or plan numbers, see `docs/phase3/03-LAUNCH-CHECKLIST-AND-PLAN-NUMBERS.md`.
