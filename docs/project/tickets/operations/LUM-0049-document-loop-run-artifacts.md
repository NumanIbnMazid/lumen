# LUM-0049 — Document run-log and state artifacts

**Status:** In Review
**Track:** operations
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-05
**Updated:** 2026-07-05
**Related:** `LUM-0040`, `docs/project/redesign/ai-loop-engineering.md`, `AUTOMATION.md`

## Problem

The AI loop writes several artifacts under `docs/project/redesign/loop-runs/` (gitignored) and elsewhere, but there is no single reference explaining what each file is, when it is written, and what it contains. A new agent or the owner has to read the code to understand them.

## Goals

- Provide one concise doc that lists every runtime artifact the loop produces and what it means.

## Scope

### In scope

- Create `docs/project/redesign/loop-artifacts.md` documenting each artifact:
  - `docs/project/redesign/loop-runs/runs.jsonl` — append-only JSONL run log (one line per loop event: plan, gated, blocked, guard_reject, turn_complete, budget_stop).
  - `docs/project/redesign/loop-runs/checkpoint-*.md` — human-readable checkpoint written each dry-run/turn.
  - `docs/project/redesign/loop-runs/notifications.log` — independent local record of every owner notification.
  - `docs/project/redesign/loop-runs/loop-state.json` — persistent daily token budget + green-since-red counter.
  - `docs/project/redesign/loop-runs/msmtp-errors.log` — stderr from real email sends (empty on success).
- Keep it short (a table or bullet list is enough) and link back to `AUTOMATION.md` and `ai-loop-engineering.md`.

### Out of scope

- Any code change. This is a documentation-only ticket.
- Changing the artifact formats themselves.

## Implementation plan

- Add `docs/project/redesign/loop-artifacts.md` with a short intro and a table of the artifacts above.

## Acceptance criteria

- [ ] `docs/project/redesign/loop-artifacts.md` exists and lists all five artifacts with a one-line description each.
- [ ] It links to `AUTOMATION.md` and `docs/project/redesign/ai-loop-engineering.md`.

## Verification

- [ ] File exists: `test -f docs/project/redesign/loop-artifacts.md`
- [ ] Mentions the run log: `grep -q runs.jsonl docs/project/redesign/loop-artifacts.md`

## Notes / updates

- 2026-07-05 — Ticket created as a safe green task to exercise one autonomous loop turn end to end.
- 2026-07-05 — Implemented: added `docs/project/redesign/loop-artifacts.md` documenting all five loop-runs artifacts (`runs.jsonl`, `checkpoint-*.md`, `notifications.log`, `loop-state.json`, `msmtp-errors.log`) in a table, with links back to `AUTOMATION.md` and `ai-loop-engineering.md`. Descriptions verified against live artifact samples. Both verification commands pass; all acceptance criteria met.
