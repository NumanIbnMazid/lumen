# Project board + PR automation (free, AI-agent friendly)

**Created:** 2026-07-05  
**Owner ticket:** `LUM-0044`  
**Related:** `LUM-0040`, `docs/project/PROCESS.md`

## Decision

Use **GitHub Issues + GitHub Projects v2 + GitHub Actions + `gh` CLI**, mirrored
from the canonical repo-local tickets in `docs/project/tickets/`. This is free for
this repo, has the best automation surface for PRs/branches/commits, and keeps the
board next to the code so AI agents can update it.

Rejected for now: Jira / Trello / Asana — extra accounts, permissions, and API
overhead, and PR automation is harder than native GitHub.

## Source of truth

- Canonical: `docs/project/tickets/**/LUM-####-*.md` + `status-board.md`.
- Mirror: GitHub Issues (one per ticket) + a Projects v2 board (status columns).
- The loop and humans edit the repo-local ticket first; a sync step reflects it to
  GitHub. Never let the mirror silently diverge.

## Status mapping

| Repo status | GitHub Project column |
|---|---|
| Todo | Todo |
| Ready | Ready |
| In Progress | In Progress |
| Blocked | Blocked |
| In Review | In Review |
| Done | Done |
| Deferred | Deferred |

## Automation phases

### Phase 1 — mirror + hygiene (no secrets beyond `gh` auth)

- `scripts/ai-loop` selection already reads the repo board.
- Add a `sync` step (future `scripts/ai-loop/lib/gh-sync.mjs`) that, given valid
  `gh` auth, creates/updates one issue per ticket and sets its Project column from
  the ticket status. Idempotent; matches by an `LUM-####` marker in the issue.

### Phase 2 — PR ↔ ticket linkage

- Branch names include the ticket id (`redesign/...` already used; per-ticket
  branches can be `feat/LUM-0043-...`).
- PR body includes `Refs LUM-####` (and `Closes #<issue>` when it fully delivers).
- A GitHub Action on PR open/merge moves the linked issue's Project column.

### Phase 3 — scheduled loop (opt-in, gated)

- A scheduled Action (or local cron) can run `pnpm loop` in dry-run to produce a
  "next ticket" report. Live execution stays gated per the AI Loop doc.

## Current state (2026-07-05)

`gh auth status` now succeeds with GitHub Projects scope. Live sync started and created/reused GitHub Project **Lumen Redesign** (#2), but the first implementation hit a GraphQL rate limit after the project reached 35 items. The sync script has since been refactored to cache issue/project item lists and add retry/backoff. Resume with `pnpm loop:github-sync:live`; it is idempotent and should finish mirroring all 44 repo-local tickets.

## Why not commit any of this as live automation yet

- Issue/project mirroring is safe to resume because it is idempotent by `LUM-####`.
- PR automation workflow is still pending until the issue/project mirror is complete.
