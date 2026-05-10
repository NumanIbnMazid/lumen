# Logging, diagnostics, and error reporting

This document describes how Lumen records logs, surfaces failures to users, and how to file useful bug reports.

## Where logs are written

The desktop app uses [Tauri `tauri-plugin-log`](https://github.com/tauri-apps/plugins-workspace/tree/v2/plugins/log): logs go to **stdout** (developer terminal when running `tauri dev`) and to **rotating files** under the OS-specific application log directory.

- **Rotation**: approximately **5 MB** per file, keeping **7** historical files; the active file is typically named `lumen.log` (suffixes appear when rotated).
- **Level**: **Info** and above from application code (`log::info!`, `warn!`, `error!` on the Rust side; `@tauri-apps/plugin-log` on the frontend for global handlers).

Resolved paths come from Tauri’s [`app_log_dir`](https://v2.tauri.app/reference/javascript/api/namespacepath/) for bundle id `app.lumen.desktop`. The **exact** folder can differ between dev (`tauri dev`) and installed builds — avoid guessing from generic OS paths.

Under **Settings → Help**, use **Open log folder** to reveal the resolved directory in Finder / File Explorer / your file manager. Rotating files are named `lumen.log`, `lumen.*.log`, etc.

When investigating crashes, also watch the **terminal** where you ran `pnpm dev` / `tauri dev`: Rust panics and sidecar output appear there even if log files are hard to locate.

## Frontend error capture

On startup the webview installs:

- **`window` `error`** and **`unhandledrejection`** listeners — each event is appended to a small in-memory ring buffer and written through the log plugin so it appears in the same log files as Rust logs.
- **`AppErrorBoundary`** — catches React render errors in the tree, logs them the same way, and shows a minimal recovery UI.
- **`SettingsErrorBoundary`** — same logging path for failures confined to the Settings page.

## Reporting problems

1. Open **Settings → Help**.
2. Use **Copy diagnostic report** — includes app version, platform, resolved log path, and recent UI-side error lines from the buffer.
3. Use **Open log folder** (opens the resolved log directory in the OS file manager via `reveal_log_folder`).
4. Optionally open **GitHub issue** (opens in the default browser via the `open_external_url` command; only `http:` / `https:` URLs are allowed).

Attach or paste relevant excerpts from `lumen.log` when the issue is hard to reproduce.

## Rust-side expectations

Startup paths that can fail (for example database open) return errors from Tauri setup and log with `log::error!` / `log::warn!` so failures are visible in logs. IPC commands should continue to return `Result<_, String>` (or structured errors) to the frontend rather than panicking in normal operation.
