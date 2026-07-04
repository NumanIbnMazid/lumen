# Mandatory development process

## 1. Ticket-first implementation

Before starting non-trivial work, create or update a ticket in `docs/project/tickets/`.

A valid ticket must include:

- stable ticket id (`LUM-####`), title, status, owner, track, priority;
- problem statement and user impact;
- scope and explicit out-of-scope;
- implementation plan with concrete file paths/modules;
- acceptance criteria;
- verification plan;
- rollout/migration notes when relevant;
- links to briefs/audits/plans.

## 2. Status hygiene

When work starts, set status to `In Progress` and update `docs/project/status-board.md`.
When work is complete, set status to `In Review` or `Done` and record verification.
If blocked, set `Blocked` and name the blocker.

## 3. Relationship to audits and plans

- Each audit finding that requires work should map to one or more tickets.
- Audit implementation plans under `docs/audits/plans/` should reference the tickets that execute them.
- Tickets may supersede older TODO lists; do not maintain hidden TODOs only in code comments.

## 4. Ticket ids

Use monotonically increasing ids:

```text
LUM-0001-auth-fail-closed.md
LUM-0002-signed-entitlements.md
```

Do not renumber existing tickets. If a ticket is split, create new ids and mark the old ticket as superseded/closed with links.

## 5. Definition of Done

A ticket is `Done` only when:

- acceptance criteria are met;
- tests/typechecks relevant to the touched apps pass;
- docs/runbooks are updated if behavior changed;
- migrations are safe and documented;
- status board is updated;
- any follow-up work is represented by tickets.
