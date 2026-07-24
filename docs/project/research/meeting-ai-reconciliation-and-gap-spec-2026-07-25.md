# Meeting AI (live + post) — reconciliation & gap spec (LUM-0059)

**Date:** 2026-07-25 · **Status:** Proposed (In Review) · **Owner ticket:** LUM-0059
**Related:** LUM-0114 (shipped assistant redesign), LUM-0115 (quality program), LUM-0045
(absorbed: multi-meeting chat/search), `session_chat_ai.rs`, `ipc/session_chat.rs`

## What is already delivered (do not rebuild)

The ticket predates LUM-0114. Verified against the code, both single-meeting legs are shipped:

- **Post-meeting chat**: evidence-first assistant — every factual unit requires a terminal
  `[MM:SS]` citation overlapping the transcript, wrapped-citation acceptance, one evidence-repair
  retry, abstention vs-unverified distinction with retry UX, prompt-injection fencing, 20-turn
  history cap, 300k transcript char budget (`session_chat_ai.rs`; UI `SessionAssistant.tsx`).
- **Live in-meeting Q&A**: `ipc/session_chat.rs` snapshots the **live in-memory transcript**
  (`live_transcript_if_matches`) at ask-time; `is_live` switches the prompt to provisional mode;
  the UI labels coverage ("captured 00:00–MM:SS · provisional"). Capture is not disrupted — chat
  runs on a worker thread off the audio path.
- **Grounding/citation UX + refusal**: shipped and regression-gated (LUM-0023's offline gate runs
  the 16-fixture corpus + both release gates on every test run).

Remaining below is what LUM-0059 still owns.

## Gap 1 — cross-meeting Q&A + semantic search (the LUM-0045 absorption)

**Decision: retrieval is on-device.** The zero-knowledge posture forbids a server-side vector
index (the API cannot read content). Design:

- **Store**: local SQLite. Stage 1 reuses the existing `meeting_search` FTS index (BM25) —
  cross-meeting keyword retrieval with zero new infrastructure. Stage 2 adds a local embedding
  table (`chunk_embedding`: meeting_id, turn range, vector blob) using a small ONNX text-embedding
  model via the existing onnxruntime dependency — hybrid BM25 + cosine re-rank.
- **Chunking**: speaker turns, merged to ~200–400 token windows with one-turn overlap; chunk id =
  (meeting_id, start_ms, end_ms) so citations stay timestamped and jump-navigable.
- **Answering**: retrieved top-k snippets (with meeting titles + dates) go to the managed proxy —
  **only the snippets leave the device**, never whole transcripts (data minimization). Citations
  become `[Meeting title · MM:SS]` and deep-link to the session detail at that offset.
- **Refusal**: same evidence guard, extended so a cross-meeting answer must cite ≥1 retrieved
  span; "Not found in your meetings." is the abstention.
- **UX surface**: a Library-level "Ask across meetings" entry (Cmd-K adjacent), reusing the
  SessionAssistant component with a scope switcher (This meeting / All meetings).

## Gap 2 — live latency budget (formalize, then gate)

- Budget: **p90 ≤ 6 s, p99 ≤ 10 s** ask→first-token on the managed proxy path, measured from the
  existing headless live harness (LUM-0094) with a mid-meeting ask injected; snapshot cost is
  in-memory and near-zero, so the budget is dominated by proxy round-trip.
- Gate: a harness assertion records the measured distribution into the session diagnostics; the
  release checklist compares against budget. No architecture change expected — this leg is
  measurement + regression protection, not a rebuild.

## Gap 3 — AI-action cost metering (billing-core)

- Every assistant answer (single or cross-meeting) already emits usage events on the managed
  path; the gap is **granularity**: cross-meeting answers must meter retrieved-context tokens so
  margin stays modeled. Add an `ai_chat` usage kind with in/out token counts (shared-contracts
  usage event already carries token fields), and a billing-core margin check for the k-snippet
  context ceiling (cap k so worst-case context ≤ the modeled cost per AI credit).
- Dashboard: the existing usage/margin views pick the new kind up automatically (kind-keyed).

## Sequencing & verification

1. **Stage A (cheap, ships first)**: FTS-based cross-meeting ask + scope switcher + extended
   evidence guard + `ai_chat` metering. Unit: retrieval fixtures (multi-meeting corpus →
   expected chunk hits), guard extension tests, metering event shape. Manual smoke: ask across
   two seeded meetings, citation deep-links jump correctly.
2. **Stage B**: local embedding re-rank (ONNX), gated by a retrieval-quality fixture (recall@k
   uplift over BM25 on the seeded corpus must be demonstrated, else stay FTS-only).
3. **Stage C**: latency-budget harness assertion (LUM-0094 extension).

Non-goal unchanged: no autonomous external actions.

## Acceptance criteria mapping

- "Live question … within latency budget" → Gap 2 (measurement + gate; mechanism shipped).
- "Post single + multi-meeting chat with citations + refusal" → single shipped; multi = Gap 1.
- "Cost/latency into billing-core" → Gap 3.
