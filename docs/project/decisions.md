# Decision Log — Lumen

Every autonomous decision the loop takes, newest first. Owner: to overturn a
decision, edit its entry with your ruling — the loop re-plans on its next turn.
Historical decisions predating this log live in
`docs/project/redesign/agent-handoff.md`.

<!-- Template:
## YYYY-MM-DD — <question>
- **Ticket**: LUM-####
- **Role**: product | engineering | design | security
- **Review skill**: /plan-ceo-review | /plan-eng-review | /plan-design-review | /cso
- **Decision**: <what was decided>
- **Rationale**: <why — including alternatives rejected>
- **Reversible**: yes/no + how
-->

## 2026-07-06 — Adopt agentic-dev-kit as Lumen's automation layer
- **Ticket**: (migration — chore/adopt-devkit)
- **Role**: engineering
- **Decision**: Wire Lumen to the devkit plugin via `devkit.config.json` +
  `.claude/settings.json`, mapping Lumen's existing conventions (LUM- prefix,
  tracks, Ready/In-Progress work queue, risk keywords, 1.5M cap, owner
  contacts). Kept `scripts/ai-loop/` as the legacy CI/GitHub-sync path.
- **Rationale**: The kit runner reproduces Lumen's exact selection behavior
  (verified: identical `LUM-0013 red gate` output) while adding the decision
  engine, Reflexion retries, learning→skillify, and cross-platform scheduler.
  Retiring `scripts/ai-loop/` and rewiring CI/GitHub-sync is deferred (red-zone,
  separate ticket).
- **Reversible**: yes — delete `devkit.config.json` + `.claude/settings.json`;
  `scripts/ai-loop/` remains fully functional.
