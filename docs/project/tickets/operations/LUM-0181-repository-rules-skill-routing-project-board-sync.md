# LUM-0181 — Harden repository rules, skill routing, and project-board synchronization

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #237
**Landed:**
**Related:** LUM-0024, LUM-0044, LUM-0147, LUM-0177, `.rules/`

## Problem

Repository guidance is being consolidated under `.rules/`, but the draft rule
set omits shipping/theming rules and does not require local ticket status to
move atomically with the GitHub issue and both Lumen Redesign Project status
fields.

Skill selection is similarly easy to perform once at session start and then
forget after scope or phase changes.

## Goals

- Make `.rules/` the complete canonical rule surface and preserve the existing
  Cursor discovery bridge.
- Require catalog-wide skill discovery and phase-aware selection.
- Make local ticket, GitHub issue, status board, and Project transitions one
  continuous workflow.
- Make every owner-facing update clear, natural, and easy to understand,
  including technical explanations and owner-gated decisions.
- Repair the live branch ticket/Project drift found during the audit.

## Non-goals

- Rewriting historical audits or handoffs that accurately cite old paths.
- Recreating owner-managed root `AGENTS.md` or `CLAUDE.md` entrypoints.
- Bulk-publishing historical tickets that require privacy review.
- Changing product behavior.

## User stories

- As the owner, I want every agent to discover the same current rules and
  skills, so work does not depend on which tool opened the repository.
- As the owner, I want GitHub Project state to change as work changes, so the
  live board never contradicts local tickets.

## Scope

### In scope

- `.rules/` canonical index, process, shipping, theming, and authorship rules.
- Compatibility entrypoints for Cursor and historical process links.
- Project-management README/template and guard references.
- Live synchronization of this ticket and the current branch ticket.

### Out of scope

- A bulk reconciliation of every historical baseline ticket.
- Product implementation and runtime changes already present in the worktree.

## Implementation plan

- `.rules/README.md` — define ownership and required reading order.
- `.rules/PROCESS.md` — add atomic board sync and recurring skill selection.
- `.rules/PROCESS.md` and the ticket template — add an owner-friendly writing
  standard for Project updates, decisions, reviews, documentation, and
  handoffs.
- `.rules/shipping-and-tests.mdc` — add worktree, verification, and pre-push
  gates.
- `.rules/lumen-theming.mdc` — preserve the deleted cross-theme guard.
- `.cursor/rules/` — retain a short discovery bridge to canonical rules.
- `docs/project/*` and ticket guards — point live references at the canonical
  process.
- `scripts/render-issue-body.mjs` — preserve wrapped user stories and show
  owner decisions in a readable GitHub issue format.
- GitHub Project #2 — read back and reconcile active items.

## Data model / migrations

None.

## Acceptance criteria

- [x] The task has a matching GitHub issue and fully populated Project item.
- [x] `.rules/` is self-contained and the existing Cursor bridge discovers it.
- [x] The process requires local and GitHub Project status transitions together
      at start, block, review, completion, deferral, pause, and handoff.
- [x] The process requires skill discovery at start/resume and reassessment at
      meaningful phase changes.
- [x] Owner-facing writing must lead with the outcome, explain technical ideas
      plainly, make review decisions actionable, and avoid canned AI language.
- [x] The ticket template gives owner decisions and readable progress updates
      a clear, repeatable structure.
- [x] The GitHub issue renderer preserves complete user stories and includes
      owner-review requests instead of truncating or hiding them.
- [x] Shipping/theming rules are retained in the canonical rule surface.
- [x] CI fails if canonical rules or supported discovery entrypoints disappear.
- [x] Current branch ticket/Project drift and PR attribution drift are repaired.
- [x] Every local ticket names its existing GitHub issue and has a readable
      Project item, including correctly handled archived history.
- [x] Ticket guards and repository reference checks pass.
- [x] Worktree and pushed commit are verified without discarding owner changes.

## Verification

- [x] `pnpm tickets:issues`
- [x] `pnpm tickets:check`
- [x] `pnpm tickets:issues:test`
- [x] `pnpm tickets:check:test`
- [x] `pnpm tickets:render:test`
- [x] `pnpm rules:check`
- [x] Rule/reference audit with `rg --hidden`
- [x] `git diff --check`
- [x] GitHub Project items read back after updates

## Risks / edge cases

- Bulk GitHub synchronization can publish private meeting data; historical
  backfill remains scrub-first and separately ticketed.
- Duplicate policy copies drift. Compatibility files therefore link to
  `.rules/` rather than restating the full process.
- This branch already contains extensive owner/agent work. All existing changes
  must be preserved and reviewed as a whole before the requested push.

## Owner review / decision

None needed. The owner has already requested these repository-wide process and
writing standards.

## Notes / updates

- 2026-07-30 — Started. Enumerated 2,404 unique local skills. Selected
  `agent-architecture-audit` for instruction/tool-discipline analysis.
  `skills-review` was selected for routing-policy review but is unavailable
  because its installed `SKILL.md` is a broken symlink; continued with direct
  catalog evidence. GitHub issue #237 and its Project item were created and
  read back with both statuses `In Progress`, P1, operations, `LUM-0181`, Docs,
  and the required labels.
- 2026-07-30 — Owner confirmed `AGENTS.md` and `CLAUDE.md` were intentionally
  deleted and will be recreated later. They remain deleted and are not required
  by the rule-integrity guard.
- 2026-07-30 — Expanded the process after owner feedback that project writing
  was difficult to follow. Tickets, Project updates, reviews, documentation,
  handoffs, and session summaries must now lead with the result, explain hard
  technical ideas in everyday language, show examples when useful, and make
  owner decisions explicit and actionable.
- 2026-07-30 — Reassessed skills for the shipping phase. Selected
  `git-workflow` for explicit staging, conventional commits, and safe push
  checks. `ship-gate` was the closest verification skill but its installed
  `SKILL.md` is a broken symlink, so the repository's shipping rule and direct
  command evidence are the fallback.
- 2026-07-30 — Verification is green. The TypeScript suite passed 1,789 tests
  with one intentional skip; Rust passed 947 tests with 14 intentional skips.
  Typechecking, linting, Rust formatting, both ticket guards, the issue-renderer
  test, the rule-integrity check, and whitespace validation also passed. The
  later push and remote/Project read-back are recorded below.
- 2026-07-30 — Reconciled the complete ticket inventory. All 179 local tickets
  now name their existing GitHub issue. Two issues that were genuinely absent
  from the Project (`LUM-0072` and `LUM-0095`) were restored. A fresh read of
  active and archived Project history found zero missing items, zero field or
  issue-state drift, zero label-category drift, and no nonterminal work hidden
  in the archive. Thirty-three terminal items remain archived as completed
  history; they were not duplicated.
- 2026-07-30 — Pushed the complete verified implementation series to
  `feat/lum-0119-speaker-harness` through `e70c910`. The remote branch matched
  local `HEAD`, and the worktree was clean after the push. This ticket remains
  `In Progress`, not `In Review` or `Done`, because the branch has not merged
  into `main`; PR #161 carries the review.
