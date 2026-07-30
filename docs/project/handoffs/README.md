# Repository handoffs

Raw agent transcripts, local runtime dumps, private meeting measurements, and
owner-machine paths do not belong in repository history.

Durable continuation state belongs in:

- the active ticket under `docs/project/tickets/`;
- `docs/project/status-board.md`;
- the synchronized GitHub issue and Project item;
- a scrubbed testing runbook under `docs/project/testing/`;
- a gitignored run checkpoint under `reports/agent-runs/`.

The current core-quality continuation guide is
`docs/project/testing/core-feature-hardening-handoff.md`.
