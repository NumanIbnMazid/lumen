# LUM-0176 — The menu bar is Tauri's stock default, so no command has a discoverable keyboard route

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #232
**Landed:**
**Related:** LUM-0164 (live-transcript accessibility; W28 F6 and W32 §4.3 are the source
observations), `docs/project/handoffs/session7/W32-voiceover-pass.md`

## Problem

The application menu is Tauri's stock default — `Lumen / File / Edit / View / Window` — with **no
application command of any kind**. Verified two ways: by enumerating every menu of the running app
(`W32-voiceover-pass.md` §4.3), and by source read — a case-insensitive grep for
`menu|tray|set_menu|MenuBuilder|SubmenuBuilder|PredefinedMenuItem|on_menu_event` across the whole
Rust tree returns only false positives (the substring `stray`).

Three consequences, in order of what the user loses:

1. **Stop Recording has no keyboard route in the window the user is looking at.** It exists in
   exactly one place in the frontend, a 36x36 px button in the Pulse HUD. `useKeyboardShortcuts.ts`
   is mounted only in `windows/Main.tsx`, so every shortcut it binds is dead in the `pulse` and
   `overlay` webviews. Stopping is the action whose delay costs the user real captured audio, and
   in Pulse the only route to it was Tab-and-look.
2. **The menu bar is an assistive-technology surface, and it was empty.** VoiceOver's menu
   navigation is for many users the primary way to discover and reach an app's commands. An app
   with no application menu has no such surface at all. W32 also measured that nothing in the
   Pulse window carries focus on arrival, so a screen-reader user had neither a starting position
   nor a menu to fall back on.
3. **The shortcuts that do exist are invisible and one is wrong.** `useKeyboardShortcuts.ts` bound
   ⌘, ⌘1 ⌘2 ⌘3 ⌘N with nothing in the UI advertising them (only ⌘N appears, in a `title=`
   tooltip on Home). **⌘3 navigates to `/settings`, duplicating ⌘,** — `/voices-library` and
   `/automations` had no shortcut at all.

## Goals

- The app has a real menu bar carrying the commands a macOS user expects plus the app's own
  primary actions.
- Stop Recording is reachable by keyboard from every window, including Pulse.
- No command in the menu is inert.

## Non-goals

- A system tray / menu-bar-extra item.
- Global (system-wide, app-not-frontmost) shortcuts — that needs
  `tauri-plugin-global-shortcut`, which is not a dependency and carries its own permission story.

## User stories

- As a keyboard-only user recording a meeting, I want to stop the recording without hunting for a
  36 px button in a floating window, so that I do not lose audio while looking for it.
- As a VoiceOver user, I want to browse the app's commands in the menu bar, so that I can find
  what the app can do without exploring every screen.

## Scope

### In scope

- A Tauri v2 `Menu` installed in `setup`, with an event handler.
- Menus: **Lumen** (About, Settings ⌘,, Services, Hide/Hide Others/Show All, Quit ⌘Q),
  **Recording** (New Recording ⌘N, Stop Recording ⌘., Pause / Resume ⌘⇧P, Show Recording Window
  ⌘⌥P), **Edit** (undo/redo/cut/copy/paste/select-all), **View** (Live ⌘1, Meetings ⌘2, Speakers
  ⌘3, Automations ⌘4, Settings, Full Screen), **Window** (minimize/zoom/bring-all-to-front/close),
  **Help** (Reveal Log Folder).
- Converting `useKeyboardShortcuts.ts` from a `keydown` binder into the menu-event listener.

### Out of scope

- A "Search Meetings… ⌘F" item. The search field lives inside the Meetings page and nothing in
  the menu layer can focus it, so the item would navigate and then stop — a command that does not
  do what its label says. Deliberately omitted; see Risks.
- Export from the menu: `export_transcript` / `export_summary` need a selected meeting, so a
  top-level item would be inert most of the time.

## Implementation plan

- `apps/desktop/src-tauri/src/app_menu.rs` — new module: `build()` constructs the menu,
  `handle_event()` routes it. Frontend actions are emitted with `emit_to("main", …)`, matching
  the one existing targeted-emit precedent (`ipc/recording.rs`).
- `apps/desktop/src-tauri/src/main.rs` — `mod app_menu;` plus `app.set_menu(...)` +
  `app.on_menu_event(...)` inside `setup`, after `app.manage(db.clone())`. Menu failure is logged
  and non-fatal.
- `apps/desktop/src/hooks/useKeyboardShortcuts.ts` — replace the `keydown` listener with
  `menu-navigate` / `menu-command` listeners. The listener **must** replace rather than accompany
  the key bindings: macOS delivers menu accelerators app-wide, so keeping both double-fires every
  shortcut, and a doubled ⌘N is two `start_recording` calls.

**Two hazards this ticket exists to get right:**

- **Quit must not be the predefined quit item.** `main.rs` intercepts the main window's
  `CloseRequested` and runs a bounded sync flush so a user who quits right after a meeting still
  gets the recording uploaded. `PredefinedMenuItem::quit` terminates the process directly and
  would silently skip that flush — data loss on the most ordinary action there is. Quit is a
  custom item that closes the main window and lets the existing interceptor run.
- **Edit-menu items are load-bearing, not decorative.** Installing a custom menu replaces the
  stock one; without explicit undo/redo/cut/copy/paste/select-all, ⌘Z/⌘X/⌘C/⌘V/⌘A stop working
  in every text field in the app.

## Data model / migrations

None.

## Acceptance criteria

- [ ] The running app shows the menus above, and every item performs its labelled action.
- [ ] Stop Recording works from the Pulse window by keyboard, with the app frontmost.
- [ ] No accelerator fires twice (no `keydown` listener remains for a key the menu owns).
- [ ] Quit still runs the shutdown flush — a recording stopped immediately before quitting is
      still uploaded.
- [ ] ⌘Z/⌘X/⌘C/⌘V/⌘A still work in a text field after the custom menu is installed.
- [ ] ⌘3 reaches Speakers rather than duplicating ⌘,.

## Verification

- [ ] `cargo check` clean; the module's own unit tests pass.
- [ ] `tsc --noEmit` and `biome check` clean on the touched frontend file.
- [ ] Menu enumerated in the running app and each item exercised, including the Pulse-window
      Stop path and the Edit-menu shortcuts inside a text field.
- [ ] A VoiceOver pass over the menu bar.

## Risks / edge cases

- **⌘. for Stop.** Chosen because it is the macOS idiom for stop/cancel and is unused here.
  ⌘⇧S was rejected: stopping a recording is consequential and should not sit on a chord whose
  muscle memory is "save".
- **Menu enablement is not mirrored from recording state.** Items stay enabled and the frontend
  guards on the authoritative `status`. Mirroring state into the menu would create a second source
  of truth that can go stale; the cost is that a menu item can be a no-op when the state does not
  allow it, which is quieter than a wrong-looking menu.
- **Replacing the stock menu is all-or-nothing.** Anything not re-declared is lost. The Edit and
  Window menus above exist for that reason, not for completeness.
- Adding an inert item (the omitted ⌘F) would reproduce W28 F11's defect class — a focusable,
  advertised control that does nothing.

## Notes / updates

- 2026-07-29 (W38) — Implemented. `cargo check` clean, module unit tests green, frontend
  typecheck and lint clean on the touched file. **Not verified in the running app** — see
  `docs/project/handoffs/session8/W38-a11y-interaction.md` §4 for exactly what is and is not
  evidenced. Nothing committed.
