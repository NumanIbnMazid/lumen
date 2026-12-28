# LUM-0361: The docs site and the weekly audit run again

**Status:** Done
**Track:** operations
**Priority:** P2
**Type:** quality
**Owner:** Numan Ibn Mazid
**Created:** 2026-12-28
**Updated:** 2026-12-28
**Issue:** #600
**Landed:** commit b000d508
**Related:** LUM-0360 / #595, LUM-0243 / #305

## Problem

GitHub Actions was turned on for v1.0.4, and two scheduled or automatic jobs fail.

- **Deploy Docs** stops because GitHub Pages is off. The site also has no base path, so its styles and links would break at `/lumen/`.
- **Audit** stops while installing browsers. `ubuntu-latest` is now Ubuntu 26.04, which Playwright 1.60 doesn't support. The browser tests haven't run on GitHub since.

## Scope

- Set the docs base path, allow a manual docs run, and turn on GitHub Pages. The owner approved publishing the site.
- Run the audit's browser tests on Ubuntu 24.04.
- Fix browser tests that no longer match the app, if any.

## Acceptance criteria

- [x] The published docs site loads signed out, with its styles, images and links.
- [x] A full Audit run passes, including the browser tests.

## Verification

- [x] Local docs build and link check
- [x] Local browser tests
- [x] PR Checks

## Risks / edge cases

- The site is public. It contains the same setup guide as the public repository.
- Ubuntu 24.04 must be raised together with Playwright later.

## Work log

- 2026-12-28: The owner asked for both jobs to be fixed. Selected no extra skills or agents, because the changes are small.
- 2026-12-28: PR #601 merged as commit 16fd7e26. GitHub Pages is on, and the docs site is published at https://numanibnmazid.github.io/lumen/. Signed out, all four pages and every internal link and image load.
- 2026-12-28: With the browser installed again, 32 of 71 browser tests failed on GitHub. The app had changed since the tests last ran: speakers and the meetings list use newer commands, live rows use other field names, and two controls have new names. No app fault was found. The tests' fake backend now matches the current app. Locally 68 tests pass and none fail. The three accessibility tests still skip, because `@axe-core/playwright` isn't installed.
- 2026-12-28: Full Audit run 52397353191 passed on PR #602, with 68 browser tests passed and 3 skipped. PR #602 merged as commit b000d508 with the same files.
