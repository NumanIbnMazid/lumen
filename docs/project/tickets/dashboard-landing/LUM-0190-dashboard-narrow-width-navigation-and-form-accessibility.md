# LUM-0190 — Dashboard narrow-width navigation and form accessibility

**Status:** Todo
**Track:** dashboard-landing
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-30
**Updated:** 2026-07-30
**Issue:** #251
**Landed:**
**Related:** LUM-0013, LUM-0037, LUM-0142, LUM-0188

## Problem

At a 375 px viewport, the dashboard's fixed 240 px sidebar leaves only about
135 px for the main workspace. The document does not technically overflow, but
tables, filters, forms, and vendor controls become too narrow to understand or
operate comfortably.

The shared form system also renders visible label text without consistently
associating it with the corresponding native control. Screen-reader and
voice-control users therefore lose the same purpose-and-control relationship
that sighted users infer from proximity.

## Goals

- Keep dashboard navigation discoverable without permanently consuming most of
  a narrow viewport.
- Preserve a useful main-content width for tables, forms, and routing controls.
- Give shared form controls programmatic labels, descriptions, and errors.
- Preserve keyboard, focus, zoom, reduced-motion, and screen-reader behavior
  across responsive states.

## Non-goals

- Redesigning the dashboard's information architecture or visual identity.
- Hiding required data columns without an explicit compact representation.
- Replacing native controls with custom widgets where native semantics work.
- Changing storage or vendor-routing semantics owned by LUM-0188/LUM-0189.

## User stories

- As an operator using a small laptop window or phone-sized viewport, I want
  navigation to get out of the way after I choose a page, so the page remains
  usable.
- As a keyboard or screen-reader user, I want every form label and error to be
  programmatically connected to its control, so I can understand and correct
  the intended field.
- As a user at 200% zoom, I want the responsive layout to reflow without
  clipping actions or forcing two-dimensional document scrolling.

## Scope

### In scope

- A responsive sidebar/drawer pattern with a labelled toggle, predictable focus
  movement, Escape dismissal, background inertness, and focus restoration.
- Main-content sizing and table/form compact behavior at 320, 375, 768, and
  desktop widths.
- Shared `FormField` label, description, required, invalid, and error
  association using stable control ids.
- Keyboard-only, screen-reader, reduced-motion, high-contrast, and 200% zoom
  verification.
- Component tests plus live dashboard readback against representative pages.

### Out of scope

- Reworking desktop-app navigation.
- New dashboard capabilities or database changes.
- Treating horizontal scrolling inside a genuinely wide data table as a
  failure when the page itself remains stable and row context is preserved.

## Implementation plan

- `apps/dashboard/src/components/layout/Sidebar.tsx` and
  `apps/dashboard/src/components/layout/DashboardLayout.tsx` — introduce the
  narrow-width navigation state and focus contract.
- `apps/dashboard/src/components/ui/FormField.tsx` and its consumers — bind
  visible labels, help text, and errors to native controls.
- Shared table/filter primitives — provide page-stable compact behavior and
  intentionally contained table scrolling where needed.
- Dashboard component tests — cover accessible names, open/close focus order,
  Escape, focus restoration, invalid fields, and reflow states.
- Live browser acceptance — exercise representative overview, users, routing,
  and API-call pages at the required widths and zoom.

## Data model / migrations

None.

## Acceptance criteria

- [ ] At 320 px and 375 px, closed navigation leaves a usable main workspace
      and the page has no two-dimensional document overflow.
- [ ] The navigation toggle has an accessible name and truthful expanded state.
- [ ] Opening navigation moves focus predictably; Escape and activation close
      it; focus returns to the toggle; background controls cannot be reached.
- [ ] Desktop navigation remains persistently usable without a regression.
- [ ] Every shared form control has a programmatic label; descriptions and
      errors are connected through `aria-describedby`.
- [ ] Invalid controls expose `aria-invalid`, and error announcements do not
      duplicate on every render.
- [ ] At 200% zoom, primary actions, labels, and values remain reachable and
      understandable.
- [ ] Reduced-motion and high-contrast preferences preserve meaning and focus
      visibility.

## Verification

- [ ] Focused layout, sidebar, `FormField`, filter, and table component tests.
- [ ] Dashboard lint, typecheck, unit suite, and production build.
- [ ] Browser keyboard and accessibility-tree readback at 320, 375, 768, and
      1440 px, plus 200% zoom.
- [ ] VoiceOver smoke test for navigation, representative forms, errors, and
      contained table scrolling.
- [ ] Repository privacy, ticket, rule, and full verification gates.

## Risks / edge cases

- A visual overlay without inert background content creates two simultaneous
  keyboard navigation regions.
- Moving controls between desktop and narrow layouts can duplicate ids or
  accessible names if both variants remain mounted.
- Over-aggressive compact tables can hide operational context or row actions.
  Prefer contained scrolling or an explicit card representation.
- Browser zoom behaves like a narrower viewport; breakpoints must follow usable
  content width rather than device labels.

## Owner review / decision

None needed for the accessibility repair. Any larger information-architecture
change remains a separate design decision.

## Notes / updates

- 2026-07-30 — Skill selected: accessibility — this ticket depends on native
  semantics, focus management, reflow, zoom, keyboard operation, and
  screen-reader verification.
- 2026-07-30 — Live dashboard inspection at 375 px measured a fixed 240 px
  sidebar and roughly 135 px remaining main content. A separate code audit
  found shared visible form labels without consistent native control
  association. This ticket records the systemic work outside LUM-0188's
  targeted vendor-control repair.
