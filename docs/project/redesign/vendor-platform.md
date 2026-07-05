# Vendor routing platform (LUM-0043)

How Lumen resolves an AI vendor per capability, hot-swaps vendors from the dashboard, and
reflects the side effects. User flows bind to CAPABILITIES, never to a concrete vendor.

## Pieces

| Layer | Where | What |
|-------|-------|------|
| Contracts | `packages/shared-contracts/src/vendor-routing.ts` | `VendorId` (open slug), `Capability`, `Vendor`, `CapabilityRoute`, `VendorRoutingPolicy`, side-effect preview. |
| Registry + adapters | `packages/ai-providers/src/index.ts`, `apps/api/src/providers/registry.ts` | Capability interfaces + `ProviderRegistry`; real adapters: `SpeechmaticsBatchAdapter` (`stt.batch`), `AssemblyAiLlmAdapter` (`llm.recap`/`llm.chat`), `SpeechmaticsDiarizer` (`diarization`). |
| Resolver | `packages/ai-providers/src/routing.ts` | `resolveVendorChain` (selectors → primary → fallbacks, `bn` covers `bn-BD`), `resolveAdapter`, `defaultRoutingPolicy`, `diffRoutingPolicies`, `summarizeRouting`. |
| Vendor seed + validation | `packages/ai-providers/src/vendor-seed.ts` | `defaultVendorSeed` (9 vendors; only speechmatics/assemblyai `active`), `validateRoutingPolicy`, `vendorsForCapability`, `languageCoverage`. |
| Persistence | `apps/api/src/db/{port,memory,postgres}.ts` | `getRoutingPolicy` / `setRoutingPolicy` (postgres: `app_config.routing_policy jsonb`). |
| Billing side effects | `packages/billing-core/src/vendor-change.ts` | `previewVendorChangeSideEffects` (margin/rate-card impact — not yet wired into an endpoint; needs SKU-per-vendor mapping). |

## Request path (batch STT)

`apps/api/src/app.ts` `/transcribe/batch`:
1. Load the active policy: `store.getRoutingPolicy() ?? deps.routingPolicy` (default).
2. `resolveVendorChain(policy, 'stt.batch', { language, region })` → the vendor to use.
3. Run through the capability adapter; attribute usage to the resolved vendor
   (`metadata.routedVendor`, and the widened open-`VendorId` `provider` field).
4. No policy wired → legacy direct `deps.batch` path (backward compatible).

## Admin endpoints (operator console)

| Method | Path | Purpose |
|--------|------|---------|
| GET | `/admin/vendors` | Vendor registry + rendered routing summary + policy version. |
| GET | `/admin/routing-policy` | Raw editable policy (stored, or default). |
| PUT | `/admin/routing-policy` | Validate (`VendorRoutingPolicy` schema + `validateRoutingPolicy`) then persist; writes a `routing_policy.update` audit entry with the changed-capability diff; returns the changes. |

Validation blocks routing to an unknown, non-active, or capability-mismatched vendor (422).

## Add a new vendor

1. Add an adapter in `apps/api/src/providers/registry.ts` implementing the capability
   interface(s), register it in `buildProviderRegistry`.
2. Add the vendor to `defaultVendorSeed` (status `active` once benchmarked; capabilities it serves).
3. Point a route/selector at it from the dashboard (`PUT /admin/routing-policy`) — validation
   ensures it advertises the capability and is active.
4. Add its rate cards so the (future) billing preview resolves SKUs.

## Not yet done (owner-gated / follow-up)

- Billing side-effect preview endpoint — needs the capability→vendor SKU mapping (rate-card SKUs
  are channel-based, e.g. `batch_standard`, not `vendor:capability`).
- Dashboard vendor UI — read `/admin/vendors`, edit via `PUT /admin/routing-policy` (visual/taste work).
- `stt.live` is temp-token provisioning (client connects direct), not a server transcriber — needs
  its own access-provisioning shape, not a batch-style adapter.
- Default routing decisions + Bengali-quality UI copy wait on the LUM-0032 benchmark (real audio).
