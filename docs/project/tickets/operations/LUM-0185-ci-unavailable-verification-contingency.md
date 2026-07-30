# LUM-0185 — The blocked-CI protocol is unreachable for most tools and looser than the workflow it replaces

**Status:** In Progress
**Track:** operations
**Priority:** P0
**Owner:** Numan Ibn Mazid
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #245
**Landed:**
**Related:** LUM-0147 (status must be backed by merged code), LUM-0181,
LUM-0182, LUM-0183, PR #242, `.rules/blocked-verification.mdc` (added in
`e3319b2`), `.github/workflows/pr.yml`

## Problem

`.rules/blocked-verification.mdc` now answers the right question. It was added
in `e3319b2` while this session was running, and it supersedes the old
*"limits never authorize a bypass"* sentence in
`.rules/git-and-authorship.mdc`. The policy is settled and this ticket does not
reopen it: restore the provider first, otherwise run the same workflows on free
infrastructure, and only then merge under an owner-authorized recorded local
verification. Two mechanical gaps stop that policy from working in practice.

**1. Most tools never find the rule.** It is `alwaysApply: true` and
`scripts/check-repository-rules.mjs` requires it to exist, but only
`.rules/README.md` (item 6) and `.cursor/rules/repository-rules.mdc` route to
it. `AGENTS.md`, `CLAUDE.md`, `AGENTIC-WORKFLOW.md` and
`scripts/agents/session-context.sh` contain zero references. `AGENTS.md` is the
entrypoint for Codex CLI, Kimi and Gemini CLI, and the session-context digest is
the mechanism `AGENTIC-WORKFLOW.md` §2 relies on precisely because "a bridge
file that merely asks to be followed is a request — an injected digest is a
mechanism". So the one rule that decides whether a blocked merge is legitimate
is absent from the mechanism built to guarantee rules are not missed. This
session demonstrated the failure: the governance digest fired, the reading chain
was followed, and the agent still reported an unrecoverable deadlock, because
the digest does not mention the contingency and the conflicting sentence in
`git-and-authorship.mdc` was the one that got read.

**2. The protocol's gate list is looser than the CI it substitutes for.** Step 3
requires *"every gate the blocked workflow would have run"*, then defines that
as `pnpm verify` plus `pnpm tickets:issues`, `pnpm tickets:check`,
`pnpm rules:check` and `pnpm check-version`. Compared with the eleven required
jobs in `.github/workflows/pr.yml`, that set is missing
`node --test scripts/check-ticket-status.test.mjs`,
`node --test scripts/check-ticket-issues.test.mjs` and
`node --test scripts/render-issue-body.test.mjs` — the tests that prove the
board guards themselves still work — and it runs a weaker Clippy:
`scripts/verify.sh` uses `cargo clippy -- -D warnings` (default targets) where
CI runs `cargo clippy --workspace --all-targets`. A merge that follows the
protocol to the letter is therefore verified less thoroughly than a merge that
waited for CI, which is the one property a substitute must never have. The list
is also hand-maintained prose, so any job added to `pr.yml` silently widens the
gap.

Step 3 also requires the run to happen *"at the merge commit, in a clean
worktree"*. Nothing implements that. In practice someone runs `pnpm verify` in
their working tree, which cannot detect the failure mode this repository has
already produced more than once: a file that exists on disk and was never
committed. That is not a hypothetical — it is how LUM-0138 reached "In Review"
with zero commits anywhere.

## Goals

- Every supported tool reaches the blocked-CI protocol through its own
  entrypoint and through the injected digest, not only through
  `.rules/README.md`.
- A recorded local verification runs at least what the blocked workflow runs,
  and cannot drift below it without failing closed.
- The run happens against a clean checkout of the commit under test, so
  uncommitted files cannot produce a pass.
- The evidence is machine-readable and states what a local run could not cover.

## Non-goals

- Reopening the policy decided in `e3319b2`. The ladder, the six preconditions,
  and the prohibitions stay exactly as written.
- Weakening any prohibition: `--no-verify`, force-pushing `main`, deleting or
  disabling checks, editing branch protection to slip a merge through, and
  skipping review all stay forbidden.
- Emulating GitHub Actions semantics — matrices, containers, services, `if:`
  expressions, or secret-dependent jobs. The gate covers the command set of the
  required jobs and declares what it does not cover.
- Configuring a self-hosted runner. That is rung 2 of the existing protocol and
  needs an owner-scoped token and a machine decision.
- Restoring GitHub billing. Owner-only.

## User stories

- As the owner, I want an agent on any tool to know the contingency exists, so I
  do not get told "nothing can ship" when the rule says otherwise.
- As the owner, when I authorize a recorded local merge I want the evidence to
  be at least as strong as CI, not a shorter list that happens to be green.
- As a reviewer later, I want to read one JSON file and see the commit, the
  exact commands, their results, and the declared coverage gaps.

## Scope

### In scope

- `AGENTS.md` — add `.rules/blocked-verification.mdc` to the required reading
  chain.
- `CLAUDE.md` — same, in its Claude-specific chain.
- `AGENTIC-WORKFLOW.md` — §2 reading chain and the §11 failure-playbook row for
  CI, which today assumes CI ran at all.
- `scripts/agents/session-context.sh` — one line in the injected governance
  digest naming the rule and that an agent never decides a blocked merge alone.
- `scripts/check-repository-rules.mjs` — extend the required markers for
  `AGENTS.md`, `CLAUDE.md`, `AGENTIC-WORKFLOW.md` and `session-context.sh` so a
  future edit cannot drop the reference silently.
- `scripts/ci-parity.mjs` (new) and `scripts/ci-parity.test.mjs` (new) —
  mechanize protocol step 3; `pnpm ci:parity` in `package.json`.
- `.rules/blocked-verification.mdc` — replace the hand-maintained gate list in
  step 3 with the command that derives it, keeping every precondition intact.

### Out of scope

- Changing what the eleven required jobs check.
- `act` support. It is already named as rung 2 in the protocol; Docker
  availability is an owner-machine question, and the gate is the rung-3 tool.
- Re-chunking or reformatting the rest of `blocked-verification.mdc`.

## Parity gate design

`scripts/ci-parity.mjs` exists to make one sentence of the protocol executable:
*every gate the blocked workflow would have run, at the merge commit, in a clean
worktree.*

- **Clean checkout, not the working tree.** It creates a detached
  `git worktree` at the requested commit in a temporary directory, runs
  everything there, and removes it afterwards. A file that was never committed
  cannot make the gate pass. This is the single most important difference
  between the gate and someone typing `pnpm verify`.
- **Job table derived from `.github/workflows/pr.yml`, checked against it.**
  The gate carries the command arrays for each required job and asserts that its
  job set equals the `needs:` list of the `ci-pass` job. If `pr.yml` gains or
  renames a required job, the gate fails closed rather than verifying a stale
  subset. A narrower gate must never read as a pass.
- **Commands run without a shell**, as argument arrays, mirroring the workflow:
  `node scripts/sync-app-version.mjs --check`; `node --test` for the
  ticket-status, ticket-issue and issue-body render tests; the three guard
  scripts; `node --test scripts/agents/agent-harness.test.mjs`;
  `pnpm install --frozen-lockfile`; `pnpm biome check .`; `pnpm typecheck`;
  `pnpm test -- --coverage`; `cargo fmt --check`;
  `cargo clippy --workspace --all-targets`;
  `cargo nextest run --no-tests=pass`. The two Python jobs reproduce the
  workflow's own `apps/sidecar/pyproject.toml` presence test and record
  `skipped` when it is absent, exactly as the hosted jobs do.
- **Declared coverage gaps, as data, every run.** Host OS and architecture
  against `ubuntu-latest`; local Node major against the workflow's Node 20; the
  absent `apt-get` Tauri system libraries; and the fact that Actions mechanics
  are not emulated. Recorded as fields so a reviewer sees what the run could not
  have caught, rather than trusting prose.
- **Vocabulary that cannot be mistaken for GitHub.** The verdict is
  `local-parity-pass` or `local-parity-fail`. The gate never emits "CI green" or
  a green check.
- **Report path** `reports/ci-parity/<sha>.json`. `reports/` is gitignored, so
  the file is evidence to paste into the PR, not a committed artifact.

## Acceptance criteria

- `AGENTS.md`, `CLAUDE.md`, `AGENTIC-WORKFLOW.md` and
  `scripts/agents/session-context.sh` each reference
  `.rules/blocked-verification.mdc`, and `pnpm rules:check` fails if any of
  those references is removed.
- `AGENTIC-WORKFLOW.md` §11 distinguishes "CI ran and is red" from "CI could not
  run", and points the second case at the protocol.
- `pnpm ci:parity --commit <sha>` runs in a clean detached worktree at that
  commit, executes the required command set, and writes a versioned JSON report
  with the commit, per-job command array, exit code, duration, captured summary
  line, declared gaps, and one verdict.
- The gate fails closed when: its job set differs from `pr.yml`'s `ci-pass`
  `needs:` list, a required local tool is missing, the requested commit does not
  exist, or any command exits non-zero.
- The gate's output and report contain no string that asserts hosted CI passed.
- `scripts/ci-parity.test.mjs` covers drift detection, sidecar-absent skip
  semantics, failure propagation, report shape, and the refusal to run against a
  nonexistent commit.
- Step 3 of `.rules/blocked-verification.mdc` names the command instead of a
  hand-maintained gate list, and its six preconditions are unchanged.
- `pnpm rules:check`, `pnpm agents:check`, `pnpm tickets:check`,
  `pnpm tickets:issues` stay green; `cargo` and `vitest` baselines unchanged.

## Verification plan

- `node --test scripts/ci-parity.test.mjs`
- `pnpm ci:parity --commit HEAD`; inspect the report and confirm the declared
  gaps are accurate for this machine.
- Break one job deliberately in a scratch commit and confirm the verdict flips
  to `local-parity-fail` naming that job.
- Add a fake job to `ci-pass`'s `needs:` in a scratch copy of `pr.yml` and
  confirm the drift check fails closed.
- `pnpm rules:check` before and after deleting a `blocked-verification`
  reference, to prove the new marker actually guards it.
- `pnpm agents:check`, `pnpm tickets:check`, `pnpm tickets:issues`.

## Rollout / migration notes

- Rung 1 (restore billing) and rung 2 (self-hosted runner) remain preferred and
  unchanged. This ticket only makes rung 3 honest and reachable.
- The first use of the gate on PR #242 will be recorded in that PR using the
  template already in `.rules/blocked-verification.mdc`, including the
  owner-authorization link and the follow-up re-run obligation.

## Risks / edge cases

- **False green from platform difference.** A macOS/arm64 run cannot see a
  Linux-only failure. Mitigated by declaring gaps as data and by the protocol
  preferring rung 2, which removes the gap entirely.
- **Node version skew.** This machine runs Node 26 against the workflow's Node
  20. Recorded as a declared gap rather than silently accepted.
- **Gate drift.** Mitigated by the `pr.yml` cross-check failing closed.
- **Habit risk.** A convenient local gate can become the default. The existing
  protocol already handles this with per-merge owner authorization and the
  re-run follow-up; this ticket adds nothing that relaxes it.
- **Worktree cost.** A clean checkout means a fresh `pnpm install` and a cold
  Rust build, so a parity run is slow. That is the correct trade for evidence
  that a working-tree run cannot provide.

## Notes

- **2026-07-30 — Superseded framing, recorded because it changed the work.**
  This ticket was first written to *create* the blocked-CI policy. Mid-session
  the working tree moved from `778c7aa` to `e3319b2`
  (`docs(rules): define what to do when hosted CI cannot run`), which added
  `.rules/blocked-verification.mdc`, resolved the contradictory sentence in
  `.rules/git-and-authorship.mdc`, routed `.rules/README.md` and the Cursor
  rules to it, and added it to `check-repository-rules.mjs`. The policy work is
  done and is not duplicated here. The ticket was rescoped to the two
  mechanical gaps that remained.
- **2026-07-30 — Owner decision.** The owner directed that a billing or usage
  outage must not deadlock shipping, and asked for a free verification path to
  be found and written into the process. `e3319b2` records that decision as
  policy; this ticket makes it discoverable and mechanically at least as strong
  as the CI it stands in for.
- **2026-07-30 — Measured, not assumed.** The billing annotation was read from
  `GET /repos/NumanIbnMazid/lumen/check-runs/90749330263/annotations`, run
  `30503884095`: all eleven jobs plus `CI Pass` report `conclusion: failure`
  with an empty `steps` array over a two-to-three second span. `main` returns
  `Branch not protected`, so there is no GitHub-enforced required check; the
  gate is policy. `GET .../actions/runners` returns zero runners, so rung 2 is
  available but unconfigured. Reading-chain coverage measured by grep:
  `.rules/README.md` 1, `.cursor/rules/repository-rules.mdc` 1, `AGENTS.md` 0,
  `CLAUDE.md` 0, `AGENTIC-WORKFLOW.md` 0, `session-context.sh` 0. Local
  toolchain present: `cargo-nextest 0.9.136`, `clippy 0.1.95`,
  `rustfmt 1.9.0`, `pnpm 9.15.0`, `node v26.5.0`, `uv 0.11.16`.
  `apps/sidecar/pyproject.toml` is absent, so both Python jobs are genuine
  no-ops here, matching the hosted skip branch.
- **2026-07-30 — Session gate baseline** (each command run in this worktree):
  `cargo test --bin lumen` → `test result: ok. 947 passed; 0 failed; 14
  ignored`; `npx vitest run` → 1789 passed / 1 skipped / 0 failed across 212
  files; `pnpm typecheck` → 14/14; `pnpm rules:check` OK with 124 baselined
  violations; `check-ticket-status.mjs` and `check-ticket-issues.mjs` OK across
  182 tickets. Dead-code set is the two known pre-existing warnings
  (`ChatMeteringOp::Session`, `complete_chat_raw`).
- **2026-07-30 — The gate caught itself producing a false green, which is the
  only reason to trust the second run.** The first real run reported
  `local-parity-pass` for `593b6ee` with `typecheck` finishing in 1.4 s —
  impossible for fourteen `tsc` projects. Cause: a linked `git worktree` has a
  `.git` *file* pointing at the primary worktree, and Turbo derives its cache
  root from git, so the clean worktree resolved to the main repository's
  `.turbo/cache` (42 entries) and replayed instead of executing. Measured
  directly in a probe worktree: unforced,
  `Cached: 14 cached, 14 total >>> FULL TURBO` in 163 ms with replayed log lines
  carrying `<user-home>/Projects/lumen/apps/api`; forced, 6.42 s with
  `Cached: 0 cached` and the worktree's own paths. `TURBO_FORCE=1` is now part
  of the gate contract with a test asserting it, because a cache hit is not
  execution and certifying a commit against another tree's work is exactly the
  failure this gate exists to prevent. The same run recorded a vitest
  stack-trace path as `test-ts` evidence: both vitest and biome colour their
  summary line under `FORCE_COLOR=0`, so the anchored patterns missed and the
  fallback took the last output line. `summaryLine` now strips escapes first,
  recognises biome's `Checked N files` line, and requires a digit after `Tests`.
- **2026-07-30 — Verified gate run** (`be64ba4`, after the fix): verdict
  `local-parity-pass`, 236.7 s wall clock, 9 jobs run and 2 skipped exactly as
  the hosted Python jobs skip. Per-job evidence: `check-version`
  `sync-app-version: OK (1.0.0)`; `ticket-status` and `ticket-issues` OK across
  183 tickets; `repository-rules` 30 harness cases; `lint-ts`
  `Checked 706 files in 120ms`; `typecheck` 14/14 in **6.7 s**;
  `test-ts` `Tests 1789 passed | 1 skipped (1790)` in 9.1 s; `lint-rust`
  `cargo fmt --check` plus `cargo clippy --workspace --all-targets` clean in
  52.7 s; `test-rust` `947 tests run: 947 passed, 14 skipped` in 100.4 s.
  Declared gaps: `host-platform` (darwin/arm64 vs ubuntu-latest),
  `node-version` (26.5.0 vs the pinned 20), `tauri-system-libraries`,
  `actions-mechanics`.
- **2026-07-30 — Correction to the status board's Clippy claim.** The LUM-0183
  row records "local `pnpm verify` separately reaches the documented 150-error
  branch-wide Clippy debt". Both halves are true but they are different checks.
  Measured on this branch: `cargo clippy -- -D warnings` in
  `apps/desktop/src-tauri` — the form `scripts/verify.sh` runs — reports **151
  errors**, because `-D warnings` promotes every warning to an error. The form
  CI actually requires, `cargo clippy --workspace --all-targets` with no
  `-D warnings`, **passes clean** at `be64ba4`. Neither is a superset of the
  other: `verify.sh` is stricter about warnings and narrower about targets. The
  parity gate follows CI because CI is what it substitutes for. Consequence
  worth stating plainly: the Clippy debt is real and worth its own ticket, but
  it is **not** what blocks PR #242 — only the billing outage is.
- **2026-07-30 — Concurrency hazard observed, not theorised.** A parallel owner
  session committed to this same branch twice mid-work: `e3319b2` (which
  created the policy this ticket was originally written to create, forcing a
  rescope) and `593b6ee` (which swept this session's staged entrypoint, guard,
  ticket and status-board changes into a commit message describing only the
  runner/`act`/Commit-Status research). Nothing was lost and authorship is the
  owner's either way, but two sessions committing to one branch produces
  commits whose messages do not describe their contents. Worth a branch split
  or a single active session next time.
- **2026-07-30 — Capability selection:** no skill or specialized agent loaded
  for the implementation; it is a bounded scripting and documentation change in
  files already read this session. Review is delegated to an independent
  reviewer agent because `AGENTIC-WORKFLOW.md` §5 forbids the author reviewing
  its own work — and author-verified evidence is exactly the property this
  ticket exists to protect.
