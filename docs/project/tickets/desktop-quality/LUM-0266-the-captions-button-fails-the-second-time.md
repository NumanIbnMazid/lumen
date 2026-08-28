# LUM-0266 — The captions button fails the second time it is pressed

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-08-29
**Updated:** 2026-08-29
**Issue:** #339
**Landed:**
**Related:** LUM-0251 (the button that made the overlay reachable), LUM-0237
(background replay must never steal focus)

## Problem

Owner report from the running app:

> Lumen — issue report (safe to share)
> Code: UNEXPECTED
> Unexpected error while completing the action.
> On lumen captions window - pulse - on top section clicking.

The captions-overlay button in Pulse — shipped in #337 to make an
already-built, unreachable overlay window openable — raises an error dialog.

## Cause

`open_overlay_window` closed any existing overlay window and immediately built
a new one under the same label:

```rust
if let Some(w) = app.get_webview_window("overlay") {
    let _ = w.close();
}
tauri::WebviewWindowBuilder::new(&app, "overlay", ...)
```

`close()` is asynchronous. It asks the window to go away and returns before the
label is released, so the builder on the next line races the teardown and fails
with a label-already-exists error. That error string matches no known pattern in
`userFacingError.ts`, so it falls through to the `UNEXPECTED` classification the
owner saw.

**The first click always worked** — there is no window to collide with until one
exists. Only the second click fails. That is precisely why the browser
design-QA lane could not see it, and why the PR that shipped the button recorded
"not verified: that the overlay button actually opens the native macOS window".
The gap was named at merge time and this is it.

## Approach

Reuse the window instead of rebuilding it, which is what this codebase already
does for Pulse in `start_recording` (`recording.rs`: "no new WebView2 is created
here, so there is no cold-start race"). An open overlay is unminimised, shown
and focused; focus is skipped during a background replay per LUM-0237.

A live window cannot be handed a new URL, so pointing an already-open overlay at
a different session goes over an event — `overlay-set-meeting-id`, mirroring
`pulse-set-meeting-id`. `App.tsx` grew a small `OverlayWindow` component that
seeds from the URL parameter and then follows that event.

## Acceptance criteria

1. Clicking the captions button twice in a row does not error. — code fixed;
   **needs a native click-through to confirm**, see Verification.
2. An already-open overlay is brought forward rather than rebuilt.
3. An open overlay follows a rebind to another meeting.
4. A background replay never has focus taken from it.

## Verification

- `cargo build` 0 warnings; `cargo nextest` **1531 passed, 0 failed**.
- `pnpm --filter @lumen/desktop typecheck` clean; desktop vitest **1666 passed,
  0 failed** (excluding the two live-capture scorers, which read
  `.qa-fixtures/` and are red on `main` for unrelated speaker-quality reasons).
- Browser design QA: `/?overlay=true&meeting_id=…` renders the captions list
  correctly through the new `OverlayWindow` wrapper.
- **Outstanding, and it is the one that matters:** a native click-through — open
  Pulse, press the captions button twice, confirm the window comes forward the
  second time instead of erroring. The design-QA lane is structurally unable to
  test this, which is how the defect shipped in the first place.

## Notes / updates

- 2026-08-29 — The lesson worth keeping is not "close is async". It is that a
  lane which cannot reach a failure mode will report success against it. #337
  said the native window was unverified; the defect lived exactly there.
