# LUM-0347: Verify public repository and personal release readiness

**Status:** Todo
**Issue:** #563
**Created:** 2026-11-03
**Updated:** 2026-11-03
**Owner:** Numan Ibn Mazid
**Track:** operations
**Priority:** P1
**Type:** chore
**Related:** LUM-0345 / #560 / PR #561

## Problem

LUM-0345 implements and tests personal providers, storage and open-source setup. Source preparation does not establish that historical hosting content is safe to expose or that signed installers and real accounts work. Repository visibility remains private.

## Scope

### In scope

Review retained GitHub Actions logs/artifacts, issue/comment and release attachment content that will become public; confirm a monitored private security-reporting route; complete exact dependency/model redistribution notices; verify signed personal installers and owner-operated real vendor/CLI/storage recovery paths. Account for LUM-0346 before a security release claim.

### Out of scope

Publishing first and cleaning later, rewriting shared history without explicit authorization, entering credentials for another person, copying private meeting data into evidence, or calling synthetic browser tests native verification.

## Implementation plan

Inventory hosting surfaces and review content without publishing private examples. Check SECURITY.md reporting route and THIRD_PARTY_NOTICES.md against resolved artifacts. Test personal installers with disposable synthetic libraries on supported platforms; verify actual upload/restore after the user supplies their own accounts. Present the concrete publication result and remaining decisions before changing repository visibility or publishing release artifacts.

## Acceptance criteria

- Hosting privacy review and exact disposition of findings are recorded without private content.
- Security reporting, notices and installer trust are verified.
- Supported platform/account/storage evidence is explicit, with limitations preserved.
- Publication occurs only after the maintainer approves the concrete reviewed state.

## Verification

Run current history/tree secret and privacy checks, dependency audits, installer/platform gates and controlled account tests. Verify repository visibility and release state after any authorized publication. Browser design QA alone is insufficient.

## Risks / edge cases

The existing all-local-refs history scan triaged 36 synthetic/noncredential findings but did not inspect all remote hosting surfaces. No live secret was identified in those findings; that result is narrower than a full publication review.

## Work record

2026-11-03: Follow-up from the open-source audit. Select official upstream research and independent security review when implementation begins; no implementation or release verification is claimed here.

## Initial hosting inventory

2026-11-03: A bounded read-only inventory confirmed the repository is private. It covered 110 issue and 90 PR titles/bodies, 100 issue comments, one release description and ten asset names. The Actions API reported 1,295 visible runs and 66 unexpired artifacts; artifact, log and release asset contents remain unreviewed. This is an inventory, not publication clearance.

Three historical items need further review: [#473](https://github.com/NumanIbnMazid/lumen/issues/473) for personal runtime provenance, [#218](https://github.com/NumanIbnMazid/lumen/issues/218) for device/environment context, and [PR #418](https://github.com/NumanIbnMazid/lumen/pull/418) for a private-runtime report reference. These are review priorities, not confirmed exposure claims. No private examples are retained in this record. The security-reporting API returned 404, so its status and the SECURITY.md contact remain unverified. No hosting settings or content were changed.
