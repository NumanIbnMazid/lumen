# LUM-0249 — The always-on-top caption window has no door

**Status:** In Review
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-27
**Updated:** 2026-08-27
**Landed:** commit b0033c24
**Issue:** #314
**Related:** LUM-0196

## What happens

Asked for as *"Live transcription — small window or something when using one single screen, not
hampering other user workflow"*.

That window exists. It is finished, it floats above other applications, and **nothing in the product
can open it.**

| piece | where | state |
| --- | --- | --- |
| the view | `components/TranscriptOverlay.tsx` (146 lines) | complete — live finals, partials, timestamps |
| the route | `App.tsx:67` — `?overlay=true` renders it | wired |
| the window | `ipc/transcription.rs:1143` — 480x420, `.always_on_top(true)`, resizable, min 320x220 | correct for the ask |
| the commands | `open_overlay_window`, `show_overlay_window`, registered in `main.rs:691` | invocable |
| **a caller** | — | **none** |

`grep -rn "open_overlay_window" apps/desktop/src` returns nothing. There is no button, no menu item,
no shortcut. It is reachable only by hand-crafting a URL.

Note the contrast with `Pulse` (`windows/Pulse.tsx`, 380x500, built at `ipc/recording.rs:709`),
which *does* show a transcript panel and *is* reachable from the menu — but is **not** always-on-top.
So the window the user can open sinks behind whatever they click, and the window that would stay
visible cannot be opened. That is the whole reported problem.

## What "fixed" means

1. The caption window can be opened from the running app — during a recording, without hunting.
2. It stays above other applications while the user works in them; that is the entire point on a
   single screen.
3. Closing it does not disturb the recording, and reopening rebinds to the live meeting.
4. Its position and size survive being closed and reopened, so it does not have to be re-placed
   every meeting.
5. It is discoverable by someone who does not already know it exists.

## Decision: pin `Pulse`, do not wire a second window

Taken deliberately, against the alternative of giving `TranscriptOverlay` a door.

`Pulse` already shows the live transcript, is already reachable from the app menu, already has a
control bar, and already remembers its disclosure state. It was missing exactly one property. The
overlay would have needed an entry point, its own placement memory, and a story for what happens
when both are open showing the same transcript — and two windows racing to display one live
transcript is a worse product than one window that behaves.

So: a **pin control in Pulse's own control bar**, next to minimize. A toggle rather than an imposed
property, because a window that will not get out of the way is its own nuisance. The preference is
remembered and re-applied on mount, since a rebuilt Pulse webview starts unpinned.

Implemented as `set_pulse_always_on_top` / `is_pulse_always_on_top` (`ipc/recording.rs`), a pin
button in `windows/Pulse.tsx`, and `lib/pulsePinPreference.ts` for the remembered choice.

**`TranscriptOverlay` is still dead code.** This ticket did not delete it — removing a finished
component is the owner's call, not a side effect of fixing something else. It is now duplicated
capability with no caller, so it is either a deliberate future feature or a liability, and that
should be decided rather than left to rot.

## Evidence required

A test that the entry point actually invokes the command, so this cannot regress back into dead
code, and a manual check on one screen that the window stays visible over another application.
