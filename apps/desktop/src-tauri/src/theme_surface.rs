//! OS-level WebView background colors matching `--lumen-bg-deep` per theme.

use tauri::webview::Color;

/// Matches `--lumen-bg-deep` for each theme so the OS-level HWND background
/// behind a still-loading WebView paints the same color the body uses once tokens apply.
pub fn hwnd_background(theme: &str) -> Color {
    match theme.trim() {
        "daybreak" => Color(247, 245, 240, 255), // #f7f5f0
        "eclipse" => Color(7, 7, 11, 255),       // #07070b — matches midnight boot shell
        // midnight and "system" both render against dark surfaces by default.
        _ => Color(7, 7, 11, 255), // #07070b
    }
}
