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

## Numbers to finalize from beta telemetry

- Real recap token P50/P95 (validate the 8-credit assumption).
- Average meeting length distribution (validate included-hours tiers).
- Trial → paid conversion (tune trial minutes).
- Overage price elasticity.
