# Architecture (provider-agnostic; Deepgram adapter v1)

This refines **`docs/03-ARCHITECTURE.md`** for Phase 2.

---

## 1. Architectural goals

1. **Invertibility** — swap Deepgram adapter for another implementing same ports without touching Pulse React beyond registry wiring.
2. **Security** — minimize secret dwell time inside JS realms; abide `02-ENGINEERING_BEST_PRACTICES §4`.
3. **Isolation** — domain types live in **`packages/core/src/ports/`** even if duplication exists temporarily alongside existing TS types (`sync plan TBD`).
4. **Thin IPC** — Tauri commands return references + statuses, not gigantic JSON blobs (> threshold → write temp sidecar artifact path or pagination).
5. **Subscription-ready modularity** — **metering**, **entitlements**, and **retail-plan parameters** are **not** scattered `if tier == \"pro\"` branches. They resolve through **`EffectivePlanConfig`** (see **`BillingConfigPort`** in §2 & §5) sourced from layered config (`defaults` ← **remote/policy** ← **Stripe/subscription resolver** ← optional BYOK override). Implements the economics assumptions in **`10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md`** without hardcoded prices in app logic.
6. **Cost-aware orchestration** — before any billable vendor call, **`EntitlementDecision`** gates or routes (model tier, diarization on/off, which intelligence jobs run). Adapters remain dumb; policy lives in **`BillingOrchestration`** adjacent to **`TranscriptionOrchestrator`**.
7. **Cloud system of record** — application rows that represent user-visible state **replicate to managed Postgres**; desktop SQLite holds cache + **`sync_outbox`**. **Media bytes never sync by default.** Full contract: **`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`**.

---

## 2. Core ports (conceptual Rust or TS pseudocode omitted here—spec only)

Define **capabilities** distinctly:

### `TranscriptionPort`

Responsibilities:

- `begin_session(config) -> SessionHandle`
- `push_pcm_frame(frame)`
- `end_session() -> FlushReport`
- Event channel: `{PartialTranscriptEvent | FinalUtteranceEvent | VendorDiagnosticEvent}`
- Capability flags: `{ streaming_diarization, detect_language }`

### `BatchTranscriptionPort` (optional fused or separate trait)

Single file ingestion post-stop for intelligence features not streaming-safe.

### `MeetingIntelligencePort`

Input: finalized audio artifact path + normalization parameters.

Output: structured `MeetingIntelligenceBundle`:

```text
summaries: Vec<DeepgramSummaryV2-ish>
topics: SegmentTopic[]
sentiments: ParagraphSentimentAgg[]
entities: RecognizedEntity[]
intents?: IntentDetection[]
diarization_debug?: SpeakersTimeline
vendor_raw: serde_json::Value (immutable archive)
vendor_request_ids: [...]
warnings: CapabilityWarning[]
```

### `SecretsPort`

Rust-only `resolve_api_key(provider_id)`

### `SyncPort` *(cloud database replica)*

- `push_pending(outbox_batch) -> Ack { revision_cursor }`
- `pull_since(cursor) -> ChangedRowSet`

Encapsulates transport (HTTPS + optional realtime). **Invariant:** merges never overwrite newer server **`revision`** with stale client payloads.

### `EntitlementPort` *(subscription-ready; MVP can be stub / local-dev “unlimited”)*

Input: `{ tenant_or_user_id, capability: StreamStart | IntelligenceJob(model), provisional_estimate?, locale }`.

Output:

```text
Decision = Allow | Deny { reason_code, retry_after_secs? }
            | Route { transcription_profile_id, intelligence_flags_subset }
BudgetHint = { included_streaming_seconds_remaining?, overage_allowed, max_concurrency }
```

- **`transcription_profile_id`** maps **only** to a **purely technical** bundle (Deepgram query template: model family, streaming vs finalize, additive $/min features). **Pricing** attaches to bundles via remote config keyed by SKU—**not hardcoded constants in Rust**.

### `UsageLedgerPort` *(append-only usage facts)*

- `record_stream_interval(tenant_id, meeting_id, billable_seconds, model_profile_id)`
- `record_intel_tokens(tenant_id, meeting_id, feature, input_tokens, output_tokens)`

Backed by **`usage_event`** in **PostgreSQL authoritative store** via **`/usage/ingest`**; SQLite holds **durably queued outbound rows** pending upload (see **`05-DATA-MODEL.md`** §7–§9, **`11-…md` §7**).

### `BillingConfigPort` *(read-only facade over merged config sources)*

| Source | Holds | Typical update cadence |
| --- | --- | --- |
| `defaults.toml` / embedded JSON | safe fallbacks | ship with app |
| Remote config manifest (CDN/backoffice) | **SKU → entitlement limits**, **`model_profiles`**, feature flags | hours–days |
| **Platform API + Postgres** (authoritative) | **subscription → SKU**, trial/revocation, **`EffectivePlanConfig` revision**, RLS tenancy | realtime + webhooks |

The **`BillingConfigPort`** production implementation resolves **preferentially from the authenticated `/me/entitlements`** (Postgres-backed), with CDN manifest as optional overlay for **`model_profiles`** static definitions only.

Merged output: **`EffectivePlanConfig`** exposing:

```text
max_streaming_hours_per_month: Option<f64>
included_intel_units: {...}           // normalized “credits”, not USD in client
allowed_model_profiles: Vec<Id>
intelligence_allowlist: FeatureFlags // topics, sentiment, …
vendor_concurrency_budget: u32       // stay under Deepgram concurrency for account
cost_routing_strategy: PreferCheapestEligible | PreferQuality | FixedProfile(Id)
overage_policy: Block | Warn | MeterToStripe | …
```

**Rule:** no subscription prices or Deepgram vendor $/minute values need to compile into the desktop binary—the app needs **identifiers + quotas** only. Finance maintains numbers in **`10`** and your billing system; engineers maintain **profiles** and **`SKU → profile map`** in remote config JSON schema.

---

## 3. Placement decision matrix (closes charter D-1)

| Option | Pros | Cons |
| --- | --- | --- |
| **A: Rust orchestrates websocket** | Matches secret locality; eliminates extra hop | Must implement backoff + audio encode (Opus/container) parity |
| **B: Dedicated micro sidecar official SDK** | Faster integration; leverages maintained SDK churn | Secrets bridging risk; extra process latency |
| **C: Mixed** Rust streams bytes; lightweight sidecar proxies only JSON parse | Separation of parsing concerns | More moving parts |

**Recommendation (provisionally A)** if encoding story is sane; spike validates.

Revert note: Spike choosing B is acceptable if schedule pressure outweighs secrecy elegance—then **enforce localhost token** + ephemeral port like today’s FastAPI bridging pattern.

---

## 4. Data flow diagrams

### 4.1 Live path

```
AudioEngine (Rust cpal mixer)
       │ frames
       ▼
BillingOrchestration::pre_stream_gate(EntitlementPort, BillingConfigPort)
       │ Decision::Allow Route{ profile … }  OR Deny → UI toast + no vendor socket
       ▼
TranscriptionOrchestrator (Rust)
       │ binary audio + session params (derived from Route profile id)
       ▼
DeepgramStreamingAdapter (or sibling adapter implementing same trait)
       │ JSON events (tokio recv)
       ▼
TranscriptReducer (Rust) — merges partial segments, aligns word timing
       │ normalized segment rows + meter ticks (billable_seconds since last flush)
       ▼
UsageLedgerPort.record_stream_interval (async/batched; fail-soft with local queue)
       ▼
DbWriter (SQLite) + selective Tauri emits for UI responsiveness
```

### 4.2 Post-stop enrichment path

```
FinalAudioPath (+ encryption metadata)
       ▼
BillingOrchestration::intel_jobs_allowed() → trimmed feature bundle per SKU + remaining credits
       ▼
JobQueue (Rust background thread pool)
       ▼
BatchTranscription+Intelligence Adapter (Deepgram prerecord REST)
       ▼
Bundle Validator (schema version + truncation checks)
       ▼
UsageLedgerPort.record_intel_tokens (per succeeded job)
       ▼
Persistence (JSON artifact + FTS fields)
```

---

## 5. Modular configuration & “three ledgers” (implementation invariant)

Echoing **`10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md`**:

| Ledger | Software responsibility |
| --- | --- |
| Customer subscription | Stripe (or Paddle, etc.) — owns **SKU** |
| Vendor spend | Deepgram account credits—**auto-load** orthogonal to SKU |
| **Internal entitlement & usage** | Lumen **`BillingOrchestration` + `UsageLedgerPort`** — authoritative rows in **Postgres** |

The desktop persists **Ledger C** facts locally until **`/usage/ingest`** ACK; servers own aggregation & Stripe metering (**`11-…md` §7**). Entitlements load from **`/me/entitlements`** (Postgres), not solely CDN.

- **`LocalDevEffectivePlan`** — YAML / env overrides for unrestricted engineering.
- **`RemoteSnapshotCache`** — last-known-good JSON fused with login response (`revision`, `expires_at`).
- **`Fail-closed`** when snapshot expired + offline beyond grace window for **cloud transcription** paths.

Deepgram **`model_profiles`** (IDs only) exemplify configurability:

```json
{
  "nova3_mono_stream_diarization": {
    "vendor": "deepgram",
    "streaming_query_template": "?model=nova-3&…",
    "add_ons_streaming_usd_anchor_id": "diarization"
  }
}
```

`usd_anchor_id` is **analytics metadata** for dashboards—**never** authorize spend in-client from USD strings.

---

## 6. Modularity checklist (code review gate)

Before merging vendor or UI features ask:

| # | Check |
| --- | --- |
| 1 | Can we add an intelligence flag without touching adapter binary protocol? *(should touch only config + normalization)* |
| 2 | Can we change SKU limits without rebuilding Rust? *(remote config boundary)* |
| 3 | Is every billable pathway preceded by entitlement + emitting a usage event? |
| 4 | Is BYOK just another **`SecretsPort` + entitlement policy** branch? |

---

## 7. Adapter registry sketch

YAML or Rust match:

```
registry:
  transcription:
    deepgram: DeepgramStreamingAdapter::new(...)
  intelligence:
    deepgram_batch: DeepgramPrerecordedAdapter::new(...)
```

Alternate provider becomes `assembly_ai_stream.rs` conforming trait.

---

## 8. Event model (Rust → React)

Maintain existing **Tauri emit** ergonomics (`transcript_partial`, …) but **freeze payload v2**:

| Event | Minimal payload |
| --- | --- |
| `tg_partial` | `{ meetingId, text, span?, seq }` |
| `tg_final` | `{ meetingId, segmentId, speakerId?, words[] }` |
| `intel_progress` | `{ meetingId, stage, pct? }` |
| `intel_complete` | `{ meetingId }` reload prompt |

Deprecation path: coexist behind feature flag Phase 2 week 1→3.

---

## 9. Error taxonomy (cross-layer alignment)

Structured error codes surfaced to UI (`DeepgramConcurrencyLimit`, `DeepgramMalformedAudio`, …). Avoid leaking raw upstream JSON stacks to user string.

Logging: `[lumen-dg]` prefix per internal logging guide.

---

## 10. Module mapping (anticipated file layout)

Rust (`apps/desktop/src-tauri/src/`):

```
billing/
  mod.rs                       # façade
  entitlement.rs               # EntitlementPort impls (stub | remote JWT | Postgres snapshot)
  config_merge.rs             # merges bundled defaults + /me/entitlements JSON
  usage_ledger.rs              # persists local queue + ACK from /usage/ingest
sync/
  port.rs                     # SyncPort traits
  outbox.rs                   # drain sync_outbox, retry policy
  client.rs                   # HTTPS / WS transport
transcription/
  port.rs                     # traits
  orchestrator.rs             # sequencing (+ calls billing pre-gate hooks)
  deepgram_stream.rs          # adapter
  deepgram_prerecord.rs       # enrichment
  reducer.rs                   # unify partial semantics
jobs/
  intelligence_job.rs          # enqueue & cancellation
config/
  defaults/                    # versioned bundled JSON schemas for SKU + model_profiles (optional cargo embed)
```

TypeScript additions:

```
packages/core/src/ports/transcription.ts (if consolidating)
apps/desktop/src/lib/transcription/normalizeVendor.ts (optional)
```

**Note:** Repo today may diverge — adjust names to avoid collision with legacy `transcription/` folder; optionally branch module as `speech/` temporarily.

---

## 11. Consistency checkpoints (developer guide cross-file)

Changing event payload mandates updates to:

| Side | Artefact |
| --- | --- |
| Rust emit structs | Serializer names |
| React listeners | Interfaces |
| Any persistence mirror | serde_json schema doc |

---

## 12. Extensibility cookbook (future vendor)

Implement:

1. `StreamingAdapterTrait`
2. Map vendor JSON → `NormalizedWord`
3. Add tests with golden vendor fixture JSON dirs
4. Register + settings UI row

Expect **≤ 400 LOC** adapter-only addition if reducer generic.

---

## References (Phase 2)

- Economics & metering narrative: **`10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md`**
- Persisted analytics events: **`05-DATA-MODEL.md`** §7–§9
- Cloud DB, auth, Stripe, sync: **`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`**
