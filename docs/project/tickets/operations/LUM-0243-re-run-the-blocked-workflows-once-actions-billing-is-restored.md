# LUM-0243 — Re-run the blocked workflows once Actions billing is restored

**Status:** Blocked
**Track:** operations
**Priority:** P1
**Type:** chore
**Owner:** Unassigned
**Created:** 2026-08-26
**Updated:** 2026-10-23
**Issue:** #305
**Related:** LUM-0182

## Why this exists

`.rules/blocked-verification.mdc` §6 requires a follow-up ticket whenever a merge
proceeds on recorded local verification instead of hosted CI. This is that ticket.

GitHub Actions on this repository is billing-blocked. Every job on the `PR Checks`
run for commit `802f2c5c` completed as **failed within 2 to 4 seconds with zero
steps executed**, annotated:

> The job was not started because recent account payments have failed or your
> spending limit needs to be increased. Please check the 'Billing & plans'
> section in your settings

That is an infrastructure block, not a code failure.

## What must happen when billing is restored

1. Re-run **both** blocked workflows on the merge commit, not just one:
   - `.github/workflows/pr.yml` — the 11 required jobs the parity gate substituted for.
   - `.github/workflows/speaker-harness.yml` — the `DER regression gate`. **The parity
     gate does not cover this workflow.** `scripts/ci-parity.mjs` derives its job set
     from `pr.yml` alone, so the speaker harness was substituted separately by running
     `bash scripts/speaker-harness.sh` locally, exactly as that workflow's own header
     instructs.
2. Compare each result against the recorded evidence on the pull request.
3. **If the hosted re-run disagrees with the parity report, file a P0 against
   `scripts/ci-parity.mjs` before trusting it again.** A gate that lies is worse than
   the outage it covered for. This instruction is `blocked-verification.mdc`'s own, and
   it is repeated here so it is not lost with the sitting that produced it.

## Recorded evidence being checked against

- Parity report: `reports/ci-parity/802f2c5c82bb60808bcf14ed16af86e8bbf29781.json`,
  verdict `local-parity-pass`, 11 of 11 required jobs accounted for (9 passed, the 2
  Python jobs skipped because `apps/sidecar` is not in the repo, which is what the
  hosted job does too).
- Speaker harness: run locally at the same commit; results recorded on the pull request.

## Known coverage gaps in the local substitute

These are the four the report states, and they are the reason this re-run matters:

- **host-platform** — ran on darwin/arm64; the required jobs run on `ubuntu-latest`, so
  a Linux-only failure cannot be observed locally.
- **actions-mechanics** — matrix legs, service containers, `if:` expressions and
  secret-dependent steps are not emulated.
- **tauri-system-libraries** — the Rust jobs' `apt-get` step for
  webkit2gtk/gtk3/appindicator/rsvg/asound has no local analogue, so a Linux-only build
  break in those bindings cannot be observed.
- **node-version** — local Node is 26.5.0; the workflow pins Node 20.

## Acceptance

- Both workflows have a green hosted run on the merge commit.
- Any disagreement with the local evidence is filed as a P0 against the parity gate.
- This ticket closes only after the hosted runs exist, not when billing is paid.

## Notes

2026-10-08: hosted CI was billing-blocked again (every job failed in seconds with zero
steps). PR #517 (LUM-0324) merged on recorded local verification with the owner's
written authorization ("Skip the github billing. Manually verify by yourself."): `pnpm
ci:parity` gave `local-parity-pass` at the merged tree and `bash
scripts/speaker-harness.sh` passed. When runners start jobs again, re-run PR Checks
and Speaker harness on commit 379e50d4 and compare them with the evidence on the pull
request.

2026-10-08 (later): three more merges landed on recorded local verification under the same
block, each with the owner's written authorization and `local-parity-pass` at its exact tree.
Re-run PR Checks on commit 5287d34b (PR #519, documentation)
and on commit 0b4bc378 (PR #520, documentation),
and both PR Checks and Speaker harness on commit 12ac5bf5 (PR #522, LUM-0326, speaker engine).
The evidence for each is on its pull request and in the comments on #305.

2026-10-09: two more merges landed on recorded local verification under the same block, each
with the owner's written authorization and `local-parity-pass` at its exact tree. Re-run PR
Checks on commit 67bc9093 (PR #523, documentation)
and on commit 1f1d54cd (PR #524, LUM-0323, a test and documentation).
The evidence for each is on its pull request and in the comments on #305.

2026-10-09 (later): Re-run PR Checks also on commit 51c99bdc (PR #525, documentation)
and on commit 64627996 (PR #527, LUM-0222 and LUM-0327, tests and test-only seams); both merged on
recorded local verification with the owner's written authorization and `local-parity-pass` at
their exact trees. The evidence is on each pull request and in the comments on #305.

2026-10-13: three more merges landed on recorded local verification under the same block, each
with the owner's written authorization and `local-parity-pass` at its exact tree. Re-run PR
Checks and Speaker harness on commit 2c587ee6 (PR #537, LUM-0328, the pass at Stop over a whole
long meeting) and on commit ba1009d8 (PR #543, LUM-0333, a development-only capture and the
replay bench), and PR Checks on commit 987f4905 (PR #542, LUM-0335, the live reconnect loop).
The speaker harness passed locally at the first two. The evidence is on each pull request and
in the comments on #305.

2026-10-14: four more merges landed on recorded local verification under the same block, each
with the owner's written authorization and `local-parity-pass` at its exact tree. Re-run PR
Checks on commit f7e04fad (PR #546, LUM-0339, the agents' disk budget), commit e5efc24c (PR
#547, LUM-0329, a small silent speaker rests while recording), commit efa8e996 (PR #549,
LUM-0337, the Soniox key in the connection request) and commit e94f14e6 (PR #550, LUM-0338,
vendor errors read by their own names). None of them touches the speaker engine, so the Speaker
harness does not run on them. The evidence is on each pull request and in the comments on #305.

2026-10-23: PR #554 merged as commit cab6cb52 after a fresh local-parity-pass at commit 73197833 and independent review. Re-run PR Checks on this commit when billing is restored; the refreshed verification table and platform gaps are recorded on #554.

2026-10-23: PR #556 merged as commit 380e5aa8 after fresh local-parity-pass and the full speaker harness at commit 60a641d0. Re-run PR Checks and Speaker Regression Harness after billing recovery; exact commands, output, review limits and coverage gaps are recorded on #556.

2026-10-23: PR #558 landed as commit 7a976df5 after strict pnpm verify and clean-worktree local-parity-pass at commit d5a535e5. The CI provider still ran zero steps (PR Checks run 39837414223), with the account payment/spending-limit annotation. The repository owner must restore GitHub Actions billing, then rerun PR Checks for this commit and the earlier recorded commits, including the final status-records PR linked from #557. Both Project status fields are reconciled to Blocked; the old Status=Blocked / Lumen Status=Todo mismatch is removed.
