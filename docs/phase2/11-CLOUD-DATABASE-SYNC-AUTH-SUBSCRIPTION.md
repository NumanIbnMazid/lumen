# Cloud database, sync, authentication & platform services

This document sets **product and architecture direction**: **all application database state** is **authoritative in a cloud PostgreSQL database** and **kept in sync** with the desktop client—**except** raw **audio / video / other media blobs**, which remain **local files** on the user’s machine (paths + metadata sync; bytes do not).

It extends **`04-ARCHITECTURE.md`**, **`05-DATA-MODEL.md`**, **`10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md`**, and supersedes purely “local-only SQLite as SoT” assumptions for Phase 2+ platform builds.

---

## 1. Boundary: what syncs vs what stays local

| Category | Cloud (Postgres) | Local only | Notes |
| --- | --- | --- | --- |
| User / org / membership | Yes | — | RLS-scoped |
| Auth identity mapping | Yes | token cache | Refresh tokens in OS keychain |
| Subscription SKU, status, trial end | Yes | cached snapshot | Stripe (or similar) is source via webhooks → DB |
| **`EffectivePlanConfig`** / entitlements | Yes | `plan_snapshot` cache | Server writes; client reads + offline grace |
| Meetings, titles, status, timestamps | Yes | — | |
| Transcript segments, speakers, notes | Yes | — | |
| Summaries, intelligence JSON, sections | Yes | — | Large JSON in PG `JSONB`; optional TOAST |
| Search indices (FTS) | Rebuild in PG or use `pg_trgm` / external search | local FTS optional for offline read | **Decision:** see §5 |
| **`usage_event`** (metering) | Yes (append) | outbox queue until uploaded | Server aggregates for billing |
| Settings (non-secret prefs) | Yes | — | Secrets still keychain-local where required |
| **`recording.encrypted_path`**, file checksums | Yes **metadata only** | **File bytes** | Path is local filesystem; cloud stores path string + optional `device_id` |
| Audio / video / waveform assets | No (default) | **Yes** | Optional future “upload to S3” is **explicit** opt-in, not Phase 2 default |

**Invariant:** Anything required for **FTS semantic parity**, **billing**, **multi-device**, or **support** lives in Postgres. Blob media is optionally **referenced** (`local_uri`, `file_id`, `size_bytes`, `checksum`) but not replicated unless a separate product decision adds cloud media.

---

## 2. Target backend shape (reference stack)

Avoid locking to one vendor in code contracts; this is the **default reference** used in diagrams:

| Concern | Reference choice | Alternative |
| --- | --- | --- |
| Database | **Supabase Postgres** (or RDS, Neon, …) | Same SQL schema |
| Auth | **Supabase Auth** or **Clerk** | Custom OIDC |
| APIs | Edge functions / small **Rust or TS** worker on **HTTPS** | Your own Nest/Axum |
| Realtime deltas | **Supabase Realtime** or **polling** | WebSocket gateway |
| Billing | **Stripe** Billing + Usage Records / Metering API | Paddle, LemonSqueezy |
| Secrets (BYOK DG key) | Encrypted column or **Vault**; never log | — |

Desktop talks to **`https://api.<your-domain>`** with **short-lived JWT** from auth; JWT carries `sub` (user id) and optional `org_id`.

---

## 3. Authentication

### 3.1 Flows

| Flow | Description |
| --- | --- |
| Sign-up / sign-in | Email magic link, OAuth (Google), or SSO (enterprise phase) |
| Device linking | Desktop receives deep link / code → exchanges for refresh token stored in OS keychain |
| Session refresh | Silent refresh when online; **read-only degraded mode** when token expired + offline (policy choice) |

### 3.2 Desktop integration

| Layer | Responsibility |
| --- | --- |
| **Rust** | Store refresh token / session handles in keychain; attach `Authorization: Bearer <access>` to sync client |
| **React** | Auth UI shells, “Sign in required to record cloud features” gates |
| **Server** | Validate JWT; issue **websocket sync tickets** if using WS |

### 3.3 Multi-device

Same user → same **`tenant_id`** (user id or org membership id). Meetings list merges by **`updated_at`** / sync version.

---

## 4. Sync engine (conceptual)

### 4.1 Pattern: **cloud-authoritative with local SQLite cache**

Recommended for Lumen:

1. **Local SQLite** = **performance + offline buffer** + encrypted cache (SQLCipher optional on cache).
2. **Postgres** = **system of record** for synced entities.
3. Every synced row carries:
   - `id` UUID (global)
   - `workspace_id` / `user_id`
   - `updated_at` timestamptz
   - **`sync_version`** or **`revision`** bigint (monotonic server-side preferred for conflict avoidance)
   - **`deleted_at`** soft delete for tombstones

### 4.2 Client write path

```
UI / Rust mutation
    → SQLite transaction (immediate UI)
    → append **sync_outbox** row { table, pk, payload_json, op, created_at }
    → background worker POST /sync/push (batch)
    → server validates entitlements + applies to Postgres → returns **`revision`**
    → client marks outbox synced + updates row revision in SQLite
```

### 4.3 Client read / pull path

```
Periodic + on websocket ping:
    GET /sync/pull?since=cursor
    → apply server changes to SQLite (LWW per `revision` or server-wins merge)
```

### 4.4 Conflict policy

**Default:** **server wins** on `revision` collision; desktop shows non-destructive “updated elsewhere” toast for rare divergences.

**Avoid** embedded CRDTs for relational meeting graph in v1—too heavy.

### 4.5 Offline

| State | Behavior |
| --- | --- |
| Offline record | Writes queue in outbox; transcript segments queue |
| Online flush | Burst upload; entitlement re-check before accepting server-side quotas |
| Long offline | `plan_snapshot.expires_at` may block **new** cloud-gated transcription until refresh |

---

## 5. Search across cloud + local

| Option | Tradeoff |
| --- | --- |
| **A: Server-side Postgres FTS / search service** | Consistent multi-device | Latency |
| **B: Local FTS5 rebuild from synced rows** | Fast local | divergence possible |
| **Hybrid** | Maintain local FTS rebuild from synced data; fallback “search server” when online | Recommended |

Semantic / vector search: vectors in Postgres (`pgvector`) **if** retained; embeddings computed locally or worker—either way vector row syncs except when dropped from product.

---

## 6. Subscription management (Stripe-shaped)

### 6.1 Webhooks → Postgres

| Event | Effect |
| --- | --- |
| `checkout.session.completed` | Create/update `billing_subscription`, set `sku` |
| `customer.subscription.updated` | Status `active|\|past_due|\|canceled`, period end |
| `invoice.payment_failed` | Mark `past_due`, tighten entitlements |

### 6.2 Entitlements refresh

Stripe does **not** replace **`EffectivePlanConfig` content definition** — it triggers **SKU** assignment. SKU → capability JSON either:

- static map in Edge Function, or
- row in Postgres `pricing_plan_revision` keyed by SKU version.

Desktop receives updates via **`/me/entitlements`** after login or realtime channel.

---

## 7. Usage management (metering pipeline)

Cross-reference **`04-ARCHITECTURE.md`** (`UsageLedgerPort`) and **`10`**.

### 7.1 End-to-end

```
Desktop metering event (billable_seconds, intel tokens)
       → POST /usage/ingest (authenticated, idempotent **`client_event_id`**)
       → Postgres append-only `usage_event` (duplicate key ignored)
       → nightly / streaming rollups → Stripe **Usage Records** (if SKU bills overage)
```

### 7.2 Idempotency

Every client-emitted usage row includes **`uuid`**; server unique index `(user_id, client_event_id)`.

### 7.3 Enforcement

Still **dual-layer**:

1. **Fast path:** desktop `EntitlementPort` prevents obvious abuse offline (cached limits).
2. **Authoritative:** server rejects push/sync if quotas exceeded (**hard stop** SaaS)—optional soft mode during beta.

---

## 8. Additional platform features (recommended backlog)

| Feature | Purpose |
| --- | --- |
| **Organizations / workspaces** | B2B: pooled hours, seats, admin role |
| **Admin dashboard** | Usage by member, SKU override, revoke device |
| **Device registry** | `device_id`, last_seen — limit concurrent desktops per seat |
| **Audit log** | Security-sensitive settings / export actions |
| **Feature flags** | LaunchDarkly or Postgres `feature_flag` JSON per tenant |
| **Support impersonation** | Time-limited with audit (enterprise) |
| **Data export / GDPR deletion** | Server jobs; local orphaned media cleanup UX |
| **Rate limiting** | Per-user API quotas at gateway |
| **Webhook retry DLQ** | Stripe idempotency table |

Implement in phases P-Cloud-* (see **`09-IMPLEMENTATION-PHASES.md`** update).

---

## 9. Security & compliance snapshots

| Topic | Requirement |
| --- | --- |
| **TLS** | All sync traffic pinned to modern TLS |
| **RLS** | Postgres policies: `workspace_id = current_setting('app.workspace_id')` set by Edge per request |
| **PII** | Transcript content in PG is sensitive—encrypt column at application level if needed beyond disk encryption |
| **Media** | Stays client-side reduces cloud storage HIPAA/retention obligations until upload feature exists |

---

## 10. Migration from local-first users

Ordered approach:

| Step | Action |
| --- | --- |
| M1 | Ship login; `sync_outbox`; import existing SQLite meetings → `/sync/migrate` one-time endpoint |
| M2 | Dual-write briefly (SQLite + cloud) guarded by flag |
| M3 | Cloud becomes SoT; local is cache only |

Document rollback: export SQLite ZIP before migrate.

---

## 11. Open decisions

| ID | Topic | Options |
| --- | --- | --- |
| CD-1 | Search primary | Postgres vs Typesense/OpenSearch vs hybrid |
| CD-2 | Voice embeddings sync | PG `bytea` vs drop cross-device voice until local-only |
| CD-3 | EU residency | Dedicated Supabase EU project vs `EU-only` tenant flag |

---

## 12. Document map (keep these aligned)

| Doc | Update focus |
| --- | --- |
| `00-CHARTER.md` | Cloud SoT principle |
| `03-USE-CASES.md` | UC-08 sign-in / multi-device |
| `04-ARCHITECTURE.md` | `SyncPort`, cloud-first metering |
| `docs/03-ARCHITECTURE.md` | §15 Phase 2 cloud plane |
| `docs/04-DATABASE.md` | Postgres primary, SQLite cache |
| `05-DATA-MODEL.md` | `sync_outbox`, server schema parity |
| `06-SETTINGS-AND-UX.md` | Account + data location copy |
| `09-IMPLEMENTATION-PHASES.md` | Cloud track C0–C3 |
| `10-*` | Usage ingest + Stripe coupling |
| `08-RISKS-*` | Sync conflict, breach, outage |
