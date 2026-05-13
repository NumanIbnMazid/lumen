# Cloud sync: Supabase, Turso, and Lumen env (operator runbook)

This guide is for **humans and coding agents** setting up optional cloud sync (brief 0014): where every secret comes from, what to click in each vendor UI, and how remote libSQL (Turso) validates tokens.

**Authoritative vendor docs (bookmark these):**

- Supabase Auth + JWTs: [JWT](https://supabase.com/docs/guides/auth/jwts), [API keys](https://supabase.com/docs/guides/api/api-keys), [JWT signing keys](https://supabase.com/docs/guides/auth/signing-keys)
- Turso authorization: [Overview](https://docs.turso.tech/sdk/authorization), [Platform tokens](https://docs.turso.tech/sdk/authorization/tokens), [External JWKS](https://docs.turso.tech/sdk/authorization/jwks), [Fine-grained permissions](https://docs.turso.tech/sdk/authorization/fine-grained-permissions)

---

## 0. How the sync engine behaves at runtime (May 2026 redesign)

The cloud sync worker is **event-driven**, not timer-driven. Every local
write that lands in `sync_state` pulses a Tokio `Notify`; the background
worker awaits that notification, debounces a short window, then runs one
tick (Turso ping → push → pull). A long idle interval (15 min) is the
fallback that picks up changes from another signed-in device when nothing
local has happened.

Practical implications for operators:

- **Sessions sync within a couple of seconds of finishing.** The author of
  a meeting can quit Lumen right after the recap finishes and the data
  still reaches the cloud (the app intercepts the main window close and
  flushes for up to 8 seconds before exiting).
- **The 2-minute polling tick is gone.** If you have older docs / log
  snippets that reference a 2-min cadence, treat them as outdated.
- **`LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS` still works** but the default is
  now **10** instead of 40 — the queue drains continuously rather than in
  large periodic bursts, so the headline cap matters less than it did.
- **The UI shows one of five states** (`Synced`, `Syncing`, `Pending`,
  `Offline`, `Sign in required`). Raw queue counters (`pending_push`,
  `in_flight`, error samples) live behind the *Show technical details*
  disclosure in Settings → Cloud sync — see them when triaging a stuck
  upload, not during normal use.
- **Audio is never uploaded** (per brief 0014). Only metadata, the
  **transcript document** (one gzip JSON blob per meeting on Turso; brief
  0015 phase 4), summaries, notes, and voice memory replicate. Local SQLite
  still keeps relational `transcript_segment` / `speaker` rows for IPC and
  FTS; they are **not** pushed row-by-row to the cloud. Per recorded hour
  the remote payload is still on the order of **~120 KB** on Turso (same
  ballpark as the old per-segment model; see brief 0015).

---

## 1. What Lumen uses today (mental model)

| Piece | Purpose | Typical source |
|--------|---------|------------------|
| `LUMEN_CLOUD_SYNC_URL` | Remote libSQL / Turso **database URL** | Turso CLI or dashboard |
| `LUMEN_CLOUD_SYNC_AUTH_TOKEN` | **Bearer token** Turso accepts for that database | Turso CLI `db tokens create` (recommended for first bring-up) |
| `LUMEN_SUPABASE_URL` | Supabase project **HTTPS base URL** | Supabase dashboard → Project Settings → API |
| `LUMEN_SUPABASE_ANON_KEY` | Supabase **publishable (anon) key** — used only from the desktop app to talk to GoTrue (`/auth/v1/...`). Not the service_role key. | Same API settings page |
| Supabase **access JWT** (after sign-in) | Used as the **libSQL bearer** when no `LUMEN_CLOUD_SYNC_AUTH_TOKEN` is set (and the in-memory access token is still valid). | Issued by Supabase after **email/password** or **Google** sign-in in Lumen (Apple is supported by GoTrue but not exposed in the desktop UI yet) |
| `LUMEN_CLOUD_SYNC_USER_ID` | Dev override for **sync partition id** when not signed in | Any stable UUID string; Turso row filter + `sync_pull_cursor` |

**Important:** Set **`LUMEN_CLOUD_SYNC_AUTH_TOKEN`** (Turso `db tokens create`) whenever you can. It is used as the libSQL **bearer first**, so you can **stay signed in** to Supabase for the correct `user.id` on sync cursors while Turso still accepts the platform token (no Supabase JWKS on Turso required). If the env token is **unset**, Lumen falls back to the **Supabase access JWT**; then Turso must trust that JWT (see §6) or pings fail.

When the env token is set, background sync **does not** call Supabase to refresh the access JWT on each tick (only needed when the JWT is the libSQL bearer).

---

## 2. Part A — Supabase (create project and get keys)

Do this at [https://supabase.com/dashboard](https://supabase.com/dashboard).

1. **Create a project** (if you have not already): New project → pick org, name, database password, region → Create.
2. Wait until the project finishes provisioning.
3. Open **Project Settings** (gear) → **API** (or **Data API** depending on UI version).
4. Copy **Project URL**.  
   - Example shape: `https://abcdefghijklmnop.supabase.co`  
   - This is your `LUMEN_SUPABASE_URL` (no trailing slash required; Lumen trims it).
5. On the same page, copy the **anon** / **publishable** public key (often labeled “anon public” or “publishable key”).  
   - This is `LUMEN_SUPABASE_ANON_KEY`.  
   - **Never** put the **service_role** secret in the desktop app or in a committed `.env`.
6. **Users (pick one path):**
   - **OAuth (Google):** first-time users are created automatically when they complete sign-in in Lumen (§5). You only need to configure providers and redirect URLs below. (**Apple** can be configured in Supabase for future desktop support; the app UI does not offer it yet.)
   - **Email + password:** **Authentication** → **Users** → **Add user** → **Email**, set email + password; or enable email sign-up in **Authentication** → **Providers** → **Email** and sign up from Lumen.
7. **JWT signing keys (critical for Turso JWKS):**  
   Supabase exposes signing public keys at:
   `https://<project-ref>.supabase.co/auth/v1/.well-known/jwks.json`  
   per [Supabase JWT docs](https://supabase.com/docs/guides/auth/jwts).  
   That endpoint only exposes **asymmetric** keys (RSA/EC). If the project still uses a **shared secret (HS256)** legacy setup, JWKS-based verifiers (including patterns Turso uses) may not see usable keys. Prefer **asymmetric signing keys** in Supabase ([signing keys guide](https://supabase.com/docs/guides/auth/signing-keys)).

---

## 3. Part B — Turso (create database, URL, platform token)

Use the [Turso CLI](https://docs.turso.tech/cli/introduction) and/or [Turso dashboard](https://turso.tech/app).

### 3.1 Install CLI (if needed)

Follow Turso’s install instructions: [https://docs.turso.tech/cli/installation](https://docs.turso.tech/cli/installation)

Log in:

```bash
turso auth login
```

### 3.2 Create a database

```bash
turso db create lumen-sync-dev
```

### 3.3 Get the **libsql://** URL (this is `LUMEN_CLOUD_SYNC_URL`)

```bash
turso db show lumen-sync-dev --url
```

Copy the printed URL into `LUMEN_CLOUD_SYNC_URL`.

### 3.4 Create a **database auth token** (this is `LUMEN_CLOUD_SYNC_AUTH_TOKEN`)

This is the straightforward path Turso documents for app access: [Platform tokens](https://docs.turso.tech/sdk/authorization/tokens).

Example (adjust name and flags to your policy):

```bash
turso db tokens create lumen-sync-dev --expiration 90d
```

Copy the token string into `LUMEN_CLOUD_SYNC_AUTH_TOKEN`. Treat it like a password.

### 3.5 Apply Lumen’s SQL schema on the empty Turso DB

From the repository root (see also `.env.example` in the repo):

```bash
turso db shell lumen-sync-dev < docs/sql/turso-baseline-schema.sql
```

(or paste the file in the Turso dashboard SQL editor and run).

**Transcript on Turso (brief 0015 phase 4):** The baseline file includes a
`transcript_document` table (`meeting_id` primary key, gzip `content` BLOB,
`user_id`, `updated_at`, etc.). The desktop push worker upserts that table;
pull applies remote documents and rebuilds local relational transcript tables.

**Upgrading an existing Turso database** that was created from an older
baseline **before** `transcript_document` existed: from the repo root, run:

```bash
turso db shell YOUR_DB_NAME < docs/sql/turso-migration-0015-transcript-document.sql
```

The script is idempotent (`CREATE TABLE IF NOT EXISTS`).

**Wipe remote data and recreate tables** (same database URL; local SQLite unchanged):

```bash
turso db shell YOUR_DB_NAME < docs/sql/turso-flush-replicated-tables.sql
turso db shell YOUR_DB_NAME < docs/sql/turso-baseline-schema.sql
```

After sign-in, the desktop app **pushes** rows still marked `pending_push` / `in_flight` in local `sync_state` to Turso, repopulating the cloud from this machine. Rows already marked `clean` are not re-sent until they change locally again.

---

## 4. Part C — Wire `.env` for Lumen

Copy `.env.example` to `.env` at the repo root and/or `apps/desktop/.env` (see comments in `.env.example` for load order).

**Minimal remote ping + push/pull with Turso token only (no Supabase sign-in):**

```bash
LUMEN_CLOUD_SYNC_URL=libsql://....turso.io
LUMEN_CLOUD_SYNC_AUTH_TOKEN=eyJ...   # from `turso db tokens create`
# Optional: scope pulls if your remote rows use a specific user_id column value
# LUMEN_CLOUD_SYNC_USER_ID=00000000-0000-0000-0000-000000000000
```

**Add Supabase sign-in (Account page in Lumen: email/password and/or Google; Apple optional in Supabase for later):**

```bash
LUMEN_SUPABASE_URL=https://YOUR_PROJECT_REF.supabase.co
LUMEN_SUPABASE_ANON_KEY=eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9...   # anon / publishable, NOT service_role
```

Restart the desktop app after changing env vars (Rust reads them at process start).

---

## 5. Part D — Sign in inside Lumen

**Operator checklist (Supabase + Google + Apple):** see `docs/utils/04-CLOUD_AUTH_SUPABASE_GOOGLE_APPLE.md` for a dedicated step-by-step.

Lumen talks to your project’s GoTrue API using `LUMEN_SUPABASE_URL` + `LUMEN_SUPABASE_ANON_KEY`. End users never paste Turso or Supabase secrets; operators set env (§4). After sign-in, the refresh token is stored on disk and the access JWT is kept in memory (see §7 cheat sheet).

### 5.1 In Lumen (all methods)

1. Set `LUMEN_SUPABASE_*` in the environment and **restart** the desktop app.
2. Open **Account** in the sidebar (or **Settings** → **General** → **Cloud sync account** for status only).
3. Choose **Continue with Google** or **email + password** (below for Supabase dashboard setup). Apple sign-in is not shown in the desktop UI yet.

**OAuth flow (Google):** Lumen opens the system browser to Supabase’s authorize URL, you sign in with the provider, then the browser is redirected to a **local loopback** URL that Lumen listens on. When you see “You can close this tab and return to Lumen”, switch back to the app; sign-in should complete within about two minutes.

### 5.2 Supabase — allow the desktop OAuth redirect (required for Google OAuth in Lumen; same URL when Apple is added to the UI later)

The desktop app uses **PKCE** and a **fixed** callback URL (no per-machine registration in Supabase):

```text
http://127.0.0.1:57483/oauth/callback
```

**Steps in the Supabase dashboard:**

1. Open [https://supabase.com/dashboard](https://supabase.com/dashboard) → your project.
2. Go to **Authentication** → **URL Configuration** (wording may be **Authentication** → **Providers** → **URL Configuration** depending on UI version).
3. Under **Redirect URLs** (or **Additional redirect URLs**), click **Add URL**.
4. Paste **exactly** (scheme `http`, host `127.0.0.1`, port `57483`, path `/oauth/callback`):

   `http://127.0.0.1:57483/oauth/callback`

5. Save. If sign-in fails with “redirect_uri_mismatch” or similar, double-check for typos, `https` instead of `http`, `localhost` instead of `127.0.0.1`, or a different port.

**Site URL:** For desktop-only flows you can leave **Site URL** as your project default, or set it to any HTTPS URL you use for testing; Lumen passes `redirect_to` on the authorize request explicitly. If Supabase rejects the flow, ensure **Redirect URLs** includes the URL above.

### 5.3 Supabase — Google sign-in

Official guide: [Login with Google](https://supabase.com/docs/guides/auth/social-login/auth-google).

**Summary:**

1. In [Google Cloud Console](https://console.cloud.google.com/), create or select a project.
2. **APIs & Services** → **Credentials** → **Create credentials** → **OAuth client ID**.
3. Application type: **Web application** (Supabase exchanges the code server-side; the redirect used in the Google console is Supabase’s callback, not Lumen’s loopback).
4. In Supabase: **Authentication** → **Providers** → **Google** → enable and paste **Client ID** and **Client Secret** from Google Cloud.
5. In Google Cloud, add **Authorized redirect URIs** exactly as Supabase shows on that provider page (usually `https://<project-ref>.supabase.co/auth/v1/callback`).
6. Complete **§5.2** in this project, then in Lumen use **Continue with Google**.

### 5.4 Supabase — Apple sign-in (optional; desktop UI does not expose Apple yet)

Official guide: [Login with Apple](https://supabase.com/docs/guides/auth/social-login/auth-apple).

**Summary:**

1. In [Apple Developer](https://developer.apple.com/account/), create an **App ID**, **Services ID** (used as client identifier), **Sign in with Apple** capability, and a **Key** with Sign in with Apple enabled (or use the flow Supabase documents for your account type).
2. In Supabase: **Authentication** → **Providers** → **Apple** → enable and fill **Services ID**, **Secret Key** (`.p8`), **Key ID**, and **Team ID** per Supabase’s form labels.
3. Apple’s **Return URLs** for the Services ID must include Supabase’s callback URL (again, Supabase’s `…/auth/v1/callback`, not Lumen’s loopback).
4. Complete **§5.2** in this project. When the Lumen desktop app adds an Apple button, users will complete sign-in the same way as Google; until then this section is for operators preparing Supabase only.

### 5.5 Email and password

1. Supabase: **Authentication** → **Providers** → **Email** — ensure sign-in (and sign-up if you want self-serve) is enabled.
2. Create a test user under **Authentication** → **Users** if you are not using public sign-up.
3. In Lumen **Account**, use the **email** fields and **Sign in**.

### 5.6 Troubleshooting OAuth

| Symptom | What to check |
|---------|----------------|
| Browser shows Supabase or Google error about **redirect** | **§5.2** URL must match exactly. Google Cloud must list Supabase’s **auth/v1/callback**; Lumen’s `127.0.0.1:57483` goes only in Supabase **Redirect URLs**. |
| “Could not listen on port 57483” | Another process (or another Lumen sign-in) is using the port; close other attempts or the other app. |
| Sign-in **times out** | Complete the browser flow within ~2 minutes; ensure no corporate proxy strips localhost. |
| Provider button works but **Turso ping** still fails | Often unrelated to OAuth: set `LUMEN_CLOUD_SYNC_AUTH_TOKEN` (§3.4) or configure JWKS / bearer for Supabase JWT (§6). |

To go back to **Turso-only** bearer tokens, use **Sign out** on the Account page or in Settings (or revoke sessions in Supabase); otherwise the app will keep sending the Supabase JWT to Turso when signed in.

---

## 6. Part E — Configure Turso to accept **Supabase** JWTs (JWKS)

**Why:** When signed in, Lumen passes the Supabase **access token** as `authToken` to libSQL. Turso must validate the JWT signature against a **JWKS URL** you register, or validation fails.

**Turso’s docs:** [External JWKS](https://docs.turso.tech/sdk/authorization/jwks). They also state that **during Turso’s beta, only Clerk and Auth0 are listed** as OIDC providers. **Supabase is not named.** Treat Supabase + Turso as **integration you verify on a staging database**.

### 6.0 Why `turso org jwks save` fails with Supabase’s documented JWKS URL

If you run:

```bash
turso org jwks save supabase-auth https://<your-ref>.supabase.co/auth/v1/.well-known/jwks.json
```

Turso may respond with:

```text
failed to save org jwks: jwks url must have path /.well-known/jwks.json: https://…
```

**This is not fixed by “replacing YOUR_PROJECT_REF with your real project id”.** Turso’s validator requires the URL path to be **exactly** `/.well-known/jwks.json` on the host you register (JWKS at the **web root** of that hostname).

Supabase, per [their JWT documentation](https://supabase.com/docs/guides/auth/jwts), publishes JWKS only at:

```text
https://<project-ref>.supabase.co/auth/v1/.well-known/jwks.json
```

That path includes the **`/auth/v1/`** prefix, so it **does not** satisfy Turso’s `/.well-known/jwks.json` rule. Supabase does not offer the same key set at `https://<ref>.supabase.co/.well-known/jwks.json` as a supported alternative.

**Implication:** you cannot register Supabase’s first-party URL directly with `turso org jwks save` until Turso relaxes this rule or Supabase adds a root JWKS alias. Use **§6.1** (skip JWKS) or **§6.2** (JWKS shim).

### 6.1 Option A — No custom JWKS: Turso platform token (simplest)

Set `LUMEN_CLOUD_SYNC_AUTH_TOKEN` from `turso db tokens create` (§3.4). Lumen uses it as the **libSQL bearer before** any Supabase JWT, so you **can stay signed in** to Supabase for account identity and sync cursors without configuring JWKS on Turso.

### 6.2 Option B — JWKS shim on **your** hostname (required for `turso org jwks save` today)

Host **any HTTPS origin you control** where this exact path works:

```text
GET https://your-shim-host.example/.well-known/jwks.json
→ 200 application/json
→ same JSON body as Supabase’s JWKS
```

Then register **that** URL with Turso (path is now correct):

```bash
turso org jwks save supabase-via-shim https://your-shim-host.example/.well-known/jwks.json
```

**Minimal Cloudflare Worker example** (replace `YOUR_PROJECT_REF`; deploy with `wrangler` or the Cloudflare dashboard). JWKS is not secret — this only proxies public keys — but use a **dedicated hostname** and do not log tokens.

```javascript
export default {
  async fetch(request) {
    const url = new URL(request.url);
    if (url.pathname !== '/.well-known/jwks.json') {
      return new Response('Not found', { status: 404 });
    }
    const upstream = await fetch(
      'https://YOUR_PROJECT_REF.supabase.co/auth/v1/.well-known/jwks.json'
    );
    return new Response(upstream.body, {
      status: upstream.status,
      headers: {
        'Content-Type': 'application/json',
        // Short TTL; Supabase also caches JWKS — avoid serving stale keys too long after rotation
        'Cache-Control': 'public, max-age=300',
      },
    });
  },
};
```

After deploy you might register e.g. `https://lumen-jwks.<your-subdomain>.workers.dev/.well-known/jwks.json`.

Equivalent options: a tiny Vercel/Netlify serverless route, nginx `proxy_pass`, or any static mirror you update when keys rotate (less convenient).

### 6.3 Verify Supabase JWKS JSON (before/after shim)

Canonical Supabase URL (browser or `curl`):

```text
https://YOUR_PROJECT_REF.supabase.co/auth/v1/.well-known/jwks.json
```

You should see `"keys": [ … ]`. If `"keys"` is empty, fix signing keys in Supabase (§2.7) before debugging Turso.

### 6.4 JWT template / claims (fine-grained access)

Turso can require **fine-grained permissions** embedded in the JWT. Generate a template:

```bash
turso org jwks template --database lumen-sync-dev --scope full-access
```

For **Clerk/Auth0**, Turso documents where to paste the template. For **Supabase**, you typically need a **[Custom Access Token Hook](https://supabase.com/docs/guides/auth/auth-hooks/custom-access-token-hook)** (or equivalent) to add Turso’s required claims — provider-specific and may depend on plan. If Turso still rejects tokens after JWKS works, capture the exact error and compare JWT payload to the template.

### 6.5 Issuer (`iss`) and audience

Supabase access tokens typically use `iss` like `https://YOUR_PROJECT_REF.supabase.co/auth/v1` ([JWT fields](https://supabase.com/docs/guides/auth/jwt-fields)). If Turso validates `iss`/`aud` strictly against the shim hostname, you may need Turso support/docs for how external JWKS interacts with issuer checks. Debug with a failed `SELECT 1` over libSQL and logs.

### 6.6 Practical verification

1. Complete §6.2 (or confirm you are on Option A in §6.1).
2. Sign in via Lumen (§5).
3. Ensure `LUMEN_CLOUD_SYNC_URL` points at the database whose permissions/JWKS you configured.
4. Wait for the background tick (~2 minutes) or watch logs: a successful Turso ping means the bearer was accepted.
5. Help → **Diagnostics** → Remote line should move past “auth missing” / failures.

---

## 7. Part F — Where each “token” appears (cheat sheet)

| What | Where to get it | Where it lives in Lumen |
|------|-----------------|-------------------------|
| Turso DB URL | `turso db show <db> --url` | `LUMEN_CLOUD_SYNC_URL` |
| Turso DB token | `turso db tokens create <db> ...` | `LUMEN_CLOUD_SYNC_AUTH_TOKEN` |
| Supabase project URL | Dashboard → Settings → API | `LUMEN_SUPABASE_URL` |
| Supabase anon key | Same page | `LUMEN_SUPABASE_ANON_KEY` |
| Supabase access JWT | Created at sign-in (short-lived) | Memory + refreshed via refresh token **on disk** (see below) |
| Supabase refresh token | Returned by GoTrue at sign-in | App data directory: `supabase_refresh_token.json` (JSON payload) |
| Sync user id override | You choose a string | `LUMEN_CLOUD_SYNC_USER_ID` (optional; ignored when session `user.id` is present) |

---

## 8. Troubleshooting

| Symptom | Things to check |
|---------|------------------|
| `jwks url must have path /.well-known/jwks.json` when saving Supabase URL | Expected: Supabase path is `/auth/v1/.well-known/...`. Use §6.2 shim or §6.1 platform token only. |
| “Set `LUMEN_SUPABASE_URL` and `LUMEN_SUPABASE_ANON_KEY`” in Settings | Env not loaded; restart app; confirm vars are non-empty after trim. |
| Sign-in fails with HTTP 400 from `…/auth/v1/token` | Wrong email/password; email confirmation required in Supabase; wrong project URL/anon key. |
| Turso ping fails **after** sign-in when **`LUMEN_CLOUD_SYNC_AUTH_TOKEN` is unset** | Lumen is using the Supabase JWT as bearer; Turso must trust it (**§6**) **or** set `LUMEN_CLOUD_SYNC_AUTH_TOKEN` so the platform token wins. |
| JWKS URL returns empty `keys` | Supabase still on symmetric legacy JWT config; migrate to asymmetric signing keys. |
| Turso dashboard shows **`device` only**, no `meeting` / `transcript_document` rows | Usually means local `sync_state` never had `pending_push` rows for those tables (library predates cloud enqueue). **Restart the desktop app once** after upgrading to a build with **DB migration v20** (backfills `sync_state`). Ensure Turso has the **`transcript_document` table** (baseline §3.5 or `docs/sql/turso-migration-0015-transcript-document.sql` on older remotes). Then trigger sync. Check Help → **Diagnostics** / logs for `cloud sync push meeting` or `cloud sync push transcript_document` warnings if rows still do not appear. |
| Cloud sync UI looks stuck on **Pending** | Open Settings → Cloud sync → **Show technical details**. If "Outstanding changes" stays the same after several seconds, look at "Last ping": **failed** → no network or Turso bearer is rejected (re-check §6); **ok** → check the app log for `cloud sync push <table>` warnings (per-row remote error). The worker retries with each local write, so a single failed push is normal and clears itself. |

## 9. Security reminders (non-negotiable)

- Never commit `.env`, tokens, or service_role keys.
- Never paste production tokens into GitHub issues or chat logs.
- Rotate Turso tokens and Supabase keys if exposed.
- The anon key is **public by design** but still gate it to your app builds; do not bundle service_role.

---

## 10. Related repo files

- `.env.example` — variable names and short comments
- `apps/desktop/src-tauri/src/sync/notifier.rs` — local-change pulse the worker listens on
- `apps/desktop/src-tauri/src/sync/push_tick.rs` — event-driven worker, idle ticker, shutdown flush
- `apps/desktop/src-tauri/src/sync/pull_tick.rs` — Turso → local pull with per-table cursors
- `apps/desktop/src-tauri/src/sync/supabase_auth.rs` — GoTrue + on-disk refresh persistence
- `apps/desktop/src-tauri/src/sync/turso.rs` — bearer selection order
- `apps/desktop/src-tauri/src/ipc/cloud_sync.rs` — `trigger_cloud_sync_now`, `get_sync_status_summary`
- `apps/desktop/src/hooks/useSyncStatus.ts` — UI state mapping (5 user-facing states)
- `docs/sql/turso-flush-replicated-tables.sql` — `DROP TABLE` all replicated Turso tables before re-applying the baseline
- `docs/sql/turso-baseline-schema.sql` — empty Turso DB DDL (includes `transcript_document`; brief 0015 phase 4)
- `docs/sql/turso-migration-0015-transcript-document.sql` — add `transcript_document` to older Turso databases
- `briefs/0014-cloud-sync-and-profiles.md` — product architecture (see §D.5 for cadence)
- `briefs/0015-cloud-sync-document-model.md` — transcript document sync and local rebuild model

When changing auth behavior, update **this guide** in the same PR so operators and agents stay aligned.
