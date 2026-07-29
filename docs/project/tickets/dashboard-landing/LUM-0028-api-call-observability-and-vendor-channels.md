# LUM-0028 — API call observability & vendor channel breakdown

**Status:** In Progress
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-02  
**Updated:** 2026-07-28
**Issue:** #68
**Related:** LUM-0022, LUM-0027, `docs/guides/10-OBSERVABILITY_GRAFANA.md`

## Problem

Operators cannot see desktop → API → vendor proxy calls in the dashboard. Vendor ops shows aggregate STT hours but not Realtime/Batch · Standard/Enhanced splits matching the Speechmatics portal. Debugging managed-cloud failures requires log diving on the API host.

## Goals

- Persist structured API call logs for Speechmatics and AssemblyAI proxy routes (token mint, batch transcribe, recap, chat, usage ingest).
- Dashboard page with filters (user, provider, operation, status, time range, meeting).
- Prometheus `/metrics` for Grafana scrape (call counts, latency, errors).
- Modular observability package (`@lumen/observability-core`) with redaction rules.
- Vendor ops usage breakdown shows channel rows (RT/Batch × Standard/Enhanced) from portal snapshot + internal metadata.

## Non-goals

- Full distributed tracing (OpenTelemetry export) — metrics + structured logs first.
- Storing raw audio, API keys, or JWTs in logs.
- Desktop-side log shipping (API is authoritative boundary).

## User stories

- As an operator, I want to filter API calls by user and event type, so I can debug failed recap or STT sessions.
- As an operator, I want Grafana panels on API error rates and latency, so I can alert before users report issues.
- As an operator, I want vendor ops to show enhanced vs standard hours, so reconciliation matches the Speechmatics portal.

## Scope

### In scope

- `api_call_log` table + admin list API
- Usage event `metadata` (channel, accuracy, model) at ingest
- Dashboard **API logs** page + vendor breakdown channels
- Prometheus metrics endpoint + Grafana setup guide

### Out of scope

- Speechmatics $30 platform fee line in vendor ops
- Log retention automation / S3 archival

## Implementation plan

- `packages/shared-contracts/src/api-call-log.ts` — log entry + query schemas
- `packages/shared-contracts/src/usage.ts` — optional event metadata
- `packages/observability-core/` — redaction, Prometheus text format
- `supabase/migrations/0010_api_call_log.sql`
- `apps/api/src/observability/` — recorder, metrics, middleware
- `apps/api/src/app.ts` — instrument proxy routes
- `apps/dashboard/src/pages/ApiLogsPage.tsx` — filterable log viewer
- `apps/api/src/services/vendor-usage-breakdown.ts` — channel rows from metadata

## Data model / migrations

`0010_api_call_log.sql`: `api_call_log` table; `usage_event.metadata` jsonb.

## Acceptance criteria

- [x] Every managed proxy route writes an `api_call_log` row (ok, blocked, or error).
- [x] Dashboard lists logs with user email, provider, operation, channel, duration, status.
- [x] Filters: user id/email, provider, operation, status, date range.
- [x] `GET /metrics` exposes Prometheus counters/histograms.
- [x] Vendor ops breakdown shows RT/Batch channel rows when portal snapshot or internal metadata exists.
- [x] Automated tests for recorder, metrics, and query parsing.
- [x] `docs/project/status-board.md` updated.
- [x] Provider filtering accepts every routed `VendorId`; Soniox/ElevenLabs
      filters are neither hidden nor silently discarded.
- [x] Unknown or malformed provider values return HTTP 400 `invalid_query`
      instead of degrading to an unfiltered result.
- [x] The dashboard provider control follows the open vendor registry, includes
      current Soniox/ElevenLabs traffic, and does not describe observability as
      a Speechmatics/AssemblyAI-only feature.
- [x] API and dashboard regression tests cover Soniox, ElevenLabs, malformed
      provider input, and the generated request query.
- [ ] Live-grant operation naming is vendor-neutral (or explicitly documents
      legacy compatibility) so an ElevenLabs/Soniox row is not presented as a
      `speechmatics.session_token` call.

## Verification

- [x] `pnpm --filter @lumen/api test`
- [x] `pnpm --filter @lumen/dashboard test`
- [x] Manual: record meeting → see rows on API logs page
- [ ] Manual: `curl /metrics` returns Prometheus text

## Notes / updates

- 2026-07-02 — Initial implementation shipped (API logs, metrics, channel breakdown, migration 0010).
- 2026-07-28 — Reopened during the exact managed ElevenLabs TS3004a run. The
  log row is correctly stored with `provider: elevenlabs`, but
  `parseApiCallLogQuery` only passes through `speechmatics` or `assemblyai`;
  `fetchApiCallLogs` and `ApiLogsPage` repeat the same legacy two-vendor
  whitelist. A live `GET /admin/api-logs?provider=elevenlabs&limit=50`
  therefore returned 50 mixed-provider rows and total 885 instead of the two
  ElevenLabs rows, with HTTP 200 and no warning. This defeats all-vendor incident
  isolation and is especially deceptive because the query looks successful.
  Add Soniox/ElevenLabs filter options from the shared `VendorId`, make unknown
  provider values fail 400 instead of becoming unfiltered, and cover API +
  dashboard behavior. Do not edit API source until the active managed recording
  finishes, because the dev watcher would restart its control plane.
- 2026-07-28 — Live dashboard evidence:
  `/tmp/lumen-dashboard-api-logs-before-lum0028.png`. The page visibly lists the
  ElevenLabs token call while the Provider dropdown contains only Speechmatics
  and AssemblyAI; the page description also names only those two legacy
  providers. The same row is labelled operation
  `speechmatics.session_token`, because `/session/token` records that closed
  legacy operation for every routed live vendor. Treat the provider-filter
  correctness fix as the first bounded patch; preserve the operation-name debt
  here rather than silently widening that patch into a data migration.
- 2026-07-28 — Provider-filter patch implemented and verified while keeping
  this ticket In Progress for the remaining operation-name debt. The API now
  passes every non-empty provider through the canonical open `VendorId` schema,
  so malformed values fail 400 rather than disappearing. The dashboard query
  type/serializer accepts `VendorId`, the provider control is a free-form
  datalist backed by `KNOWN_VENDOR_IDS`, and the page copy is vendor-neutral.
  A fetch error also clears prior rows, preventing stale ElevenLabs results from
  being shown as if they matched an invalid provider. Verification:
  `api-call-logs.test.ts` 10/10, `app.test.ts` 116/116,
  `admin-api-api-logs.test.ts` 3/3, API/dashboard typechecks and targeted Biome
  checks pass. Live API proof returned exactly 22 ElevenLabs rows with no mixed
  provider; malformed `Speechmatics` returned 400 `invalid_query`. Live
  dashboard proof showed provider `elevenlabs`, 22 matching rows, 22 visible
  ElevenLabs rows and no alert; the invalid filter then showed the 400 with
  zero stale matching rows. Redacted visual evidence:
  `/tmp/lumen-dashboard-api-logs-after-lum0028.png`.
