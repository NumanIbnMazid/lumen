# LUM-0196 — The caption hint tells you to open what you are already reading

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-31
**Updated:** 2026-08-05
**Issue:** #257
**Landed:**
**Related:** LUM-0174 (Pulse asserts live captions are coming after the backend refused them),
LUM-0175 (live-transcript waiting copy), LUM-0164 (live-transcript accessibility)

## Problem

While a meeting is being recorded with the Captions pane open and captions visibly scrolling past,
the status line above them reads:

> Captions are coming through — open Captions to read them.

It instructs the user to do the one thing they have already done, and it keeps saying it for the
rest of the meeting. Observed directly in the running app with the pane open and three named
speakers on screen.

The cause is that `captureProgressState` has no idea whether the pane is open. Once `finalCount`
goes above zero it returns that sentence unconditionally, so the copy is right exactly once — the
moment before the user opens the pane — and wrong from then on.

The surrounding logic is careful about this class of mistake elsewhere: `blockedMessage` takes
precedence precisely so the app cannot claim captions are coming after the stream was refused
(LUM-0174). The same standard was not applied to the pane's own state.

## Goals

- The status line never issues an instruction the user has already carried out.
- The state is still reported when the pane is open — "captions are coming through" is useful; the
  instruction attached to it is not.

## Non-goals

- Redesigning the Pulse status line or the collapsed-by-default behaviour of the Captions pane.
  Whether captions should be collapsed by default is a separate question, noted below.

## Scope

`apps/desktop/src/lib/captureProgress.ts`, `apps/desktop/src/components/PulseCaptureProgress.tsx`,
`apps/desktop/src/windows/Pulse.tsx`.

## Acceptance criteria

1. With the pane open, the hint reads "Captions are coming through." and contains no instruction.
2. With the pane closed, the existing invitation is unchanged.
3. Regression tests cover both, and fail without the fix.

## Verification

- `pnpm --filter @lumen/desktop test`
- `pnpm verify`
- Observation in the running app with the pane open

## Risks / edge cases

- The pane state is passed from Pulse; any other surface embedding this component must pass it too
  or it falls back to the invitation, which is the safe direction.

## Notes / updates

- 2026-07-31 — Found while observing a live simulated session in the browser for LUM-0191.
  A related observation, **not** filed as a defect because it is a design decision rather than a
  bug: the Captions pane is **collapsed by default**, so a live meeting opens on an empty black
  window and the user must discover the toggle before seeing any of their transcript. That is worth
  the owner's judgement rather than a unilateral change.

- 2026-08-05 — **The owner answered that design question: "yes, expand".** Pulse's Captions
  disclosure now ships **expanded**, so a session opens on the transcript rather than on an empty
  shell. Details stays collapsed — it is settings and provenance, not the thing being read.

  Scope was resolved by reading rather than guessing. The pane in question is Pulse's, in
  `apps/desktop/src/windows/Pulse.tsx`. It is **not** `HomeLiveCaptions.tsx`: that is the main
  window's pane, it belongs to LUM-0197, and the owner has *already* chosen its default —
  LUM-0197's notes record "show live captions, keep collapsed by default". Expanding that one too
  would have overturned a standing answer rather than implemented this one. (An earlier draft of
  this note said the main-window question was unanswered; an independent reviewer found the
  standing answer and the reasoning is corrected here.)

  The default is one exported constant, `PULSE_DEFAULT_DISCLOSURE` in
  `apps/desktop/src/lib/pulseMeetingIdentity.ts`, rather than two literals. The Pulse webview is
  built once and only hidden, so the initial state and the rebind reset are two separate code
  paths; when they disagreed, one native run opened with the transcript panel expanded and the next
  two opened collapsed (LUM-0134). One constant makes that impossible instead of merely unlikely.

  The native first paint moved with it: `build_pulse_window` in
  `apps/desktop/src-tauri/src/ipc/recording.rs` opened the window at 380×140, the compact-HUD
  height, explicitly so the preloaded first paint would not flash. With Captions expanded by
  default that same 140 px *is* the flash, so it is now 380×500 — `COMPACT_WITH_TRANSCRIPT_H` in
  `Pulse.tsx`. The minimum stays 320×140, so collapsing still shrinks the window.

  Evidence, and what it does not cover. Ten tests in `pulseMeetingIdentity.test.ts`; the two that
  pin the wiring were executed **red** with `Pulse.tsx` reverted to its literal `useState(false)`
  and green with the constant. Those two read `Pulse.tsx` as text rather than rendering it, which
  is a weaker check and is labelled as such in the file: the shell drives native window resizing
  through Tauri `invoke` and the suite has no window to resize. What they do pin is the exact
  failure the constant exists to prevent — a correct default in a tested module beside a stale
  literal in the component. A render test that drives the disclosure through a real session is the
  stronger guard and is not written.

  **An independent reviewer returned DEFECTIVE on the first draft of this change, and was right.**
  The constant was written `as const`, which gave its fields the literal types `false` and `true`;
  `useState` inferred those literals and **both toggle buttons stopped compiling**
  (`TS2345: Argument of type 'true' is not assignable to parameter of type 'SetStateAction<false>'`).
  The narrow test file was green throughout — it never types the component. `pnpm verify` step 2/6
  would have caught it, and dev builds would not, because esbuild strips types without checking
  them. Fixed with a `PulseDisclosure` interface of plain booleans, `Readonly<PulseDisclosure>` on
  the constant, and the same interface as `resizeThen`'s parameter type. The reviewer also found
  two of the four new tests decorative — `not.toContain` assertions subsumed by the positive ones
  and pinned to Biome's current line wrapping — and they were removed; the remaining two are
  whitespace-insensitive and were re-confirmed red.

  **Residual risk, recorded rather than papered over.** The transcript panel renders only on
  `showTranscript && meetingId`, and the preloaded shell has no meeting id. A window preloaded at
  500 px therefore holds empty space under the HUD until the id arrives, and `open_pulse_window`
  emits the id and calls `show()` back to back. If the webview repaints in the same frame the user
  sees nothing; if it lags, they see a tall empty card for a moment. The alternative — preload at
  140 px — guarantees a visible 140→500 jump on every session instead, which is what the original
  comment on that line was written to avoid, so 500 is the lesser of the two. **No native run has
  confirmed either the first-paint height or this race**; it is the runbook's step 5, updated in
  this change, and it needs a real Mac.

  Superseded elsewhere: LUM-0106's checked item "Pulse opens at 380×140" describes the old
  first-paint size and no longer holds.
