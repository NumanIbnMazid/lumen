# LUM-0347: Verify public repository and personal release readiness

**Status:** In Progress
**Issue:** #563
**Created:** 2026-11-03
**Updated:** 2026-11-29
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

## Release verification pass

2026-11-29: Verify the current personal-first build across the six release targets. Separate installer-only testing from tagged draft creation and verify every declared package before upload. Continue the hosting, desktop feature, storage and speaker reviews using synthetic or registered public inputs. Use one repository with explicit personal and managed deployment paths. A managed dashboard belongs to the managed deployment. Treat any speaker identity without sufficient evidence as unknown. Release publication and repository visibility require review and approval.

The supervised run uses the repository governance check, targeted package verification, the public speaker harness and independent release review. Its limits are three hours and nine iterations, with no additional paid services. The detailed brief and evidence are in the local LUM-0347 run journal.

GitHub returned 1,333 visible workflow runs, 51 unexpired artifacts and one release with ten assets. Actions is disabled by the owner's choice. The repository privacy guard passed and the local history scan reproduced the previous count of 36 detections. The native dependency audit still lists eight advisories. Full retained hosting content review, production signing and a confirmed private security-reporting route remain release gates.

Screened 590 issue and pull request descriptions and 652 comments for personal paths, private-runtime wording and attachment links. The 59 text matches need context review before publication. The previously listed security email domain publishes a null mail record, so the security policy now points to GitHub private reporting. Enable and verify that reporting route as part of publication.

The current main application built successfully as both macOS disk images and a Windows x64 setup executable. Both Mac app bundles passed strict local test-signature checks. The Windows package was cross-built and its app binary architecture was inspected. These are private local test builds. Native installation, vendor and cross-device recovery tests still require independent evidence.
