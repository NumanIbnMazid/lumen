# Phase 2 charter

## 1. Executive summary

**Goal:** Replace the current **local Whisper / sidecar transcription pipeline** and **multi-provider LLM summarization pipeline** (as they exist today) with a **unified Deepgram-backed** capability set for:

- **Streaming and/or batch transcription** suitable for meeting capture.
- **Speaker diarization** where Deepgram exposes it for the chosen model/path.
- **Audio intelligence outputs** aligned with Deepgram’s product (summaries, sentiment, intents, topics, entities—subject to prerecord/streaming/matrix from Deepgram docs).

Architect the solution as **vendor-agnostic ports** with a **Deepgram adapter v1**, so AssemblyAI / others can be added later without rewriting the recording UI or SQLite domain model again.

---

## 2. Alignment with project guides

### 2.1 `docs/guides/01-DEVELOPER_GUIDE.md`

- **Risky integration:** Phase 2 is explicitly high-risk (network billing, websocket lifecycle, CSP, key custody). Mandatory **Rust-side spike**: open a Deepgram websocket, pump synthetic PCM/opus-compliant audio, consume JSON until stable.
- **Reversible increments:** Removing legacy Whisper/sidecar paths happens in **explicit phases** (see `09-IMPLEMENTATION-PHASES.md`), not in one undocumented mega-commit.
- **Layering:** UI remains dumb; orchestration owns state machines; adapters own vendor JSON.
- **No silent scope creep:** Out-of-scope items are listed below and must become separate Phase 3+ tasks if reopened.

### 2.2 `docs/guides/02-ENGINEERING_BEST_PRACTICES.md`

- **Secrets:** API keys never shipped in frontend bundles; preferably **Rust keychain-backed** retrieval and either Rust-mediated HTTP/WebSocket OR authenticated loopback bridge (architecture choice locked in `04-ARCHITECTURE.md`).
- **Failure modes:** Structured errors surfaced in UI—rate limits, concurrent connection caps, malformed audio, truncated responses.

### 2.3 `docs/03-ARCHITECTURE.md` (drivers tension)

Existing drivers include **privacy-first / works offline**.

**Conflict:** Pure Deepgram default **requires internet** and sends audio outside the machine.

**Resolution for Phase 2 (pick one posture—recommended default):**

1. **Posture A — Cloud-primary (explicit consent)** **[recommended for strict user request]**  
   - First-run banner + Settings: **“Meeting audio may be processed on Deepgram’s servers when transcription is enabled.”**  
   - Optional future **Posture B** re-introduces **local Whisper** adapter when user toggles **Offline mode**.

2. **Posture B — Hybrid by default** (heavier engineering)  
   - Default local when model present; Deepgram toggle for “max speed”.  
   - **Out of Phase 2 minimum scope** unless product owner prioritizes parity.

Phase 2 charter assumes **Posture A**, with architecture **allowing Posture B** via a second adapter.

---

## 3. Scope

### In scope

- **Subscription-ready modularity (cross-cutting):** design and implement **config-driven entitlements**, **usage ledger events**, and **`model_profile` / SKU indirection** so retail plans, limits, and cost-routing strategies in **`10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md`** can change without hardcoded `if plan == …` forks across the codebase. Deepgram auto-load / Stripe ledgers remain operationally separate (**`04-ARCHITECTURE.md` §5**).
- Removing **legacy transcription + downstream summary generation** stacks as currently wired (Rust → sidecar HTTP, LLM summaries, Whisper model selectors, HF token coupling for transcription, multi-LLM template pipeline **as implemented today**) **after** parity substitute exists for MVP flows (record → transcript → recap-like view).
- **Deepgram-backed** transcription path with **streaming** where feasible for live Pulse UI.
- **Post-record enrichment** requesting **eligible intelligence flags** Deepgram exposes for prerecorded audio (summarize/topics/sentiment/intents/etc., per eligibility matrix—see `01-DEEPGRAM-RESEARCH.md`).
- **Unified persistence**: transcript segments + immutable **raw Deepgram response archive** (`request_id`-keyed JSON) + normalized columns for FTS search.
- **Settings cleanup**: remove Whisper/LLM summary controls that Phase 2 supersedes; replace with Deepgram-centric configuration (model tier, endpoints, toggles).
- Provider **ports** (+ registry) documented and stubbed non-Deepgram adapters for future insertion.
- **Cloud data plane** — **PostgreSQL** (or equivalent managed Postgres) is the **system of record** for all **synced application data** (meetings, transcripts, summaries, intelligence blobs, settings mirror, usage events, entitlements cache copies, etc.). **Audio / video / media files stay local**; only **metadata** (paths, checksums, duration) syncs. Details: **`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`**.
- **Platform services** — authentication, subscription lifecycle (webhook-driven), usage ingest, and sync transport are **in scope** as phased work alongside Deepgram; local-only mode may remain for dev/break-glass.

### Out of scope (unless explicitly reopened)

- **Cross-meeting biometric speaker recognition** parity with legacy `sqlite-vec` voice-print flow (different science + needs local audio embeddings). Planned as Phase 3+ or “Local Diarization adapter” spike.
- **Optional cloud media hosting** (uploading raw WAV/video to object storage by default)—explicit future SKU if ever offered.
- **Shipping multiple speech vendors simultaneously** beyond interface readiness (only Deepgram MVP implementation).

---

## 4. Product principles (Phase 2)

1. **Truthful modes** — UI always shows active engine (Deepgram Streaming vs Offline placeholder).
2. **One mental model** — “Transcription runs on Deepgram”; optional intelligence badges are subsets of **one response family**, not disparate features scattered in unrelated modals.
3. **Preserve Lumen metaphors** — floating recorder, timestamps, transcript ↔ playback sync, searchable archive—all remain.
4. **Forward compatibility** — any column or JSON envelope must tolerate **additive** Deepgram schema changes (`serde`/`unknown` preservation).
5. **Configurable commercial envelope** — **quotas**, **allowed model profiles**, and **feature bundles** resolve from **`EffectivePlanConfig`** (bundled defaults + cached remote overrides). Implementation must expose **stub / dev-unlimited / production-server** backends behind the same **`EntitlementPort`**.
6. **Cloud-authoritative DB** — the user’s narrative data **converges** to the cloud replica; SQLite is an **offline-capable cache** with **`sync_outbox`** semantics, not the long-term lone source of truth (**`11-…md`**).

---

## 5. Success criteria (measurable)

| ID | Metric | Target |
| --- | --- | --- |
| S-1 | Live transcript latency | Match or exceed spec `R-2.1` for cloud path (`< ~1 s` typical under good network)—measure with internal timer logs |
| S-2 | Crash-free websocket sessions | 0 orphaned sockets on pause/stop; verified by stress-stop |
| S-3 | Post-meeting enrichment | Completed job persists summary/topics/sentiment when requested and language-qualified |
| S-4 | Cost transparency | Estimated minutes & feature flags surfaced (order-of-magnitude) before user enables expensive bundles |
| S-5 | Provider swap cost | Implementing alternate provider touches **≤ 5 modules** enumerated in `09-IMPLEMENTATION-PHASES.md` |
| S-6 | Sync integrity | Pending outbox drains without permanent loss under intermittent network (retry + idempotent server) |

---

## 6. Approval gate before merge to `main`

- Deepgram spike binary / branch demonstrates stable streaming session + prerecord enrichment on **real WAV export** from Lumen.
- Legal/privacy copy reviewed (cloud processing statement).
- Rollback plan written (feature flag to disable Deepgram path).

---

## 7. Open decisions (must close before coding)

| ID | Question | Options | Owner |
| --- | --- | --- | --- |
| D-1 | Where does WebSocket client live? | Rust only / Sidecar only / Split | Arch — see `04-ARCHITECTURE.md` |
| D-2 | Summarization semantics | Deepgram short summary only vs hybrid client-side expansion | Product |
| D-3 | Voice-print future | Defer vs partial local embedding | Product |

This charter is **not** final code; it constrains Phase 2 scope and ordering.
