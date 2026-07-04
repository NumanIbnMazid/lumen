# Phase 3 — Operational runbooks

Operational procedures for the cloud platform. Keep these current; link incidents
back here.

## 1. Vendor price change detected

1. Drift alert appears (dashboard → Vendor price-drift checker, or the scheduled
   reconciliation job raises a `pricing_alert`).
2. Open the alert; review `previous → observed` and the per-plan margin impact
   (`revisionMarginImpact`).
3. If acceptable, dismiss. If not:
   - Create a **new** `pricing_plan_revision` (bump `version`) with adjusted
     price/included minutes.
   - Update the relevant `provider_rate_card` (`source: 'invoice'`, set
     `verified_at`).
   - Mark the alert `approved`.
4. **Existing subscribers are untouched** — they stay pinned to their revision.
   New checkouts and renewals pick up the new default revision.

## 2. Rotate the entitlement signing key

1. Generate a new Ed25519 keypair; store private PEM in the secret store with a
   new `LUMEN_SIGNING_KEY_ID`.
2. Ship the new **public** key to the desktop (verifier accepts both old+new
   `keyId` during overlap).
3. Switch the API to sign with the new key.
4. After all cached snapshots expire (≥ `snapshotTtlMs`), retire the old key.

## 3. Rotate a vendor key

1. Provision a new key in the vendor console.
2. Update `LUMEN_SPEECHMATICS_API_KEY` / `LUMEN_ASSEMBLYAI_API_KEY`.
3. Roll the API. Live token mints + proxies pick up the new key immediately;
   already-minted session tokens expire within 60s.
4. Revoke the old vendor key.

## 4. Paddle webhook failures (billing drift)

1. Symptom: subscription status in `subscription` lags Paddle.
2. Check API logs for `bad_signature` (rotated secret?) or `bad_json`.
3. If secret rotated: update `LUMEN_PADDLE_WEBHOOK_SECRET`, roll API.
4. Replay missed events from the Paddle dashboard; idempotency
   (`webhook_event`) makes replay safe.

## 5. Suspected AI-cost abuse

1. Alert: a user's `ai_credits_used` spikes or anomaly job flags them.
2. Inspect `usage_event` for that user (kind = `chat.complete` / `recap.complete`).
3. Mitigations: the per-plan credit cap already blocks once exhausted; if abuse
   pre-exhaustion, tighten plan credit grant in a new revision and/or suspend
   (`app_user.status = 'suspended'`).

## 6. User data export / deletion (GDPR)

- Export: dump the user's rows across `app_user`, `subscription`, `usage_event`,
  `device`, `app_config_override` (+ meeting data from Turso).
- Delete: `delete from public.app_user where id = $1` cascades control-plane
  rows; trigger Turso purge + vendor data deletion requests.

## 7. API incident (elevated 5xx)

1. Check `/healthz`, dependency status (Supabase, Paddle, vendors).
2. If a vendor is down: live mint/proxy 5xx — surface a clear desktop message;
   local recording continues (offline grace).
3. Roll back the last API deploy if correlated.
