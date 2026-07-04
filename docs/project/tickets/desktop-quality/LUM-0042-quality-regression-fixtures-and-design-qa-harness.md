# LUM-0042 — Quality regression fixtures and design QA harness

**Status:** Todo  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

A from-scratch redesign can regress core transcript quality, speaker quality, performance, and visual consistency unless measurable fixtures and QA loops exist.

## Goals

- Create fixture plan for transcription/speaker/sync/design performance.
- Add before/after screenshot and interaction QA flow.
- Define acceptance gates for every redesign PR.

## Non-goals

- Replacing existing tests without preserving coverage.
- Using private real meeting audio without consent/redaction.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Create fixture plan for transcription/speaker/sync/design performance.
- Add before/after screenshot and interaction QA flow.
- Define acceptance gates for every redesign PR.

### Out of scope

- Replacing existing tests without preserving coverage.
- Using private real meeting audio without consent/redaction.

## Implementation plan

- `tests/*` — fixture and e2e coverage.
- `apps/desktop/src/*` — test hooks if needed.
- `docs/guides/08-TESTING.md` — QA process update.
- `reports/*` — generated QA evidence.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [ ] Fixture inventory exists.
- [ ] Design QA flow captures desktop/dashboard/landing screenshots.
- [ ] Speech quality gates are measurable.
- [ ] Redesign PR checklist includes tests/typecheck/lint and QA artifacts.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
