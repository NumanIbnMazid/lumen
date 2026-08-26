# LUM-0187 — Re-run hosted verification after GitHub Actions billing recovery

**Status:** Blocked — hosted GitHub Actions cannot start any job on this repository. The account annotation reads: a recent payment failed or the Actions spending limit needs to be increased. Re-confirmed 2026-08-19 against the most recent PR Checks and Speaker harness runs, in which all ten jobs completed as failures with zero steps executed. Owner action: restore Actions billing capacity under Settings then Billing and plans. Once runners allocate, re-run PR Checks and Speaker harness against the exact replacement commit and reconcile any divergence from the local parity report.
**Track:** operations
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-30
**Updated:** 2026-08-19
**Issue:** #247
**Landed:**
**Related:** LUM-0186, canonical draft PR #242

## Problem

GitHub Actions currently fails before any step starts because account billing
or spending capacity prevents runner allocation. This is an infrastructure
block, not a product-test failure. Exact-commit local parity cannot prove the
Ubuntu runner, Node 20, Linux Tauri system-library, workflow-mechanics, matrix,
service-container, or secret-dependent behavior.

## Goals

- Restore hosted runner capacity without weakening branch protection.
- Execute every required workflow against the exact replacement commit or its
  landed squash commit.
- Reconcile every difference from local parity as a product or parity-harness
  defect.

## Non-goals

- Changing billing settings or spending limits from an agent session.
- Treating local parity as hosted CI.
- Weakening, deleting, or bypassing required checks.
- Reopening the product scope of LUM-0186.

## User stories

- As the repository owner, I want the clean replacement reverified on the
  hosted Linux workflow after billing recovery, so that a locally green macOS
  build cannot conceal a platform or workflow failure.

## Scope

### In scope

- GitHub Actions PR Checks and Speaker Harness for the replacement PR.
- Exact run URLs, target SHA, job conclusions, and any divergence from the
  immutable local parity report.
- Status synchronization across this ticket, issue #247, the Project item, and
  the replacement PR.

### Out of scope

- Editing GitHub billing or payment settings.
- Merging a red hosted run.
- Copying credentials, user identifiers, private meeting data, or raw logs
  containing sensitive values into the evidence record.

## Implementation plan

- `.github/workflows/pr.yml` — rerun every required PR job without editing the
  workflow merely to obtain a pass.
- `.github/workflows/speaker-harness.yml` — rerun the public labelled speaker
  gate on the exact target SHA.
- `reports/ci-parity/<sha>.json` — compare the immutable local report with the
  hosted job set and record declared platform gaps.
- `docs/project/tickets/operations/LUM-0187-rerun-hosted-verification-after-billing-recovery.md`
  and issue #247 — record run links, results, discrepancies, and closure
  evidence.
- Replacement PR — attach the same evidence and keep it open if any required
  job fails.

## Data model / migrations

None.

## Acceptance criteria

- [ ] Billing or spending capacity is restored without weakening branch protection.
- [ ] PR Checks and Speaker Harness start and execute real steps.
- [ ] Every required hosted job passes on the target commit.
- [ ] Run links and results are recorded in this ticket, issue #247, and the PR.
- [ ] Any disagreement with local parity opens a P0 against the parity harness.

## Evidence required before unblock

- Exact replacement commit SHA and immutable parity report.
- Exact zero-step provider failure message and run link.
- Speaker-harness commands, fixture registry entries, and results.
- Explicit owner authorization in the replacement PR or this ticket's GitHub
  issue if the blocked-CI merge exception is requested.

## Verification

- [ ] Read the failed pre-recovery runs and confirm they contain zero executed
      steps and the provider billing/spending allocation message.
- [ ] Rerun PR Checks and Speaker Harness on the exact candidate SHA.
- [ ] Confirm every required job starts, executes real steps, and passes.
- [ ] Compare hosted jobs and results to
      `reports/ci-parity/<candidate-sha>.json`.
- [ ] Read back this ticket's Project item as Done only after run links and
      conclusions are recorded and the landed SHA is on `main`.

## Coverage gaps to preserve

- Local host is macOS/arm64; hosted jobs require `ubuntu-latest`.
- Actions mechanics, matrices, services, conditions, and secret-dependent
  steps are not emulated locally.
- Linux Tauri/GTK/WebKit dependency installation is not reproduced.
- Local Node differs from the workflow-pinned Node 20.

## Risks / edge cases

- A rerun after a new commit proves only the new SHA; never attach it to an
  earlier candidate.
- A green local report can coexist with a Linux-only dependency, workflow, or
  service-container failure. Record and fix the divergence.
- GitHub may recover runner allocation while a vendor-secret job remains
  unavailable. Keep that job blocked rather than silently omitting it.
- The speaker harness is a separate workflow and must be checked explicitly.

## Owner review / decision

The owner must restore GitHub Actions billing or spending capacity. If the
replacement is considered for the recorded local-verification exception before
that recovery, the owner must authorize that exact merge in issue #247 or the
replacement PR after reviewing the immutable parity report, independent
reviews, coverage gaps, and public speaker-gate result.

## Rollout and rollback

- Rollout is evidence-only: rerun the existing workflows on the exact SHA, then
  update records.
- If any hosted job fails, keep the PR open, open or update the owning defect,
  and rerun only after a new fix commit. There is no rollback from a verification
  run.

## Notes / updates

- 2026-07-30 — Capability selection: GitHub issue/Project operations and the
  repository's blocked-verification workflow apply. The work is infrastructure
  verification, so no product-specific automation skill is needed.
- 2026-07-30 — Issue #247 and its Project item were created and read back as
  Blocked / P0 / operations / Chore.
- 2026-07-30 — Local parity is diagnostic evidence only. Hosted rerun remains
  blocked on owner-controlled GitHub billing/spending capacity.
- 2026-07-30 — Canonical draft PR #242 replaced the earlier candidate and its
  exact-head hosted PR Checks and Speaker Harness again failed with empty step
  arrays. Exact URLs and SHA are recorded on issue #247 and the PR; no merge
  exception or hosted pass is claimed.

## Status audit — 2026-08-19

- The status field said only `Blocked`. It now names the blocker and the owner action. The block
  was re-verified on 2026-08-19 rather than taken on trust: the newest hosted runs are still
  failing before any step executes, with the billing annotation attached.
