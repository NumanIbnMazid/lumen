# Lumen repository rules

This directory is the canonical source for repository-wide working rules.
Tool-specific entrypoints link here and must not become competing copies of
the policy. The owner approved the current entrypoint set in LUM-0182: root
`AGENTS.md` (Codex/Kimi/other AGENTS.md-standard tools), root `CLAUDE.md`
(Claude Code), and `.cursor/rules/repository-rules.mdc` (Cursor). Keep them
as short discovery bridges; agents must not add new entrypoints without an
owner-approved ticket.

Autonomous operation (long/unattended runs, budgets, checkpoints,
usage-limit resume, owner-attention escalation) is governed by the canonical
root manual `AGENTIC-WORKFLOW.md`, which layers on top of these rules and
never overrides them.

That manual is followed **by default**, not on request: root `.agent-mode`
ships `mode: agentic`, and `scripts/agents/session-context.sh` injects the
governance digest at session start (wired for Claude Code and Gemini CLI;
other tools call it from their own session hook when supported).
The owner switches the behavior in `.agent-mode`; agents never edit it.

## Required reading order

Before non-trivial work:

1. Read `.rules/PROCESS.md` for tickets, GitHub Project synchronization, skill
   selection, owner-friendly communication, and completion rules.
2. Read `.rules/git-and-authorship.mdc` before any commit, PR, or push.
3. Read `.rules/security-and-privacy.mdc` before touching secrets, config,
   dependencies, user data, or anything that gets published.
4. Read `.rules/prompt-refinement.mdc` before acting on any prompt that is
   not trivial or purely conversational.
5. Read `.rules/shipping-and-tests.mdc` before implementation and again before
   handoff or shipping.
6. Read `.rules/blocked-verification.mdc` when hosted CI cannot run at all
   (billing, quota, or provider outage) — never treat that as a code failure or
   as permission to skip the gates.
7. For desktop UI work, also read `.rules/lumen-theming.mdc`.
7b. Before the first native action of any session that operates the real
   desktop app or the admin dashboard, read
   `docs/guides/11-LIVE-DESKTOP-TESTING.md` and
   `.plumbline/project/50-desktop-navigation.md`. Read them from disk, not
   from memory of an earlier session, and update the runbook in the same
   change whenever a user flow, control label, route, permission prompt, or
   replay guard moves.
8. Read root `AGENTIC-WORKFLOW.md` whenever root `.agent-mode` says
   `mode: agentic` (the default — it then governs the whole session), and in
   `mode: regular` whenever the owner explicitly requests autonomous,
   long-running, or multi-agent work. Agents never edit `.agent-mode`; the
   switch is the owner's.

All rules marked mandatory or `alwaysApply: true` apply together. If two rules
appear to conflict, stop at the narrower safe boundary, record the conflict in
the active ticket, and resolve the canonical documents rather than silently
choosing one.

## Keeping the rule surface healthy

- Add repository-wide policy here first.
- Keep tool-specific entrypoints short and link back here.
- Update live references when a canonical rule moves. Historical audits and
  handoffs may retain the path that was true when they were written.
- Review the available skill catalog at task start/resume and at meaningful
  phase changes. Enumerate the catalog, but load only the skills selected for
  the current work.
