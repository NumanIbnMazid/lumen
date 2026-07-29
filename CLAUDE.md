# Lumen — Claude Code Guide

Orientation for agents lives in [AGENTS.md](AGENTS.md); process in
[docs/project/PROCESS.md](docs/project/PROCESS.md); automation in
[AUTOMATION.md](AUTOMATION.md). Keep this file lean.

## gstack

Use /browse from gstack for all web browsing. Never use mcp__claude-in-chrome__* tools.
Available skills: /office-hours, /plan-ceo-review, /plan-eng-review, /plan-design-review,
/design-consultation, /design-shotgun, /design-html, /review, /ship, /land-and-deploy,
/canary, /benchmark, /browse, /qa, /qa-only, /design-review, /retro, /investigate,
/document-release, /document-generate, /codex, /cso, /autoplan, /spec, /careful, /freeze,
/guard, /unfreeze, /gstack-upgrade, /learn.

## Design intelligence (ui-ux-pro-max)

Installed in `.claude/skills/` (ui-ux-pro-max + design, ui-styling, brand,
banner-design, design-system, slides). These are description-triggered — Claude
auto-invokes them on UI/design work (building/refactoring components, choosing
color/typography/spacing/layout, reviewing UI code). They inform the *build*;
gstack's `/design-review` runs the *review* pass. Update with
`npx ui-ux-pro-max-cli update`.

## Process

- **Ticket-first**: every non-trivial change needs a `LUM-####` ticket in
  `docs/project/tickets/`; keep `docs/project/status-board.md` (source of truth)
  and the GitHub "Lumen Redesign" board in sync. New tickets get a self-contained
  GitHub issue via `scripts/render-issue-body.mjs`.
- **Sprint order**: /office-hours → /autoplan → implement → /review → /qa → /ship → /retro.
- **Decide, don't pause**: take product/scope/tech decisions autonomously via
  role-switch review (record durable ones with `gstack-decision-log`). Gate ONLY
  owner-sensitive issues — cost, billing, Paddle/payment, credentials, legal,
  destructive/irreversible actions.

## Skill routing

When the user's request matches an available skill, invoke it via the Skill tool. When in doubt, invoke the skill.

Key routing rules:
- Product ideas/brainstorming → invoke /office-hours
- Strategy/scope → invoke /plan-ceo-review
- Architecture → invoke /plan-eng-review
- Design system/plan review → invoke /design-consultation or /plan-design-review
- Full review pipeline → invoke /autoplan
- Bugs/errors → invoke /investigate
- QA/testing site behavior → invoke /qa or /qa-only
- Code review/diff check → invoke /review
- Visual polish → invoke /design-review
- Ship/deploy/PR → invoke /ship or /land-and-deploy
- Save progress → invoke /context-save
- Resume context → invoke /context-restore
- Author a backlog-ready spec/issue → invoke /spec

## Multi-skill discipline (MANDATORY — applies to every session, no reminder needed)

Do NOT solo-reason through work that a specialist skill/agent does better. **Switch
skills by work phase within a single session** — think with one, design with another,
code with another, decide/verify with another. Pick proactively and silently; only
surface the choice if it changes cost/scope or is owner-gated. This is a standing rule,
not a per-request instruction.

Phase → skill (reach for these automatically). **Every name below is verified to
resolve** — the previous list carried five stale namespaced names
(`product-skills:`, `ra-qm-skills:`, `pm-skills:`, `marketing-skills:`) that do not
exist and silently no-op'd:
- **Product / scope / strategy** → /office-hours, /plan-ceo-review, `cpo-advisor`,
  `ceo-advisor`, product-management:product-brainstorming.
- **Architecture / system design** → /plan-eng-review, `senior-architect`,
  `database-schema-designer`, `migration-architect`, `rag-architect`.
- **Design / UI / UX** → ui-ux-pro-max (auto-triggered), /design-consultation, /design-review.
- **Security / crypto / biometric / auth** → /cso, `senior-security`, `ciso-advisor`,
  `gdpr-audit-prep`, `soc2-audit-prep` BEFORE committing the design.
- **ML / speech / eval** (vendor bakeoff, embeddings, DER) → `senior-ml-engineer`,
  `senior-data-engineer`.
- **Economics / pricing / margin** → `financial-analyst`, `saas-metrics-coach`,
  `pricing-strategist`; run margin side-effects through packages/billing-core.
- **Backend / API / vendor integration** → `senior-backend`, `stripe-integration-expert`.
- **Observability / logging / error handling** → `observability-designer` + `senior-security`.
- **PM / tickets / board** → product-management:write-spec, `ecc:jira`; keep issues
  self-contained + labeled.
- **Coding** → apply `tdd-guide` + `code-reviewer` discipline; **verify** with /review + /qa before /ship.
- **Decisions** → log durable ones with `gstack-decision-log`; reverse with `--supersede`.
- **Research first** → WebFetch/WebSearch or a research agent before building anything unfamiliar
  (vendor APIs, best practices) — never guess an external contract.

## Project agents (`.claude/agents/`)

For multi-discipline work, enter through the orchestrator rather than fanning out
by hand — it owns the decision and the done-gate:

- **`product-owner-orchestrator`** — CEO/product owner. Entry point for any request
  spanning engineering + security + UX + QA, or any "keep working until perfect" round.
  Decides, delegates, gates. Escalates only cost/billing/credentials/legal/destructive.
- **`staff-engineer`** — cross-layer root cause; also the adversarial verifier that
  tries to refute other agents' findings.
- **`realtime-audio-engineer`** — capture to committed line. Latency, stalls, dead
  sessions, grant resolution.
- **`speaker-identity-engineer`** — clustering, voiceprint matching, Unknown Speaker,
  attribution measurement.
- **`security-privacy-auditor`** — vendor retention, biometric/voice data, auth
  boundaries, and whether a privacy claim is actually true.
- **`qa-live-tester`** — runs the real app, reproduces defects as a user, screenshots.
- **`ux-reviewer`** — live-transcript readability, error/empty states, WCAG contrast.

Standing constraint for every delegated worker: **no git state-changing commands**
(`stash`/`checkout`/`reset`/`commit`/`clean`). The worktree carries in-progress work
across many files; a subagent once popped the owner's stash and caused a conflict.

Standard loop stays: /office-hours → /autoplan → implement (specialist skills inform the build)
→ /review → /qa → /ship → /retro; /investigate for bugs. If a skill fits and isn't used, that's a miss.
See memory `feedback_use_skills_autonomously`.
