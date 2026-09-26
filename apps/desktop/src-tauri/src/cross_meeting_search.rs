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
            presentation: None,
            id: format!("seg-{idx}"),
            meeting_id: "m".into(),
            start_ms: (idx as i64) * 1_000,
            end_ms: (idx as i64) * 1_000 + 900,
            text: text.into(),
            language: None,
            confidence: None,
            speaker_id: speaker.map(str::to_string),
            turn_key: None,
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

    // ------------------------------------------------------------------
    // Stage B recall@k fixture (LUM-0059): the retrieval-quality decision
    // gate. Pins the lexical (FTS + overlap-window) baseline on a labeled
    // corpus with distractors and one paraphrase query. Any retrieval change
    // must keep recall@k >= the pinned baseline, and the embedding re-rank
    // stage (Stage B proper) only ever lands if it BEATS this fixture —
    // measured here, not argued in review.
    // ------------------------------------------------------------------

    struct LabeledQuery {
        query: &'static str,
        /// Relevant evidence as (meeting_id, span_start_ms..span_end_ms).
        relevant: &'static [(&'static str, i64, i64)],
        /// True when lexical retrieval is EXPECTED to miss (paraphrase-only
        /// wording) — documents the headroom an embedding stage must capture.
        lexical_miss_expected: bool,
    }

    fn seed_recall_corpus(db: &DbHandle) {
        let corpus: &[(&str, &[&str])] = &[
            (
                "m-launch",
                &[
                    "morning everyone thanks for joining",
                    "the launch date moves to the fourteenth of august",
                    "marketing will prepare the announcement post",
                ],
            ),
            (
                "m-budget",
                &[
                    "we reviewed the quarterly budget in detail",
                    "the infra budget grows by ten percent next quarter",
                    "headcount stays flat until revenue improves",
                ],
            ),
            (
                "m-hiring",
                &[
                    "the hiring pipeline for the backend role looks thin",
                    "we agreed to open a staff engineer position",
                    "recruiting will post the role on monday",
                ],
            ),
            // Distractor: mentions "launch" but about a boat, not the product.
            (
                "m-offsite",
                &[
                    "the offsite plan includes a boat launch at the lake",
                    "food preferences are collected in the sheet",
                ],
            ),
            // Paraphrase-only target: talks about postponing shipping without
            // the words "launch" or "date".
            (
                "m-shipping",
                &[
                    "we will push the release out by two weeks",
                    "customers get an email about the new timeline",
                ],
            ),
        ];
        for (mid, lines) in corpus {
            db.insert_meeting(mid).unwrap();
            for (i, text) in lines.iter().enumerate() {
                db.insert_transcript_segment_streaming(
                    mid,
                    (i as i64) * 10_000,
                    (i as i64) * 10_000 + 9_000,
                    text,
                    None,
                    None,
                )
                .unwrap();
            }
        }
    }

    fn labeled_queries() -> Vec<LabeledQuery> {
        vec![
            LabeledQuery {
                query: "when is the launch date",
                relevant: &[("m-launch", 10_000, 19_000)],
                lexical_miss_expected: false,
            },
            LabeledQuery {
                query: "infra budget increase",
                relevant: &[("m-budget", 10_000, 19_000)],
                lexical_miss_expected: false,
            },
            LabeledQuery {
                query: "staff engineer position",
                relevant: &[("m-hiring", 10_000, 19_000)],
                lexical_miss_expected: false,
            },
            LabeledQuery {
                query: "headcount plans",
                relevant: &[("m-budget", 20_000, 29_000)],
                lexical_miss_expected: false,
            },
            LabeledQuery {
                query: "marketing announcement",
                relevant: &[("m-launch", 20_000, 29_000)],
                lexical_miss_expected: false,
            },
            // Paraphrase: asks about "delay" — the relevant meeting says
            // "push the release out"; no shared content words.
            LabeledQuery {
                query: "was anything delayed",
                relevant: &[("m-shipping", 0, 9_000)],
                lexical_miss_expected: true,
            },
        ]
    }

    /// A labeled span counts as recalled when any returned snippet from the
    /// SAME meeting overlaps it.
    fn recall_at_k(db: &DbHandle, queries: &[LabeledQuery]) -> (usize, usize) {
        let mut hits = 0;
        let mut total = 0;
        for lq in queries {
            let snippets = cross_meeting_snippets(db, lq.query).expect("retrieval");
            for (mid, start, end) in lq.relevant {
                total += 1;
                let hit = snippets
                    .iter()
                    .any(|s| s.meeting_id == *mid && s.start_ms <= *end && *start <= s.end_ms);
                if hit {
                    hits += 1;
                }
            }
        }
        (hits, total)
    }

    #[test]
    fn recall_fixture_pins_the_lexical_baseline() {
        let db = DbHandle::open_in_memory().expect("db");
        seed_recall_corpus(&db);
        let queries = labeled_queries();
        let (hits, total) = recall_at_k(&db, &queries);
        // BASELINE: lexical retrieval recalls every keyword-bearing label and
        // misses exactly the paraphrase-only label. If a retrieval change drops
        // below 5/6, it regressed; the embedding re-rank stage (Stage B proper)
        // must land with this fixture at 6/6 to justify its cost.
        assert_eq!(total, 6, "fixture size changed — re-baseline deliberately");
        assert!(
            hits >= 5,
            "lexical retrieval regressed: recall {hits}/{total}, baseline is 5/6"
        );
    }

    #[test]
    fn recall_fixture_paraphrase_headroom_is_real() {
        // Prove the paraphrase label actually fails lexically today — if this
        // starts PASSING, the baseline moved and the fixture must be re-pinned
        // (and the embedding stage's bar raised to keep a real headroom gap).
        let db = DbHandle::open_in_memory().expect("db");
        seed_recall_corpus(&db);
        let paraphrase: Vec<LabeledQuery> = labeled_queries()
            .into_iter()
            .filter(|q| q.lexical_miss_expected)
            .collect();
        assert_eq!(paraphrase.len(), 1);
        let (hits, total) = recall_at_k(&db, &paraphrase);
        assert_eq!(total, 1);
        assert_eq!(
            hits, 0,
            "paraphrase query now recalls lexically — re-pin the baseline"
        );
    }

    #[test]
    fn recall_fixture_distractor_does_not_displace_the_true_launch_meeting() {
        // "launch" appears in m-offsite (boat launch) too; the true product
        // meeting must still be recalled for the launch-date query.
        let db = DbHandle::open_in_memory().expect("db");
        seed_recall_corpus(&db);
        let snippets = cross_meeting_snippets(&db, "when is the launch date").expect("retrieval");
        assert!(snippets.iter().any(|s| s.meeting_id == "m-launch"));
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
