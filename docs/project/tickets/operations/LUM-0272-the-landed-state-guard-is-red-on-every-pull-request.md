# LUM-0272 — The landed-state guard is red on every pull request

**Status:** Done
**Track:** operations
**Priority:** P1
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-02
**Updated:** 2026-09-02 (merged in PR #355)
**Issue:** #354
**Landed:** commit 55cba7e8
**Related:** LUM-0147 (the guard this breaks), LUM-0113 (repair the PR CI merge
gate)

## Problem

"Ticket status backed by merged code" has failed on **every** recent pull
request — #342, #346, #350, #352 — reporting 65 tickets whose landed commits are
supposedly not merged. Every one of those 65 is a false alarm. The same command
passes locally.

That is worse than a gate that does nothing. `.rules/git-and-authorship.mdc`
requires all CI checks green before merge; a check that is permanently red
either blocks every merge or, in practice, teaches everyone to merge past it —
and once people merge past one red check they stop reading the others. This
guard exists because a ticket marked done-but-unshipped let a defect reach a
real meeting. It has not been able to catch that for some time.

## Cause

`scripts/check-ticket-status.mjs` asks `git merge-base --is-ancestor <sha> main`,
defaulting `baseRef` to the bare name `main`.

A developer clone has a local `main` branch, so it resolves and the guard works.
A CI checkout has no local `main` — `actions/checkout` creates a branch only for
the ref it checks out, and for a pull request that is the merge ref. Git's
revision rules resolve a bare name against `refs/heads/`, `refs/tags/`,
`refs/remotes/<name>`, and `refs/remotes/<name>/HEAD` — **not** against
`refs/remotes/origin/main`. So the command fails with "unknown revision",
`realIsAncestor` catches it and returns `false`, and every ticket that names a
genuinely merged commit is reported as not merged.

`fetch-depth: 0` in the workflow is correct and is not the problem — the history
is all there. Only the name fails to resolve.

Reproduced exactly, in a fresh clone of this repository:

```text
$ node scripts/check-ticket-status.mjs
NEW status claims not backed by merged code (65):
  LUM-0022  [not-merged]  commit 09925c3 is not an ancestor of main
  …

$ node scripts/check-ticket-status.mjs --base origin/main
OK — 267 tickets evaluated, no new unbacked status claims.
```

## Approach

Resolve the base ref once, before any ancestry question, trying the candidates
in order — the given name, then `origin/<name>`, then `refs/remotes/origin/<name>`
— and use the first that resolves. An explicit `--base` is honoured as given and
only falls back within that same name.

If none resolves, say so and skip the ancestry checks rather than reporting
every ticket as unmerged. A guard that cannot see the integration branch does
not know that the work is missing; it knows that it cannot tell. Those are
different answers and only one of them is honest.

## Out of scope

- The 38 baselined violations. They are real and pre-dated the guard.
- Any ticket's status. This changes what the guard can see, not what is true.

## Acceptance criteria

1. The guard passes in a fresh clone with no local `main`, and reports the same
   result there as in a developer clone.
2. An unresolvable base ref is reported as unresolvable and skips ancestry
   checks; it never manufactures `not-merged` violations.
3. An explicit `--base` still works, including for a ref that only exists on the
   remote.
4. Genuine violations are still caught — a ticket naming an unmerged commit is
   still reported when the base ref does resolve.

## Verification

- `node --test scripts/check-ticket-status.test.mjs`
- `node scripts/check-ticket-status.mjs` in a fresh clone with no local `main`,
  which is the case that has been failing.
