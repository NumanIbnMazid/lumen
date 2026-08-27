//! Today's meetings, from a calendar the user subscribed to (LUM-0259).
//!
//! The URL is a secret ICS link the user pastes in Settings. It is fetched
//! read-only and never written back to, so the worst this can do to a calendar
//! is nothing.

use std::sync::Arc;

use tauri::State;

use crate::calendar::{events_for_day, parse_ics, CalendarEvent, MAX_ICS_BYTES};
use crate::db::DbHandle;

/// Where the subscription URL lives. One value in `app_meta`, like the
/// vocabulary library — a single user-pasted string needs no table.
const CALENDAR_URL_KEY: &str = "calendar_ics_url";

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Only http(s). A calendar URL is user-supplied text that becomes a network
/// request, so `file://` must never be reachable through it.
fn usable_calendar_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2_048 {
        return None;
    }
    // webcal:// is how calendars advertise these links; it is https in practice.
    let normalised = if let Some(rest) = trimmed.strip_prefix("webcal://") {
        format!("https://{rest}")
    } else {
        trimmed.to_string()
    };
    if !(normalised.starts_with("https://") || normalised.starts_with("http://")) {
        return None;
    }
    Some(normalised)
}

#[tauri::command]
pub fn get_calendar_url(db: State<'_, Arc<DbHandle>>) -> Result<Option<String>, String> {
    db.app_meta_text(CALENDAR_URL_KEY)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_calendar_url(url: String, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    if url.trim().is_empty() {
        return db
            .set_app_meta_text(CALENDAR_URL_KEY, "")
            .map_err(|e| e.to_string());
    }
    let usable = usable_calendar_url(&url).ok_or_else(|| {
        "That does not look like a calendar link (https:// or webcal://).".to_string()
    })?;
    db.set_app_meta_text(CALENDAR_URL_KEY, &usable)
        .map_err(|e| e.to_string())
}

/// Today's events, or an empty list when no calendar is subscribed.
///
/// Returns `Ok(vec![])` rather than an error when there is no URL: a missing
/// calendar is the normal state, not a fault, and an error would put a red
/// banner on the home screen of everyone who never set one up.
#[tauri::command]
pub async fn list_todays_events(
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<CalendarEvent>, String> {
    let Some(url) = db
        .app_meta_text(CALENDAR_URL_KEY)
        .map_err(|e| e.to_string())?
        .and_then(|raw| usable_calendar_url(&raw))
    else {
        return Ok(Vec::new());
    };

    let response = reqwest::Client::new()
        .get(&url)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Could not reach that calendar.".to_string())?;
    if !response.status().is_success() {
        return Err("That calendar link did not work.".to_string());
    }
    let body = response
        .text()
        .await
        .map_err(|_| "That calendar could not be read.".to_string())?;
    if body.len() > MAX_ICS_BYTES {
        return Err("That calendar is too large to read.".to_string());
    }
    Ok(events_for_day(&parse_ics(&body), now_ms()))
}

/// Attach the invite's roster to a meeting (LUM-0261).
///
/// Called when a recording is started from a calendar event. Stored on the
/// meeting rather than re-read later, because a calendar entry can be edited or
/// deleted after the meeting happened.
#[tauri::command]
pub fn set_meeting_attendees(
    meeting_id: String,
    attendees: Vec<String>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    db.set_meeting_attendees(&meeting_id, &attendees)
        .map_err(|e| e.to_string())
}

/// The invite's roster for one meeting (LUM-0261).
///
/// Read by the speaker picker so naming offers "which of these four?" instead
/// of a blank field. Returns an empty list rather than an error for a meeting
/// that never came from a calendar, because that is the ordinary case.
#[tauri::command]
pub fn meeting_attendees(
    meeting_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<String>, String> {
    db.meeting_attendees(&meeting_id).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A calendar URL is user text that becomes a network request.
    #[test]
    fn only_a_web_url_is_accepted() {
        assert!(usable_calendar_url("https://example.com/cal.ics").is_some());
        assert!(usable_calendar_url("http://example.com/cal.ics").is_some());
        assert_eq!(
            usable_calendar_url("webcal://example.com/cal.ics").as_deref(),
            Some("https://example.com/cal.ics"),
            "webcal is how calendars advertise these links"
        );
        for bad in [
            "",
            "   ",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ftp://example.com/cal.ics",
            "/etc/passwd",
        ] {
            assert!(usable_calendar_url(bad).is_none(), "{bad} must be refused");
        }
    }

    #[test]
    fn an_absurdly_long_url_is_refused() {
        let long = format!("https://example.com/{}", "a".repeat(4_000));
        assert!(usable_calendar_url(&long).is_none());
    }
}
