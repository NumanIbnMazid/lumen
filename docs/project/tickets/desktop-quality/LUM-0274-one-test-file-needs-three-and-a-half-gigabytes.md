# LUM-0274 — One test file needs three and a half gigabytes

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-09-02
**Updated:** 2026-09-02
**Issue:** #357
**Landed:**
**Related:** LUM-0272 (the CI-gate sweep that found this), LUM-0273

## Problem

"Test (TS)" failed on every recent pull request with:

```text
Vitest caught 1 unhandled error during the test run.
Error: Worker exited unexpectedly
 Test Files  260 passed | 4 skipped (265)
      Tests  2580 passed | 84 skipped (2707)
```

Every test that ran was green, so it read as a flake and was re-run and shrugged
at. It is not a flake. A vitest worker was dying of an out-of-memory, taking its
remaining test files with it — which is why the reported file and test counts
were *lower* than a local run (263 files locally, 262 in CI) and varied between
runs.

Comparing the two file lists names the worker that died:
`apps/desktop/src/components/LiveTranscriptAllSurfacesParagraph.test.tsx`.

## Cause, measured

That file builds 10 000–16 400 sentence objects across several tests and renders
them through the paragraph windowing stack with DOM measurement. Bisecting the
heap cap locally, on the file alone with coverage on:

| `--max-old-space-size` | result |
|---|---|
| 400 MB | `FATAL ERROR: Reached heap limit` → `Worker exited unexpectedly` |
| 1024 MB | same |
| 2048 MB | same |
| 3072 MB | same |
| **3584 MB** | **passes** |

A developer machine's default limit is ~4 144 MB. The file needs ~3.5 GB, which
leaves about 15% of headroom — enough to pass locally every time and to die on a
runner whose default is lower. That gap is the whole story: it is why this
looked like CI being flaky rather than a test being enormous.

## Done in LUM-0272's PR

`NODE_OPTIONS: --max-old-space-size=6144` on the TypeScript test steps in
`pr.yml` and `audit.yml`, so the gate stops failing for a reason that has
nothing to do with the change under review. The cap is a ceiling, not a
reservation.

**That is a mitigation, not the fix.** The tests still need 3.5 GB, and the next
fixture added to this file walks into the same wall — just at a different
number.

## What this ticket is for

Bring the file's peak memory down without weakening what it proves. The scale is
deliberate — these tests exist to show the windowing bounds hold on large
transcripts, and shrinking the fixtures to make the number go down would delete
the reason the tests exist.

Worth looking at first:

- Whether every one of the 43 tests needs its own full-size fixture, or whether
  the large ones can share one built once per file.
- Whether the fixtures need to be materialised as arrays at all, or can be
  generated per index.
- Whether the retained DOM from earlier tests in the file is being released
  between them.

## Acceptance criteria

1. The file passes with a 2 GB cap, with the same assertions and the same
   fixture scale.
2. The CI `NODE_OPTIONS` override can then be lowered or removed, and is.

## Verification

```bash
NODE_OPTIONS=--max-old-space-size=2048 pnpm vitest run \
  src/components/LiveTranscriptAllSurfacesParagraph.test.tsx --coverage
```
