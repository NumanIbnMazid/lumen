# LUM-0032 — Speech vendor benchmark and routing decision

> **SUPERSEDED (2026-07-08)** by LUM-0056 (real bakeoff harness with verified vendors). GitHub issue closed. Kept for history.

**Status:** Deferred (superseded by LUM-0056 (real bakeoff harness with verified vendors), 2026-07-08)
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #72
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

Bengali, multilingual meetings, low-latency live transcription, and speaker identification are core product requirements. Vendor choice must be benchmark-backed, not based on marketing claims.

## Goals

- Build benchmark plan and fixtures for Bengali, English+Bengali code-switching, noise, long meetings, and multi-speaker audio.
- Evaluate Speechmatics, AssemblyAI, Deepgram, Gladia, Soniox, Google, and Azure where feasible.
- Recommend primary and fallback vendor routing by use case.

## Non-goals

- Immediate production vendor migration before benchmark evidence.
- Committing proprietary or private audio fixtures.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Build benchmark plan and fixtures for Bengali, English+Bengali code-switching, noise, long meetings, and multi-speaker audio.
- Evaluate Speechmatics, AssemblyAI, Deepgram, Gladia, Soniox, Google, and Azure where feasible.
- Recommend primary and fallback vendor routing by use case.

### Out of scope

- Immediate production vendor migration before benchmark evidence.
- Committing proprietary or private audio fixtures.

## Implementation plan

- `docs/project/redesign/research-notes.md` — benchmark template.
- `packages/ai-providers/src/*` — provider abstraction review or additions.
- `apps/api/src/*` — managed provider routing review.
- `packages/billing-core/src/*` — per-hour COGS updates.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Benchmark fixture requirements are documented.
- [ ] Provider matrix includes Bengali, code-switching, latency, diarization, speaker identity, privacy, and cost.
- [ ] Decision doc recommends primary/fallback routes.
- [ ] Any chosen migration has separate implementation tickets.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Loop checkpoint (Fugu/Codex): vendor landscape captured in `docs/project/redesign/research-findings-2026-07-05.md`. Interim direction: Soniox + Speechmatics + Deepgram Nova-3 lead for live Bengali/code-switch; Speechmatics/ElevenLabs/AssemblyAI for batch. NOTE: AssemblyAI streaming does not cover Bengali well; Deepgram Bengali is monolingual for code-switch. Remaining: build fixtures + run measured WER/CER/DER/latency/cost benchmark before any production migration.
- 2026-07-05 — Cross-link: benchmark verdicts must feed the routing-policy defaults defined in `LUM-0043` (`docs/project/redesign/vendor-routing-architecture.md`). Vendor choice is per-capability, not global.
