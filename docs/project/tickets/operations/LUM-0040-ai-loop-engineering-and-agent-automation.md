# LUM-0040 — AI Loop Engineering and agent automation

**Status:** In Progress  
**Track:** operations  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`

## Problem

The user wants agents to continue work across model/provider switches, token limits, and credit limits, and to notify them only when intervention is needed.

## Goals

- Design loop runner and state protocol.
- Document Codex/Fugu/Claude/Cursor/OpenClaw handoff.
- Prototype a dry-run local runner before unattended execution.
- Add email/WhatsApp notification setup docs.

## Non-goals

- Bypassing AI provider limits.
- Committing credentials.
- Unattended destructive commands or auto-merges.

## User stories

- As the product owner, I want this work represented in a durable ticket so any AI agent can resume without relying on chat history.

## Scope

### In scope

- Design loop runner and state protocol.
- Document Codex/Fugu/Claude/Cursor/OpenClaw handoff.
- Prototype a dry-run local runner before unattended execution.
- Add email/WhatsApp notification setup docs.

### Out of scope

- Bypassing AI provider limits.
- Committing credentials.
- Unattended destructive commands or auto-merges.

## Implementation plan

- `docs/project/redesign/ai-loop-engineering.md` — operating model.
- `docs/project/redesign/agent-handoff.md` — state protocol.
- `scripts/*` — future dry-run runner.
- `.github/workflows/*` — future scheduled automation if approved.

## Data model / migrations

None for planning. Any implementation ticket that changes data shapes must update `packages/shared-contracts` first and document migrations/rollback.

## Acceptance criteria

- [x] Loop model handles token limit, provider switch, and rate/credit blockers.
- [x] Notification setup is documented with env vars.
- [x] Dry-run runner does not execute agents or send messages.
- [x] Safety rails are explicit.

## Verification

- [ ] Review linked docs/tickets for consistency.
- [ ] Run targeted tests/typechecks once implementation touches code.
- [ ] Confirm `docs/project/status-board.md` is updated with the current status.

## Risks / edge cases

- Scope is large; split into smaller follow-up tickets before implementation if any slice exceeds 1-3 days.
- Agent handoff can fail if progress is stored only in chat; keep notes in this file.

## Notes / updates

- 2026-07-05 — Ticket created for Lumen 2.0 redesign planning.
- 2026-07-05 — Loop checkpoint:
  - Agent/model: Codex (fugu-ultra worker).
  - Files changed: `scripts/ai-loop/**` (runner + libs + tests + README),
    `docs/project/redesign/ai-loop-engineering.md`, `docs/project/redesign/openclaw-setup.md`,
    `docs/project/redesign/project-board-automation.md`, `package.json` (loop scripts),
    `.gitignore` (loop-runs), new ticket `LUM-0044`.
  - Verification run: `pnpm loop:test` (12 pass), `node scripts/ai-loop/run.mjs --dry-run`,
    `node scripts/ai-loop/run.mjs --notify-test`.
  - Result: dry-run runner selects the top P0 In-Progress ticket, builds a bounded
    context bundle (~7.5k tokens), writes a checkpoint + JSONL run log, and previews
    WhatsApp/email notifications without sending. All safe by default.
  - Remaining work: (1) implement gated `--live` executor + retry-on-reset loop;
    (2) wire real WhatsApp/email sending behind explicit enablement; (3) OpenClaw
    repo-scoped coding executor per `openclaw-setup.md`.
  - Blockers: OpenClaw `coding-agent` skill disabled + global workspace (needs
    `openclaw configure`); `gh` token invalid (blocks `LUM-0044` GitHub automation).
