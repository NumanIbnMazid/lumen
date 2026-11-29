# LUM-0358: Keep personal Settings focused and keyboard accessible

**Status:** In Progress
**Issue:** #590
**Created:** 2026-11-29
**Updated:** 2026-11-29
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** bug
**Related:** LUM-0347 / #563; LUM-0345 / #560

## Problem

Personal users see a registered device list and a managed account sync panel that require a deployment they do not use. Settings tabs also lack an accessible link to their content and cannot be switched using the usual arrow-key controls.

## Scope

### In scope

Keep account-specific Settings in managed deployments. Keep personal backups available in Storage & backup, route old personal Devices links there, and make Settings tabs work with the keyboard. Explain live and batch provider choices accurately.

Place the recording folder in Storage & backup so users can find it alongside backup destinations.

### Out of scope

Account permission checks, device records, backup formats, recording path defaults, and cloud services.

## Implementation plan

Use existing deployment and auth state in `apps/desktop/src/pages/Settings.tsx`. Cover both deployment states, direct links and keyboard navigation in `Settings.navigation.test.tsx`. Update the Settings steps in `docs/guides/11-LIVE-DESKTOP-TESTING.md`.

## Acceptance criteria

- Personal users see no managed account sync panel or registered device tab.
- Configured managed and sync-only deployments keep their account controls. A personal Devices link opens Storage & backup.
- Storage & backup shows the recording folder and clearly states when a folder change takes effect.
- Tab, arrow and Home/End keys work with predictable focus and the active panel has an accessible label.
- Live and batch provider guidance reflects the existing selection behavior.

## Verification

Run focused Settings tests, desktop typecheck, browser design QA in Daybreak and Midnight, and the repository gates. Have an independent reviewer check managed behavior, keyboard focus and route fallback.

## Work record

2026-11-29: Selected the plain-language writing and project verification skills because this patch changes a primary user flow. Use the browser design-QA lane for theme and focus checks and isolated synthetic data for the deployment states. The build-and-release review remains tracked in LUM-0347.

2026-11-29: The 46 focused Settings, backup, recap and chat tests passed. Desktop TypeScript and repository guards passed. Browser design QA passed in Daybreak at 960 px and Midnight at 1280 px. It covered the relocated recording folder, the old Devices link, keyboard focus, backup defaults and the managed preview. Native file dialogs and real accounts still need their own release checks.
