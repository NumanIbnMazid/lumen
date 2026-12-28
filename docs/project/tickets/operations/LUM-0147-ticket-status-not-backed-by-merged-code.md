# LUM-0147 — A ticket can reach "In Review" with every criterion checked and zero commits

**Status:** In Progress
<!-- Not In Review: the guard is committed but NOT merged. `git merge-base --is-ancestor
     0490544 main` fails, so the guard's own rule (a status of In Review/Done must name a
     commit reachable from the integration branch) is not satisfied yet. Setting this ticket
     to In Review would be the exact defect it exists to prevent. -->
**Landed:** <not merged — committed as 0490544 on `feat/lum-0119-speaker-harness`; `main` is at 1b01946 and is not a descendant>
**Track:** operations
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-28
**Issue:** #188
**Related:** LUM-0090, LUM-0138, LUM-0144

## Problem

The status board records intent, not reality. A ticket can be marked **In Review**
with every acceptance criterion checked and a full test-count citation, while the
code it describes exists only as uncommitted working-tree edits. The defect then
recurs in a real meeting, and the board says it is already handled.

This is not hypothetical. It is how LUM-0138 was found still live on 2026-07-28.

### The evidence

`docs/project/status-board.md:269` marks **LUM-0138 "In Review 2026-07-26"** and
cites `api 115/115, JS/TS 1,528, typecheck 14/14, lint 13/13`. The ticket has all
four acceptance criteria checked. But:

- `git log --grep` finds **zero commits** for LUM-0138 on `main` **and** on the
  current branch.
- `git show main:apps/api/src/app.ts` still contains the pre-fix line
  `const code = decision.reason === 'concurrency_limit' ? 429 : 402;`.
- The change exists only as uncommitted edits in the working tree.
- The current branch is **19 commits ahead of `main` and 0 behind**, with **134
  changed or untracked files**.

The tests genuinely passed — against code that was never committed. Nobody was
careless; the process simply has no step that ties a status transition to a
durable artifact.

### Why it matters beyond bookkeeping

The board is the input to triage. When it is wrong, the same defect is
re-investigated from scratch — as happened here — and, worse, a **real defect is
believed fixed**. LUM-0090 (P0, live latency) shows the same shape: it has carried
an "In Progress"/"In Review" reading for weeks while the defect is measurably
worse today than when the ticket was opened.

This is a defect generator. It will keep producing "still broken" reports from the
owner regardless of engineering quality, because engineering quality is not what
is failing.

## Goals

- A ticket's status is a verifiable claim about the repository.
- "Fixed" is falsifiable at a glance.

## Non-goals

- Slowing routine work, or adding ceremony to small changes.
- Retroactively re-auditing every historical ticket.
- Changing any other ticket's status to compensate for this one. Statuses should
  be corrected by the guard, once it exists, not by hand now.

## Scope

### In scope

- A required commit/PR reference on any transition to In Review or Done.
- An automated check that the reference exists and is reachable from `main`.
- A board lint that flags a ticket whose status outranks its evidence.

### Out of scope

- Enforcing where work is committed, or branch policy.

## Implementation plan

- Add a **Landed** field to the ticket template: commit SHA or PR number, plus the
  branch it is reachable from. Empty is allowed only for Todo/In Progress.
- `scripts/` check, wired into CI and runnable locally:
  - every ticket at In Review or Done has a non-empty `Landed`;
  - each referenced SHA exists and is an ancestor of `main` (or of the release
    branch) — `git merge-base --is-ancestor`;
  - the board row and the ticket file agree on status.
- Verification blocks cite the commit the tests ran against, not just counts. A
  test count with no SHA is unfalsifiable.
- Optional follow-up: a pre-flight in `/ship` that refuses to move a ticket to In
  Review while its files are dirty in the working tree.

## Acceptance criteria

- [x] A ticket at In Review or Done without a resolvable, merged commit reference
      fails the check.
- [x] The check runs in CI and is runnable locally.
      `pnpm tickets:check`; CI job `ticket-status` in `.github/workflows/pr.yml`,
      wired into `ci-pass`. Checkout uses `fetch-depth: 0` — a shallow clone would
      report every genuinely-landed ticket as `unknown-commit`.
- [x] Running it today reports LUM-0138 as unbacked — the known-true case is the
      test fixture.
- [x] The check does not fire on Todo or In Progress tickets.

## Verification

- [x] Run against the current repository and confirm it reproduces the LUM-0138
      finding without being told about it. **It does**, from a clean run with no
      knowledge of the case:

      ```
      LUM-0138  [status-mismatch]  ticket file says "In Review", board section says "Todo"
      LUM-0138  [missing-landed]   status "In Review/Todo" requires a **Landed:** commit reference
      ```

- [x] `node --test scripts/check-ticket-status.test.mjs` → `tests 29 / pass 29 / fail 0`.
- [x] Confirm no false positive on a ticket whose work is genuinely merged.
      **Done against real git history, not injected mocks.** LUM-0060 now carries
      `**Landed:** 4b4afd1, 7ff7c45, e042c2e (main)` — three real commits for its
      PII-redaction work — and the guard reports **no violation for it at all**
      (it was previously in the baseline as `missing-landed`; it is now absent from
      both the new and the baselined lists).

      All three outcomes exercised against the real repository:

      | Input | Guard verdict |
      | --- | --- |
      | `4b4afd1, 7ff7c45, e042c2e` (merged to `main`) | clean — no violation |
      | `13f66a6` (real commit, branch-only, ahead of `main`) | `not-merged: commit 13f66a6 is not an ancestor of main` |
      | `deadbee1234` (nonexistent) | `unknown-commit: commit deadbee1234 does not exist in this repository` |

      This matters because a guard that fails *everything* is indistinguishable from
      a working one until a true negative passes.

## Measured state of the board on 2026-07-29 (first run)

151 tickets checked, **102 violations**: 63 `missing-landed`, 39 `status-mismatch`.
That is the honest size of the gap this ticket describes, and it is larger than the
single LUM-0138 case that prompted it. Notable: **LUM-0090 (P0, live latency)** is
`In Progress` in its file and `In Review` on the board with no commit — exactly the
shape that let LUM-0138 be believed fixed.

Per this ticket's own non-goals the 102 are **not** hand-corrected. They are pinned in
`docs/project/ticket-status-baseline.json` and the guard fails only on **new**
violations, so it is adoptable today and the number can only ratchet down. Re-pin with
`node scripts/check-ticket-status.mjs --update-baseline`; `--report` lists the baselined
ones.

## Risks / edge cases

- Work legitimately spanning several commits needs a list, not a single SHA.
- Tickets closed as Retracted or Deferred must be exempt — LUM-0139 is retracted
  with no code and is correctly so.
- The check must not become a reason to commit prematurely; the fix is honest
  status, not forced landings.

## Notes / updates

- 2026-07-28 — Found while triaging six owner-reported defects from two real
  meetings. LUM-0138 was cited as the explanation for a live `concurrency_limit`
  failure; its code turned out never to have been committed. The actual cause was
  different (LUM-0144), so the stale status also sent the investigation down the
  wrong path before the code was checked.
- 2026-07-28 — Deliberately **not** fixed by editing statuses. Hand-correcting the
  board would hide the systemic gap that produced it. The guard is the fix.
