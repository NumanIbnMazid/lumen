# LUM-0043 — Vendor abstraction, capability routing, and hot-swap side-effect propagation

**Status:** In Review (backend + operator UI complete this session; awaiting merge/live verify)  
**Track:** cloud-platform  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-08-19
**Issue:** #83
**Landed:** commits 43fc8ae, 733cecc, 122ae4d, 1f19695 (merged to `main`)
**Related:** `docs/project/redesign/vendor-routing-architecture.md`, `LUM-0032`, `LUM-0026`, `LUM-0027`, `LUM-0028`, `LUM-0037`, `LUM-0033`

## Problem

Vendors are hardcoded: `packages/shared-contracts/src/providers.ts` fixes `PROVIDERS = ['speechmatics','assemblyai']`, `apps/api/src/providers/*` instantiate concrete clients directly, and `billing-core` price references are keyed to that fixed set. Operators cannot switch vendors or run multiple vendors per capability from the dashboard, and a vendor change does not automatically propagate to pricing, COGS, margins, plans, entitlements, usage accounting, and dashboard views.

## Goals

- Make vendor identity data-driven (open registry), not a closed enum.
- Bind user flows to capabilities (purposes), never to concrete vendors.
- Add a dashboard-owned routing policy that is hot-swappable without breaking user flows.
- Support multiple vendors for multiple capabilities simultaneously, with language/plan/region/experiment selectors and fallbacks.
- Propagate every side effect of a vendor change: pricing pull, COGS recompute, margin preview, plan-pricing flags, entitlement/quota remap, usage accounting continuity, dashboard reflection, canary rollout, and audit.

## Non-goals

- Choosing the final production vendors (that is `LUM-0032`, benchmark-driven).
- Putting any vendor secret on desktop/mobile clients.
- Building brand-new billing UI from scratch where `LUM-0026/0027/0028` already provide Vendor Ops, rate cards, drift, utilization, and rollouts.

## User stories

- As an operator, I want to switch `stt.live` from Speechmatics to Soniox for Bengali users from the dashboard, without a deploy and without breaking recording.
- As an operator, I want to see margin impact at P50/P95 before I commit a vendor change.
- As an operator, I want a vendor change to fail safe via canary rollout and be fully audited.
- As a developer, I want to add a new vendor by writing adapter files + registry entries + rate cards, with zero user-flow code changes.

## Scope

### In scope

- Contract model: open `VendorId`, `Vendor`, `Capability`, `VendorRoutingPolicy`; add `vendorId` + `capability` to usage events (backward compatible).
- `packages/ai-providers`: capability interfaces, per-vendor adapters, registry, and `Fake*` adapters.
- `apps/api`: resolve adapters via routing policy; admin policy read/write endpoints with audit + canary rollout; keep existing endpoints stable.
- `packages/billing-core`: COGS/margin keyed by (vendorId, capability, sku); vendor-change side-effect preview helper.
- `apps/dashboard`: Vendor Registry + Routing Policy UI with margin-impact preview, pricing pull/verify, and canary rollout controls.

### Out of scope

- Final vendor selection and production migration cutover (separate tickets after `LUM-0032`).
- Client-side vendor secrets or direct client vendor calls.

## Implementation plan

- `packages/shared-contracts/src/providers.ts` — open vendor id, `Vendor`, capability enum, keep legacy ids valid.
- `packages/shared-contracts/src/vendor-routing.ts` — new `VendorRoutingPolicy` contract.
- `packages/shared-contracts/src/usage.ts` — add `vendorId`/`capability` fields (optional for old rows).
- `packages/ai-providers/src/*` — capability interfaces, registry, adapters, fakes; wrap existing `apps/api/src/providers/*`.
- `apps/api/src/providers/*` — route via registry+policy; add policy admin endpoints.
- `apps/api/src/services/*` — vendor-change side-effect orchestration + audit + rollout.
- `packages/billing-core/src/*` — COGS/margin keyed by (vendorId, capability, sku); side-effect preview.
- `apps/dashboard/src/*` — Vendor Registry + Routing Policy pages reusing Vendor Ops/Finance.

## Data model / migrations

- Add `vendor_id` and `capability` columns to usage/rate-card tables where missing (nullable/backfill). Update `packages/shared-contracts` first; write forward + rollback migration notes. Preserve existing `speechmatics`/`assemblyai` rows.

## Acceptance criteria

- [ ] No user-flow module imports a concrete vendor after migration; all go through capability resolution.
- [ ] Adding a vendor requires only adapter files + registry entries + rate cards (no user-flow edits).
- [ ] Routing policy supports primary + fallback + language/plan/region selectors per capability.
- [ ] Changing a vendor from the dashboard triggers pricing verification, COGS recompute, and margin preview before commit.
- [ ] Vendor change applies via canary rollout with promote/cancel and writes an audit entry with margin delta.
- [ ] Usage events record vendorId + capability so historical vs new-vendor spend are separable.
- [ ] Every capability has a `Fake*` adapter and tests cover resolution, fallback, and side-effect preview.

## Verification

- [ ] `pnpm --filter @lumen/shared-contracts test`
- [ ] `pnpm --filter @lumen/billing-core test`
- [ ] `pnpm --filter @lumen/api test`
- [ ] `pnpm --filter @lumen/dashboard test`
- [ ] Manual: dashboard switch `stt.live` vendor → margin preview → canary → promote → Vendor Ops reflects new vendor.

## Risks / edge cases

- Unit mismatch across vendors (per-second vs per-token) must be normalized in COGS/quota mapping.
- Missing rate card for a new vendor SKU must block or clearly warn before routing production traffic.
- Mid-session vendor switch must not affect in-flight sessions; apply on next session/token issuance.
- Signed-config propagation must respect offline grace so clients never hard-break.

## Notes / updates

- 2026-07-05 — Ticket opened from owner requirement (dashboard-configurable, multi-vendor, side-effect-aware vendor management). Architecture in `docs/project/redesign/vendor-routing-architecture.md`. Marked Ready; implementation must pass the `/autoplan` gate and go contracts-first.
- 2026-07-05 — Implementation started contracts-first. Added `packages/shared-contracts/src/vendor-routing.ts` with open `VendorId`, `Capability`, `Vendor`, `VendorRoutingPolicy`, selectors, fallbacks, and `VendorChangeSideEffectPreview`. Extended `UsageEventMetadata` with backward-compatible `vendorId` + `capability`. Verification: `pnpm --filter @lumen/shared-contracts test` and `pnpm --filter @lumen/shared-contracts typecheck` passed.
- 2026-07-05 — `packages/ai-providers` slice complete. Added capability interfaces, `ProviderRegistry`, usage estimates carrying `vendorId` + `capability`, and fake batch/LLM adapters for tests. Verification passed: `pnpm --filter @lumen/ai-providers lint`, `test`, and `typecheck`. Note: local workspace symlink for `@lumen/shared-contracts` was refreshed for verification; future `pnpm install` will materialize it normally from package.json.
- 2026-07-05 — Billing side-effect preview slice complete. Opened `ProviderRateCard.provider` and `PricingAlert.provider` to `VendorId` so Soniox/Deepgram/etc. can have rate cards and drift alerts without schema edits. Added `packages/billing-core/src/vendor-change.ts` with `previewVendorChangeSideEffects` for missing SKU detection, pricing-verification flags, and plan margin flags. Verification passed: shared-contracts tests/typecheck, billing-core tests/typecheck, ai-providers tests/typecheck, plus API and dashboard typechecks.

- 2026-07-05 — Loop checkpoint (Claude Fable 5 — first real adapter):
  - Wired the concrete Speechmatics batch STT provider behind the `@lumen/ai-providers`
    capability registry: `apps/api/src/providers/registry.ts` adds `SpeechmaticsBatchAdapter`
    (maps the capability `stt.batch` request/result + emits a normalized ProviderUsageEstimate)
    and `buildProviderRegistry()`. Added `@lumen/ai-providers` as an api workspace dep.
  - Verification: `pnpm --filter @lumen/api typecheck` clean; `registry.test.ts` 4/4 pass.
  - Next: wrap the live STT (`stt.live`), diarization, and LLM recap/chat providers the same
    way; then the routing-policy resolver (capability → vendor by language/plan/region) and the
    API endpoints that persist/resolve the dashboard-owned routing policy.

- 2026-07-05 — Loop checkpoint (routing resolver + LLM adapters):
  - Added AssemblyAI `llm.recap`/`llm.chat` adapters (`apps/api/src/providers/registry.ts`);
    `buildProviderRegistry` now takes a wiring object and registers only wired capabilities.
  - Added the routing RESOLVER in `@lumen/ai-providers` (`routing.ts`): `resolveVendorChain`
    (selectors first-match → primary → fallbacks, deduped; language matches by base tag so
    `bn` ↔ `bn-BD`) and `resolveAdapter` (first routed vendor that has a registered adapter,
    walking the failover chain). This is the interpreter of the dashboard-owned
    `VendorRoutingPolicy`.
  - Verification: `pnpm --filter @lumen/ai-providers typecheck` clean, 12 tests pass;
    `pnpm --filter @lumen/api typecheck` clean, 7 adapter tests pass.
  - Next: live STT (`stt.live`, streaming) + diarization adapters; then the API endpoints that
    persist/serve the routing policy inside the signed managed-config snapshot; then the
    Dashboard Vendor Registry / Routing Policy UI (LUM-0037) with the billing side-effect preview.

- 2026-07-05 — Loop checkpoint (Claude Fable 5 — autonomous session, vendor platform build-out):
  The capability-routing backbone is now feature-complete as pure, tested code:
  - `packages/ai-providers/src/`: capability interfaces + `ProviderRegistry`; real adapters
    (`SpeechmaticsBatchAdapter` stt.batch, `AssemblyAiLlmAdapter` llm.recap/chat,
    `SpeechmaticsDiarizer` diarization); `routing.ts` resolver
    (`resolveVendorChain`/`resolveAdapter`, selectors→primary→fallbacks, bn↔bn-BD),
    `defaultRoutingPolicy` (Bengali wedge), `diffRoutingPolicies` (feeds billing preview),
    `summarizeRouting` (dashboard rows); `vendor-seed.ts` `defaultVendorSeed` (9 vendors —
    speechmatics/assemblyai active, rest benchmark-only, Bengali only where verified) +
    `validateRoutingPolicy` (blocks unknown/non-active/capability-mismatched routes).
  - `apps/api/src/providers/registry.ts`: `buildProviderRegistry(wiring)` registers the real
    adapters from the concrete providers.
  - `packages/billing-core/src/vendor-change.ts`: `previewVendorChangeSideEffects` (pre-existing)
    is the margin/rate-card preview; `diffRoutingPolicies` produces its input.
  - Verification: whole-repo `pnpm typecheck` 14/14; `@lumen/ai-providers` 23 tests, `@lumen/api`
    provider tests pass. NOTE quirk: the pre-commit `turbo typecheck` skips test files — always
    run `pnpm --filter <pkg> typecheck` to catch test type errors.
  - NOT done (needs care / decisions, left for a supervised pass):
    1. Route the LIVE batch-transcription handler (`apps/api/src/app.ts:~637`, `deps.batch.transcribe`)
       through `resolveAdapter(registry, policy, 'stt.batch', ctx)` + attribute usage to the resolved
       vendorId. Touches the request path — do with the full `@lumen/api` test run.
    2. Persist/serve the `VendorRoutingPolicy` in the signed managed-config snapshot (store + endpoint).
    3. Dashboard Vendor Registry / Routing Policy UI (LUM-0037) consuming `summarizeRouting` +
       `previewVendorChangeSideEffects` + `validateRoutingPolicy`.
    4. `stt.live` capability is temp-token provisioning (NOT a server transcriber) — needs its own
       access-provisioning shape, not a batch-style adapter.

- 2026-07-05 — Loop checkpoint (autoplan #1 done — live path is REAL, not theater):
  Routed the live batch-transcription handler (`apps/api/src/app.ts /transcribe/batch`) through
  the vendor resolver: when `deps.routingPolicy` is present it resolves the `stt.batch` vendor via
  `resolveVendorChain`, runs through `SpeechmaticsBatchAdapter`, and attributes usage to the
  resolved vendor (`metadata.routedVendor`). Backward-compatible (no policy → legacy direct path).
  Wired the default policy in `server.ts`. Verification: whole-repo `pnpm typecheck` 14/14;
  `@lumen/api` **144 tests** (added a routed-path test). This closes the autoplan finding that the
  platform was "control-plane theater" until production traffic exercised the resolver.
  Next: persist/serve the dashboard-owned policy in signed config (replacing the default), then the
  observability recorder `provider` field widening to open VendorId.

## Notes / updates

- 2026-07-12 — **Selector-scoped route diffing (autopilot iter 10, 9bd21eb, 1f19695).** Fixed a real hole in the vendor-change side-effect preview: `diffRoutingPolicies` compared only PRIMARY vendors per capability, so re-pointing a per-language selector (e.g. Bengali Speechmatics→Soniox) while leaving the primary untouched produced **zero** changes — the margin/audit preview silently missed it. For a multilingual-first product that pins Bengali via a selector, that under-reports the impact of a swap. Now `diffRoutingPolicies` also emits a selector-scoped `RouteChange` for each selector whose *effective* vendor for its match changed (re-point; added = from the old primary; removed = to the new primary), and correctly treats a selector as *insulating* its match from a primary-only change. `RouteChange` gained an optional `{selector:{kind,match}}` (ai-providers + dashboard mirror) for labeling; the existing margin preview costs a selector change as a conservative capability-level upper bound. +4 unit tests; ai-providers 61 green, api 199 green (no regression), dashboard tsc clean.
- 2026-07-12 — **Canary vendor rollout landed (122ae4d).** Optional per-capability `canary { vendorId, percent }` on `VendorRoutingPolicy`: `resolveVendorChain` routes `percent`% of traffic to the canary vendor ahead of the primary, bucketed deterministically by a stable `bucketKey` (userId) via FNV-1a — a user always lands on the same side, and ramping the percent only ADDS users (no flapping). Precedence: explicit selectors still win; the canary only gradually replaces the PRIMARY for un-selected traffic. Batch path wired to bucket by `user.userId`. This is the "canary rollout" the ticket's admin-side needs — an operator can de-risk a vendor switch before committing it primary. +4 ai-providers tests; shared-contracts 24 + ai-providers 65 + api green. **Remaining:** dashboard Routing Policy UI (incl. a canary control) + usage vendor_id/capability migrations.
- 2026-07-12 — **Canary surfaced in the dashboard routing table + NUL-byte fix (3d42aa5, 733cecc).** `summarizeRouting` now includes each capability's active canary (vendorId + percent, or null); the Vendor Routing page renders a "Canary" column ("25% to Soniox" badge, else dash), so operators see gradual rollouts at a glance next to primary/fallbacks/selectors. Also fixed a latent defect from the iter-10 selector-diff: a literal NUL byte in `selectorKey` made `file` classify routing.ts as binary + plain grep skip it — replaced with the escaped code point (identical runtime, clean source). ai-providers 66 green; dashboard tsc + biome + production build clean. **Remaining:** a canary EDIT control (percent slider + vendor picker) in the routing editor + usage vendor_id/capability migrations.
- 2026-07-12 — **Usage vendor/capability attribution: fields now populated (43fc8ae).** `UsageEvent.metadata` already declared `vendorId` + `capability` (the open-vendor, group-by-purpose fields the platform should prefer), but server enrichment only set the legacy `provider` enum, leaving them empty — so usage couldn't be grouped by vendor or capability. `enrichUsageEventsForIngest` now stamps both: `capability` is authoritative from the event kind (`stt.stream.tick`→`stt.live`, `stt.batch.complete`→`stt.batch`, `recap.complete`→`llm.recap`, `chat.complete`→`llm.chat`); `vendorId` defaults to the serving vendor (`speechmatics` STT / `assemblyai` LLM) but **preserves a client-supplied vendorId** so a relay-routed Soniox/ElevenLabs event isn't mis-attributed. Legacy `provider` untouched. 2 tests (default stamping across all four kinds + client-vendorId preservation); api 212 green, tsc+biome clean. **Remaining:** promote `vendor_id`/`capability` from metadata JSON to first-class Postgres columns + a `group by vendor_id, capability` aggregate for the margin/COGS view (additive migration; deploy owner-gated), and the dashboard Routing Policy UI incl. canary control.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
