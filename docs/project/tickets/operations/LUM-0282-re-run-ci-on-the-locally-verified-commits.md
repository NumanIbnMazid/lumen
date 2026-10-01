# LUM-0282 — Re-run CI on the commits verified only by local parity

**Status:** Done
**Track:** operations
**Priority:** P1
**Type:** chore
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-04
**Updated:** 2026-10-01
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/390
**Landed:** commit 2e9f2226 (main, verified on hosted CI; no code change)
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

## Resolution (2026-10-01)

Hosted CI runs again: billing was restored by 11:00Z on 2026-10-01. PR Checks runs only on pull
requests, so re-running it on each of the 35 commits merged since 2026-09-04 would need one pull
request per commit. The owner chose to verify the current main instead ("Current main only").

- **PR Checks passes on Linux.** Every job of `pr.yml` passed on hosted Linux for main at
  commit 2e9f2226 plus PR #474's change (runs 36867779982 and 36873382586); #474 then merged as
  commit 91c95d55.
- **Parity agrees with the hosted run.** At PR #474's commit 7bcbdd3e the parity report and the
  hosted run both pass, job for job, so there is no disagreement to file against
  `scripts/ci-parity.mjs` (acceptance criterion 2).
- **The speaker harness fails on Linux on main.** It is a separate workflow, not part of `pr.yml`,
  so local parity never covered it. On main (run 36868687159) one test line stays unnamed on one
  meeting shape; it passes on macOS, and the cause is how each ffmpeg version renders that test
  meeting. Tracked as LUM-0313 (#476).
- **Acceptance criterion 1** ("every locally-verified commit has a real hosted run") is replaced by
  the owner's scope decision: main's latest code has one.
- **A gap worth knowing:** `pnpm ci:parity` mirrors `pr.yml` only, so during a billing block a
  speaker-engine change also skips the Linux speaker harness.
