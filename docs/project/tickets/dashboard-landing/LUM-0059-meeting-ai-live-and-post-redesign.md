# LUM-0059 — Meeting AI: live in-meeting Q&A + post-meeting chat, redesigned

**Status:** Todo
**Track:** dashboard-landing
**Priority:** P1
**Owner:** Unassigned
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

- 2026-07-12 — **Pre-redesign quality fix landed (bb05f7f):** the existing session AI-chat truncated the transcript context from the START, so on a meeting over the 120k-char budget it kept the opening and silently dropped the END — exactly where decisions + action items live (what users ask the chat about). Added a pure `fit_transcript_lines` head+tail fitter (~30% opening + ~70% recent + an elision marker; recency weighted heavier for Q&A) and routed both the live-snapshot and SQLite context builders through it. 3 Rust unit tests. This hardens the current chat while the ticket's larger redesign (live Q&A + post-meeting chat, absorbs LUM-0045) stays Todo pending product scoping.
- 2026-07-12 — **Pre-redesign quality fix #2 (77e1b12):** bounded the AI-chat multi-turn history. `send_chat` was pushing the FULL persisted conversation into every LLM request; an ever-growing chat inflated tokens/cost/latency and compounded the 120k transcript toward the model's context limit. Added `recent_history` (keep the last 20 turns at the send_chat choke point — protects both managed-proxy and direct paths). 2 Rust tests. Together with the transcript head+tail fit (bb05f7f) + fence sanitization (3a470df), the current chat's context handling is now budget-safe + injection-hardened while the larger redesign stays Todo.
