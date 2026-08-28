//! Read a calendar without asking anyone for an OAuth token (LUM-0259).
//!
//! # Why this exists, and why it is not "just an integration"
//!
//! Forty-odd tickets in this repository are about naming speakers correctly.
//! LUM-0245 measured why that stays hard: a genuine same-voice similarity runs
//! 0.610–0.926 against an enrolled profile, so the engine is asked to separate
//! an unbounded set of unknown voices on a badly calibrated scale.
//!
//! An invite hands you the roster. Four names on it turns *"who is this, out of
//! everyone alive?"* into *"which of these four?"* — open-set clustering becomes
//! closed-set assignment, which is a fundamentally easier problem.
//!
//! # Why ICS rather than Google or Microsoft
//!
//! Every calendar worth reading publishes a secret ICS URL, and the existing
//! design (`docs/project/research/calendar-meeting-app-integrations-requirements-2026-07-25.md`)
//! chose that deliberately: local-first, no OAuth, no third party holding a
//! token, and identical on every platform. macOS EventKit would add a
//! permission prompt and work on one OS.
//!
//! # What this parser is not
//!
//! Not a general RFC 5545 implementation. It reads the handful of properties a
//! meeting recorder needs and ignores the rest, because a calendar file is
//! untrusted input from the network and the smallest surface that answers the
//! question is the right one. Recurrence (`RRULE`) is deliberately unhandled —
//! see `parse_ics`.

use std::collections::HashSet;

/// A calendar file is fetched from the network. Bound it so a hostile or broken
/// feed cannot exhaust memory.
pub const MAX_ICS_BYTES: usize = 4 * 1024 * 1024;
/// Past this, a feed is not a calendar a person keeps.
pub const MAX_EVENTS: usize = 2_000;
/// Attendee lists longer than this are mailing lists, not rooms, and a roster
/// that large helps the speaker engine less than a short one.
pub const MAX_ATTENDEES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    /// The event's own identifier, used to avoid offering the same meeting twice.
    pub uid: String,
    pub title: String,
    /// Unix ms. Absent when the feed gave a date with no usable time.
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    /// Display names where the feed gave them, e-mail local parts otherwise.
    /// This is the roster the speaker engine can use.
    pub attendees: Vec<String>,
}

/// Undo RFC 5545 line folding: a continuation line begins with a space or tab
/// and belongs to the previous line. Without this, a long SUMMARY silently
/// loses everything after the first 75 octets.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if (line.starts_with(' ') || line.starts_with('\t')) && !out.is_empty() {
            let last = out.last_mut().expect("checked non-empty");
            last.push_str(&line[1..]);
        } else {
            out.push(line.to_string());
        }
    }
    out
}

/// Split `NAME;PARAM=x:value` into its name, its parameters and its value.
fn split_property(line: &str) -> Option<(String, Vec<String>, String)> {
    // The colon that ends the name may be preceded by parameters, and a
    // parameter value may itself be quoted and contain a colon.
    let mut in_quotes = false;
    for (index, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                let (head, value) = line.split_at(index);
                let mut parts = head.split(';');
                let name = parts.next()?.to_ascii_uppercase();
                let params = parts.map(str::to_string).collect();
                return Some((name, params, value[1..].to_string()));
            }
            _ => {}
        }
    }
    None
}

/// RFC 5545 escaping inside a text value.
fn unescape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(other) => out.push(other),
            None => break,
        }
    }
    out
}

/// `20260828T140000Z`, `20260828T140000` or `20260828` to Unix ms.
///
/// A floating time (no `Z`) is read as UTC rather than guessed at. Guessing a
/// zone would put a meeting an hour out for half the year, and being an hour
/// wrong is worse than being explicit about the assumption.
fn parse_ics_time(value: &str) -> Option<i64> {
    let raw: String = value
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 8 {
        return None;
    }
    let year: i64 = digits[0..4].parse().ok()?;
    let month: i64 = digits[4..6].parse().ok()?;
    let day: i64 = digits[6..8].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (hour, minute, second) = if digits.len() >= 14 {
        (
            digits[8..10].parse::<i64>().ok()?,
            digits[10..12].parse::<i64>().ok()?,
            digits[12..14].parse::<i64>().ok()?,
        )
    } else {
        (0, 0, 0)
    };
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some((days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000)
}

/// Days since 1970-01-01. Howard Hinnant's civil-from-days, which is exact and
/// needs no date crate — this file already refuses a dependency it can avoid.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A name a human would recognise, from `CN=` or from the address.
fn attendee_display_name(params: &[String], value: &str) -> Option<String> {
    for param in params {
        let (key, raw) = param.split_once('=')?;
        if key.eq_ignore_ascii_case("CN") {
            let name = raw.trim().trim_matches('"').trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    // `mailto:ada.lovelace@example.com` → "ada.lovelace". Better than nothing,
    // and often exactly the name the speaker engine needs.
    let address = value.trim().trim_start_matches("mailto:").trim();
    let local = address.split('@').next()?.trim();
    if local.is_empty() {
        return None;
    }
    Some(local.to_string())
}

/// Parse the events out of an ICS document.
///
/// **Recurrence is deliberately not expanded.** An `RRULE` event is returned
/// with the start time the feed literally gave, which for a weekly meeting is
/// its first occurrence. Expanding recurrence correctly means timezones,
/// `EXDATE`, `RECURRENCE-ID` overrides and DST — a real implementation, not a
/// helper — and getting it half-right would put meetings on the wrong day,
/// which is worse than not offering them. Callers must not present a recurring
/// event as if its listed time were today's.
pub fn parse_ics(text: &str) -> Vec<CalendarEvent> {
    let mut events = Vec::new();
    let mut current: Option<CalendarEvent> = None;
    let mut seen_uids: HashSet<String> = HashSet::new();

    for line in unfold(&text.chars().take(MAX_ICS_BYTES).collect::<String>()) {
        let trimmed = line.trim_end();
        if trimmed.eq_ignore_ascii_case("BEGIN:VEVENT") {
            current = Some(CalendarEvent {
                uid: String::new(),
                title: String::new(),
                start_ms: None,
                end_ms: None,
                attendees: Vec::new(),
            });
            continue;
        }
        if trimmed.eq_ignore_ascii_case("END:VEVENT") {
            if let Some(mut event) = current.take() {
                if event.title.trim().is_empty() {
                    event.title = "Untitled event".to_string();
                }
                // A feed that repeats a UID is describing the same meeting; the
                // first spelling wins rather than the list growing duplicates.
                let unique = !event.uid.is_empty() && !seen_uids.insert(event.uid.clone());
                if !unique && events.len() < MAX_EVENTS {
                    events.push(event);
                }
            }
            continue;
        }
        let Some(event) = current.as_mut() else {
            continue;
        };
        let Some((name, params, value)) = split_property(trimmed) else {
            continue;
        };
        match name.as_str() {
            "UID" => event.uid = value.trim().to_string(),
            "SUMMARY" => event.title = unescape_text(value.trim()),
            "DTSTART" => event.start_ms = parse_ics_time(&value),
            "DTEND" => event.end_ms = parse_ics_time(&value),
            "ATTENDEE" => {
                if event.attendees.len() < MAX_ATTENDEES {
                    if let Some(name) = attendee_display_name(&params, &value) {
                        if !event.attendees.contains(&name) {
                            event.attendees.push(name);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    events
}

/// The events that overlap the local day containing `now_ms`.
///
/// Uses the same UTC assumption as `parse_ics_time`, and takes `now_ms` rather
/// than reading the clock so it can be tested.
pub fn events_for_day(events: &[CalendarEvent], now_ms: i64) -> Vec<CalendarEvent> {
    let day = now_ms.div_euclid(86_400_000);
    let day_start = day * 86_400_000;
    let day_end = day_start + 86_400_000;
    let mut today: Vec<CalendarEvent> = events
        .iter()
        .filter(|e| match (e.start_ms, e.end_ms) {
            // An event with no start cannot be placed on a day at all.
            (None, _) => false,
            (Some(start), Some(end)) => start < day_end && end > day_start,
            (Some(start), None) => start >= day_start && start < day_end,
        })
        .cloned()
        .collect();
    today.sort_by_key(|e| e.start_ms.unwrap_or(i64::MAX));
    today
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:abc-1\r\nSUMMARY:Weekly planning\r\nDTSTART:20260828T140000Z\r\nDTEND:20260828T150000Z\r\nATTENDEE;CN=\"Ada Lovelace\":mailto:ada@example.com\r\nATTENDEE;CN=Grace Hopper:mailto:grace@example.com\r\nATTENDEE:mailto:alan.turing@example.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_the_fields_a_meeting_recorder_needs() {
        let events = parse_ics(SAMPLE);
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.uid, "abc-1");
        assert_eq!(event.title, "Weekly planning");
        assert_eq!(event.start_ms, Some(1_787_925_600_000));
        assert!(event.end_ms.unwrap() > event.start_ms.unwrap());
    }

    /// The roster is the entire reason this module exists.
    #[test]
    fn the_attendee_roster_is_names_a_person_would_recognise() {
        let event = &parse_ics(SAMPLE)[0];
        assert_eq!(
            event.attendees,
            vec![
                "Ada Lovelace".to_string(),
                "Grace Hopper".to_string(),
                // No CN, so the address local part — better than nothing, and
                // often exactly the name the speaker engine needs.
                "alan.turing".to_string(),
            ]
        );
    }

    /// A folded line is the normal way a long title arrives. Without unfolding
    /// the title silently loses everything past 75 octets.
    #[test]
    fn a_folded_line_is_rejoined_rather_than_truncated() {
        let ics = "BEGIN:VEVENT\r\nUID:f\r\nSUMMARY:A very long meeting title that the\r\n  server folded across lines\r\nDTSTART:20260828T090000Z\r\nEND:VEVENT\r\n";
        assert_eq!(
            parse_ics(ics)[0].title,
            "A very long meeting title that the server folded across lines"
        );
    }

    #[test]
    fn escaped_text_is_unescaped() {
        let ics = "BEGIN:VEVENT\r\nUID:e\r\nSUMMARY:Budget\\, scope\\; and timing\r\nDTSTART:20260828T090000Z\r\nEND:VEVENT\r\n";
        assert_eq!(parse_ics(ics)[0].title, "Budget, scope; and timing");
    }

    /// A quoted parameter may contain a colon, which a naive split on the first
    /// colon would treat as the end of the property name.
    #[test]
    fn a_colon_inside_a_quoted_parameter_does_not_end_the_name() {
        let ics = "BEGIN:VEVENT\r\nUID:q\r\nATTENDEE;CN=\"Doe, John: CEO\":mailto:j@example.com\r\nSUMMARY:Board\r\nDTSTART:20260828T090000Z\r\nEND:VEVENT\r\n";
        assert_eq!(
            parse_ics(ics)[0].attendees,
            vec!["Doe, John: CEO".to_string()]
        );
    }

    #[test]
    fn a_date_only_event_still_parses() {
        let ics = "BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:All day\r\nDTSTART;VALUE=DATE:20260828\r\nEND:VEVENT\r\n";
        assert_eq!(parse_ics(ics)[0].start_ms, Some(1_787_875_200_000));
    }

    #[test]
    fn an_event_with_no_title_is_named_rather_than_blank() {
        let ics = "BEGIN:VEVENT\r\nUID:n\r\nDTSTART:20260828T090000Z\r\nEND:VEVENT\r\n";
        assert_eq!(parse_ics(ics)[0].title, "Untitled event");
    }

    /// Untrusted input from the network must not panic or hang.
    #[test]
    fn a_broken_or_hostile_feed_yields_nothing_rather_than_panicking() {
        for bad in [
            "",
            "not a calendar at all",
            "BEGIN:VEVENT",   // never closed
            "END:VEVENT\r\n", // closed without opening
            "BEGIN:VEVENT\r\nDTSTART:garbage\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nDTSTART:20261399T990000Z\r\nEND:VEVENT\r\n", // impossible date
            "BEGIN:VEVENT\r\nATTENDEE;CN=\"unclosed\r\nEND:VEVENT\r\n",
        ] {
            let events = parse_ics(bad);
            assert!(events.len() <= 1, "{bad:?} produced {}", events.len());
            for e in events {
                assert!(e.start_ms.is_none() || e.start_ms.unwrap() > 0);
            }
        }
    }

    #[test]
    fn a_repeated_uid_is_one_meeting_not_two() {
        let ics = "BEGIN:VEVENT\r\nUID:same\r\nSUMMARY:First\r\nDTSTART:20260828T090000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:same\r\nSUMMARY:Second\r\nDTSTART:20260828T100000Z\r\nEND:VEVENT\r\n";
        let events = parse_ics(ics);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "First", "the first spelling wins");
    }

    #[test]
    fn an_enormous_attendee_list_is_bounded() {
        let mut ics = String::from(
            "BEGIN:VEVENT\r\nUID:big\r\nSUMMARY:All hands\r\nDTSTART:20260828T090000Z\r\n",
        );
        for i in 0..200 {
            ics.push_str(&format!("ATTENDEE:mailto:person{i}@example.com\r\n"));
        }
        ics.push_str("END:VEVENT\r\n");
        assert_eq!(parse_ics(&ics)[0].attendees.len(), MAX_ATTENDEES);
    }

    #[test]
    fn only_todays_events_are_offered_and_they_are_in_order() {
        let ics = "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Later today\r\nDTSTART:20260828T160000Z\r\nDTEND:20260828T170000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Earlier today\r\nDTSTART:20260828T090000Z\r\nDTEND:20260828T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Tomorrow\r\nDTSTART:20260829T090000Z\r\nDTEND:20260829T100000Z\r\nEND:VEVENT\r\n";
        // Midday on 2026-08-28.
        let today = events_for_day(&parse_ics(ics), 1_787_918_400_000);
        assert_eq!(
            today.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(),
            vec!["Earlier today", "Later today"]
        );
    }

    /// A meeting running over midnight is still today's meeting.
    #[test]
    fn an_event_spanning_midnight_counts_for_both_days() {
        let ics = "BEGIN:VEVENT\r\nUID:o\r\nSUMMARY:Overnight\r\nDTSTART:20260828T230000Z\r\nDTEND:20260829T010000Z\r\nEND:VEVENT\r\n";
        let events = parse_ics(ics);
        assert_eq!(
            events_for_day(&events, 1_787_918_400_000).len(),
            1,
            "on the 28th"
        );
        assert_eq!(
            events_for_day(&events, 1_788_004_800_000).len(),
            1,
            "and the 29th"
        );
    }
}

/// Tell the recap who the invite said would be in the room (LUM-0261).
///
/// This is the roster reaching a consumer. It is the *weak* half of what a
/// roster is worth — the strong half is handing it to the speaker engine as a
/// closed candidate set, which turns open-set clustering into closed-set
/// assignment and is not done yet. Naming the difference here so this block is
/// not mistaken for that work.
///
/// The instruction is careful about what a roster is and is not evidence for:
/// an invitee may never have spoken, and someone may have joined who was never
/// invited. A recap that puts words in an absent invitee's mouth because their
/// name was on a calendar entry is worse than one that never saw the list.
pub fn roster_prompt_block(attendees: &[String]) -> Option<String> {
    let names: Vec<&str> = attendees
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return None;
    }
    Some(format!(
        "The calendar invite for this meeting listed these people: {}.\n\n\
         Use this only to spell names correctly and to prefer a listed name over \
         inventing one. It is not evidence that any of them spoke: an invitee may \
         not have attended, and somebody may have joined who was never invited. \
         Never attribute a statement to someone because their name appears here — \
         attribute only from the transcript.",
        names.join(", ")
    ))
}

#[cfg(test)]
mod roster_tests {
    use super::*;

    #[test]
    fn no_roster_means_no_block() {
        assert_eq!(roster_prompt_block(&[]), None);
        assert_eq!(
            roster_prompt_block(&["".to_string(), "   ".to_string()]),
            None
        );
    }

    #[test]
    fn the_roster_is_offered_as_spelling_not_as_attendance() {
        let block =
            roster_prompt_block(&["Ada Lovelace".to_string(), "Grace Hopper".to_string()]).unwrap();
        assert!(block.contains("Ada Lovelace, Grace Hopper"));
        // The guard that keeps a recap from inventing who spoke.
        assert!(block.contains("not evidence that any of them spoke"));
        assert!(block.contains("Never attribute a statement to someone because their name appears"));
    }

    #[test]
    fn blank_names_are_dropped_rather_than_listed_as_gaps() {
        let block =
            roster_prompt_block(&["Ada".to_string(), "  ".to_string(), "Grace".to_string()])
                .unwrap();
        assert!(block.contains("Ada, Grace"), "{block}");
    }
}
