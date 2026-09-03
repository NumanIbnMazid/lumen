# LUM-0282 — Re-run CI on the commits verified only by local parity

**Status:** Todo
**Track:** operations
**Priority:** P1
**Type:** chore
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-04
**Updated:** 2026-09-04
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/390
**Landed:**
**Related:** LUM-0281

## Problem

Hosted CI stopped mid-session. Every job completes as failed within ~3 seconds
with zero steps executed, annotated:

> The job was not started because recent account payments have failed or your
> spending limit needs to be increased. Please check the 'Billing & plans'
> section in your settings

That is the exact signature `.rules/blocked-verification.mdc` documents. It is
an infrastructure block, not a code failure.

## What was done instead

Merges during the block are backed by `pnpm ci:parity --commit <sha>`, run in a
detached worktree at the merge commit, with verdict `local-parity-pass`. The
gate derives its job set from `.github/workflows/pr.yml` and refuses to run if
the two have drifted, so it cannot verify less than the check it replaces.

## Why this ticket exists anyway

Local parity is a stand-in, not an equal. The report's own `coverageGaps`:

- **host-platform** — ran on darwin/arm64; required jobs run on ubuntu-latest.
- **actions-mechanics** — matrix legs, service containers, `if:` expressions
  and secret-dependent steps unverified.
- **tauri-system-libraries** — the Rust jobs' apt-get
  webkit2gtk/gtk3/appindicator/rsvg/asound step has no local analogue.
- **node-version** — local Node 22.23.2 against the workflow's pinned Node 20.

The first gap is sharper than usual this week. LUM-0281 was a **Linux-only**
failure that passed on macOS *for the wrong reason* — the harness set a 4 KiB
receive window that macOS clamped away and Linux honoured. A parity run on a Mac
is structurally unable to catch that class of defect. So the outstanding risk
here is not theoretical; the repository has just produced an example of it.

## Scope

1. Owner restores Billing & plans. Only the owner can; an agent asks and waits.
2. Re-run the required workflows on every commit merged with a
   `local-parity-pass` rather than a green check.
3. Compare each against its `reports/ci-parity/<sha>.json`.

## Acceptance criteria

1. Every locally-verified commit has a real hosted run.
2. Any disagreement between a hosted run and its parity report is filed as a P0
   against `scripts/ci-parity.mjs` before the gate is trusted again.
