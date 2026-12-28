# LUM-0059 — Meeting AI: live in-meeting Q&A + post-meeting chat, redesigned

**Status:** Done
**Track:** dashboard-landing
**Priority:** P1
**Owner:** Unassigned
**Issue:** #99
**Related:** LUM-0020 (session AI assistant), LUM-0045 (multi-meeting AI chat + semantic search), `apps/api` recap/chat proxy, `session_chat_ai.rs`

## Problem

Owner directive (2026-07-08): asking AI questions **during** a live meeting and **after** the meeting (chat) both need redesign — the current mechanism isn't good enough. This is a core differentiator (every competitor has some form: Fireflies AskFred live + post, Otter AI Chat, Fathom Ask Fathom, Granola chat) and must be genuinely good, grounded, and fast.

## Goals

- **Live**: ask the AI a question mid-meeting and get a grounded, low-latency answer over the running transcript (and optionally prior meetings) without disrupting capture.
- **Post-meeting**: chat over one meeting, and over many meetings (semantic search + cross-meeting Q&A), with timestamped citations.
- Answers are grounded (cite transcript spans), private (managed proxy, no keys on client), and cheap enough for the margin model.

## Non-goals

- Autonomous "agents" that take external actions (later wave).

## Scope

- Retrieval: index transcripts (per-meeting + cross-meeting) for grounded RAG; decide the store (reuse the cloud plane vs a vector index) and chunking over speaker turns.
- Live path: incremental context from the running transcript buffer; strict latency budget; graceful behavior when the transcript is still partial.
- Post path: single-meeting chat + multi-meeting search/Q&A with citations (absorbs LUM-0045).
- Grounding + citation UX (timestamped quotes); refusal when unsupported.
- Cost/latency accounting into billing-core (AI actions are a metered unit).

## Skills to apply

engineering-advanced-skills:rag-architect for retrieval/grounding design; senior-backend for the live path + latency; senior-prompt-engineer for the answer/citation prompts; /spec to lock it, then /plan-eng-review.

## Acceptance criteria

- [ ] Live question during a real meeting returns a grounded answer within the latency budget without disrupting capture.
- [ ] Post-meeting single + multi-meeting chat answers with timestamped citations and refuses when unsupported.
- [ ] AI-action cost/latency flow into billing-core.

## Verification

- [ ] /spec + /plan-eng-review pass; live + post paths demoed on real meeting data.

## Notes / updates

- 2026-07-08 — Created from owner directive. Absorbs LUM-0045; supersedes the older LUM-0020 assistant framing. Spec-first.

## Notes / updates

- 2026-07-12 — **Pre-redesign quality fix landed (b9ccfcb):** the existing session AI-chat truncated the transcript context from the START, so on a meeting over the 120k-char budget it kept the opening and silently dropped the END — exactly where decisions + action items live (what users ask the chat about). Added a pure `fit_transcript_lines` head+tail fitter (~30% opening + ~70% recent + an elision marker; recency weighted heavier for Q&A) and routed both the live-snapshot and SQLite context builders through it. 3 Rust unit tests. This hardens the current chat while the ticket's larger redesign (live Q&A + post-meeting chat, absorbs LUM-0045) stays Todo pending product scoping.
- 2026-07-12 — **Pre-redesign quality fix #2 (b786e0b):** bounded the AI-chat multi-turn history. `send_chat` was pushing the FULL persisted conversation into every LLM request; an ever-growing chat inflated tokens/cost/latency and compounded the 120k transcript toward the model's context limit. Added `recent_history` (keep the last 20 turns at the send_chat choke point — protects both managed-proxy and direct paths). 2 Rust tests. Together with the transcript head+tail fit (b9ccfcb) + fence sanitization (9fa136c), the current chat's context handling is now budget-safe + injection-hardened while the larger redesign stays Todo.

## Notes / updates (2026-07-25)

- **Reconciled + gap spec delivered, moved In Review** on `feat/board-batch-todos`:
  `docs/project/research/meeting-ai-reconciliation-and-gap-spec-2026-07-25.md`. Both
  single-meeting legs shipped via LUM-0114 (evidence-first post chat; live snapshot Q&A off the
  audio path) — verified in code, not assumed. Remaining scope specced: Gap 1 cross-meeting Q&A
  with **on-device retrieval** (server-side vector index would break zero-knowledge; Stage A
  reuses meeting_search FTS, Stage B local ONNX embedding re-rank behind a recall@k fixture
  gate), snippets-only egress, `[Meeting · MM:SS]` deep-link citations; Gap 2 live latency budget
  (p90 ≤ 6 s) measured via the LUM-0094 harness; Gap 3 `ai_chat` metering kind + billing-core
  margin cap on retrieved context. Non-goal (no autonomous actions) unchanged.

- 2026-07-25 — **Owner: "Go ahead." → In Progress.** Implementing the gap spec: Stage A cross-meeting Q&A (FTS retrieval, snippets-only egress, guard extension), `ai_chat` metering, latency-gate harness extension to follow.
- 2026-07-25 (later) — **Stage A retrieval core landed** (`cross_meeting_search.rs` on
  `feat/lum-0023-0059-commissioned`): on-device lexical retrieval — `search_meetings` ranking →
  matched segments → merged ±1-turn windows, capped 3/meeting + 12 global (the Gap 3 context
  ceiling), snippets carry meeting id/title/date + ms range for `[Meeting · MM:SS]` citations.
  6 tests incl. an in-memory end-to-end (right meeting, right span, caps hold). **Remaining Stage
  A legs (next iteration):** `ask_across_meetings` IPC command + prompt build (snippets-only
  egress), extended evidence guard, Library scope-switcher UI, `ai_chat` usage kind + margin cap;
  then Stage B recall@k gate and the Gap 2 latency harness.
- 2026-07-26 — **Stage A leg 2 landed** (`cross_meeting_chat.rs`): snippets-only prompt (numbered
  `[S<n>]` blocks, fence-injection neutralized) + tagged-citation evidence guard — every factual
  unit must end `[S<n> MM:SS(-MM:SS)]` with the timestamp inside that snippet's span (bare
  `[MM:SS]` rejected as cross-meeting-ambiguous); exact abstention "Not found in your meetings.";
  wrapped-citation tolerance mirrors the per-session guard. Shared unit-splitter refactored out of
  `session_chat_ai` (pure refactor, 12/12 chat tests green). 6 new tests; full Rust 675/675.
  **Remaining:** `ask_across_meetings` IPC command wiring the retrieval→prompt→proxy→guard chain,
  Library scope-switcher UI, `ai_chat` metering, latency harness, Stage B recall@k gate.
- 2026-07-26 — **Stage A leg 4 landed: "Ask your meetings" UI.** `LibraryAskPanel` on the Meetings
  page (entry button → panel), `crossMeetingCitations.ts` (parse/linkify `[S<n> MM:SS]` → safe
  `#lumen-xm-…` hrefs; out-of-range tags stay plain text), sanitizer allowlist extended for the new
  href class, citation click deep-links `/sessions/<id>?t=<ms>`. **Browser-verified end-to-end**
  (dev mock mode): panel opens, grounded chip renders, citations clickable, deep-link navigates to
  the cited meeting+moment. Live verification also CAUGHT+FIXED a real crash: the dev mock returned
  `null` for the unknown command and `answer.reply` took down the page via the error boundary —
  panel now validates the IPC payload shape (regression-tested) and the mock serves a canned
  grounded answer for design QA. Desktop Vitest 816/817, tsc + Biome clean.
  **Remaining:** `ai_chat` metering (Gap 3), latency harness (Gap 2), Stage B recall@k,
  session-page `?t=` scroll-to-moment (currently lands on the meeting; jump uses existing recap
  navigation next).
- 2026-07-26 — **Gap 3 landed: cross-meeting metering.** New usage kind
  `chat.cross_meeting.complete` (shared-contracts), `/chat-cross` proxy route reusing the chat
  pipeline + aiAssistant gate but metering its own kind (margin-visible retrieval context),
  enrich/breakdown wiring ("Cross-meeting chat LLM"), desktop `proxy_chat_cross` +
  `ChatMeteringOp` on the raw-completion path, and a billing-core **margin ceiling test**: one
  worst-case ask (12 snippets × ~400 tok + 700 scaffold in, 1024 out) ≤ 2 AI credits and < $0.01
  at current chat rates — rate/cap drift now fails the suite before it erodes margin.
  api 281/281, packages 287/287, Rust 13/13. **Remaining:** Gap 2 latency harness, Stage B
  recall@k, session-page `?t=` scroll-to-moment.
- 2026-07-26 — **`?t=` scroll-to-moment closed.** Citation deep links now navigate to
  `/sessions/<id>/echo?t=<ms>` (the transcript tab — the only route consuming the anchor, same
  navigation the per-session assistant uses). Browser-verified: ask → citation → transcript tab at
  the cited moment. **Remaining:** Gap 2 latency harness (LUM-0094 extension), Stage B recall@k.
- 2026-07-26 — **Gap 2 groundwork landed: ask-latency instrumentation.** New `ai_latency` module
  emits one stable machine-parseable line per AI ask
  (`ai-latency kind=<chat_session|chat_cross> retrieval_ms=<n> provider_ms=<n> total_ms=<n>`),
  wired into both the per-session worker and the cross-meeting ask (retrieval vs provider split).
  Line shape is unit-pinned so it cannot drift under refactors. **LUM-0094 checklist item (owner's
  machine):** run a live session with several asks, grep `ai-latency`, and verify p90 total_ms ≤
  6 000 on the managed proxy — that measurement is the release gate; this leg only guarantees the
  data exists. **Remaining:** Stage B recall@k fixture.
- 2026-07-26 — **Stage B recall@k fixture landed — ALL open legs complete → In Review.**
  Labeled 5-meeting corpus (incl. a "boat launch" distractor and a paraphrase-only target) with 6
  labeled evidence spans. Lexical baseline pinned at **5/6** (`recall_fixture_pins_the_lexical_baseline`);
  a companion test proves the paraphrase headroom is REAL today (0/1 lexically) so the baseline
  cannot silently move; the distractor test proves "launch date" is not displaced by the offsite's
  boat launch. **Decision gate:** the embedding re-rank stage (Stage B proper) only lands if it
  brings this fixture to 6/6 — measured, not argued.

  **In Review summary — everything landed on `feat/lum-0023-0059-commissioned` (PR #154):**
  retrieval core → tagged evidence guard → `ask_across_meetings` IPC → Ask-your-meetings UI with
  citation deep links (browser-verified, incl. a caught+fixed page-crash) → `?t=` transcript-tab
  landing → `chat.cross_meeting.complete` metering + margin ceiling test → ask-latency
  instrumentation → recall@k baseline gate. **Owner checklist:** live p90 ≤ 6 s via LUM-0094
  (`grep ai-latency`), and PR #154 review/merge.

- 2026-07-26 — **Done.** Owner merged PR #154 (`6a43ae0`). Live p90 check + embedding-stage gate remain recorded above as owner/future items.
