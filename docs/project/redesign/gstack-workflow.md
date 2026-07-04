# gstack workflow for Lumen redesign

**Created:** 2026-07-05  
**Related:** `LUM-0030`, `LUM-0040`

This file makes the redesign workflow explicit so another agent can continue it even if the active model/provider changes.

## Required loop sequence

For every non-trivial slice:

1. **Office-hours / product shaping** — clarify user value, wedge, and scope.
2. **Spec** — create or update the repo-local ticket before implementation.
3. **Autoplan / plan reviews** — run CEO, design, engineering, and DX reviews for risky or broad plans.
4. **Implementation** — one ticket per loop; do not mix unrelated changes.
5. **Investigate** — use when behavior is broken or root cause is unknown.
6. **Browse / QA / QA-only / design-review** — verify UI and product flows with evidence.
7. **Review / health / CSO** — run code quality, security, and pre-landing review before PR.
8. **Document-release** — update docs/runbooks after behavior changes.
9. **Ship** — push branch, create PR, reference ticket IDs, no AI/tool attribution.
10. **Land-and-deploy / canary** — merge, deploy, and verify production when configured.
11. **Context-save** — save state before stopping or switching agents.

## When to use each workflow

| Situation | gstack workflow |
|---|---|
| New product idea or major rethink | `/office-hours` |
| Turn broad request into tickets/issues | `/spec` |
| Full plan gauntlet with auto-decisions | `/autoplan` |
| Strategy/scope pressure test | `/plan-ceo-review` |
| Architecture/data/test review | `/plan-eng-review` |
| UI/UX plan review | `/plan-design-review` |
| Developer-facing/API/CLI review | `/plan-devex-review` |
| Bug/root cause | `/investigate` |
| Browser product QA | `/qa` or `/qa-only` |
| Visual polish | `/design-review` |
| Performance | `/benchmark` or `/web-perf` |
| Security | `/cso` |
| PR/code diff | `/review` |
| Release PR | `/ship` |
| Merge/deploy/canary | `/land-and-deploy`, `/canary` |
| Resume after interruption | `/context-restore` |
| Save before interruption | `/context-save` |

## Current applied subset

This initial loop applied the planning subset manually within Codex/Fugu:

- `office-hours` framing: product reset, user value, wedge, and scope.
- `spec` behavior: tickets `LUM-0030` through `LUM-0042` were created before implementation.
- `autoplan` behavior: CEO/design/eng/DX concerns were pre-structured into phased tickets, but a full interactive `/autoplan` review still needs to run on the design plan before code implementation.

## Next required gstack checkpoint

Before implementing `LUM-0034` desktop redesign code, run a real full review gate:

1. `/autoplan docs/project/redesign/2026-lumen-ai-meeting-platform-redesign.md`
2. Resolve user challenges/taste decisions.
3. Mark `LUM-0034`, `LUM-0037`, and/or `LUM-0038` as `Ready`.
4. Then implement one ticket at a time.
