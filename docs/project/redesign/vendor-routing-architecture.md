# Vendor routing architecture — dashboard-configurable, multi-vendor, hot-swappable

**Created:** 2026-07-05  
**Owner ticket:** `LUM-0043`  
**Related:** `LUM-0032` (vendor benchmark), `LUM-0026`/`LUM-0027`/`LUM-0028` (existing vendor ops), `LUM-0037` (dashboard), `LUM-0033` (sync)

## Requirement (from owner)

- Vendors must be configurable/changeable at any time from the dashboard.
- Changing a vendor must be easy and must not break any user flow.
- Multiple vendors may be used for multiple purposes (capabilities) simultaneously.
- Code must be modular, configurable, and well-architected.
- Every side effect of a vendor change must be handled: pricing pull, plan/price redesign impact, profit-margin impact, usage/COGS accounting, entitlements, and dashboard reflection.

## Current state (verified 2026-07-05)

- `packages/shared-contracts/src/providers.ts` hardcodes `PROVIDERS = ['speechmatics','assemblyai']` as a zod enum. Adding a vendor is a breaking code+contract change.
- `apps/api/src/providers/` has concrete `HttpSpeechmaticsBatchTranscriber`, `HttpLlmGateway`, `speechmatics.ts` (temp tokens), each instantiated directly.
- `packages/billing-core/src/vendor-pricing.ts` embeds a hardcoded reference price catalogue keyed by the same enum.
- Vendor Ops, rate cards, drift alerts, utilization margins, and config rollouts already exist (`LUM-0026/0027/0028`) but assume the fixed provider set.

Conclusion: there is a solid economics/ops base, but the vendor identity and capability routing are not first-class or runtime-configurable. That is the gap.

## Target model

### 1. Capabilities (purposes), not products

Define stable capability keys that user flows depend on. User flows bind to a capability, never to a vendor.

| Capability key | Purpose |
|---|---|
| `stt.live` | Low-latency streaming transcription |
| `stt.batch` | High-accuracy batch transcript repair |
| `diarization` | Speaker turn segmentation |
| `speaker.identity` | Voice embedding / speaker matching |
| `language.detect` | Language + code-switch detection |
| `llm.recap` | Post-meeting summary/action extraction |
| `llm.chat` | Meeting Q&A / assistant |
| `translation` | Optional translation |
| `noise.suppression` | Optional audio cleanup |

### 2. Vendor registry (data, not enum)

Replace the closed `Provider` enum with an open registry.

- `VendorId` becomes a validated string (slug), not a fixed enum. Zod uses a branded string with a format check, so adding a vendor is data, not a schema break.
- A `Vendor` record describes id, display name, status (`active`/`disabled`/`benchmark-only`), supported capabilities, regions, languages (including Bengali flag), auth mode, and privacy posture.
- Existing `speechmatics` and `assemblyai` ids are preserved for backward compatibility.

### 3. Adapter interface per capability

`packages/ai-providers` (currently a stub `index.ts`) becomes the modular adapter layer:

- One TypeScript interface per capability (`LiveTranscriber`, `BatchTranscriber`, `Diarizer`, `SpeakerIdentifier`, `LanguageDetector`, `RecapLlm`, `ChatLlm`, ...).
- One adapter module per vendor-capability pair (e.g. `speechmatics/live.ts`, `soniox/live.ts`, `deepgram/live.ts`, `assemblyai/llm.ts`).
- A `registry` maps `capability + vendorId -> adapter factory`. Adding a vendor = new adapter file(s) + registry entries + rate-card seed. No user-flow code changes.
- Existing `apps/api/src/providers/*` implementations move behind these adapters without behavior change.

### 4. Routing policy (dashboard-owned, hot-swappable)

A `VendorRoutingPolicy` contract in `shared-contracts` holds, per capability:

- `primaryVendorId`
- ordered `fallbackVendorIds`
- optional selectors: by language (e.g. Bengali → Soniox), by plan tier, by region, by A/B experiment bucket.
- health/circuit-breaker config.

The API resolves the effective adapter at request time from the current policy snapshot. Because flows call `resolve(capability, context)` rather than a hardcoded vendor, switching a vendor in the dashboard is a policy write, not a deploy.

### 5. Signed config propagation

- Routing policy is part of the signed managed-config/entitlement snapshot already delivered to clients.
- Desktop/mobile never learn vendor secrets; they receive short-lived capability tokens or proxy through `apps/api`.
- A policy change updates the signed snapshot; clients pick it up on next refresh with offline grace — no user-flow breakage.

## Side-effect propagation (must all be handled on any vendor change)

A vendor/policy change must trigger, atomically and auditably:

1. **Rate-card resolution** — ensure active rate cards exist for the new vendor's SKUs; block or warn if missing (reuse `ProviderRateCard` + drift monitor).
2. **Pricing pull / verification** — pull or prompt for the new vendor's list prices; record `source`, `verifiedAt`; raise a pricing alert if unverified.
3. **COGS recompute** — recompute per-capability COGS using the new vendor's SKUs (`billing-core` COGS/utilization-margin).
4. **Margin impact preview** — before commit, show gross-margin delta at P50/P95/full utilization per affected plan (reuse `revisionTechnicalMarginDelta` + utilization bands).
5. **Plan/pricing redesign flags** — if margin drops below target, surface a required plan-pricing review; optionally propose new price points.
6. **Entitlement/quota mapping** — remap capability quotas/units if the new vendor bills in different units (e.g. per-second vs per-token).
7. **Usage accounting continuity** — usage events must carry `vendorId` + `capability` so historical vs new-vendor spend are separable in Vendor Ops.
8. **Dashboard reflection** — Vendor Ops, Finance, Plan Studio, Config Rollouts, and drift/alerts all read from the same contracts, so they reflect the change automatically.
9. **Rollout safety** — apply via existing `config_rollout` canary (percentage cohort) with promote/cancel; never flip 100% instantly for production.
10. **Audit** — write an `audit_log` entry with before/after policy, actor, and margin delta.

## Multi-vendor operating examples

- Bengali live meeting → `stt.live` routes to Soniox; English → Speechmatics; batch repair → Speechmatics/ElevenLabs; recap → AssemblyAI LLM gateway. All simultaneous, all policy-driven.
- If Soniox is degraded, `stt.live` fails over to the next `fallbackVendorId` without user action.

## Non-negotiables carried in

- No vendor keys on clients.
- `shared-contracts` changes first, then `billing-core`, then `apps/api`, then dashboard/desktop.
- Every capability has a `Fake*` adapter for tests.
- Backward compatibility: existing `speechmatics`/`assemblyai` ids and rate cards keep working through migration.

## Migration sequence (implementation, gated by /autoplan)

1. Contracts: open `VendorId`, add `Vendor`, `Capability`, `VendorRoutingPolicy`, add `vendorId`+`capability` to usage events. Keep old enum values valid.
2. ai-providers: capability interfaces + registry; wrap current implementations; add `Fake*` adapters.
3. api: resolve adapters via policy; keep endpoints stable; add policy read/write admin endpoints with audit + rollout.
4. billing-core: COGS/margin keyed by (vendorId, capability, sku); side-effect preview helper.
5. dashboard: Vendor Registry + Routing Policy UI with margin-impact preview, pricing-pull, and canary rollout.
6. benchmark integration (`LUM-0032`): benchmark verdicts feed recommended routing defaults.

## Acceptance (design-level, for LUM-0043)

- Capability + vendor-registry + routing-policy model is specified in contracts terms.
- Every side effect above has a named owner module.
- Backward-compatibility and rollout/rollback paths are explicit.
- No user flow references a concrete vendor after migration.
