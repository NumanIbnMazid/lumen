# LUM-0127 — Fail closed for unpriced managed LLM models

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-26
**Updated:** 2026-08-19
**Issue:** #168
**Related:** LUM-0115, LUM-0125

## Problem

Managed configuration accepts an arbitrary recap model even when no matching
rate card exists. The API then records the minimum `$0.001` estimated charge
instead of the actual provider cost. A native GPT-4.1 recap used 5,333 input
and 1,099 output tokens: the recorded estimate was `$0.001`, while the
provider's published rates imply approximately `$0.019458`. This is a billing,
margin, quota, and operator-trust failure.

## Goals

- Prevent production managed traffic from using models without an active rate
  card.
- Keep model configuration, routing preview, metering, and billing aligned.
- Make unsupported configuration actionable to an operator before users are
  charged incorrectly.

## Non-goals

- Choosing a new default recap model.
- Changing provider pricing or customer plan economics.

## User stories

- As an operator, I want invalid model/rate-card combinations rejected before
  rollout, so that managed usage cannot silently lose money.
- As a customer, I want usage and quota accounting to reflect the model that
  actually served my recap.

## Scope

### In scope

- Validate configured managed LLM models against active rate cards.
- Fail closed at configuration time and retain a defensive request-time guard.
- Surface the missing provider/model/SKU in admin validation and routing preview.
- Test configuration, request, metering, and grandfathered-config behavior.

### Out of scope

- BYO-key pricing.
- Automatic rate-card creation from vendor web pages.

## Implementation plan

- `apps/api/src/routes/admin*` — reject an unpriced managed LLM model.
- `apps/api/src/providers/llm.ts` — defensive fail-closed guard before inference.
- `packages/billing-core` and rate-card storage — expose an exact model-price
  lookup shared by validation and metering.
- `apps/dashboard` — show an actionable configuration error.

## Data model / migrations

None expected; seed/update rate-card data as a deployment operation.

## Acceptance criteria

- [x] Admin configuration cannot activate a managed model without an active rate card.
- [x] A stale or drifted configuration cannot send an unpriced production request.
- [x] Routing preview reports the exact missing provider/model/SKU.
- [x] Metered cost for every accepted managed model uses its active rate card.
- [x] Existing configurations have an explicit migration or grandfathering policy.

## Verification

- [x] API unit and integration tests cover configured, missing, partial, routed,
  and stale-effective-config rate-card cases.
- [x] Dashboard validation is exercised in a live admin flow.
- [x] A priced native recap records the expected token-derived estimate.

## Risks / edge cases

- Rejecting a previously accepted model can interrupt recaps; deploy the rate
  card or migrate the configuration before enabling the request-time guard.
- Vendor aliases and dated model names must resolve explicitly, never by fuzzy
  matching.

## Notes / updates

- 2026-07-26 — Native GPT-4.1 comparison recorded `$0.001` for 5,333 input /
  1,099 output tokens. Published `$2/M` input and `$8/M` output rates imply
  `$0.019458`, exposing a roughly 19.5× underestimate.
- 2026-07-26 — Implementation started with two ordered guards: reject a newly
  selected global model unless both input and output rate units exist for the
  routed vendor, and defensively block inference before any provider call if
  an effective plan/global/user model is unpriced. Existing priced defaults
  remain unaffected; an operator must add cards before migrating an old custom
  model.
- 2026-07-26 — Implementation complete for every managed configuration entry
  point: global config, plan revision create/update, per-user override, bulk
  override, and rollout creation all return an exact `409
  llm_rate_card_missing` before mutation. The proxy repeats the check against
  the effective routed vendor immediately before inference, records a blocked
  API call, returns a stable 503, does not call the provider, and does not
  write usage.
- 2026-07-26 — Migration policy is intentionally fail closed, not
  grandfathered: add and verify both `mtok_in` and `mtok_out` cards for the
  routed vendor/model before activating or retaining a custom model. A stale
  stored model remains visible but cannot serve traffic until pricing is
  complete.
- 2026-07-26 — Live Postgres-backed dashboard acceptance selected unpriced
  `gpt-4.1`, displayed the incomplete-pricing warning, and received the
  actionable API rejection. The persisted defaults remained `gpt-5-nano` for
  recap and `gemini-2.5-flash-lite` for chat. API route suite: 113/113;
  dashboard pricing/error tests: 5/5; API/dashboard typechecks and Biome pass.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `1b01946` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
