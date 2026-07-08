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

## devkit

This repo runs on the [agentic-dev-kit](https://github.com/numanibnmazid/agentic-dev-kit).
Loop config: `devkit.config.json`. Automation guide: `AUTOMATION.md`.
Full kit docs (philosophy, guides, commands, config reference):
[docs/index.md](https://github.com/numanibnmazid/agentic-dev-kit/blob/main/docs/index.md).
- **Ticket-first**: every change needs a `LUM-####` ticket in `docs/project/tickets/`.
  A ticket enters the loop's work queue only at status **Ready** or **In Progress**
  (Todo is backlog — promote it to Ready to schedule it).
- **Sprint order**: /office-hours → /autoplan → implement → /review → /qa → /ship → /retro.
- **Decide, don't pause**: take product/scope/tech decisions autonomously via
  role-switch review (record in `docs/project/decisions.md`). Gate ONLY
  owner-sensitive issues — cost, billing, Paddle/payment, credentials, legal,
  destructive/irreversible actions.
- **Commands**: `/devkit:loop` (run the loop) · `/devkit:dashboard` (visual
  control panel for all config) · `/devkit:doctor` (health) · `/devkit:configure`
  (notifications/scheduler) · `/devkit:sync` (updates) · `ai-loop --dry-run`
  (plan from shell).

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

Phase → skill (reach for these automatically):
- **Product / scope / strategy** → /office-hours, /plan-ceo-review, product-skills:product-strategist.
- **Architecture / system design** → /plan-eng-review, engineering-skills:senior-architect,
  engineering-advanced-skills:{database-schema-designer, migration-architect, rag-architect}.
- **Design / UI / UX** → ui-ux-pro-max (auto-triggered), /design-consultation, /design-review.
- **Security / crypto / biometric / auth** → /cso, engineering-skills:senior-security,
  ra-qm-skills:{gdpr-dsgvo-expert, soc2-compliance} BEFORE committing the design.
- **ML / speech / eval** (vendor bakeoff, embeddings, DER) → engineering-skills:senior-ml-engineer,
  senior-data-engineer.
- **Economics / pricing / margin** → finance-skills:{financial-analyst, saas-metrics-coach},
  marketing-skills:pricing-strategy; run margin side-effects through packages/billing-core.
- **Backend / API / vendor integration** → engineering-skills:senior-backend, stripe-integration-expert.
- **Observability / logging / error handling** → engineering-advanced-skills:observability-designer + senior-security.
- **PM / tickets / board** → pm-skills:{senior-pm, jira-expert}; keep issues self-contained + labeled.
- **Coding** → apply tdd-guide + code-reviewer discipline; **verify** with /review + /qa before /ship.
- **Decisions** → log durable ones with `gstack-decision-log`; reverse with `--supersede`.
- **Research first** → WebFetch/WebSearch or a research agent before building anything unfamiliar
  (vendor APIs, best practices) — never guess an external contract.

Standard loop stays: /office-hours → /autoplan → implement (specialist skills inform the build)
→ /review → /qa → /ship → /retro; /investigate for bugs. If a skill fits and isn't used, that's a miss.
See memory `feedback_use_skills_autonomously`.
