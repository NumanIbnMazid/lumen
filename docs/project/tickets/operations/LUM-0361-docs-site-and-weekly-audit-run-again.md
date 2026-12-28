# LUM-0361: The docs site and the weekly audit run again

**Status:** In Progress
**Track:** operations
**Priority:** P2
**Type:** quality
**Owner:** Numan Ibn Mazid
**Created:** 2026-12-28
**Updated:** 2026-12-28
**Issue:** #600
**Landed:**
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

- [ ] The published docs site loads signed out, with its styles, images and links.
- [ ] A full Audit run passes, including the browser tests.

## Verification

- [ ] Local docs build and link check
- [ ] Local browser tests
- [ ] PR Checks

## Risks / edge cases

- The site is public. It contains the same setup guide as the public repository.
- Ubuntu 24.04 must be raised together with Playwright later.

## Work log

- 2026-12-28: The owner asked for both jobs to be fixed. Selected no extra skills or agents, because the changes are small.
