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
- 2026-07-05 — Loop checkpoint (Claude Fable 5, /plan-eng-review → implement):
  - Ran a full eng review + Codex outside voice on the LUM-0040 autonomy design.
    Design doc hardened at `~/.gstack/projects/NumanIbnMazid-lumen/numanibnmazid-redesign-lumen-ai-meeting-platform-design-20260705-125824.md`.
  - Autonomy is now a runtime mode: `full` (default) / `hybrid` / `human`. `full` grinds the
    green backlog unattended; red/unknown tickets need `--allow-red-unattended` (off by default)
    so the fail-closed classifier is a real guardrail.
  - Implemented the pure policy core: `scripts/ai-loop/lib/policy.mjs` —
    `classifyTicketRisk` (fail-closed unknown→red, self-mod→red, red-keyword-wins),
    `resolveMode`, `allowRedUnattended`, `shouldRunUnattended` (full truth table),
    `parseVerificationCommands` (reads existing `## Verification` sections, no new frontmatter).
  - Backfilled the two untested libs: `context.test.mjs`, `notify.test.mjs`. Added `policy.test.mjs`.
  - Verification run: `pnpm loop:test` → 42 pass / 0 fail (was 15); `pnpm exec biome check scripts/ai-loop/lib/*.mjs` clean.
  - Remaining Phase 1 (14 tasks in `~/.gstack/projects/NumanIbnMazid-lumen/tasks-eng-review-*.jsonl`):
    wire `run.mjs` executor spawn (timeout + non-interactive), git-snapshot + diff-scope guard,
    dedicated-worktree + clean-tree refusal, `LUMEN_NOTIFY_EMAIL_CMD` fallback (A2 prereq before
    `--live`), credit-limit notify-first, secret scan, assertion-integrity, daily-cap persistence,
    executor-never-marks-Done, red starvation guard.
  - Blockers before real `--live`: A2 (OpenClaw is SPOF for exec+notify) → wire email fallback first.

- 2026-07-05 — Loop checkpoint (Claude Fable 5 — executor wiring):
  - Executor is now **Claude-primary** (`claude -p` headless / non-interactive), Fugu/Codex
    side fallbacks, behind `lib/executor.mjs` `runExecutor()` seam (timeout + env allowlist +
    no stdin). Corrected from the prior Fugu-default assumption.
  - Rewrote `run.mjs` into a gated live pipeline: resolveMode/executor/allowRed →
    `decideTurn` (execute|gate|none) → live preflight (`preflightLive`: A2 email-fallback OR
    `--allow-notify-spof`, + clean worktree) → `runExecutor` → `classifyResult` notify-first on
    credit/rate/auth → guards (`checkDiffScope` + `scanSecrets` + parsed `## Verification`) →
    commit WIP (staged files only, never -A) → `markInReview` (never Done) → notify with diff.
  - New tested libs: `policy.mjs`, `orchestrate.mjs`, `guard.mjs`, `git.mjs`, `executor.mjs`,
    `minimatch.mjs` (+ backfilled `context`/`notify`). `pnpm loop:test` → **74 pass / 0 fail**.
    Biome clean across 26 ai-loop files.
  - Fixed a fail-closed bug the dry-run caught: ticket file paths all contain `docs/`, which
    leaked the green keyword `doc` onto every ticket. Classification now uses title+track only;
    regression test added. Verified: LUM-0018→red, LUM-0044→green, LUM-0031→green.
  - Remaining Phase-1 hardening (not blocking MVP): dedicated per-ticket worktree isolation
    (today clean-worktree preflight guards it), wire `assertionIntegrityOk` into run.mjs via
    `git show base:path`, daily-token-cap persistence, red-starvation guard. Tasks T10/T11/T14 +
    worktree in `tasks-eng-review-*.jsonl`.
  - To run a real turn: set `LUMEN_NOTIFY_EMAIL_CMD` (A2), keep a clean tree, then
    `node scripts/ai-loop/run.mjs --live` (green tickets) — Claude executes, guards gate the commit.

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
