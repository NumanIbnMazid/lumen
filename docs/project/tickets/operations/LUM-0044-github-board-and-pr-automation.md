# LUM-0044 — GitHub board + PR automation (free, agent-driven)

**Status:** Done
**Track:** operations  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-07-05  
**Updated:** 2026-08-19
**Issue:** #84
**Landed:** commits f725cd7, 76f7cb2 (merged to `main`)
**Related:** `docs/project/redesign/project-board-automation.md`, `LUM-0040`

## Problem

The owner wants a free project-management board with automated tickets, status
updates, and PR creation that AI agents can drive. Repo-local tickets exist and
are canonical, but there is no external mirror or PR automation, the `gh` CLI token was invalid initially, then refreshed; the sync is now partially complete and resumable.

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
- Implement `gh-sync.mjs` and CLI wrapper (in progress; dry-run/test passing).
- Resume idempotent live sync after partial run created project/items.
- Add PR automation workflow after issue/project mirror is complete.

## Data model / migrations

None.

## Acceptance criteria

- [x] `gh auth status` succeeds.
- [x] Each repo-local ticket has a matching GitHub issue with an `LUM-####` marker.
- [x] Ticket status maps to the Project column automatically via `pnpm loop:github-sync:live`.
- [x] Opening/merging a PR moves the linked issue column when `LUMEN_PROJECT_TOKEN` is configured; local/manual fallback is `pnpm loop:github-pr-status:live`.
- [x] No secrets committed.

## Verification

- [x] `gh auth status`
- [x] Dry-run sync prints planned issue/column changes before applying.
- [x] Live sync verified 44 GitHub Project items and 44 mirrored LUM issues.
- [x] `pnpm loop:test`
- [x] `pnpm exec biome check scripts/ai-loop`
- [x] `pnpm loop:github-pr-status -- --status in-review --text "Refs LUM-0044"` dry-run
- [x] `docs/project/status-board.md` reflects the current status.

## Risks / edge cases

- Duplicate issues if matching is not idempotent — always match by `LUM-####`.
- Rate limits on bulk sync — current script was refactored to cache issue/item lists and retry/back off.
- Previous live run hit GraphQL rate limit after partially syncing; rerun is idempotent.

## Notes / updates

- 2026-07-05 — Implementation committed and moved to `In Review`. Remaining verification is the first real PR event or manual live `pnpm loop:github-pr-status:live` run against a referenced ticket.

- 2026-07-05 — Opened. Design documented. BLOCKED on owner running
  `gh auth login -h github.com`; token for `NumanIbnMazid` is invalid in this
  environment, so GitHub mirroring/PR automation cannot proceed yet.

- 2026-07-05 — GitHub auth refreshed and project sync started. Created/reused GitHub Project **Lumen Redesign** (#2) and mirrored at least `LUM-0001` (issue #41). Live sync hit GitHub GraphQL API rate limit after project reached 35 items. Rate limit later reset to full (`5000/5000`). Script was updated to cache issues/project items, add retry/backoff, link project to repo, parse all legacy tickets (`LUM-0001` onward), and expose `pnpm loop:github-sync:live`. Next session should run `pnpm loop:github-sync:live` to finish remaining tickets, then verify project has 44 items.

- 2026-07-05 — Resumed after rate-limit handoff. `pnpm loop:github-sync:live` completed all 44 tickets. Verified GitHub Project #2 has 44 LUM items and the repo has 44 LUM issues. Added a local/manual PR status updater (`scripts/ai-loop/github-pr-status.mjs`) plus an opt-in GitHub Actions workflow (`.github/workflows/project-automation.yml`) that only runs when `LUMEN_PROJECT_TOKEN` is configured, so GitHub Free/Actions limits or missing secrets do not block manual progress.

## Status audit — 2026-08-19

- Closed. Every acceptance criterion and every verification line is checked, the implementation
  commits are ancestors of `main`, and the result is observable today: all 224 local tickets name
  a GitHub issue, `node scripts/check-ticket-issues.mjs` passes, and no ticket in a terminal state
  has a stale open issue. Nothing a reader would still see is outstanding.
