# LUM-0197 — The main window cannot show a meeting being transcribed

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-07-31
**Issue:** #258
**Landed:**
**Related:** LUM-0196 (caption hint), LUM-0191 (live caption reflow), LUM-0174 (Pulse plan notice)

## Problem

While a meeting is recording, the main window shows a timer and an "Open live" link and nothing
else. There are **zero** caption nodes in the document. Every word of the live transcript lives in
the separate Pulse window, so if Pulse is closed, minimised behind something, or simply never
noticed, there is no way to watch a meeting being transcribed without starting a hunt for another
window.

Confirmed by inspecting the running app during a live recording: the main window at `/` contains no
transcript or caption element at all.

The owner's decision, recorded here because it is a product judgement rather than a defect
diagnosis: **the main window should be able to show live captions, and the section should stay
collapsed by default.** Collapsed keeps the landing surface calm and preserves Pulse as the
dedicated always-on view; being able to expand it means the main window is never a dead end.

## Goals

- A user recording a meeting can read their live transcript in the main window.
- The section is collapsed by default, so nothing about the current landing surface changes for
  someone who does not want it.
- Expanding costs one obvious click and the state is remembered for the session.

## Non-goals

- Changing Pulse, its default collapsed captions pane (LUM-0196), or the "Open live" affordance.
- Making the main window a replacement for Pulse.
- Persisting the expanded state across app restarts.

## Scope

`apps/desktop/src/pages/Home.tsx`, reusing the existing `LiveTranscript` component. Out of scope:
the Pulse window and the transcript components themselves.

## Acceptance criteria

1. While recording, the main window offers a live captions section.
2. It is collapsed by default; the landing surface is otherwise unchanged.
3. Expanded, it renders the live transcript for the active meeting and follows the live tail.
4. It is absent when nothing is recording.
5. A regression test covers the collapsed default and the recording-only presence.

## Verification

- `pnpm --filter @lumen/desktop test`
- `pnpm verify`
- Observation in the running app during a live simulated session

## Risks / edge cases

- Two live transcript surfaces subscribe to the same meeting when Pulse is also open. The shared
  transcript store already refcounts subscribers and serves one snapshot and one poll for all of
  them, so this adds a consumer rather than a second data path.
- Rendering the transcript while collapsed would pay the cost for no benefit; it must not mount
  until expanded.

## Notes / updates

- 2026-07-31 — Opened after the owner reviewed the observation from the LUM-0191 UI pass and chose
  "show live captions, keep collapsed by default".
