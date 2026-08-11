# LUM-0218 — Run final cross-vendor browser and native desktop acceptance

**Status:** Ready
**Issue:** #280
**Track:** operations
**Priority:** P0
**Type:** test
**Owner:** Unassigned
**Created:** 2026-08-11
**Updated:** 2026-08-11
**Related:** LUM-0056 (quality scorer), LUM-0094 (headless harness), LUM-0212–LUM-0217

## Problem

Unit and headless contracts do not prove the shipped desktop experience. Release evidence must cover
all live surfaces, vendor shapes, long sessions, themes, zoom, playback, reconnects, accessibility,
privacy, and resource bounds. Existing capture readers still contain product-red assertions that
later units must close.

## Goals

- Produce one reproducible report naming every tested vendor, route, surface, and lane.
- Run deterministic free evidence before any external/paid verification.
- Isolate native evidence from private data and the owner's normal application state.

## Non-goals

- Fixing product defects inside the verifier or retrying paid lanes until they pass.
- Treating browser/headless/direct-provider evidence as native end-to-end proof.

## Scope

### In scope

- Home, Overlay, Pulse, saved transcript, Session Detail playback, search/export/recap readers, and
  every supported vendor-normalized route.
- Daybreak/dark, narrow widths, 400% zoom, keyboard/screen-reader/focus/target-size/live-announcement,
  long-history, reconnect, and terminal behavior.
- Disposable-root native replay with registered public-labelled or synthetic fixtures.
- Privacy-safe evidence with exact source/build hashes and explicit skipped lanes.

### Out of scope

- Private meetings, normal databases, production credentials, and unbounded screenshots.
- Paid execution without separate explicit authority and preflight.

## Implementation plan

1. Freeze deterministic fixture/scorer/product dependencies and run independent gates.
2. Run browser acceptance over the full surface/vendor matrix.
3. Run native desktop against a fresh disposable data root.
4. Only if separately authorized, run one no-retry paid/vendor lane after fixed preflight.
5. Publish a scrubbed report of passes, failures, limits, hashes, cleanup, and unrun lanes.

## Acceptance criteria

- [ ] Every deterministic cross-vendor product assertion passes without a skip that hides support.
- [ ] All surfaces pass browser behavior, performance, themes, narrow/400% zoom, keyboard,
  screen-reader, and focus checks.
- [ ] Native replay passes on a disposable data root and leaves no test data/processes.
- [ ] LUM-0212–LUM-0217 playback, freshness, queue, route, edit, and downstream budgets appear.
- [ ] Evidence contains no private data, absolute path, credential, raw error, audio, vector, or
  internal id.
- [ ] The report states exactly what ran, passed, failed, and did not run.

## Verification

- [ ] Ticket/rules/privacy gates and exact fixture hashes before execution.
- [ ] Browser acceptance/accessibility automation with bounded target-window screenshots.
- [ ] Native runbook replay and cleanup verification.
- [ ] Independent correctness and security/resource review of the report.
- [ ] Any paid lane follows an authorized fixed-command, one-shot/no-retry protocol.

## Risks / edge cases

- Native WebView timing differs from browser automation; both are separate evidence.
- Vendor drift can fail a paid lane; it cannot authorize a retry or weakened contract.

## Owner review / decision

Explicit approval is required only before paid/vendor/model-heavy execution. Keep that lane closed
until every free deterministic, browser, and native gate passes.

## Notes / updates

- 2026-08-11 — Skills selected: `ai-regression-testing` for acceptance integrity and false-green
  mutations, and `accessibility` for keyboard, focus, zoom, and announcement proof.
- 2026-08-11 — This verifier unit must not repair product code or reinterpret a failing product
  assertion without independent evidence.
