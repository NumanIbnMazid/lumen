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
- Local/manual path: `pnpm loop:github-pr-status:live -- --status in-review --text "Refs LUM-####"`.
- Optional GitHub Action: `.github/workflows/project-automation.yml` moves linked issues to `In Review` when a non-draft PR opens/updates, `In Progress` for drafts, and `Done` when merged. It only runs when the repo secret `LUMEN_PROJECT_TOKEN` is configured, so missing Actions quota/secrets never blocks local work.

### Phase 3 — scheduled loop (opt-in, gated)

- A scheduled Action (or local cron) can run `pnpm loop` in dry-run to produce a
  "next ticket" report. Live execution stays gated per the AI Loop doc.

## Current state (2026-07-05)

`gh auth status` succeeds with GitHub Projects scope. Live sync completed: GitHub Project **Lumen Redesign** (#2) has 44 LUM items and the repo has 44 mirrored LUM issues. `scripts/ai-loop/github-sync.mjs` remains the idempotent source-of-truth mirror from repo-local tickets to GitHub.

PR status automation now has two paths:

- Manual/local, free-mode safe: run `pnpm loop:github-pr-status:live -- --status in-review --text "Refs LUM-####"` or pass `--from-pr-event <event.json>`.
- GitHub Actions, opt-in: add a repo secret named `LUMEN_PROJECT_TOKEN` with `repo` + `project` scope. If that secret is absent, the workflow exits with a notice and does not fail the PR.

## Free-mode fallback rule

If GitHub Actions quota, token scope, or any hosted automation blocks the path, keep the repo-local ticket canonical and run the local scripts manually:

```bash
pnpm loop:github-sync:live
pnpm loop:github-pr-status:live -- --status in-review --text "Refs LUM-####"
```

Never wait on hosted automation to continue implementation.
