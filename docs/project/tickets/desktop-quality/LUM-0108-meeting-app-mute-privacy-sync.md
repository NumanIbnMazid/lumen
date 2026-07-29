# LUM-0108 — Meeting-app mute privacy synchronization

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Codex
**Created:** 2026-07-16
**Updated:** 2026-07-16
**Issue:** #141
**Related:** LUM-0107

## Problem

The existing privacy preference starts Lumen's microphone muted when system audio capture is enabled,
but it does not follow a user's mute/unmute action in Google Meet, Zoom, or Microsoft Teams. That can
record a voice the user expected to remain private.

## Goals

- Make meeting-mute privacy enabled by default and explicit in the UI.
- Introduce a reliable, permission-aware mute-state bridge where a supported meeting platform exposes
  one, and fail closed rather than pretending generic detection exists.
- Keep an immediate manual Lumen control as the universal fallback.

## Non-goals

- Scraping private meeting contents or bypassing app/browser permissions.
- Claiming generic OS-level mute detection where no stable public API exists.

## Scope

### In scope

- Audit current default, live toggle behavior, and UI disclosure.
- Define supported integration adapters and a privacy-safe fallback state.
- Add unit tests for state transitions and configuration migration.

### Out of scope

- Publishing a Google Meet / Zoom / Teams integration before the required provider registration,
  manifest permissions, and review are available.

## Implementation plan

- `apps/desktop/src-tauri/src/ipc/settings.rs` and `apps/desktop/src/windows/Pulse.tsx` — preserve
  the default-on privacy control and make the active capture state unambiguous.
- `apps/desktop/src-tauri/src/meeting_mute/*` — adapter boundary and state machine for future approved
  provider integrations; unsupported apps remain explicit/manual rather than guessed.
- Tests and a product decision note with provider constraints.

## Data model / migrations

Configuration-only; migration must preserve existing user preference.

## Acceptance criteria

- [ ] New users default to meeting-mute privacy enabled.
- [ ] The live UI accurately states whether Lumen's microphone is muted and why.
- [ ] Unsupported meeting apps never produce a false “synced” indication.
- [ ] Provider-specific synchronization is only enabled after explicit permissions and verified events.

## Verification

- [ ] Settings and state-machine tests.
- [ ] Native UI check for default-on and manual fallback.
- [ ] Documented integration evidence from provider primary documentation.

## Risks / edge cases

- Google Meet, Zoom, and Teams do not expose one universal desktop mute-state API. Each approved
  integration needs provider registration/permissions; an Accessibility-only heuristic is not
  authoritative and must not silently control privacy behavior.

## Notes / updates

- 2026-07-16 — Ticket opened from owner live-meeting privacy report. Current implementation only
  starts Lumen muted when system audio is enabled; it does not observe third-party app mute state.
