/**
 * Cross-window contract for LUM-0236: Pulse's "Go to Storage & backup" affordance.
 *
 * Pulse is a bare webview with no client-side router — `App.tsx`'s `isPulse`
 * branch renders only `<Pulse />`, never a `BrowserRouter`, so it has no
 * `/settings` route to navigate to the way the main window's `HomeLiveCaptions`
 * panel does with a plain `react-router` `Link`. Pulse instead invokes the Rust
 * command named by {@link OPEN_CLOUD_SYNC_SETTINGS_COMMAND}
 * (`open_cloud_sync_settings` in `recording.rs`), which emits the event named by
 * {@link OPEN_CLOUD_SYNC_SETTINGS_EVENT} to the main window and focuses it —
 * `Main.tsx` is the only listener, and reacts by navigating to
 * `/settings?tab=cloudSync`, mirroring how it already reacts to the
 * Rust-emitted `recording-stopped` event.
 *
 * This is the one canonical explanation; every call site below just points
 * here rather than repeating it.
 *
 * Rust and TypeScript cannot share an import, so the two sides are pinned
 * independently: `recording.rs` mirrors {@link OPEN_CLOUD_SYNC_SETTINGS_EVENT}
 * in its own `OPEN_CLOUD_SYNC_SETTINGS_EVENT` constant, with a test asserting
 * the literal value — changing one without the other makes the button
 * silently inert.
 */

/** Tauri command Pulse invokes to ask the main window to open Settings → Storage & backup. */
export const OPEN_CLOUD_SYNC_SETTINGS_COMMAND = 'open_cloud_sync_settings';

/** Event the above command emits to the main window; see the module doc for the full contract. */
export const OPEN_CLOUD_SYNC_SETTINGS_EVENT = 'open-cloud-sync-settings';
