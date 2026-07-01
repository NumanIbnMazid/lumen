# Observability — Grafana & Prometheus (LUM-0028)

Operator guide for scraping Lumen API metrics and viewing structured call logs in the admin dashboard.

## What is instrumented

Every managed desktop → API proxy call writes an **`api_call_log`** row and increments Prometheus metrics:

| Operation | Provider | When |
|-----------|----------|------|
| `speechmatics.session_token` | Speechmatics | Live STT session start |
| `speechmatics.batch_token` | Speechmatics | Batch token mint |
| `speechmatics.batch_transcribe` | Speechmatics | Server-side batch proxy |
| `assemblyai.recap` | AssemblyAI | Recap LLM |
| `assemblyai.chat` | AssemblyAI | Chat LLM |
| `usage.ingest` | Both | Desktop usage flush |

Fields include **user**, **channel** (e.g. `rt_enhanced`, `batch_standard`, `llm:…`), **meeting/session**, **duration**, **tokens/seconds**, **status** (`ok` / `blocked` / `error`), and redacted **metadata**.

## Admin dashboard

**API logs** (`/api-logs`) — filter by user email, provider, operation, status, meeting id. Click a row for full metadata JSON.

**Vendor ops** — usage breakdown shows **Realtime/Batch · Standard/Enhanced** when portal snapshot or enriched usage metadata is present.

## Prometheus scrape

The API exposes:

```text
GET http://127.0.0.1:8787/metrics
Content-Type: text/plain; version=0.0.4
```

### prometheus.yml (local dev)

```yaml
scrape_configs:
  - job_name: lumen-api
    static_configs:
      - targets: ['host.docker.internal:8787']
    metrics_path: /metrics
    scrape_interval: 15s
```

### Key series

| Metric | Labels | Use |
|--------|--------|-----|
| `lumen_api_calls_total` | `provider`, `operation`, `status` | Error rate, blocked quota |
| `lumen_api_call_duration_ms` | `provider`, `operation` | Latency histogram |

## Grafana starter panels

1. **Call rate** — `sum(rate(lumen_api_calls_total[5m])) by (operation)`
2. **Error %** — `sum(rate(lumen_api_calls_total{status="error"}[5m])) / sum(rate(lumen_api_calls_total[5m]))`
3. **Blocked (quota)** — `sum(rate(lumen_api_calls_total{status="blocked"}[5m])) by (operation)`
4. **p95 latency** — `histogram_quantile(0.95, sum(rate(lumen_api_call_duration_ms_bucket[5m])) by (le, operation))`

Import these into a dashboard named **Lumen API — Managed proxy**.

## Database migration

Apply `supabase/migrations/0010_api_call_log.sql` (Postgres). In-memory dev store keeps logs for the process lifetime without migration.

## Configuration

Runtime defaults live in `@lumen/observability-core` (`DEFAULT_OBSERVABILITY_CONFIG`). Admin config endpoint:

```text
GET /admin/observability/config
```

## Security

- API keys and JWTs are **never** stored in `api_call_log.metadata`.
- Logs are admin-only (`/admin/api-logs`).
- `/metrics` is unauthenticated — restrict at the network edge in production (VPC, allowlist, or auth proxy).

## Related

- Ticket: `docs/project/tickets/dashboard-landing/LUM-0028-api-call-observability-and-vendor-channels.md`
- Broader ops: `docs/project/tickets/operations/LUM-0022-observability-and-diagnostics.md`
