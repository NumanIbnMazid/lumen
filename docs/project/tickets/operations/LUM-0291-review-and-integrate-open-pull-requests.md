# LUM-0291 — Review and integrate the open pull requests

**Status:** In Review
**Issue:** #424
**Created:** 2026-09-09
**Updated:** 2026-09-26
**Landed:** commit 03c5e26ecdb88e57350ea8aa1c4915adaf2ad9f4 (last of the six PRs, #423, 2026-09-26)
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

### 2026-09-09 — first integration completed
PR #349 merged to main as `2c2f712fbc556ff8c38890ad94a259674b82ff0d`. The squash tree exactly matches the independently reviewed and fully verified `51a18337cbee58022b6cb19794a472d85793e333`: local parity passed all applicable jobs, with TypeScript2639 passed/84skipped and Rust1591 passed/51skipped. Evidence: https://github.com/NumanIbnMazid/lumen/pull/349#issuecomment-5590097945. Hosted CI remains billing-blocked; #390 tracks the hosted rerun. Five other PRs remain in progress.

PR #348 merged to main as `f44ffbb8a1a2571a870f1a41001ff0c6845f1edd` after independent review and complete local parity at9371f57d6b8a85853644788f792d68a796853d10. TypeScript2639/Rust1591 passed; documented skips and host coverage gaps remain. Four PRs remain:345,347,418,423. Evidence: https://github.com/NumanIbnMazid/lumen/pull/348#issuecomment-5590221742.

2026-09-13: PRs #348 and #349 remain merged; #345, #347, #418 and #423 remain open. Recovered the interrupted transcript-sync changes exactly from the saved checkpoint and the organisation-sync repair from its local commit into durable worktrees. The owner reports continued speaker and live/saved display failures; the speech investigation is active under LUM-0287. Integration and accuracy acceptance remain incomplete.

## September 14 exact progress
Four original PRs are merged (#345, #347, #348, #349); #418 and #423 remain open.
PR #345 landed as commit `a78e25effe9ffc28199a2856c681f26dfcebb687` after
full parity (2,651 TypeScript/1,639 Rust passed). PR #347 landed as commit
`c7390fbfd79446b20f32eba7221f4fa852eec95f` after independent integration review
and exact clean-commit parity (2,651 TypeScript/1,676 Rust passed). Both squash
trees equal their tested candidates. Real two-device recovery/organisation QA
remains In Review under LUM-0269/LUM-0264; hosted reruns remain tracked in #390.

PR #418 review reproduced short-row overlap and all-short manual-lock defects,
including conflicting profile names across simultaneous clusters. The repaired
candidate `879ef26aaaf6c23fec47280f61555bf5ae87e390` passes 1,693 native package
tests with 59 skips. Independent review accepted all 24 files with 77 focused
tests passing, including anonymous and profile-linked saved-speaker refusals.
Integration onto current main and clean-commit parity are still pending. PR #423 contains the
provider, speaker and live/saved UI work, with 11 frozen quality failures still
open. Native replay was interrupted by human controls and remains unscored,
with cleanup coordination unanswered. Audited live-rate creation and curated
Plumbline records are pushed. No full speaker/native acceptance is claimed.

## All six pull requests merged — 2026-09-26
Every PR in scope is now on `main`: #349, #348, #345, #347, #418 (commit 447b13c7) and #423 (commit 03c5e26e). Each merge followed the recorded local-verification protocol: an independent review, a clean-commit `pnpm ci:parity` pass on the exact merged tree, the owner's written authorization quoted on the PR, and the coverage gaps listed. #423 was rebased onto the reviewed #418 with #418's safety behaviour as the baseline in every conflict; its speaker results were measured identical before and after the rebase.

**Why In Review, not Done.** Two parts of the original scope still need a real run: native desktop verification (blocked on this machine — macOS Accessibility for the automation host and an unreachable test database; see LUM-0287), and the two-device QA for #345/#347, tracked in LUM-0269 and LUM-0264. Hosted CI is re-run under #390 once billing is restored.
