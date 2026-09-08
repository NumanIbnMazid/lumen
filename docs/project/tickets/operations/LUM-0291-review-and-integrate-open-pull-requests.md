# LUM-0291 — Review and integrate the open pull requests

**Status:** In Progress
**Issue:** #424
**Created:** 2026-09-09
**Updated:** 2026-09-09
**Landed:**
**Owner:** Numan Ibn Mazid
**Track:** operations
**Priority:** P0
**Type:** chore

## Problem
Six open PRs contain related unmerged product and test work. The owner requests review, repairs and integration to main, using local verification while hosted CI is billing-blocked.

## Goals
Review and integrate PRs #345, #347, #348, #349, #418 and #423 without losing dependent changes or publishing unsupported verification claims.

## Scope
### In scope
Independent correctness/security review, concrete review repairs, dependency-aware integration, current local checks, renewed Muse and native desktop verification, and synchronized ticket/Project status.
### Out of scope
Production data changes, permanent weakening of branch protection or hooks, unrelated redesign and universal speech accuracy guarantees.

## Plan
Review exact PR heads and dependencies. Repair transcript key/account isolation, escrow concurrency and sync cursors; folder/tag propagation; test lock order; saved-speaker negative evidence and cancellation. Keep historical handoff explicitly archival. Validate each candidate, then squash merge in dependency order and recheck main. Preserve failed acceptance as open tracked work.

## Acceptance criteria
All six PRs have recorded independent review; actionable findings are repaired or explicitly resolved with evidence. Merged work is present on main, with local verification results and CI coverage gaps recorded. Ticket, issue and Project status agree. No unverified accuracy or hosted-CI pass is claimed.

## Verification
Focused red-before/green-after regressions, applicable package checks, pnpm ci:parity on clean candidate commits, ticket/rules/privacy guards, registered real-service Muse and isolated native tests. Record exact failures and unsupported lanes. Re-run hosted checks once infrastructure is restored.

## Rollout
Use ordinary PR squash merges and the owner-authorized billing-blocked local protocol. Preserve existing safeguards and published work. Schema changes remain additive and independently reviewed.

## Notes
2026-09-09: Owner explicitly authorized all six current PR merges and hosted billing CI bypass, and reported the key/permissions fixed. Muse key presence, Accessibility and Screen Recording preflights pass. M1 supervised, existing repository ceilings, cost unmetered. Capabilities selected: independent sync security reviewer, test/document reviewer, speech reviewer and scoped implementers; repository local parity workflow. Root coordinates sequential GitHub integration.

2026-09-09 scope addition: owner requested Plumbline runs in git. Publish reviewed run manifests, plans, decisions, verification snapshots and review findings under each run’s published directory. Raw runtime state, environment files and unsanitized captures stay ignored. This does not assert completion.
