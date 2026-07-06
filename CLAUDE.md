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
