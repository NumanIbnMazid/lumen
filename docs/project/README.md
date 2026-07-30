# Lumen project management

This folder is the canonical project-management system for Lumen. It complements briefs/audits:

- **Briefs** (`briefs/00xx-*.md`) explain product intent and design context.
- **Audits** (`docs/audits/`) identify gaps and risks.
- **Project plans** (`docs/project/ROADMAP.md`) define delivery phases and priorities.
- **Tickets** (`docs/project/tickets/`) are the implementable units of work, like Jira/Asana tickets.

## Required workflow

Every feature, bug fix, refactor, audit finding, or product gap must have a ticket before implementation unless it is a trivial one-line cleanup. Every PR or branch should reference the ticket id(s) it closes or advances.

1. Create or update a ticket under `docs/project/tickets/<track>/LUM-####-slug.md`.
2. Create/update its GitHub issue and Lumen Redesign Project item in the same
   work boundary; populate both status fields and every required metadata field.
3. Keep `docs/project/status-board.md`, the issue, and the Project item in sync
   whenever status changes.
4. Discover the current skill catalog at task start/resume, select and read the
   relevant skills, and reassess at meaningful phase changes.
5. Write every ticket, Project update, review request, document, handoff, and
   summary in plain, natural language. Lead with the result, explain technical
   ideas simply, and make any owner decision and next action explicit.
6. If scope changes, update the ticket and GitHub mirror before continuing code.
7. When implementation lands, update status, notes, verification, Project
   fields, and follow-ups.
8. If a ticket changes a cross-app contract, update
   `packages/shared-contracts` and cite that in the ticket.

## Status values

| Status | Meaning |
|---|---|
| `Todo` | Approved work, not started. |
| `Ready` | Fully specified and unblocked. |
| `In Progress` | Actively being implemented. |
| `Blocked` | Cannot proceed without named dependency/decision. |
| `In Review` | Implemented, needs review/QA. |
| `Done` | Implemented and verified. |
| `Deferred` | Valid work intentionally postponed. |

## Tracks

- `cloud-platform` — API, entitlements, billing, usage, providers, Supabase migrations.
- `desktop-quality` — desktop UX, transcription quality, speaker identification, recording performance, cloud sync UX.
- `dashboard-landing` — admin dashboard, marketing, checkout, account/billing UX.
- `operations` — launch, legal, runbooks, QA, observability, CI/release.

## Files

- [ROADMAP.md](./ROADMAP.md) — whole-project delivery roadmap.
- [status-board.md](./status-board.md) — ticket board grouped by status/track.
- [`.rules/PROCESS.md`](../../.rules/PROCESS.md) — canonical mandatory
  development process (`PROCESS.md` remains a compatibility link).
- [templates/ticket-template.md](./templates/ticket-template.md) — copy this for new tickets.
