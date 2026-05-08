# Product specification deltas (Phase 2 vs current `docs/02-SPECIFICATION.md`)

This document translates **architecture & product commitments** affected by migrating to Deepgram-first flows.

---

## 1. Sections impacted

| Spec section | Status | Phase 2 behavior |
| --- | --- | --- |
| §3.1 Recording | **Mostly unchanged** | Still Rust-owned capture; waveform & encryption persist |
| §3.2 Live transcription | **REPLACE engine** | Cloud streaming STT replaces faster-whisper path for default SKU |
| §3.3 Speaker ID | **REGRESS → PARTIAL RESTORE later** | Cloud diarization labels only; biometric cross-meeting match deferred |
| §3.4 Summarization | **REPLACE modality** | Template-driven LLM summaries removed for Phase 2 default; substituted by Deepgram Intelligence + pragmatic UI adaptations |
| §3.5 AI provider configuration | **SIMPLIFY THEN EXTEND** | Strip Whisper/model download keys; Deepgram-centric until second adapter arrives |
| §3.6 Search | **EXTEND SCHEMA** | Transcript FTS remains; embeddings may degrade until alternative |
| §3.9 Insights | **PIVOT SOURCE** | Use topics/sentiment/entities intents instead of LLM JSON scaffolding |

---

## 2. Detailed requirement remapping

### R-2.x Live transcription

| ID | Legacy expectation | Phase 2 note |
| --- | --- | --- |
| R-2.1 | `<2 s` local, `<1 s` cloud alternate | Maintain cloud target; latency now vendor/network bound |
| R-2.2 | Streaming partial hypotheses | Map Deepgram `is_final`/interim events to pulse UI |
| R-2.3 | Lang auto-detect + override | Respect Deepgram `language`/`detect_language` capabilities; degrade gracefully where intelligence requires English-only |
| R-2.4 | Bengali-heavy code-switch | **Risk**: cloud path may degrade vs Whisper-large bilingual—document user expectation |
| R-2.5 | Word timestamps | Use Deepgram words array when emitted; unify to `[start_ms,end_ms]` domain model |

### R-3.x Speakers

| ID | Legacy | Phase 2 |
| --- | --- | --- |
| R-3.1 | pyannote on-device | **Replace** with Deepgram `diarize=true` (model-dependent path) |
| R-3.2 | Rename Speaker_N | Preserve UI affordance; labels stored per-meeting row |
| R-3.3 | Embedding store matching | **Deferred** (`08-RISKS-AND-EDGE-CASES.md`) |
| R-3.4 | Confidence-based auto labeling | Approximate via diarization confidence where present |
| R-3.5 | Merge speaker clusters | Adapt to merge ephemeral cluster IDs |

### R-4.x Summaries

Legacy: LLM emits structured sections + anchored timestamps referencing transcript.

Deepgram summarize v2 emits **single `short` summary** spanning whole audio—not sectioned.

Phase 2 **options** (choose one globally per product—you can evolve):

| Option | UX | Complexity |
| --- | --- | --- |
| **F1 Minimal** | Show `summary.short`; drop template selector | Lowest |
| **F2 Tabs** | “Overview” (`short`) + “Topics” (`topics segments`) + “Sentiments” aggregates | Medium |
| **F3 Compose** | Use topics + entities to synthesize Markdown client-side deterministic layout (no cloud LLM) | Medium-low |
| **F4 Hybrid (Phase 3+)** | Optional paid LLM re-rank/expansion offline | Highest |

Recommendation: Ship **F2 + partial F3** (deterministic templating purely client-side).

**R-4.3 timestamp anchoring** — Intelligence segments often reference spans or word offsets; derive synthetic anchors linking to transcript times.

---

## 3. Non-functional shifts

### Privacy stance

Previously: “everything local feasible.” Phase 2 default: explicit **online processing acknowledgment**.

### Offline

Recording may continue offline buffering, but transcription requires queueing until reconnect—new **“Pending sync”** state.

---

## 4. Acceptance checklist (QA-oriented)

| # | Scenario |
| --- | --- |
| AC-1 | User without API key sees gated record state with onboarding CTA |
| AC-2 | Network drop mid-live session surfaces retry + preserves partial finals |
| AC-3 | Completed meeting persists transcript + attachments + intelligence JSON |
| AC-4 | Non-English meeting with intelligence toggles gracefully degrades (warnings displayed) |

---

## 5. Documentation debt after merge

Update:

- `docs/02-SPECIFICATION.md` (mark superseded clauses or annotate Phase 2 branch)
- `docs/03-ARCHITECTURE.md` diagram removing Python Whisper default (or annotate optional)

Per guide `01-DEVELOPER_GUIDE §8`.
