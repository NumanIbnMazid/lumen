# Implementation phases (plan-wise, buildable increments)

Each phase ends with **working software** (Developer Guide §1.3). Estimates are indicative engineering days for a single mature contributor—adjust.

Legend: **D** = dependency on prior phase.

---

## Phase 0 — Foundations & spike (2–4 D)

**Goal:** Prove Deepgram streaming + prerecord intelligence on **synthetic + one real Lumen capture file** outside main app loop.

Tasks:

| ID | Task | Output |
| --- | --- | --- |
| P0-1 | Create `spikes/deepgram-phase2-ws/` Cargo or Python throwaway | runnable script + README |
| P0-2 | Validate model permutations: streaming diarization vs not | matrix table |
| P0-3 | Record raw JSON fixtures (redacted) into `fixtures/deepgram/` | golden files |
| P0-4 | Measure median partial latency under good Wi-Fi | numeric note in spike README |

Exit criteria: Go/No-Go decision recorded; **D-1 placement** chosen with one paragraph rationale.

---

## Phase 1 — Ports & types (2–3 D) **D: P0**

**Goal:** Introduce provider traits + domain normalization **without** deleting legacy path yet (parallel operation behind feature flag).

Tasks:

| ID | Task |
| --- | --- |
| P1-1 | Add `NormalizedWord`, `UtteranceSegment`, `MeetingIntelligenceBundle` types (Rust) |
| P1-2 | Mirror minimal TS types for UI if not using codegen yet |
| P1-3 | Define error enum + `CapabilityWarning` bridging |
| P1-4 | Feature flag `deepgram_transcription_enabled` (compile-time or runtime) |
| P1-5 | Sketch Rust types `EffectivePlanConfig`, `ModelProfileId`, `EntitlementDecision` (+ JSON schema file) consumed by **`04-ARCHITECTURE.md`** ports |

Exit: Unit tests compile-only for trait fake impl (`MockTranscriber`).

---

## Phase 2 — Database migration (1–2 D) **D: P1**

**Goal:** Persist new columns/tables with safe defaults.

Tasks:

| ID | Task |
| --- | --- |
| P2-1 | SQL migration `meeting_intelligence` + `meetings` extra columns |
| P2-2 | Repository insert/get paths + tests |
| P2-3 | Size guard policy for storing raw JSON inline vs adjunct file |
| P2-4 | Migrations for **`plan_snapshot`** + **`usage_event`** per **`05-DATA-MODEL.md` §7** |
| P2-5 | Seed `LocalDevEffectivePlan` row (unlimited or dev cap) for engineers |

Exit: Existing app still launches; migrations idempotent.

---

## Phase 2b — Billing façade & usage hooks (2–5 D) **D: P2**

**Goal:** Wire **modular** billing orchestration **before** live Deepgram spend—no-op / stub path must reach production quality.

| ID | Task |
| --- | --- |
| P2b-1 | Implement `billing/` module: `config_merge`, `usage_ledger`, `entitlement` stub (`AlwaysAllow` + `FromSnapshot` variant) |
| P2b-2 | Unit tests: deny path blocks `TranscriptionOrchestrator::start` without opening vendor socket |
| P2b-3 | Emit usage rows on **simulated** stream intervals (integrate with mock transcription loop before P4) |
| P2b-4 | Document remote manifest JSON schema in `docs/phase2/schemas/` (add file when first cut exists) |

Exit: Feature flag can run full record UI with **zero cloud** but ledger rows prove instrumentation.

---

## Phase 3 — Orchestrator skeleton (3–5 D) **D: P1,P2,P2b**

**Goal:** Stateful session machine independent of Deepgram specifics.

Tasks:

| ID | Task |
| --- | --- |
| P3-1 | Implement streaming session struct (pause/resume, seq ids) |
| P3-2 | Emitter bridge to legacy Tauri event names initially (avoid huge React churn Week 1) |
| P3-3 | Cancellation + Drop safety for websocket/stream handle |
| P3-4 | Call **`BillingOrchestration::pre_stream_gate`** before adapter connect; mid-session periodic usage flush |

Exit: Simulate events with Mock adapter powering Pulse UI shadows (feature flag gated internal build).

---

## Phase 4 — Deepgram streaming adapter (5–9 D) **D: P0,P3**

**Goal:** Replace mock with live vendor line.

Tasks:

| ID | Task |
| --- | --- |
| P4-1 | Encode / chunk audio per Deepgram requirements (research exact container in spike) |
| P4-2 | Parse transcripts into reducer |
| P4-3 | Optional streaming diarize mapping |
| P4-4 | Retry/backoff policy table implementation |
| P4-5 | Exhaustive instrumentation `[lumen-dg]` |

Exit: Live meeting produces stable segments in SQLite under flag.

---

## Phase 5 — Prerecord intelligence job (4–7 D) **D: P2,P2b,P4**

**Goal:** Post-stop REST call bundling toggled features **after entitlement trim** (`EffectivePlanConfig.intelligence_allowlist` ∩ remaining token/second budgets).

Tasks:

| ID | Task |
| --- | --- |
| P5-0 | **`BillingOrchestration::intel_jobs_allowed`** computes final feature subset + records pre-job estimate |
| P5-1 | Build query param matrix from **resolved** prefs (user prefs ∩ entitlement allowlist ∩ model support) |
| P5-2 | Merge warnings into UI model |
| P5-3 | Normalize topics/sentiment/entities into DB JSON columns |
| P5-4 | Progress event channel |

Exit: Completed meeting shows intelligence panels (English sample).

---

## Phase 6 — React integration (4–8 D) **D: P4,P5**

**Goal:** User-visible surfaces consistent with `06-SETTINGS-AND-UX.md`.

Tasks:

| ID | Task |
| --- | --- |
| P6-1 | Settings UI rewrite strip legacy provider controls (scope per charter) |
| P6-2 | Session detail new **Insights** composition |
| P6-3 | Pulse indicator states |
| P6-4 | Copy + consent blocks |

Exit: Walkthrough `QA-SCRIPT-MVP.md` passes.

---

## Phase 7 — Legacy removal & hardening (4–10 D) **D: P6**

**Goal:** Delete unused Whisper/sidecar transcription + LLM summary pipeline code paths **only after** parity checklist signed.

Tasks:

| ID | Task |
| --- | --- |
| P7-1 | Remove Python endpoints / Rust invoke routes (catalog via `rg transcribe` audit) |
| P7-2 | Prune settings fields + migration for old keys |
| P7-3 | CI update: drop obsolete jobs installing HF models for transcription tests |
| P7-4 | Docs sweep (`02`, `03`, `10`, `PROGRESS.md`) |

Exit: `cargo check` + `pnpm typecheck` green; bundle size reduced measurable.

---

## Phase 8 — Provider readiness stub (1–2 D) **D: P7 optional parallel**

**Goal:** Land `NoopTranscriber` + `assemblyai-placeholder` module outline (compile-only) proving registry extensibility without full second integration.

---

## Cloud track (parallel or after P2b — detail in `11-…md`)

These phases live in a **`platform/`** repo (or equivalent) where **Postgres + HTTPS API** are deployed. Desktop work depends on stable API contracts (`/auth/*`, `/sync/*`, `/usage/ingest`, `/me/entitlements`).

### Cloud 0 — Foundations (3–7 D)

| ID | Task |
| --- | --- |
| C0-1 | Postgres project + baseline schema mirroring synced entities + RLS stubs |
| C0-2 | Auth provider wired (e.g. Supabase Auth / Clerk); JWT contract documented |
| C0-3 | Stripe webhook ingress → update `billing_subscription` / SKU rows |

### Cloud 1 — Sync protocol (5–10 D)

| ID | Task |
| --- | --- |
| C1-1 | `POST /sync/push`, `GET /sync/pull`, conflict policy **server revision wins** |
| C1-2 | Desktop `sync_outbox` drain + integration tests with fake server |
| C1-3 | Tombstones + soft-delete meetings |

### Cloud 2 — Usage & entitlements API (3–6 D)

| ID | Task |
| --- | --- |
| C2-1 | `POST /usage/ingest` idempotent store |
| C2-2 | `GET /me/entitlements` returns `EffectivePlanConfig` + **`revision`** |
| C2-3 | Optional nightly Stripe usage report job |

### Cloud 3 — Hardening (ongoing)

Rate limits, audit log, admin list-users, device revocation, EU region project split per **`11-…md` CD-3**.

**Note:** Deepgram integration (P4–P6) and Cloud 1 can proceed in parallel once **auth token** is available in desktop dev builds.

---

## Cross-phase continuous activities

| Activity | When |
| --- | --- |
| Fixture refresh | Any Deepgram doc update suspect |
| Threat modeling pass | Before P4 |
| Performance sampling | After P4 |
| Legal copy review | Before P6 beta |

---

## Dependency graph (condensed)

```
P0 ─► P1 ─► P2 ─► P2b ─┬► P3 ─► P4 ─► P5 ─► P6 ─► P7
                        │                 ▲
                        └─────────────────┘ (bundle writes after first live segments)
```

---

## Rollback strategy

| Stage | Action |
| --- | --- |
| ≤ P5 | Flip feature flag off |
| Post P7 | Maintain git tag `pre-deepgram-removal` for fast revert branch |

---

## Definition of Done (program level)

1. `QA-SCRIPT-MVP.md` complete
2. Updated top-level architecture doc references Deepgram default path
3. No critical open items in `08-RISKS-AND-EDGE-CASES.md` unresolved without explicit waivers

---

## File touch heatmap preview ( indicative )

| Area | Expected churn |
| --- | --- |
| `apps/desktop/src-tauri/src/transcription/*` | High |
| `apps/desktop/src-tauri/src/ipc/*` | Medium |
| `apps/desktop/src/hooks/useRecording*` | Medium |
| `apps/desktop/src/pages/Session*` | Medium |
| `apps/sidecar/*` | High delete / shrink |
| `apps/desktop/src/components/*Settings*` | Medium |

Precise enumeration should follow an `rg` audit at Phase 7 start.
