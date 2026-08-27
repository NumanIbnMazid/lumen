# LUM-0262 — A transcript hook test flakes under suite load

**Status:** Todo
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-28
**Updated:** 2026-08-28
**Issue:** #330
**Related:** LUM-0247

## What happens

`useTranscript speaker-heal live bypass > retries a rejected listener before snapshot readiness and
visibility cannot bypass the barrier` fails intermittently.

Measured: it failed once in three full-suite runs, then **zero times in four further full-suite
runs**, and **zero times in six runs in isolation**. So one failure in seven full-suite runs — the
first sample of one-in-three was luck, and the real rate is lower and harder to catch. Two
`pnpm ci:parity` runs on the identical commit `57fc5dff` disagreed — the first reported
`Test (TS) … failed — 1 failed | 2619 passed`, the second `passed — 2620 passed`. Nothing changed
between them.

So it fails under parallel suite load and passes alone. That is the same shape as the Rust flakes
LUM-0247 fixed, and it has the same consequence: while hosted CI is blocked, the parity report is
the only evidence behind a merge, and a gate that answers differently on identical input cannot
distinguish a regression from noise. It also teaches everyone to re-run until green, which is how a
real failure eventually gets merged.

## Not yet diagnosed

The name says retry and readiness, so the likely cause is the same family as LUM-0247's: a
wall-clock or scheduling assumption that holds when the test has the machine to itself and does not
when a hundred other test files are running. That is a hypothesis from the title and the failure
pattern, **not** a measurement — LUM-0247 was wrong twice about causes assumed from names, so this
needs the actual assertion captured under load before anything is changed.

## How to reproduce

Run the whole desktop suite repeatedly; it does not appear when the file is run alone:

```bash
cd apps/desktop && for i in 1 2 3 4 5; do npx vitest run 2>&1 | grep -E "Tests  "; done
```

## Why this is still filed rather than fixed

Seven full-suite runs did not reproduce it a second time, so the failing assertion has not been
captured. Changing the test on the strength of its name would be guessing, and LUM-0247 was wrong
twice about causes inferred that way — once about the relay sharing a defect it did not have, once
about a classifier counting occurrences rather than distinct phrases. A rare flake fixed blind
usually becomes a rare flake plus a weakened assertion.

Catching it will likely need a loop of twenty or more full-suite runs, or `--reporter=verbose` with
the output retained, which is cheap to run unattended and expensive to run interactively.

## Evidence required

The failing assertion captured under load, a named cause, and then the suite run enough times to
show the flake is gone — LUM-0247 used twelve consecutive clean runs. A retry override is not a fix
here for the same reason it was not there: it masks the flip rather than removing it.
