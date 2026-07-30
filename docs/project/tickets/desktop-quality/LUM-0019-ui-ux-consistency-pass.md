# LUM — UI/UX consistency pass

**Status:** In Progress  
**Track:** desktop-quality  
**Priority:** P1  
**Owner:** Unassigned  
**Created:** 2026-06-27  
**Updated:** 2026-06-27  
**Issue:** #59
**Related:** briefs/0009-app-redesign.md; docs/audits/cloud-monetization-platform-branch-audit-2026-06-27.md

## Problem

Desktop, dashboard, and landing must feel intuitive and consistent. Several flows still need loading/empty/error states and design-token polish.

## Goals

- Many new surfaces use tokens. Remaining: full UX review and fixes for onboarding, settings, plan usage, account, dashboard tables, checkout, and error states.
- Keep behavior consistent across desktop, API, dashboard, landing, and shared contracts where applicable.
- Maintain automated verification for the critical path.

## Non-goals

- Do not introduce unrelated product scope.
- Do not weaken local-first guarantees, secret handling, or signed entitlement invariants.
- Do not ship UI changes that bypass Lumen theme tokens.

## User stories

- As a Lumen user, I want this flow to work predictably without hidden setup traps.
- As an operator, I want clear controls and diagnostics for this capability.
- As an engineer, I want a bounded implementation with tests and rollback notes.

## Scope

### In scope

- Implement or maintain the behavior described in the goals.
- Update all affected app/package surfaces listed in the implementation plan.
- Add or update tests where the behavior is not trivial.
- Update docs/runbooks if operator or user behavior changes.

### Out of scope

- Unrelated redesigns or speculative future platform work.
- Vendor contract changes unless explicitly called out in this ticket.

## Implementation plan

- `apps/desktop/src` — update/verify this surface.
- `apps/dashboard/src` — update/verify this surface.
- `apps/landing/src` — update/verify this surface.

## Data model / migrations

No schema changes.

## Acceptance criteria

- [ ] Done requires screen-by-screen checklist across midnight/eclipse/daybreak, keyboard navigation, and responsive layouts.
- [ ] Relevant app typechecks pass.
- [ ] Relevant unit/integration tests pass.
- [ ] User-facing error/loading/empty states are clear where UI is touched.
- [ ] `docs/project/status-board.md` reflects the current status.

## Verification

- [ ] Run targeted tests for touched app(s).
- [ ] Run typecheck for touched TypeScript package/app.
- [ ] Run `cargo check` or targeted Rust tests when `apps/desktop/src-tauri` changes.
- [ ] Manual smoke test for the user/operator flow if UI or vendor calls are involved.

## Risks / edge cases

- Cross-app contracts can drift; update `packages/shared-contracts` first when shapes change.
- Cloud/vendor failures must surface actionable messages and must not leak secrets.
- Offline desktop behavior must degrade gracefully when cloud calls fail.

## Notes / updates

- 2026-06-27 — Partially implemented. The remaining tasks below must be finished before the ticket can move to Done.

- 2026-06-27 — Added meeting mute privacy mode: when system audio capture is enabled, Lumen starts its local mic muted by default so Google Meet/Zoom mute does not still record private local speech. Users can explicitly unmute Lumen or disable the privacy setting to record themselves while meeting-muted.
- 2026-07-12 — **Fixed "1 recordings"/"1 speakers" pluralization papercuts + added a reusable helper.** Swept count labels for singular/plural bugs. Most already handled it inline (`ConversationAnalyticsPanel` "1 speaker", `SpeakerManagementPanel` "1 voice needs a name"), but two didn't: the Meetings bulk-delete confirmation showed **"Move 1 recordings to Trash?"** (visible modal title, `SessionsList.tsx`) and `ParticipantAvatars` exposed a **"1 speakers"** aria-label for single-speaker meetings. Added a small tested `lib/pluralize.ts` (`pluralize(count, singular, plural?)`) so counts read grammatically instead of scattered hand-rolled ternaries, and applied it at both sites. 2 helper tests + desktop suite 507 green (+2), tsc 0, biome clean. (Left the already-correct inline sites unchurned; the helper is available for future count labels.) Sync-conflict count strings (`SyncConflictBulkActions`, `CloudSyncConflictsSection`) also lack singular handling but are in the owner's active cloud-sync lane — left untouched.
