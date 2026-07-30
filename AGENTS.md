# AGENTS.md — Lumen

Entry point for AI coding agents (Codex CLI, Cursor, Kimi, Gemini CLI, and
any tool that reads the AGENTS.md standard). This file is a **bridge**: it
tells you where the real rules live. Do not rely on a remembered version of
any rule — read the files below at the start of every session.

## Required reading, in order

0. `.agent-mode` (root) — session mode switch. `mode: agentic` (default):
   `AGENTIC-WORKFLOW.md` governs this entire session. `mode: regular`:
   base `.rules/` stay fully mandatory, the agentic machinery applies only
   on explicit request. Never edit this file yourself; missing = agentic.
1. `.rules/README.md` — canonical rule index; follow its reading order
   (`.rules/PROCESS.md`, `.rules/git-and-authorship.mdc`,
   `.rules/security-and-privacy.mdc`, `.rules/prompt-refinement.mdc`,
   `.rules/shipping-and-tests.mdc`, `.rules/blocked-verification.mdc` when
   hosted CI cannot run at all, `.rules/lumen-theming.mdc` for UI work).
2. `AGENTIC-WORKFLOW.md` — read for the whole session in `agentic` mode; in
   `regular`, read it only when the owner explicitly requests autonomous,
   long-running, or multi-agent work. It governs budgets, checkpoints,
   usage-limit resume, owner attention, and multi-tool parity.
3. `.plumbline/core/`, then `.plumbline/project/`,
   `.plumbline/WORKFLOW.md`, and `plumbline.config.json` — the installed
   cross-tool governance and resumable-run layer. It is additive: when two
   rules overlap, follow the stricter requirement.
4. The active ticket in `docs/project/tickets/` (ticket-first development
   is mandatory for non-trivial work).

<!-- plumbline:begin — managed block, edits here are overwritten -->
## Governance (Plumbline)

Read every file in `.plumbline/core/` and `.plumbline/project/`, then
`.plumbline/WORKFLOW.md` and `plumbline.config.json`, at session start and after
resume or compaction. Never edit managed `.plumbline/core/` files or
owner-controlled `plumbline.config.json` during ordinary task work.

Use `plumb context` for the session digest. Workflow prompts live in
`.plumbline/commands/`: `plumb-run` starts governed work, `plumb-resume`
continues it, `plumb-check` verifies, `plumb-attention` escalates,
`plumb-done` closes it, and `plumb-status` reports it. If a tool does not
support slash commands, read and follow the matching command file.
<!-- plumbline:end -->

## Project quick facts

- Lumen: meeting recording, live transcription, speaker identification, and
  meeting intelligence. Desktop app plus cloud services.
- Monorepo: pnpm workspaces + Turbo. `apps/` (desktop = Tauri: React/TS in
  `src`, Rust in `src-tauri`; api; dashboard; landing; website-docs),
  `packages/` (shared TS libraries).
- Common commands: `pnpm lint` · `pnpm typecheck` · `pnpm test` (vitest) ·
  `pnpm build` · `pnpm verify`.
- Guards you must keep green when touching process/ticket files:
  `pnpm tickets:issues` · `pnpm tickets:check` · `pnpm rules:check`.

## Hard constraints (details in the rules above)

- Sole human authorship: never add AI/tool signatures or co-author trailers
  to commits, PRs, code, or docs.
- Conventional Commits; never bypass hooks; never force-push `main`; ship
  through PRs with green CI. If CI cannot run at all (billing, quota, provider
  outage), that is an infrastructure block, not a code failure and not a
  shortcut: follow `.rules/blocked-verification.mdc`, and never decide such a
  merge without the owner.
- Never commit secrets or private meeting data; scrub before publishing
  anything (see `.rules/PROCESS.md` §2).
- Never kill or reconfigure the owner's running processes.
