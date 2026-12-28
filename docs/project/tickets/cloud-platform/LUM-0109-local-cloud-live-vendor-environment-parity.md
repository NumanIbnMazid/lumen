# LUM-0109 — Local cloud stack must pass configured live-vendor credentials

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Priority:** P0
**Area:** Cloud control plane / local developer stack
**Owner:** Desktop + API
**Issue:** #142
## Problem

`pnpm dev:cloud` loads the root environment and starts the managed API, but it
only exports Speechmatics and AssemblyAI vendor values. The Soniox live relay
therefore starts without `LUMEN_SONIOX_API_KEY`, even when the root `.env` has
one. This makes a local managed route appear configured while live Soniox
cannot be tested or used after a supported stack restart.

## Acceptance criteria

- The supported local cloud launcher passes server-only Soniox credentials to
  the API process when configured.
- The launcher preserves the existing rule that no vendor secret is written to
  desktop, dashboard, or landing environment files.
- A controlled Soniox replay can connect after a `pnpm dev:cloud` restart.

## Verification

- Inspect API startup/session behavior under the supported launcher.
- Run the labelled live replay and record relay progress plus caption arrival.

## Notes

- Discovered during the 2026-07-16 controlled Soniox replay investigation.
- 2026-07-16 — `scripts/dev-cloud.sh` now forwards `LUMEN_SONIOX_API_KEY` (and the
  existing server-only ElevenLabs value) solely into the API process. `bash -n` passes;
  after a supported `pnpm dev:cloud` restart a managed Soniox session opened successfully.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `1b01946` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
