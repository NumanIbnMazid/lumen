# Lumen repository rules

This directory is the canonical source for repository-wide working rules.
Tool-specific entrypoints must link here rather than become competing copies of
the policy. The current Cursor bridge is
`.cursor/rules/repository-rules.mdc`; root `AGENTS.md` and `CLAUDE.md`
entrypoints are intentionally owner-managed and may be absent.

## Required reading order

Before non-trivial work:

1. Read `.rules/PROCESS.md` for tickets, GitHub Project synchronization, skill
   selection, owner-friendly communication, and completion rules.
2. Read `.rules/git-and-authorship.mdc` before any commit, PR, or push.
3. Read `.rules/shipping-and-tests.mdc` before implementation and again before
   handoff or shipping.
4. For desktop UI work, also read `.rules/lumen-theming.mdc`.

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
