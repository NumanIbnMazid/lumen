# Lumen project management

This folder is the canonical project-management system for Lumen. It complements briefs/audits:

- **Briefs** (`briefs/00xx-*.md`) explain product intent and design context.
- **Audits** (`docs/audits/`) identify gaps and risks.
- **Project plans** (`docs/project/ROADMAP.md`) define delivery phases and priorities.
- **Tickets** (`docs/project/tickets/`) are the implementable units of work, like Jira/Asana tickets.

## Required workflow

Every feature, bug fix, refactor, audit finding, or product gap must have a ticket before implementation unless it is a trivial one-line cleanup. Every PR or branch should reference the ticket id(s) it closes or advances.

1. Create or update a ticket under `docs/project/tickets/<track>/LUM-####-slug.md`.
2. Keep `docs/project/status-board.md` in sync with ticket status.
3. If scope changes, update the ticket first, then code.
4. When implementation lands, update the ticket status, implementation notes, verification, and follow-ups.
5. If a ticket changes a cross-app contract, update `packages/shared-contracts` and cite that in the ticket.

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
- [PROCESS.md](./PROCESS.md) — mandatory development process.
- [templates/ticket-template.md](./templates/ticket-template.md) — copy this for new tickets.
