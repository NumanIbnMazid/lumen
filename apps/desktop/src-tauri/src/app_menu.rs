//! The macOS application menu (LUM-0164 / LUM-0176).
//!
//! Until this module existed the app shipped Tauri's stock default menu —
//! `Lumen / File / Edit / View / Window` with **no application command of any
//! kind**, verified by enumerating every menu of the running app in
//! `docs/project/handoffs/session7/W32-voiceover-pass.md` §4.3. Two consequences,
//! both accessibility ones:
//!
//! 1. **There was no discoverable keyboard route to anything**, including Stop
//!    Recording — the one control whose delay costs the user real captured audio.
//!    `useKeyboardShortcuts.ts` bound a handful of keys, but it is mounted only in
//!    `windows/Main.tsx`, so it was dead in the `pulse` and `overlay` webviews —
//!    i.e. dead in exactly the window the user is looking at while recording.
//! 2. A menu bar is a first-class assistive-technology surface. VoiceOver's menu
//!    navigation is, for many users, the primary way to find an app's commands.
//!    An empty menu bar means the app has no such surface at all.
//!
//! ## Two hazards this file exists to avoid
//!
//! **Quit must not be `PredefinedMenuItem::quit`.** `main.rs` intercepts the main
//! window's `CloseRequested` and runs a bounded sync flush before exiting, so a
//! user who quits right after a meeting still gets the recording uploaded. The
//! predefined quit item terminates the process directly and would silently skip
//! that flush — data loss on the most ordinary action there is. `menu:quit` below
//! therefore closes the main window and lets the existing interceptor do its job.
//!
//! **Accelerators must not double-fire.** macOS menu accelerators are delivered
//! app-wide. Any key also bound by a `keydown` listener in the webview would fire
//! twice, and `⌘N` firing twice means two `start_recording` calls. The webview
//! hook was converted to listen for these menu events instead of binding keys —
//! see `apps/desktop/src/hooks/useKeyboardShortcuts.ts`.

use tauri::{
    menu::{AboutMetadataBuilder, Menu, MenuEvent, MenuItemBuilder, SubmenuBuilder},
    AppHandle, Emitter, Manager, Wry,
};

/// Emitted to the `main` webview with a route path payload.
pub const MENU_NAVIGATE_EVENT: &str = "menu-navigate";
/// Emitted to the `main` webview with no payload; the frontend owns the action.
pub const MENU_COMMAND_EVENT: &str = "menu-command";

/// Menu ids that the frontend, not Rust, is authoritative for. Kept as one list
/// so the handler and the builder cannot drift apart.
const FRONTEND_COMMANDS: &[&str] = &[
    "menu:start-recording",
    "menu:stop-recording",
    "menu:toggle-pause",
    "menu:open-pulse",
];

const NAV_ROUTES: &[(&str, &str)] = &[
    ("menu:nav-live", "/"),
    ("menu:nav-meetings", "/sessions"),
    ("menu:nav-speakers", "/voices-library"),
    ("menu:nav-automations", "/automations"),
    ("menu:nav-settings", "/settings"),
];

pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let about = AboutMetadataBuilder::new()
        .name(Some("Lumen"))
        .version(Some(env!("CARGO_PKG_VERSION")))
        .build();

    let settings = MenuItemBuilder::with_id("menu:nav-settings", "Settings…")
        .accelerator("CmdOrCtrl+,")
        .build(app)?;
    // See the module doc: this deliberately does NOT use the predefined quit.
    let quit = MenuItemBuilder::with_id("menu:quit", "Quit Lumen")
        .accelerator("CmdOrCtrl+Q")
        .build(app)?;

    let app_menu = SubmenuBuilder::new(app, "Lumen")
        .about(Some(about))
        .separator()
        .item(&settings)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&quit)
        .build()?;

    let start = MenuItemBuilder::with_id("menu:start-recording", "New Recording")
        .accelerator("CmdOrCtrl+N")
        .build(app)?;
    // `CmdOrCtrl+Period` is the macOS idiom for stop/cancel. Deliberately not
    // `⌘⇧S`: stopping a recording is consequential and should not sit on a chord
    // whose muscle memory is "save".
    let stop = MenuItemBuilder::with_id("menu:stop-recording", "Stop Recording")
        .accelerator("CmdOrCtrl+Period")
        .build(app)?;
    let toggle_pause = MenuItemBuilder::with_id("menu:toggle-pause", "Pause / Resume Recording")
        .accelerator("CmdOrCtrl+Shift+P")
        .build(app)?;
    let open_pulse = MenuItemBuilder::with_id("menu:open-pulse", "Show Recording Window")
        .accelerator("CmdOrCtrl+Alt+P")
        .build(app)?;

    let recording_menu = SubmenuBuilder::new(app, "Recording")
        .item(&start)
        .item(&stop)
        .item(&toggle_pause)
        .separator()
        .item(&open_pulse)
        .build()?;

    // Required, not decorative: installing a custom menu replaces the stock one,
    // and without these the standard ⌘Z/⌘X/⌘C/⌘V/⌘A shortcuts stop working in
    // every text field in the app.
    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;

    let mut view = SubmenuBuilder::new(app, "View");
    for (idx, (id, _)) in NAV_ROUTES.iter().enumerate() {
        let label = match *id {
            "menu:nav-live" => "Live",
            "menu:nav-meetings" => "Meetings",
            "menu:nav-speakers" => "Speakers",
            "menu:nav-automations" => "Automations",
            _ => "Settings",
        };
        // Settings already has ⌘, in the app menu; a second accelerator on the
        // same command would show two shortcuts for one action.
        let item = if *id == "menu:nav-settings" {
            MenuItemBuilder::with_id(*id, label).build(app)?
        } else {
            MenuItemBuilder::with_id(*id, label)
                .accelerator(format!("CmdOrCtrl+{}", idx + 1))
                .build(app)?
        };
        view = view.item(&item);
    }
    // Deliberately no "Search Meetings… ⌘F": the search field lives inside the
    // Meetings page and nothing here can focus it, so the item would navigate and
    // then stop — a menu command that does not do what its label says. That is the
    // same defect class as W28 F11 and is worse than the item's absence.
    let view_menu = view.separator().fullscreen().build()?;

    let window_menu = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .separator()
        .bring_all_to_front()
        .separator()
        .close_window()
        .build()?;

    let logs = MenuItemBuilder::with_id("menu:reveal-logs", "Reveal Log Folder").build(app)?;
    let help_menu = SubmenuBuilder::new(app, "Help").item(&logs).build()?;

    Menu::with_items(
        app,
        &[
            &app_menu,
            &recording_menu,
            &edit_menu,
            &view_menu,
            &window_menu,
            &help_menu,
        ],
    )
}

pub fn handle_event(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref();

    if id == "menu:quit" {
        // Route through the main window's `CloseRequested` interceptor so the
        // bounded sync flush in `main.rs` runs. `app.exit(0)` here would skip it.
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.close();
        } else {
            app.exit(0);
        }
        return;
    }

    if id == "menu:reveal-logs" {
        if let Err(e) = crate::ipc::diagnostics::reveal_log_folder(app.clone()) {
            log::warn!("menu reveal_log_folder: {e}");
        }
        return;
    }

    // Everything else is a frontend action. Bring the main window forward first:
    // these can be triggered from the Pulse or overlay webview, where the
    // destination is not visible.
    if let Some((_, route)) = NAV_ROUTES.iter().find(|(nav_id, _)| *nav_id == id) {
        focus_main(app);
        if let Err(e) = app.emit_to("main", MENU_NAVIGATE_EVENT, *route) {
            log::warn!("menu navigate emit: {e}");
        }
        return;
    }

    if FRONTEND_COMMANDS.contains(&id) {
        // Not focused for stop/pause: yanking the window forward mid-meeting is
        // exactly the attention theft the live surface is not allowed to do.
        if id == "menu:start-recording" {
            focus_main(app);
        }
        if let Err(e) = app.emit_to("main", MENU_COMMAND_EVENT, id) {
            log::warn!("menu command emit: {e}");
        }
        return;
    }

    log::debug!("unhandled menu event: {id}");
}

fn focus_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_nav_route_starts_at_the_app_root() {
        for (_, route) in NAV_ROUTES {
            assert!(route.starts_with('/'), "route {route} is not absolute");
        }
    }

    #[test]
    fn nav_ids_and_command_ids_do_not_overlap() {
        for (id, _) in NAV_ROUTES {
            assert!(
                !FRONTEND_COMMANDS.contains(id),
                "{id} is registered as both a navigation and a command"
            );
        }
    }

    #[test]
    fn quit_is_not_delegated_to_the_frontend() {
        // Regression guard for the data-loss hazard in the module doc: quit must
        // stay a Rust-side action that closes the main window, so the shutdown
        // flush interceptor runs.
        assert!(!FRONTEND_COMMANDS.contains(&"menu:quit"));
        assert!(!NAV_ROUTES.iter().any(|(id, _)| *id == "menu:quit"));
    }
}
