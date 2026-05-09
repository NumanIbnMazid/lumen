//! Completion notifications shared with [`crate::post_meeting`].

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::db::DbHandle;

/// Native OS toast so users see completion when Lumen is in the background.
pub(crate) fn notify_summary_ready(
    app: &AppHandle,
    db: &DbHandle,
    meeting_id: &str,
    recap_title_display: &str,
) {
    let name = db
        .get_meeting(meeting_id)
        .ok()
        .flatten()
        .and_then(|m| m.title.filter(|t| !t.trim().is_empty()))
        .map(|t| t.trim().to_owned())
        .unwrap_or_else(|| {
            let rt = recap_title_display.trim();
            if !rt.is_empty() && !rt.eq_ignore_ascii_case("meeting recap") {
                return rt.to_owned();
            }
            meeting_id.chars().take(8).collect::<String>()
        });

    let body = format!(
        "“{}” · Your AI recap is ready — open Lumen whenever you’d like.",
        name
    );

    let mut b = app
        .notification()
        .builder()
        .title("Summary ready")
        .group("lumen-summary")
        .body(body);

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        b = b.sound("default");
    }

    if let Err(e) = b.show() {
        eprintln!("[lumen] summary notification failed: {e}");
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCompletePayload {
    pub meeting_id: String,
    pub summary_id: String,
}
