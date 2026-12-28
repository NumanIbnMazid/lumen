# LUM-0182 — Autonomous agentic operations: cross-tool harness, budget, resume, and owner-attention protocol

**Status:** Blocked — hosted GitHub Actions cannot start any job on this repository. The account annotation reads: a recent payment failed or the Actions spending limit needs to be increased. Re-confirmed 2026-08-19 against the most recent PR Checks and Speaker harness runs, in which all ten jobs completed as failures with zero steps executed. Owner action: restore Actions billing capacity under Settings then Billing and plans. Once runners allocate, merge PR #161 first and then PR #240, which is stacked on it.
**Track:** operations
**Priority:** P1
**Owner:** Numan Ibn Mazid
**Created:** 2026-07-30
**Updated:** 2026-08-19
**Issue:** #239
**Landed:**
**Related:** LUM-0024, LUM-0044, LUM-0147, LUM-0181, `.rules/`

## Problem

Lumen is developed with several AI coding tools (Claude Code, Cursor, Codex
CLI, Kimi, and others), sometimes in long unattended sessions that run
overnight or across multiple days. Today the repository has strong process
rules under `.rules/`, but no operating manual for *autonomous* work:

- There is no cross-tool entrypoint. Tools that follow the open `AGENTS.md`
  standard (Codex, Cursor, Kimi, Gemini CLI) find nothing at the root, so
  each session depends on the operator remembering to point the tool at
  `.rules/`.
- There is no defined behavior for the hard scenarios of unattended work:
  usage/token limits running out mid-run while multiple subagents are active,
  crash recovery, knowing when the limit resets and resuming automatically,
  and escalating decisions that only the owner can make.
- There is no prompt-intake standard. A short novice prompt fed directly to
  an agent produces low-quality, expensive work; the rewrite-and-confirm step
  is currently ad hoc.
- There is no cost policy. Model routing (cheap vs. expensive models), context
  budgeting, and per-run spend ceilings are left to each session's judgment.

The result: long runs are riskier and more expensive than they need to be,
and behavior varies by tool and by session.

## Goals

- One canonical, owner-readable document that defines the autonomous agentic
  workflow end to end, discoverable from every tool.
- Root `AGENTS.md` (open standard, read by Codex/Cursor/Kimi/Gemini) and
  `CLAUDE.md` (Claude Code) as short bridges that route every tool into
  `.rules/` and the workflow document — no duplicated policy.
- Defined, testable protocols for: prompt refinement, run checkpointing,
  usage-limit exhaustion and auto-resume, owner-attention escalation, budget
  and model routing, and safe stop conditions.
- Everything an agent must "always do" lives in discoverable rules files, so
  nothing depends on session memory.

## Non-goals

- Building or vendoring a swarm-orchestration framework. Independent audits
  of the popular option (ruvnet/ruflo, formerly claude-flow) found most of
  its tool surface non-functional; we adopt its useful *ideas* (file-based
  checkpoints, cost ledger) without the dependency.
- Changing product code, CI pipelines, or branch protections.
- Automating GitHub Project field writes (existing PROCESS.md flow stays).

## User stories

- As the owner, I can hand any AI tool a one-line prompt and the tool will
  refine it into a scoped, budgeted plan before spending tokens on it.
- As the owner, I can start an overnight run and find in the morning either
  finished, verified work — or a checkpointed state with a clear attention
  file explaining exactly what is blocked and what decision is needed.
- As the owner, when usage limits cut a run short, the run resumes by itself
  once the limit window resets, without losing completed work.

## Scope

### In scope

- `AGENTIC-WORKFLOW.md` (repo root) — the single canonical operations doc.
- `AGENTS.md` and `CLAUDE.md` (repo root) — short cross-tool bridges.
- `.rules/README.md` reading-order registration of the new document.
- `scripts/agents/resume-watchdog.sh` — usage-limit watchdog and auto-resume
  helper for unattended runs.
- Run-state conventions under `reports/agent-runs/` (checkpoints, budget
  ledger, attention queue).

### Out of scope

- Retrofitting historical tickets or audits.
- Tool-specific agent definition files (`.claude/agents/`, `.cursor/agents/`)
  beyond what the document specifies as conventions.
- Any change to `.rules/PROCESS.md` semantics (this ticket layers on top).

## Implementation plan

1. Research current practice: Cursor subagents, ruvnet/ruflo, the
   awesome-claude-code catalog, the AGENTS.md open standard, usage-limit
   auto-resume tooling, and cost-routing patterns (done in-session; findings
   summarized in the workflow document's appendix).
2. Write `AGENTIC-WORKFLOW.md` at the repo root covering: rule precedence and
   discovery; operating modes; prompt refinement protocol; orchestration
   tiers and role separation; budget and model routing; checkpoint/resume;
   usage-limit exhaustion playbook; owner-attention protocol; failure
   scenario playbook; multi-tool interop matrix.
3. Add root `AGENTS.md` and `CLAUDE.md` bridges that link `.rules/` and the
   workflow document without duplicating policy.
4. Add `scripts/agents/resume-watchdog.sh` and the `reports/agent-runs/`
   layout it manages.
5. Register the document in `.rules/README.md` reading order and keep
   `.cursor/rules/repository-rules.mdc` pointing at `.rules/` only.
6. Run `pnpm rules:check`, `pnpm tickets:issues`, `pnpm tickets:check`;
   update the status board; ship via PR.

## Acceptance criteria

- Root `AGENTS.md`, `CLAUDE.md`, and `AGENTIC-WORKFLOW.md` exist; the bridges
  contain no policy of their own beyond discovery and quick-start facts.
- The workflow document answers, explicitly and in owner-readable language:
  what happens when usage runs out mid-run with subagents active; how a run
  resumes when the limit resets; how an agent escalates for owner attention;
  how a novice prompt is refined before execution; how models are routed for
  cost; when an autonomous loop must stop.
- `pnpm rules:check` passes with the new entrypoints in place.
- `pnpm tickets:issues` and `pnpm tickets:check` pass.
- Status board row exists and matches this ticket's status.

## Verification plan

- `pnpm rules:check` — rule surface discovery guard.
- `pnpm tickets:issues && pnpm tickets:check` — ticket/board guards.
- `bash -n scripts/agents/resume-watchdog.sh` — syntax check; plus a dry-run
  invocation documented in the script header.
- Manual read-through of every new doc against `.rules/PROCESS.md` §5
  (owner-readable writing standard).

## Rollout / migration notes

- Additive only; no behavior change for existing tooling. Cursor keeps
  reading `.cursor/rules/repository-rules.mdc`; tools that read `AGENTS.md`
  gain discovery they previously lacked.
- `.rules/README.md` previously stated root `AGENTS.md`/`CLAUDE.md` are
  owner-managed and may be absent; the owner requested them in this ticket,
  so that note is updated to reflect that they now exist as managed bridges.

## Links

- `.rules/PROCESS.md`, `.rules/README.md`
- Research sources: cursor.com/docs/subagents, github.com/ruvnet/ruflo,
  github.com/hesreallyhim/awesome-claude-code, agents.md (open standard)

## Notes

- **2026-07-30 — Skill selection (PROCESS §4):** enumerated the live catalog
  and selected: `ecc:autonomous-loops` (loop architectures, stop conditions,
  cross-iteration context bridging — core subject matter),
  `ecc:agent-harness-construction` (context budgeting, recovery contracts,
  anti-patterns for the harness design), `ecc:token-budget-advisor`
  (depth/token estimation heuristics informing the budget policy), and
  `ecc:prompt-optimizer` (the 6-phase prompt-refinement pipeline adapted into
  the Prompt Refinement Protocol). Review/shipping phase adds no code skills;
  the work is documentation plus one shell script.
- **2026-07-30 — Blocked (delivered, waiting on the owner to unblock the
  merge chain):** full scope is implemented and pushed on
  `docs/lum-0182-agentic-operations` (commit `590236a`), PR #240, stacked on
  the LUM-0181 rules branch because `.rules/` exists only there — merge
  order is PR #161 then PR #240. Verification: `pnpm tickets:issues`
  (180 OK), `pnpm tickets:check` (no new unbacked claims),
  `pnpm rules:check` (8 entrypoints discoverable), `bash -n` on the
  watchdog script. Blocker: GitHub Actions cannot start any job until the
  owner resolves the billing/spending-limit issue recorded on LUM-0181
  (**Settings → Billing & plans**); the landed-state gate stays unmet until
  both PRs merge to `main`, so this ticket does not claim In Review or
  Done.
- **2026-07-30 — Research summary:** Cursor subagents = markdown+frontmatter
  agent definitions with depth-capped nesting and background resume; ruflo's
  orchestration audited as largely non-functional (adopt file checkpoints and
  cost-ledger ideas only); awesome-claude-code and the AGENTS.md standard
  surveyed for auto-resume and cross-tool discovery practice.

## Status audit — 2026-08-19

- The status field said only `Blocked`. The blocker (hosted CI cannot allocate a runner) and the
  owner action (restore Actions billing, then merge PR #161 followed by PR #240) are now named in
  the status itself. Verified still blocking on 2026-08-19.
