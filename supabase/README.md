# Lumen control-plane database (Supabase / Postgres)

Authoritative store for accounts, billing, entitlements, managed config, usage
metering, and provider rate cards. Meeting/transcript data continues to sync via
Turso until a later consolidation phase.

## Layout

- `migrations/0001_control_plane.sql` — schema + Row Level Security.
- `migrations/0003_plan_revision_paddle_price.sql` — Paddle price id per revision.
- `seed.sql` — launch plan ladder + provider rate cards (mirrors
  `packages/billing-core/src/catalog.ts`).

## Apply (Supabase CLI)

```bash
supabase db reset                 # local: applies migrations + seed
# or against a project:
supabase db push                  # apply migrations
psql "$DATABASE_URL" -f supabase/seed.sql
```

## Access model (read this before touching RLS)

- `apps/api` connects with the **service role** key and is the only writer. It
  authenticates the end user (Supabase JWT) and scopes every query by `user_id`.
- RLS is defense-in-depth for any direct anon/auth client access: a user can
  read only their own rows; the public plan catalogue is world-readable; rate
  cards, pricing alerts, and the audit log are admin/service only.
- There are intentionally **no** anon/auth INSERT/UPDATE/DELETE policies — all
  writes go through `apps/api`.
- **Vendor API keys are never stored here.** They live in the API's secret
  store / environment (`LUMEN_SPEECHMATICS_API_KEY`, `LUMEN_ASSEMBLYAI_API_KEY`).

## Signing keys

`apps/api` signs entitlement/config snapshots with an Ed25519 key
(`LUMEN_SIGNING_PRIVATE_KEY`, PEM). Ship the matching public key to the desktop
so it can verify cached snapshots offline. Rotate via `LUMEN_SIGNING_KEY_ID`.

**Operator setup (Supabase, admin, MFA, Paddle, release):**  
`docs/guides/09-CLOUD_MONETIZATION_SETUP.md`
