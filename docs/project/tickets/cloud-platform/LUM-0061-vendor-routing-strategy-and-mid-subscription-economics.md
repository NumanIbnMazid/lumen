# LUM-0061 — Vendor routing strategy (per-language + mid-session) + mid-subscription cost economics

**Status:** Todo
**Track:** cloud-platform
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-08
**Related:** LUM-0043 (vendor abstraction/routing — this extends it), LUM-0056 (bakeoff feeds routing defaults), `packages/ai-providers/src/routing.ts`, `packages/billing-core/src/{drift,margin,grandfather,vendor-change,utilization-margin,plan-studio}.ts`, `packages/shared-contracts/src/{vendor-routing,subscription}.ts`

## Problem

Owner requirements (2026-07-08): vendors must be dashboard-configurable, and a vendor change must correctly reflect cost + profit-margin impact — including the case where a user is **already on a monthly/yearly subscription at a locked price**. Plus routing strategy edge cases: a single default vendor per capability vs per-language routing (Bengali→X, English→best), and the risk that a language-pinned session loses quality when the speaker switches language mid-meeting. A senior-architect + SaaS-economics review produced the design below; the core gap is that per-vendor COGS does not exist yet (drift.ts hardcodes Speechmatics), so margin previews return zero for a new vendor.

## Goals

- Dashboard-configurable routing: default vendor per capability AND per-language selectors, with deterministic resolution.
- Correct, vendor-aware COGS + margin previews on any vendor/policy change.
- Handle the mid-session language-switch edge case without UX breakage.
- Model the mid-subscription cost change honestly: locked-price (grandfathered) cohort vs repriceable new cohort, with guardrails.

## Non-goals

- Mid-session live vendor swapping (explicitly rejected — see routing decision).
- Changing existing subscribers' prices mid-term (grandfathering is a hard constraint).

## Scope

### In scope

**Routing (`ai-providers/routing.ts`, `shared-contracts/vendor-routing.ts`):**
- Add `SELECTOR_KIND_PRECEDENCE = ['language','region','planSlug','experiment']`; sort `route.selectors` by kind in `resolveVendorChain` so "Bengali→X wins over plan→Y" is a guarantee, not array-order convention. Backward-compatible for single-kind policies.
- **`stt.live` is pinned at session open**: `resolveVendorChain` is called ONCE at session start with the declared/detected-at-join language; the resolved vendor is frozen for the whole session. No re-resolution on mid-session `language.detect` events. Live language selectors only bias the *opening* pick among code-switch-capable vendors.
- **Per-language routing applies to `stt.batch` only** (post-meeting, no live WS to swap) — this is where Bengali→X / English→Y earns margin without UX risk.
- Migrate `defaultRoutingPolicy` live primary from Speechmatics → the bakeoff winner (Soniox expected) once rate cards are seeded; fallback = Gladia.

**Vendor-aware COGS (the core gap — `billing-core/drift.ts`, `cogs.ts`):**
- Widen `RateLookup` from `(provider:'speechmatics'|'assemblyai', sku)` to `(vendorId: VendorId, sku)`.
- Add `resolveCogsRates(policy, revision, ctx) → RateLookup` that resolves the routed vendor per capability via `resolveVendorChain` and returns that vendor's card rate, so `estimateRevisionCogsUsd` costs the *actual* routed vendor.
- Per-language COGS is a **blend**: `cogs = Σ langShare(lang) × sttCost(vendorFor(lang))`; add a per-plan `languageMix` assumption (seed from observed usage; default single dominant language).

**Mid-subscription economics (`billing-core/mid-subscription.ts` new, `shared-contracts`):**
- `previewMidSubscriptionImpact(...)` returns a two-cohort model:
  - **Grandfathered cohort** (active subs on revision R, `resolveSubscriptionRevision`): locked price, `cogsBefore/After` at P50/P95, `marginDeltaFraction` (`revisionMarginImpact`), `healthAfter` (good/thin/loss), **`lockedExposureUsd`** = Σ `(cogsAfter−cogsBefore)` prorated to each sub's remaining days to `currentPeriodEnd`, `runoffDate` = max `currentPeriodEnd`, split by monthly/annual.
  - **New cohort** (post-change signups, `selectDefaultRevision`): `repriceable:true`, `suggestedMinPriceUsd` (`suggestMinPriceForMargin`), proposed R+1.
- **Annual shown separately + prominently** — same margin % is up to ~12× the absolute committed loss vs monthly.

**Side-effect pipeline (mostly exists):** diff (`diffRoutingPolicies`) → rate-card resolution (`buildRateCardComparisons`+`detectDrift`) → `previewVendorChangeSideEffects` (now non-zero) → P50/P95 bands (`utilizationMarginBandsForRevision`) → price-floor (`suggestMinPriceForMargin`) → entitlement/quota remap (block if a paid feature would silently regress, e.g. diarization→Gladia) → audit (bump `version`) → canary (`ConfigRolloutJob`).

### Out of scope

- Mid-session live vendor swap (rejected).
- Repricing existing subs before renewal.

## Data model / migrations

Additive contracts: `MidSubscriptionImpactPreview` (cohort split, `lockedExposureUsd`, `runoffDate`, `healthAfter`, `blocked`, `suggestedMinPriceUsd`) in shared-contracts; per-plan `languageMix`. `RateLookup` signature widened. No destructive migration; document rollback.

## Acceptance criteria

- [ ] A dashboard vendor change produces a **non-zero** margin delta at P50/P95 for the target vendor (the current hardcoded-Speechmatics zero is gone).
- [ ] Per-language selector routes `stt.batch` by language with a deterministic precedence; `stt.live` resolves once at session open and is pinned (verified by a test that a mid-session language event does not re-resolve).
- [ ] The console shows the two-cohort mid-subscription preview: grandfathered (locked price, `lockedExposureUsd`, `runoffDate`, monthly vs annual) vs new (repriceable, suggested price).
- [ ] Guardrail: a vendor change that makes the grandfathered cohort's P50 gross profit negative, OR pushes annual `lockedExposureUsd` over budget, is **BLOCKED** (explicit override required); a thin-but-positive change WARNs and requires a companion R+1 reprice for new signups.

## Verification

- [ ] `pnpm --filter @lumen/billing-core test` (vendor-aware COGS, mid-subscription two-cohort, guardrail predicate).
- [ ] `pnpm --filter @lumen/ai-providers test` (selector precedence, live-pin invariant).
- [ ] Manual: change a vendor in the dashboard, see cohort-split margin impact + guardrail behavior.

## Risks / edge cases

- Per-language COGS blend wrong for mixed-language tenants if `languageMix` is a scalar — must be a distribution.
- Annual cohort exposure dwarfs monthly for the same margin % — guardrails must read absolute `lockedExposureUsd`, not just the fraction.
- Routing diarization to a weak-diarization vendor (Gladia) silently regresses a paid feature — entitlement remap must block.

## Notes / updates

- 2026-07-08 — Created from owner requirements + senior-architect/SaaS-economics design. Extends LUM-0043. Mid-session decision: pin one code-switch generalist per live session; per-language routing on batch only.
