
## W1b / LUM-0147 — status-transition guard implemented (ORCHESTRATOR, COMPLETE)

The session-3 handoff called this "the most important finding" because it produces
"still broken in my real meeting" reports **independently of engineering quality**.
It is now enforced rather than described.

### What was built
- `scripts/check-ticket-status.mjs` — pure evaluation with git access injected, so the
  rules are testable without a repository.
- `scripts/check-ticket-status.test.mjs` — **29 tests, 29 pass, 0 fail** (`node --test`).
- `pnpm tickets:check` / `pnpm tickets:check:test` in root `package.json`.
- CI job `ticket-status` in `.github/workflows/pr.yml`, added to `ci-pass` needs.
  Uses `fetch-depth: 0` — a shallow clone would report every genuinely-landed ticket as
  `unknown-commit`, i.e. the guard would be worse than useless.
- `**Landed:**` added to `docs/project/templates/ticket-template.md` with the rationale.

Rules: In Review / Done require a `**Landed:**` naming a commit that (a) exists and
(b) is an ancestor of `main`; ticket file and board section must agree. Todo, In
Progress, Blocked, Deferred, Retracted, Duplicate, Won't Fix are exempt — the goal is
honest status, not forced landings.

### FIRST REAL RUN — the number is worse than the single case that prompted the ticket
**151 tickets checked, 102 violations: 63 `missing-landed`, 39 `status-mismatch`.**

It reproduces the known-true case with no knowledge of it, which was the ticket's own
acceptance test:
```
LUM-0138  [status-mismatch]  ticket file says "In Review", board section says "Todo"
LUM-0138  [missing-landed]   status "In Review/Todo" requires a **Landed:** commit reference
```
Also caught, and worth the owner's attention: **LUM-0090 (P0, live latency)** is
`In Progress` in its file and `In Review` on the board with no commit — the same shape
that let LUM-0138 be believed fixed while the owner hit it in a real meeting.

Per the ticket's own non-goals the 102 are **not** hand-corrected. They are pinned in
`docs/project/ticket-status-baseline.json`; the guard fails only on **new** violations,
so it is adoptable today and the number can only ratchet down.

### The guard caught its own author, immediately
Setting LUM-0147's file status to In Progress while its board row still said Todo
produced a fresh violation on the very next run. Fixed by moving the board row. That is
the first evidence that it works on a real edit rather than on a fixture.

### Two design decisions worth recording
1. **No heuristic for "looks like a SHA".** A first draft rejected all-digit tokens as
   "not hex" — which silently rejects `8008560`, a real commit in this repository. Git
   is the only thing that can tell `8008560` (commit) from `20260728` (a date), so both
   are extracted and `git cat-file` arbitrates. The rejected heuristic would have made
   the guard quietly wrong in the direction of passing.
2. **A checked acceptance list must never substitute for a commit.** There is an
   explicit test for this, because "all criteria checked + test counts" is exactly the
   evidence LUM-0138 carried while being unshipped.

### NOT done — the one criterion that would catch a false-positive guard
**No ticket in the repository carries a `Landed:` field yet**, so the
merged-and-passing path has been exercised only by unit tests with injected git,
never against real history. A guard that fails everything is indistinguishable from a
guard that works until one true-positive-free case passes. Settle it by adding
`Landed: 28e5da4` to LUM-0083 (whose commit is on this branch) and re-running.

### UPDATE — the open criterion is now closed against REAL git history
`LUM-0060` now carries `**Landed:** 436175c, c50d4b8, cc2e78a (main)` (its real
PII-redaction commits) and the guard reports **no violation for it at all** — it was
previously baselined as `missing-landed` and is now absent from both lists.

All three outcomes exercised against the real repository, not injected mocks:

| Input | Guard verdict |
|---|---|
| `436175c, c50d4b8, cc2e78a` (merged to `main`) | clean — no violation |
| `28e5da4` (real commit, branch-only, ahead of `main`) | `not-merged: commit 28e5da4 is not an ancestor of main` |
| `deadbee1234` (nonexistent) | `unknown-commit: commit deadbee1234 does not exist in this repository` |

A guard that fails *everything* is indistinguishable from a working one until a true
negative passes. It now has one. LUM-0147's acceptance criteria are all met; it stays
**In Progress** rather than In Review only because the guard's own code is uncommitted,
which is precisely the rule it enforces.
