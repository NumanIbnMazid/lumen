# LUM-0028 — API call observability & vendor channel breakdown

**Status:** Done  
**Track:** dashboard-landing  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-02  
**Updated:** 2026-07-02  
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

## Verification

- [x] `pnpm --filter @lumen/api test`
- [x] `pnpm --filter @lumen/dashboard test`
- [ ] Manual: record meeting → see rows on API logs page
- [ ] Manual: `curl /metrics` returns Prometheus text

## Notes / updates

- 2026-07-02 — Initial implementation shipped (API logs, metrics, channel breakdown, migration 0010).
