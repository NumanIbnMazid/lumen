# LUM-0314 — The CI gate fails when a check never ran

**Status:** Done
**Landed:** commit 70dc3887084f3ed60b90830207d029e672bb264f (PR #498)
**Issue:** #481
**Created:** 2026-10-06
**Updated:** 2026-10-06
**Owner:** Numan Ibn Mazid
**Track:** operations
**Priority:** P2
**Type:** bug
**Related:** LUM-0282, LUM-0308

## Problem

The `CI Pass` job in `.github/workflows/pr.yml` is the one line that says "every check passed".
It fails only when a job it waits for *failed*:

```
if [[ "${{ contains(needs.*.result, 'failure') }}" == "true" ]]; then
```

A job that was cancelled or skipped never ran, and `CI Pass` still turns green. On 2026-10-05,
during GitHub's Actions outage, PR #480's first run had six of its eleven jobs cancelled with zero
steps ("The job was not acquired by Runner of type hosted even after multiple attempts"), and
`CI Pass` reported success. The PR was merged only after a fifth attempt ran every job.

`main` has no branch protection or ruleset (checked 2026-10-06: GitHub answers "Branch not
protected"), so the merge gate is the person or agent reading the checks. A green summary that
hides checks which never ran misleads exactly them.

## Goals

`CI Pass` is green only when every check it stands for actually ran and passed.

## Scope

### In scope

- `.github/workflows/pr.yml`: `CI Pass` fails unless every job it waits for succeeded — a
  cancelled, skipped or failed job fails it — and names the jobs that did not succeed. No job in
  `pr.yml` is meant to be skipped as a whole (the Python jobs skip steps when there is no sidecar,
  not the job).
- The same check for any other summary job in `.github/workflows/`, if one exists.

### Out of scope

- Which jobs run, what they run, and which runners they use.
- Branch protection itself (the owner's decision).

## Plan

1. Replace the `contains(needs.*.result, 'failure')` test with a check that every entry of
   `needs` has result `success`, printing each job and result that is not.
2. Verify on a PR run that passes, and on one where a job is cancelled by hand.

## Acceptance criteria

1. A run in which any needed job is cancelled, skipped or failed shows `CI Pass` red, naming the
   job.
2. A run in which every job succeeded shows `CI Pass` green, as today.

## Verification

A passing PR run; one run with a job cancelled by hand showing `CI Pass` red; `pnpm rules:check`
if the rules mention the gate; an independent review.

## Notes

2026-10-06 — Opened on the owner's decision ("Yes, open a ticket"), found while PR #480 waited out
GitHub's Actions outage (LUM-0311 run). To be fixed in its own PR. Capabilities: none beyond the
repository's own CI and checks; the independent reviewer before merge.

2026-10-06 — Started. `CI Pass` now reads every needed job's result and fails unless all of them are `success`,
printing each job that is not with its result (`cancelled`, `skipped` or `failure`). The other
workflows have no pass/fail summary job (`audit.yml`'s report job and the deploy steps in `docs.yml`
and `release.yml` depend on other jobs, but none of them is a gate; `speaker-harness.yml` is a
single job). `scripts/ci-parity.mjs` reads only the summary job's `needs:` list, which is unchanged.
Capabilities: none beyond the repository's own CI; a fresh reviewer agent before merge.

- **Verified on GitHub** (PR #498, run 37532562022). Attempt 1: all 11 jobs succeeded and `CI Pass`
  was green ("All CI jobs passed."). Attempt 2, re-run and cancelled by hand while 10 jobs were in
  progress: 8 jobs cancelled and 3 succeeded; `CI Pass` still ran and failed, naming each cancelled
  job; before the change that run would have been green. Attempt 3, a full re-run: green.
- **What changes for readers of the checks.** A run that a newer push supersedes
  (`cancel-in-progress`) now shows `CI Pass` red on the old commit; the newer run is the one that
  counts. A red `CI Pass` caused by cancelled jobs is cleared by "Re-run failed jobs", which re-runs
  cancelled jobs too and carries the passed ones over as successes.
- **Independent review:** approve with nits. Applied: a guard so an empty job-results value fails
  instead of reporting a pass; a comment on why `if: always()` stays (the documented `!cancelled()`
  alternative would make a cancelled run show `CI Pass` skipped, which reports success); these
  notes.

2026-10-06 — Landed and closed.

- PR #498 merged on main as commit 70dc3887, a squash of the reviewed and checked head, after an
  independent review (approve with nits, applied) and CI 13 of 13 on the final commit, where `CI
  Pass`, guard included, printed "All CI jobs passed."
- **Acceptance criteria met.** (1) A run with needed jobs cancelled shows `CI Pass` red, naming each
  job (PR #498, run 37532562022, attempt 2: eight jobs named). (2) A run in which every job
  succeeded shows `CI Pass` green (attempts 1 and 3, and the final commit's run).
- **Status: Done.** Branch protection on `main` stays the owner's decision; with or without it, the
  summary no longer turns green over checks that did not finish.
