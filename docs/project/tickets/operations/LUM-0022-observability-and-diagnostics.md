# LUM — Observability and diagnostics

**Status:** In Review (all observability primitives landed; live dashboard render pending owner/QA)
**Track:** operations  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-08-19
**Issue:** #62
**Landed:** commits ffaf15f, def6848, fc3a1ba, 0cba0f1 (merged to `main`)
**Related:** docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md

## Problem

Support needs useful diagnostics for cloud auth, entitlement refresh, usage flushing, transcription proxy, Paddle, and sync without leaking PII/secrets.

## Goals

- Existing diagnostics cover some desktop sync state. Remaining: API structured logs/metrics, request ids, dashboard health, and desktop support bundle fields for managed cloud.
- Keep behavior consistent across desktop, API, dashboard, landing, and shared contracts where applicable.
- Maintain automated verification for the critical path.

## Non-goals

- Do not introduce unrelated product scope.
- Do not weaken local-first guarantees, secret handling, or signed entitlement invariants.
- Do not ship UI changes that bypass Lumen theme tokens.

## User stories

- As a Lumen user, I want this flow to work predictably without hidden setup traps.
- As an operator, I want clear controls and diagnostics for this capability.
- As an engineer, I want a bounded implementation with tests and rollback notes.

## Scope

### In scope

- Implement or maintain the behavior described in the goals.
- Update all affected app/package surfaces listed in the implementation plan.
- Add or update tests where the behavior is not trivial.
- Update docs/runbooks if operator or user behavior changes.

### Out of scope

- Unrelated redesigns or speculative future platform work.
- Vendor contract changes unless explicitly called out in this ticket.

## Implementation plan

- `apps/api/src` — update/verify this surface.
- `apps/desktop/src-tauri/src/ipc/diagnostics.rs` — update/verify this surface.
- `apps/dashboard/src/pages/OverviewPage.tsx` — update/verify this surface.

## Data model / migrations

Potential future metrics table or external telemetry; none yet.

## Acceptance criteria

- [ ] Done requires documented log fields, redaction rules, and support diagnostics for key failure modes.
- [ ] Relevant app typechecks pass.
- [ ] Relevant unit/integration tests pass.
- [ ] User-facing error/loading/empty states are clear where UI is touched.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification

- [ ] Run targeted tests for touched app(s).
- [ ] Run typecheck for touched TypeScript package/app.
- [ ] Run `cargo check` or targeted Rust tests when `apps/desktop/src-tauri` changes.
- [ ] Manual smoke test for the user/operator flow if UI or vendor calls are involved.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-06-27 — Partially implemented. The remaining tasks below must be finished before the ticket can move to Done.

## Notes / updates

- 2026-07-12 — **API request-id correlation landed (9902876).** Foundational tracing primitive from the goals ("request ids… structured logs"): a Hono middleware gives every request a correlation id (sanitized inbound `x-request-id` or fresh uuid), stores it on the context (typed via a `ContextVariableMap` augmentation), and **echoes it in the response `x-request-id` header** so clients + support can correlate a request with its server-side trail. New `safeRequestId` rejects unsafe/oversized inbound values (no reflection of junk into headers/logs). The 5 handlers that record api calls now read the canonical id from context, so the logged id equals the echoed header. Tests: `safeRequestId` accept/reject/bounds + a response-header echo test (generate / echo-safe / replace-unsafe). api 205 green; tsc + biome clean. **Remaining:** structured request/response log lines keyed on the id; dashboard health surface; desktop support-bundle fields for managed cloud.
- 2026-07-12 — **Structured API access log landed (0cba0f1).** Middleware emits one JSON line per request (`{t:"api.access", requestId, method, path, status, durationMs}`) via an injectable sink (default stdout; tests capture). The `requestId` matches the echoed `x-request-id` header, so a request is traceable header→log end to end. Routing metadata only (no bodies/query/headers/user-ids) → no redaction pass needed. Tests: `formatAccessLog` shape + an app-level capture. api 207 green; tsc + biome clean. **Remaining:** dashboard health surface + desktop support-bundle fields for managed cloud (the two API observability primitives — request ids + structured access logs — are now in place).
- 2026-07-12 — **Desktop support-bundle speaker fields landed (fc3a1ba).** `get_diagnostic_info` + the copyable Help report now include a `speakerEngine` section: embedding model tag, embedder + segmentation model **presence on disk**, and the compiled acoustic gate defaults. This directly answers the first triage question on any "speakers over-split / not recognised" report — *are the acoustic models even present on this device?* (a missing embedder = no acoustic identity, which presents exactly like over-splitting — the open on-device hypothesis for the blocked speaker cluster). No secrets. Rust test asserts tag + gates match source of truth; tsc + biome + desktop tests green. **Remaining:** dashboard health surface (API request-id + structured access log + desktop support bundle are now all in place).
- 2026-07-12 — **`/health` readiness endpoint landed (def6848).** Distinct from the always-ok `/healthz` liveness probe: `GET /health` exercises the control-plane store and reports per-component status (store, signing key, speechmatics, assemblyai), returning **503 when a hard dependency is down** (store read fails / signing key missing) and 200 otherwise; missing vendor keys degrade gracefully. Carries the request id; no secrets. Tests: healthy 200/ok + degraded 503 when the store throws. api 208 green. This is the **data source for the dashboard health surface**. **Remaining:** a dashboard widget that renders `/health` (the API observability primitives — request ids, structured access logs, `/health`, desktop support bundle — are all now in place; only the dashboard-side rendering remains).
- 2026-07-12 — **Dashboard API-health widget landed (ffaf15f) → moving to In Review.** The admin Overview now renders the `/health` readiness endpoint (overall status + per-component config as tone-coded Badges) via a self-contained `ApiHealthCard` + unit-tested `health-view` tone mapping + a public `fetchHealth`. dashboard vitest + tsc + biome + production build green. **All four observability primitives are now in place** — request-id correlation, structured access logs, `/health` readiness + dashboard widget, desktop speaker/support bundle (plus the pre-existing Prometheus `/metrics` + MetricsRegistry). **In Review:** the only unverified bit is the live dashboard render, which needs the full cloud stack (API + admin auth) running — an owner/QA confirmation, not more AI code. Deeper cloud tracing (spans/OTel) is a separate future ticket if wanted.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
