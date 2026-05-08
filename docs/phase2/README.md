# Phase 2 — Deepgram-first transcription & intelligence

This folder holds the **design and implementation plan** for rebuilding Lumen’s transcription and downstream “meeting understanding” flows around **Deepgram**, with clear extension points for other providers later.

It is written to satisfy:

- **`docs/guides/01-DEVELOPER_GUIDE.md`** — phased work, reversible steps, brief/spike mindset for risky integrations.
- **`docs/guides/02-ENGINEERING_BEST_PRACTICES.md`** — security baseline, layered testing, trunk-friendly scope.
- **`docs/03-ARCHITECTURE.md`** — hexagonal / ports & adapters, thin IPC, Rust owns secrets where applicable.

**Important:** Documents here are **authoritative for Phase 2 planning**. When implementation starts, either add a matching `briefs/NNNN-*.md` per project convention or treat `00-CHARTER.md` + `09-IMPLEMENTATION-PHASES.md` as the approved brief analogue.

**Subscription / COGS modular design** is threaded through **`04-ARCHITECTURE.md`** (§2, §4–§6), **`05-DATA-MODEL.md`** §7–§9, **`06-SETTINGS-AND-UX.md`** §1.0, and quantified in **`10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md`**. **Cloud Postgres as system of record** (synced data only; media stays local) plus auth, Stripe, and metering transport: **`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`**.

---

## Reading order

| Order | Doc | Purpose |
| --- | --- | --- |
| 1 | [`00-CHARTER.md`](./00-CHARTER.md) | Goals, non-goals, conflict resolution vs current spec |
| 2 | [`01-DEEPGRAM-RESEARCH.md`](./01-DEEPGRAM-RESEARCH.md) | Capability matrix & API facts (with links) |
| 3 | [`02-PRODUCT-SPEC-DELTA.md`](./02-PRODUCT-SPEC-DELTA.md) | What changes vs `docs/02-SPECIFICATION.md` |
| 4 | [`03-USE-CASES.md`](./03-USE-CASES.md) | User journeys & acceptance notions |
| 5 | [`04-ARCHITECTURE.md`](./04-ARCHITECTURE.md) | Ports, layering, Rust/TS boundaries, adapter registry |
| 6 | [`05-DATA-MODEL.md`](./05-DATA-MODEL.md) | Persistence for transcripts + intelligence payloads |
| 7 | [`06-SETTINGS-AND-UX.md`](./06-SETTINGS-AND-UX.md) | Settings surface, onboarding, transparency |
| 8 | [`07-BRAINSTORM-FEATURES.md`](./07-BRAINSTORM-FEATURES.md) | Product ideas leveraging Deepgram + current UI affordances |
| 9 | [`08-RISKS-AND-EDGE-CASES.md`](./08-RISKS-AND-EDGE-CASES.md) | Failure modes, billing, latency, locale |
| 10 | [`09-IMPLEMENTATION-PHASES.md`](./09-IMPLEMENTATION-PHASES.md) | Ordered delivery plan with milestones |
| — | [`QA-SCRIPT-MVP.md`](./QA-SCRIPT-MVP.md) | Manual QA checklist for first RC |
| 11 | [`10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md`](./10-SUBSCRIPTION-UNIT-ECONOMICS-AND-METERING.md) | Deepgram COGS, retail plan examples, margins, metering & “auto-buy” reality |
| 12 | [`11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md`](./11-CLOUD-DATABASE-SYNC-AUTH-SUBSCRIPTION.md) | Cloud Postgres SoT, sync outbox, auth, Stripe, usage ingest, ops backlog |

---

## External references (maintain alongside this folder)

Primary Deepgram entry points consulted for this planning pass:

- [Audio Intelligence getting started](https://developers.deepgram.com/docs/audio-intelligence)
- [STT intelligence feature overview (table)](https://developers.deepgram.com/docs/stt-intelligence-feature-overview)
- [Summarization (`summarize=v2`)](https://developers.deepgram.com/docs/summarization)
- [Speaker diarization](https://developers.deepgram.com/docs/diarization)
- [Topic detection](https://developers.deepgram.com/docs/topic-detection)
- Documentation indices: [`llms.txt`](https://developers.deepgram.com/llms.txt), [`llms-full.txt`](https://developers.deepgram.com/llms-full.txt)

Capabilities and constraints **change** — before coding, re-check the upstream pages for streaming vs prerecorded support per model.
