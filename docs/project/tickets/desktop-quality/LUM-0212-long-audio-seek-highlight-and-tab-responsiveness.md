# LUM-0212 — Keep long-audio seeking and transcript highlighting responsive

**Status:** Ready
**Issue:** #274
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-11
**Updated:** 2026-08-11
**Related:** LUM-0096 (session-detail playback), LUM-0191 (stable transcript rows), LUM-0211
(large histories)

## Problem

On a long recording, clicking the audio timeline can move playback without updating the highlighted
transcript row. The skip-forward control does update it, which proves the controls are using
different seek paths. Switching to another tab while playback is in the middle of a long recording
also becomes visibly laggy.

## Goals

- Give timeline clicks, scrubbing, skip controls, and keyboard seeks one authoritative media clock.
- Keep the active transcript fragment highlighted and reachable in a large virtualized document.
- Keep tab changes responsive while audio continues or pauses in the background.

## Non-goals

- Redesigning the audio player or transcript styling.
- Loading the whole transcript into the DOM to make seeking easier.
- Profiling private recordings or the owner's normal application database.

## Scope

### In scope

- `apps/desktop/src/hooks/useHtmlMediaClock.ts`, `apps/desktop/src/pages/SessionDetail.tsx`, and
  transcript cursor/virtualizer consumers: unify seek publication and active-row selection.
- Make rapid seeks last-wins and prevent an older async scroll/highlight request from winning.
- Suspend or bound hidden-tab animation, measurement, and transcript work.
- Preserve playback time and highlight when leaving and returning to the tab.
- Content-free synthetic long-audio and 10,000-line transcript fixtures.

### Out of scope

- Audio decoding changes and new playback formats.
- Live transcript text editing, tracked separately in LUM-0213.

## Implementation plan

1. Route every seek input through one clamped media-clock command and monotonic seek revision.
2. Map the acknowledged time to an immutable transcript line key and mount/reveal it before
   highlighting.
3. Coalesce time updates to one frame, cancel superseded work, and pause unnecessary hidden-tab
   measurement.
4. Add browser component/performance tests and a disposable-root native playback replay.

## Acceptance criteria

- [ ] Timeline click, scrub, skip, and keyboard seek select the same audio time and transcript line.
- [ ] The correct line is highlighted within one logical frame and 100 ms on the deterministic
  10,000-line browser fixture.
- [ ] Rapid seeks are last-wins; no stale request scrolls or highlights an older line.
- [ ] Tab switching produces no application long task above 50 ms and is interactive within 100 ms
  in the synthetic profile.
- [ ] Hidden playback has no unbounded rAF, ResizeObserver, or full-document scan.
- [ ] Returning preserves time, highlight, focus, and keyboard order.
- [ ] Speechmatics, Soniox, and ElevenLabs normalized transcript shapes behave identically.

## Verification

- [ ] Focused media-clock, seek-clamp, SessionDetail, cursor, and virtualizer tests.
- [ ] Desktop typecheck, Biome, privacy, and performance/read-count guards.
- [ ] Browser replay with synthetic long audio and 10,000 transcript lines.
- [ ] Native Tauri replay on a fresh disposable data root; no private meeting data.

## Risks / edge cases

- Media time updates can be coarser than seek events, so the explicit revision must remain
  authoritative until the media element acknowledges it.
- Virtualization can temporarily unmount the destination; focus/highlight may move only after the
  final mounted range commits.

## Owner review / decision

None needed. The deterministic budgets are acceptance targets; native profiling records the real
platform result without weakening them.

## Notes / updates

- 2026-08-11 — Skills selected: `ai-regression-testing` for equivalent seek paths and stale-update
  mutations, and `accessibility` for focus, keyboard, highlight, and tab-transition behavior.
- 2026-08-11 — Created from the owner's direct long-audio report; LUM-0096 does not cover transcript
  highlight synchronization or tab responsiveness.
