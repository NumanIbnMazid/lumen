# Data model & persistence (Phase 2)

Extends **`docs/04-DATABASE.md`** with Deepgram-derived artifacts—actual migrations land in Rust during implementation.

---

## 1. Principles

| Goal | Means |
| --- | --- |
| Query speed | FTS on transcript text + optional topic labels denormalized |
| Forensics | Persist **immutable raw vendor envelope** tied to Deepgram metadata request id |
| Migration safety | additive columns + defaulted NULLs |

---

## 2. Minimal new entities

### 2.1 `meeting_intelligence`

| Column | Type | Notes |
| --- | --- | --- |
| `meeting_id` | TEXT PK FK | |
| `schema_version` | INTEGER | Bump when normalization mapping changes |
| `provider` | TEXT | `'deepgram'` |
| `raw_response_path` | TEXT | Encrypted adjunct file optional if JSON huge |
| `raw_response_json` | TEXT NULL | Inline fallback when small |
| `summary_short` | TEXT NULL | From `results.summary.short` |
| `summary_result` | TEXT NULL | `success`/`failure` |
| `warnings_json` | TEXT NULL | verbatim warnings array subset |
| `topics_json` | TEXT NULL | normalized segments [{text,start_word,end_word,topics}] |
| `sentiment_json` | TEXT NULL | structure per Deepgram prerecord docs |
| `intents_json` | TEXT NULL | optional |
| `entities_json` | TEXT NULL | optional |
| `created_at` | INTEGER | unix ms |

**Index:** FTS virtual table bridging via triggers or denormalized `topic_labels_csv`.

### 2.2 Extend `meetings`

| Column | Type | Purpose |
| --- | --- | --- |
| `transcription_backend` | TEXT | `'deepgram'`/`future`/`offline-queue` |
| `transcription_status` | TEXT | `streaming|paused_offline|error|completed` |

### 2.3 Extend `transcript_segments` (if granular word store needed)

Potential `deepgram_words_json` for round-trip fidelity; avoid duplicating gigantic arrays if raw archive exists—document space tradeoff decision per meeting length distribution.

---

## 3. Consistency rules

When partial streaming produces segments merging with batch reconcile:

1. Maintain **immutable streaming history** optionally in ancillary table `segment_history` (**optional** MVP off).
2. Final authoritative version flagged `authority='deepgram_finalize'` replacing provisional rows OR soft-merge textual diff surfaced to user.

Recommendation MVP: overwrite rolling segments keyed by provisional ids with merge log only in diagnostics file.

---

## 4. Search impacts

Topics may need **SQLite FTS supplementary** inserts on completion job.

Semantic vector search degrade: if embeddings absent, degrade UI gracefully (badge “Semantic search paused”).

---

## 5. Export formats

Reuse export pipeline layering:

```
Transcript plaintext
Insights Markdown appendices (topics bullets)
(Optional) attach raw_redacted_vendor.json zipped for enterprise user
```

---

## 6. Migration ordering

```
M1 CREATE meeting_intelligence
M2 ALTER meetings add columns nullable
M3 (optional) word-level extension
M4 entitlement + usage scaffolding (see §7)
M5 CREATE sync_outbox + optional server_revision/pending_sync columns (see §9)
M6 Postgres DDL in platform repo mirroring synced entities + RLS (+ deploy separate from desktop)
```

All backward compatible until legacy reader removed (desktop); server migrations versioned independently.

---

## 7. Subscription & metering scaffolding (configurable, modular)

Aligns with **`04-ARCHITECTURE.md`** ports, **`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`**, and **`10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md`**. **Postgres holds canonical rows**; SQLite mirrors snapshot + outbound queue for offline.

### 7.1 `plan_snapshot` (effective entitlements cache)

**Authoritative:** server `profiles`/`entitlements` table (name TBD). **Local** denormalized row per **workspace or user**.

| Column | Type | Notes |
| --- | --- | --- |
| `tenant_id` | TEXT PK | e.g. stable device+account id pre-auth |
| `sku` | TEXT | `free` / `starter` / `pro` … from billing system |
| `config_version` | INTEGER | bump when remote manifest changes |
| `effective_json` | TEXT NOT NULL | **`EffectivePlanConfig`** JSON (limits, allowlists, model profile ids) |
| `fetched_at` | INTEGER | unix ms |
| `expires_at` | INTEGER NULL | fail-closed grace for offline |
| `signature` | TEXT NULL | optional Ed25519 of manifest for tamper detection |

**Rule:** UI derives **visible toggles** by intersecting **`effective_json.intelligence_allowlist`** with vendor capability — not from unbounded local settings when subscription mode is on.

### 7.2 `usage_event` (append-only ledger facts)

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT PK | uuid |
| `tenant_id` | TEXT | |
| `meeting_id` | TEXT NULL | |
| `kind` | TEXT | `stream_seconds` \| `intel_tokens` \| `prerecord_seconds` |
| `model_profile_id` | TEXT | links to config registry, not raw vendor string |
| `quantity` | REAL | seconds or token count per `kind` convention |
| `input_tokens` | INTEGER NULL | intelligence |
| `output_tokens` | INTEGER NULL | intelligence |
| `feature` | TEXT NULL | `summarize` \| `topics` \| … |
| `created_at` | INTEGER | device clock |
| `sync_state` | TEXT | `pending_local` \| `uploaded` — Postgres row is authoritative after ingest ACK |

Monthly rollups for UI can be **materialized view** or nightly summary table—keep raw events for disputes.

**Server twin:** duplicate append-only **`usage_event`** in Postgres keyed by **`client_event_id`** UNIQUE `(user_id, client_event_id)`.

### 7.3 Remote config manifest (optional local cache)

Optional table `billing_config_cache (key TEXT PK, json TEXT, etag TEXT, updated_at INTEGER)` for CDN-fetched **SKU → limits** / **model_profiles** documents when you do not embed everything in `plan_snapshot`.

### 7.4 Privacy

Usage events contain **no raw audio** — only derived counts and internal profile ids.

---

## 8. Implementation note

**Do not** encode retail prices or USD/GBP amounts in SQLite for authorization—only **quota integers** and **feature allowlists**. Monetary planning stays in **`10`** and your payment provider.

---

## 9. Sync outbox & revision columns (SQLite client)

Required for **`SyncPort`** (**`04-ARCHITECTURE.md`**, **`11-…md` §4**).

### 9.1 `sync_outbox`

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT PK | uuid |
| `entity` | TEXT | `meeting` \| `transcript_segment` \| … |
| `entity_id` | TEXT | UUID |
| `operation` | TEXT | `upsert` \| `delete` |
| `payload_json` | TEXT | Server-validated subset |
| `created_at` | INTEGER | |
| `attempt_count` | INTEGER | backoff |
| `last_error` | TEXT NULL | debug |

Drain → `POST /sync/push` batch; on success DELETE or mark **`sent_at`**.

### 9.2 Per-entity reconciliation (recommended)

Every synced dominant table carries:

| Column | Type | Notes |
| --- | --- | --- |
| `server_revision` | INTEGER NULL | Cursor from last successful ACK |
| `pending_sync` | INTEGER | 0/1 dirty flag |

**Media exception:** **`recording`** row syncs **`encrypted_path`**, **`duration_ms`**, **`checksum_sha256`** — blob never uploaded Phase 2.

### 9.3 Server Postgres schema parity

Maintain **same logical columns** (`docs/04-DATABASE.md`) for synced entities plus:

- **`workspace_id`** (or `tenant_id`) for RLS
- **`revision`** BIGINT **defaults from server sequence**
- Standard audit columns (`created_at`, `updated_at`, optional `deleted_at`)

FTS on server: regenerate from text columns or replicate client strategy (**`11-…md` §5**).
