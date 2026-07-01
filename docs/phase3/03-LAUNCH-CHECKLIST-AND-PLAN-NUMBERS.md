# Phase 3 — Launch checklist & plan numbers

## Plan ladder (launch defaults)

Source of truth: `packages/billing-core/src/catalog.ts` (`DEFAULT_PLAN_REVISIONS`)
and `supabase/seed.sql`. Validate the COGS lines against beta P95 telemetry
before locking.

| Plan | Price/mo | Included | AI credits | Live accuracy | Overage | Concurrency |
| --- | --- | --- | --- | --- | --- | --- |
| Free trial | $0 | 60 min | 200 | standard (locked) | — | 1 |
| Starter | $12 | 8 hr | 1,500 | standard (locked) | $0.90/hr | 1 |
| Pro | $29 | 20 hr | 6,000 | enhanced (selectable) | $0.90/hr | 2 |
| Team | $79 | 40 hr | 12,000 | enhanced (selectable) | $0.90/hr | 5 |

Economics are computed live in the dashboard (full-utilization margin,
break-even hours) via `@lumen/pricing-presentation`. Key levers:

- **STT COGS**: real-time enhanced $0.56/hr, standard $0.24/hr (Speechmatics,
  per-second). The double-transcription fix (no auto batch) keeps per-hour STT
  at the live rate, not live+batch.
- **AI credits**: 1 credit = $0.001 of LLM spend. A recap ≈ 8 credits; a chat ≈
  2 credits. Plan credit grants are a hard monthly LLM budget.
- **Payment fee**: Paddle MoR ≈ 5% + $0.50 (`PADDLE_FEE`; refine from statements).

## Trial sizing

60 minutes standard ≈ $0.24 STT + ≤200 credits ($0.20) ≈ **$0.44 worst-case
CAC** per trial, before abuse controls. One trial per identity **and** device.

## Launch checklist

- [ ] Supabase project created; `migrations/0001` + `seed.sql` applied.
- [ ] Secrets set: vendor keys, signing key (+ key id), Paddle webhook secret,
      Supabase JWKS URL/issuer.
- [ ] Public key shipped to desktop for snapshot verification.
- [ ] Paddle products/prices created and mapped to `plan_revision_id` via
      checkout `custom_data` (`user_id`, `plan_revision_id`).
- [ ] Webhook endpoint registered; signature verified end-to-end.
- [ ] Admin accounts provisioned with `app_metadata.role = 'admin'` + MFA.
- [ ] Legal pages published (`docs/legal/*`) and linked from landing footer.
- [ ] Pen-test of token mint + proxy; load test `/usage/ingest` + `/session/token`.
- [ ] Monitoring/alerting on 5xx, vendor errors, credit/minute anomalies, drift.
- [ ] Runbooks (`02-RUNBOOKS.md`) reviewed by on-call.
- [ ] Desktop integration (Phase 6) shipped: keys removed, sign-in, quota UI,
      offline grace, double-transcription fix.
- [ ] Launch smoke evidence captured from the target environment with
      `pnpm smoke:launch`; attach `reports/launch-smoke/latest.json` to the
      release ticket or PR.

## Executable launch smoke

The repeatable smoke script lives at `tests/e2e/scripts/launch-smoke.mjs` and is
exposed from the repo root:

```bash
pnpm smoke:launch
```

Local dry-run:

1. Start the cloud stack in one terminal:

   ```bash
   pnpm dev:cloud
   ```

2. Run the smoke in another terminal:

   ```bash
   pnpm smoke:launch
   ```

The dry-run validates health, public plan data, checkout configuration shape,
dashboard/landing shells, admin APIs, signed entitlement/config snapshots, live
STT and batch gates, recap/chat fail-closed behavior, and writes pass/fail
evidence to `reports/launch-smoke/`.

Staging or launch-gate run:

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

Use a sandbox/staging Paddle tenant, an entitled paid-user token, and a
disposable trial user when `LUMEN_SMOKE_MUTATING=1`; that mode posts usage
events and may claim a trial.

### Smoke pass/fail evidence

Each run writes:

- `reports/launch-smoke/launch-smoke-<timestamp>.json`
- `reports/launch-smoke/latest.json`

The JSON report records target URLs, strictness flags, pass/warn/skip/fail
counts, per-check duration, and sanitized response details. Do not paste bearer
tokens into tickets or reports.

### Rollback if smoke fails

1. Stop the rollout or remove the new build from the release channel.
2. Revert API/dashboard/landing traffic to the previous known-good deployment.
3. Disable Paddle checkout links or point the default checkout URL back to the
   prior landing build if checkout/config checks fail.
4. Keep existing desktop entitlement public keys available until clients have
   refreshed to a known-good signed snapshot.
5. If usage ingest or trial smoke created bad staging data, remove only the
   smoke event/user rows by `meetingId = 'smoke-meeting'` or the disposable user
   id; never truncate production ledgers.
6. Re-run `pnpm smoke:launch` against the rollback target and attach the new
   report before resuming launch.

## Numbers to finalize from beta telemetry

- Real recap token P50/P95 (validate the 8-credit assumption).
- Average meeting length distribution (validate included-hours tiers).
- Trial → paid conversion (tune trial minutes).
- Overage price elasticity.
