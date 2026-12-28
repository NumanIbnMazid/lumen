# LUM-0036 — Mobile, tablet, iOS, and Android strategy

**Status:** Done
**Track:** desktop-quality  
**Priority:** P2  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Issue:** #76
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The target product includes desktop, mobile, tablet, iOS, and Android, but building all platforms at once would risk quality and delay core SaaS readiness.

## Goals

- Define mobile companion vs mobile recording scope.
- Choose likely cross-platform strategy.
- Identify shared contracts/packages needed now.
- Document OS recording limitations.

## Non-goals

- Starting a mobile app before desktop/cloud core is stable.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Define mobile companion vs mobile recording scope.
- Choose likely cross-platform strategy.
- Identify shared contracts/packages needed now.
- Document OS recording limitations.

### Out of scope

- Starting a mobile app before desktop/cloud core is stable.

## Implementation plan

- `packages/shared-contracts/src/*` — client contracts.
- `packages/core/src/*` — portable domain logic.
- `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md` — mobile roadmap.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Mobile roadmap separates companion features from recording features.
- [ ] Platform limitations are documented.
- [ ] No desktop/cloud architecture decision blocks future mobile.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.

- 2026-07-25 — **Strategy doc delivered, moved In Review** on `feat/board-batch-todos`:
  `docs/project/research/mobile-cross-platform-strategy-2026-07-25.md`. Companion-first (M1
  read/act, zero capture code) → in-person mic-only recorder (M2, spike-gated); meeting-app/call
  capture on mobile permanently out (OS-forbidden on iOS + Android — the honest split: mobile
  records the room, desktop records the meeting). Framework: Tauri 2 mobile (production-functional
  2026, reuses the existing Rust core + React frontend). Contracts already mobile-ready
  (shared-contracts + OCC sync + LUM-0053 annotations); one additive ask: platform column in
  device diagnostics. Sequencing non-goal enforced: nothing starts before desktop/cloud stability.

- 2026-07-25 — **Owner reviewed → Done.** Delivered via PR #152 (merged `fee67d5`).
