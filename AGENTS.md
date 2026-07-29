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
   `.rules/security-and-privacy.mdc`, `.rules/shipping-and-tests.mdc`,
   `.rules/lumen-theming.mdc` for UI work).
2. `AGENTIC-WORKFLOW.md` — the agentic operations manual: prompt
   refinement, autonomous/overnight runs, budgets, checkpoints, usage-limit
   resume, owner-attention escalation, multi-tool parity.
3. The active ticket in `docs/project/tickets/` (ticket-first development
   is mandatory for non-trivial work).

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
  through PRs with green CI.
- Never commit secrets or private meeting data; scrub before publishing
  anything (see `.rules/PROCESS.md` §2).
- Never kill or reconfigure the owner's running processes.
