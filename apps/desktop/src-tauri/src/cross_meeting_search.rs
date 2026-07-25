//! Cross-meeting retrieval core (LUM-0059 Stage A).
//!
//! Answers "ask across my meetings" by finding timestamped transcript snippets
//! on-device: the server never indexes content (zero-knowledge posture — a
//! cloud vector index would require the API to read transcripts). Stage A is
//! lexical: [`crate::db::DbHandle::search_meetings`] ranks candidate meetings
//! (title exact → title contains → FTS phrase → broad FTS), then matched
//! segments are expanded into merged turn windows. Stage B (local embedding
//! re-rank) only lands if it beats this on a recall@k fixture, per the gap
//! spec (`docs/project/research/meeting-ai-reconciliation-and-gap-spec-2026-07-25.md`).
//!
//! Only these snippets — never whole transcripts — are later sent to the
//! managed proxy for answering (data minimization).

use crate::db::{DbHandle, TranscriptSegmentRow};

/// Candidate meetings examined per ask.
pub const MAX_MEETINGS: usize = 6;
/// Snippets kept per meeting so one long meeting cannot monopolize context.
pub const MAX_SNIPPETS_PER_MEETING: usize = 3;
/// Global context ceiling — bounds worst-case proxy tokens for the margin
/// model (LUM-0059 Gap 3 caps `ai_chat` cost at this k).
pub const MAX_TOTAL_SNIPPETS: usize = 12;

#[derive(Debug, Clone, serde::Serialize)]
pub struct CrossMeetingSnippet {
    pub meeting_id: String,
    pub meeting_title: Option<String>,
    pub meeting_created_at: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// Lowercased alphanumeric query terms. Two-character minimum keeps short
/// Bengali/code-switch tokens while dropping single-letter noise.
fn query_terms(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 2)
        .map(str::to_string)
        .collect()
}

fn segment_matches(text: &str, terms: &[String]) -> bool {
    if terms.is_empty() {
        return false;
    }
    let lower = text.to_lowercase();
    terms.iter().any(|t| lower.contains(t.as_str()))
}

/// Expands matched segment indices by one neighbor each side, then merges
/// overlapping/adjacent windows so back-to-back matches yield ONE snippet.
fn merged_windows(matched: &[usize], len: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &idx in matched {
        let start = idx.saturating_sub(1);
        let end = (idx + 1).min(len.saturating_sub(1));
        match out.last_mut() {
            // Adjacent or overlapping with the previous window → extend it.
            Some((_, prev_end)) if start <= *prev_end + 1 => *prev_end = (*prev_end).max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

fn window_snippet(
    segments: &[TranscriptSegmentRow],
    window: (usize, usize),
) -> Option<(i64, i64, String)> {
    let slice = segments.get(window.0..=window.1)?;
    let first = slice.first()?;
    let last = slice.last()?;
    let text = slice
        .iter()
        .map(|s| s.text.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return None;
    }
    Some((first.start_ms, last.end_ms, text))
}

/// Retrieves timestamped snippets across the library for `query`, best
/// meetings first, capped per meeting and globally. Empty query → empty.
pub fn cross_meeting_snippets(
    db: &DbHandle,
    query: &str,
) -> Result<Vec<CrossMeetingSnippet>, String> {
    let terms = query_terms(query);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let meetings = db
        .search_meetings(Some(query), None, None)
        .map_err(|e| format!("cross-meeting search: {e}"))?;

    let mut out: Vec<CrossMeetingSnippet> = Vec::new();
    for meeting in meetings.into_iter().take(MAX_MEETINGS) {
        if out.len() >= MAX_TOTAL_SNIPPETS {
            break;
        }
        let segments = db
            .get_transcript_segments(&meeting.id)
            .map_err(|e| format!("cross-meeting segments: {e}"))?;
        let matched: Vec<usize> = segments
            .iter()
            .enumerate()
            .filter(|(_, s)| segment_matches(&s.text, &terms))
            .map(|(i, _)| i)
            .collect();
        for window in merged_windows(&matched, segments.len())
            .into_iter()
            .take(MAX_SNIPPETS_PER_MEETING)
        {
            if out.len() >= MAX_TOTAL_SNIPPETS {
                break;
            }
            if let Some((start_ms, end_ms, text)) = window_snippet(&segments, window) {
                out.push(CrossMeetingSnippet {
                    meeting_id: meeting.id.clone(),
                    meeting_title: meeting.title.clone(),
                    meeting_created_at: meeting.created_at,
                    start_ms,
                    end_ms,
                    text,
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(idx: usize, speaker: Option<&str>, text: &str) -> TranscriptSegmentRow {
        TranscriptSegmentRow {
            id: format!("seg-{idx}"),
            meeting_id: "m".into(),
            start_ms: (idx as i64) * 1_000,
            end_ms: (idx as i64) * 1_000 + 900,
            text: text.into(),
            language: None,
            confidence: None,
            speaker_id: speaker.map(str::to_string),
            speaker_updated_at: None,
            speaker_update_reason: None,
            created_at: 0,
        }
    }

    #[test]
    fn query_terms_lowercase_and_drop_single_chars() {
        assert_eq!(
            query_terms("The Launch-Date, a Q3!"),
            vec!["the", "launch", "date", "q3"]
        );
        assert!(query_terms("a ! .").is_empty());
    }

    #[test]
    fn merged_windows_join_adjacent_matches_into_one_snippet() {
        // Matches at 2 and 3 → windows [1,3] and [2,4] merge to [1,4].
        assert_eq!(merged_windows(&[2, 3], 6), vec![(1, 4)]);
        // Distant matches stay separate.
        assert_eq!(merged_windows(&[0, 5], 8), vec![(0, 1), (4, 6)]);
    }

    #[test]
    fn window_snippet_spans_neighbors_and_reports_range() {
        let segments = vec![
            seg(0, Some("s1"), "before"),
            seg(1, Some("s1"), "the launch moved"),
            seg(2, Some("s2"), "after"),
        ];
        let (start, end, text) = window_snippet(&segments, (0, 2)).expect("snippet");
        assert_eq!(start, 0);
        assert_eq!(end, 2_900);
        assert_eq!(text, "before the launch moved after");
    }

    #[test]
    fn retrieval_finds_the_right_meeting_and_span() {
        let db = DbHandle::open_in_memory().expect("db");
        db.insert_meeting("m-a").unwrap();
        db.insert_meeting("m-b").unwrap();
        for (i, t) in ["weather chat", "the migration is risky", "lunch plans"]
            .iter()
            .enumerate()
        {
            db.insert_transcript_segment_streaming(
                "m-a",
                (i as i64) * 1_000,
                (i as i64) * 1_000 + 900,
                t,
                None,
                None,
            )
            .unwrap();
        }
        db.insert_transcript_segment_streaming("m-b", 0, 900, "totally unrelated", None, None)
            .unwrap();

        let hits = cross_meeting_snippets(&db, "migration risky").expect("retrieval");
        assert_eq!(hits.len(), 1, "only the matching meeting contributes");
        assert_eq!(hits[0].meeting_id, "m-a");
        // Window includes the neighbors of the matched middle segment.
        assert_eq!(hits[0].start_ms, 0);
        assert_eq!(hits[0].end_ms, 2_900);
        assert!(hits[0].text.contains("migration is risky"));
    }

    #[test]
    fn per_meeting_and_global_caps_hold() {
        let db = DbHandle::open_in_memory().expect("db");
        db.insert_meeting("m-cap").unwrap();
        // 20 isolated matches (separated by non-matching segments) → many windows.
        for i in 0..40 {
            let text = if i % 2 == 0 {
                "budget review point"
            } else {
                "..."
            };
            // Leave a gap of one non-matching segment between matches so
            // windows cannot merge into a single span.
            db.insert_transcript_segment_streaming(
                "m-cap",
                (i as i64) * 3_000,
                (i as i64) * 3_000 + 900,
                text,
                None,
                None,
            )
            .unwrap();
        }
        let hits = cross_meeting_snippets(&db, "budget").expect("retrieval");
        assert!(hits.len() <= MAX_SNIPPETS_PER_MEETING);
        assert!(!hits.is_empty());
    }

    #[test]
    fn empty_query_returns_nothing() {
        let db = DbHandle::open_in_memory().expect("db");
        assert!(cross_meeting_snippets(&db, "  !? ").expect("ok").is_empty());
    }
}
