# LUM-0044 — GitHub board + PR automation (free, agent-driven)

**Status:** Blocked  
**Track:** operations  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-07-05  
**Related:** `docs/project/redesign/project-board-automation.md`, `LUM-0040`

## Problem

The owner wants a free project-management board with automated tickets, status
updates, and PR creation that AI agents can drive. Repo-local tickets exist and
are canonical, but there is no external mirror or PR automation, and the `gh` CLI
token is currently invalid so nothing can be pushed to GitHub yet.

## Goals

- Mirror repo-local tickets to GitHub Issues + Projects v2 (status columns).
- Automate PR ↔ ticket linkage and column transitions via GitHub Actions.
- Keep the repo-local board canonical; the mirror never silently diverges.

## Non-goals

- Replacing repo-local tickets with an external tool.
- Introducing Jira/Trello/Asana.
- Committing any credential.

## User stories

- As the owner, I want a free board that updates itself as the loop works, so I can
  see progress without babysitting the agent.

## Scope

### In scope

- `scripts/ai-loop/lib/gh-sync.mjs` (future) — idempotent issue/project sync.
- `.github/workflows/*` — PR/issue column automation.
- Docs: `docs/project/redesign/project-board-automation.md`.

### Out of scope

- Live unattended agent execution (that is `LUM-0040`).

## Implementation plan

- Document the design (done: `project-board-automation.md`).
- After `gh` re-auth: implement `gh-sync.mjs` and a PR automation workflow.

## Data model / migrations

None.

## Acceptance criteria

- [ ] `gh auth status` succeeds (owner action).
- [ ] Each repo-local ticket has a matching GitHub issue with an `LUM-####` marker.
- [ ] Ticket status maps to the Project column automatically.
- [ ] Opening/merging a PR moves the linked issue column.
- [ ] No secrets committed.

## Verification

- [ ] `gh auth status`
- [ ] Dry-run sync prints planned issue/column changes before applying.
- [ ] `docs/project/status-board.md` reflects the current status.

## Risks / edge cases

- Duplicate issues if matching is not idempotent — always match by `LUM-####`.
- Rate limits on bulk sync — batch and back off.

## Notes / updates

- 2026-07-05 — Opened. Design documented. BLOCKED on owner running
  `gh auth login -h github.com`; token for `NumanIbnMazid` is invalid in this
  environment, so GitHub mirroring/PR automation cannot proceed yet.
