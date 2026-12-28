# LUM-0113 — Repair PR CI merge gate

**Status:** Done
**Track:** operations
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-19
**Updated:** 2026-07-19
**Issue:** #225
**Related:** `LUM-0044`, PR #143

## Problem

PR #143 contains verified live-transcription fixes but cannot merge: repository-wide
Biome checks fail on existing script formatting/lint violations, and the otherwise
successful TypeScript test job fails while uploading a non-essential coverage artifact
because the GitHub Actions artifact quota is exhausted.

## Goals

- Make required code-quality checks pass without weakening lint or test assertions.
- Keep the test result authoritative when optional artifact retention is unavailable.
- Merge the verified live-transcription branch only after the required PR gate is green.

## Non-goals

- Deleting organization artifacts or changing billing/storage settings.
- Hiding an actual test, typecheck, or lint failure.

## Scope

### In scope

- Normalize the currently failing Biome violations in repository scripts/tests.
- Make coverage upload a non-blocking diagnostic artifact while retaining it whenever
  storage is available.
- Run the complete PR check set and merge PR #143 when GitHub reports it mergeable.

### Out of scope

- Broader CI workflow redesign.

## Implementation plan

- `.github/workflows/pr.yml` — preserve the TS test gate while making an exhausted
  artifact quota a visible warning rather than a false test failure.
- Failing files reported by `pnpm biome check .` — apply the formatter and narrow
  lint-safe rewrites.

## Data model / migrations

None.

## Acceptance criteria

- [x] `pnpm biome check .` passes.
- [x] `pnpm test -- --coverage` remains required and passes.
- [x] Coverage upload does not fail the test job solely due to artifact storage quota.
- [x] PR #143 required checks pass and the PR is merged to `main`.

## Verification

- [x] `pnpm biome check .`
- [x] `pnpm test -- --coverage`
- [x] `gh pr checks 143 --watch` — all required checks, including the aggregate
  CI gate, passed.

## Risks / edge cases

- Coverage artifacts can be unavailable while quota is exhausted; the workflow must
  report that condition, but must never suppress a preceding test failure.

## Notes / updates

- 2026-07-19 — Opened after CI inspection. The TypeScript tests completed; their
  artifact upload was the failure. Lint reported 12 existing Biome violations.

- 2026-07-19 — Normalized all reported violations without disabling lint rules.
  Verified repository Biome, the 23 transcription-QA script tests, the full
  TypeScript suite with coverage, and all workspace typechecks. The upload step
  remains diagnostic-only and short-lived; a failed test command still fails the job.
  Awaiting GitHub's PR run and merge.

- 2026-07-19 — PR #143 merged to `main` as `d78ba05` after every required
  check passed. This is complete: artifact quota/billing failures can no longer
  mask a successful test result, while lint, test, typecheck, Rust, Python,
  version, and security checks remain required.
