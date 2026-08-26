# LUM-0142 — Admin tables advertise unavailable row interaction

**Status:** In Progress (demoted from In Review by the 2026-08-19 tracker audit: no commit implementing it is reachable from the integration branch, which this repository's status guard requires before In Review)
**Track:** dashboard-landing
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-08-19
**Issue:** #183
**Related:** LUM-0037;
`docs/project/testing/core-feature-hardening-handoff-2026-07-28.md`;
`https://github.com/NumanIbnMazid/lumen/issues/183`

## Problem

The live Vendor Routing dashboard tells operators “Click a row to view
details” above both the capability and vendor tables, but neither table
supplies an `onRowClick` handler. The rows correctly have no click cursor,
keyboard focus, or action, so mouse and keyboard attempts do nothing.

The misleading instruction comes from `AdminTable` defaulting its hint to an
interaction that is optional. It affects every read-only `AdminTable` caller
that does not override the hint, not only Vendor Routing. This makes the
operator console feel broken and teaches users to distrust its affordances.

## Goals

- Show the default row-action hint only when rows really are interactive.
- Preserve explicit informational hints and explicit `null` suppression.
- Lock the behavior with a focused component regression.

## Non-goals

- Add detail drawers where none are designed.
- Change routing state or table data.
- Redesign dashboard tables.

## User stories

- As an operator, I want table instructions to match available interactions so
  I do not waste time clicking inert rows.
- As a keyboard user, I want interactivity communicated only when a row is
  actually focusable and actionable.

## Scope

### In scope

- Shared `AdminTable` default-hint behavior.
- Focused server-rendered component tests for interactive, read-only, explicit
  hint and explicit suppression cases.
- Native local-dashboard verification on Vendor Routing.

### Out of scope

- New row-detail panels.
- Table visual redesign or pagination changes.

## Implementation plan

- `apps/dashboard/src/components/ui/AdminTable.tsx` — derive the default hint
  from the presence of `onRowClick`.
- `apps/dashboard/src/components/ui/AdminTable.test.tsx` — test the four hint
  states and row accessibility semantics.

## Data model / migrations

None.

## Acceptance criteria

- [x] A read-only table without an explicit hint renders no “Click a row”
      instruction.
- [x] An interactive table still renders the default instruction.
- [x] An explicit custom hint is preserved.
- [x] `hint={null}` suppresses a hint even for an interactive table.
- [x] Interactive rows remain keyboard focusable; read-only rows remain
      non-focusable.

## Verification

- [x] `pnpm --filter @lumen/dashboard test -- AdminTable.test.tsx`
- [x] `pnpm --filter @lumen/dashboard typecheck`
- [x] Local Vendor Routing browser check confirms v61 and no false row hint.

## Risks / edge cases

- Callers may have relied on the incorrect default for static guidance. An
  explicit string remains supported for intentional informational copy.

## Notes / updates

- 2026-07-28 — Discovered by clicking the real Vendor Routing table during the
  TS3004a Speechmatics live run. DOM/source inspection confirmed both rows are
  intentionally inert; the shared hint default is the defect.
- 2026-07-28 — Fixed the shared default test-first. A read-only table now has no
  false instruction; interactive tables retain the default; custom and `null`
  hints remain exact. The focused regression first failed 1/4 and now passes
  4/4; the full dashboard suite passes 63/63, TypeScript is clean, and Biome is
  clean on both touched files. Vite HMR verification on the real v61 Vendor
  Routing page confirmed both false hints disappeared while Edit Routing still
  offered Speechmatics, Soniox and ElevenLabs and kept Preview/Save disabled
  until a change.

## Status audit — 2026-08-19

- Status corrected from `In Review` to `In Progress`. `main` sits at `95b44b8` and has not moved
  since 2026-07-25; no commit implementing this ticket is reachable from it, so there is nothing
  for a reviewer to review and `scripts/check-ticket-status.mjs` would refuse the claim. The work
  itself was not re-scoped — only the status was made checkable.
