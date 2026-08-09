//! Export transcript and summary to various file formats (brief 0021).
//!
//! The React layer opens the native save dialog (via `@tauri-apps/plugin-dialog`)
//! and passes the chosen path here. Rust handles all text formatting and
//! file writing to keep business logic out of the UI layer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::db::{DbHandle, SummaryRow, TranscriptSegmentRow};

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// Write transcript to `output_path` in the requested format.
///
/// `format` is one of: `"txt"`, `"srt"`, `"md"`, `"json"`.
#[tauri::command]
pub fn export_transcript(
    meeting_id: String,
    format: String,
    output_path: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    let path = PathBuf::from(&output_path);
    let segments = db
        .get_transcript_segments(&meeting_id)
        .map_err(|e| e.to_string())?;

    let speaker_map = build_speaker_map(&db, &meeting_id)?;

    let content = match format.as_str() {
        "txt" => format_transcript_txt(&segments, &speaker_map),
        "srt" => format_transcript_srt(&segments, &speaker_map),
        "md" => format_transcript_md(&segments, &speaker_map, &db, &meeting_id),
        "json" => format_transcript_json(&segments, &speaker_map, &db, &meeting_id)?,
        other => return Err(format!("Unsupported transcript format: {other}")),
    };

    std::fs::write(&path, content.as_bytes())
        .map_err(|e| format!("Failed to write export file: {e}"))?;

    let log_id = Uuid::new_v4().to_string();
    db.insert_export_log(&log_id, &meeting_id, "transcript", &format, &output_path)
        .map_err(|e| e.to_string())?;

    Ok(())
}

/// Write AI summary to `output_path` in the requested format.
///
/// `format` is one of: `"txt"`, `"md"`.
#[tauri::command]
pub fn export_summary(
    meeting_id: String,
    format: String,
    output_path: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    let path = PathBuf::from(&output_path);

    let summary = db
        .get_summary(&meeting_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No summary found for this session.".to_string())?;

    let meeting_title = db
        .get_meeting(&meeting_id)
        .ok()
        .flatten()
        .and_then(|m| m.title)
        .unwrap_or_else(|| "Meeting".to_string());

    let content = match format.as_str() {
        "md" => format_summary_md(&summary, &meeting_title),
        "txt" => format_summary_txt(&summary, &meeting_title),
        other => return Err(format!("Unsupported summary format: {other}")),
    };

    std::fs::write(&path, content.as_bytes())
        .map_err(|e| format!("Failed to write export file: {e}"))?;

    let log_id = Uuid::new_v4().to_string();
    db.insert_export_log(&log_id, &meeting_id, "summary", &format, &output_path)
        .map_err(|e| e.to_string())?;

    Ok(())
}

// ---------------------------------------------------------------------------
// Transcript formatters
// ---------------------------------------------------------------------------

fn format_transcript_txt(
    segments: &[TranscriptSegmentRow],
    speaker_map: &HashMap<String, String>,
) -> String {
    let mut out = String::new();
    let mut open_speaker: Option<String> = None;
    let identities = resolve_turn_identities(segments);
    for (index, seg) in segments.iter().enumerate() {
        if seg.text.trim().is_empty() {
            continue;
        }
        let identity = identities.get(index).cloned().flatten();
        if let Some(speaker) = turn_heading(&identity, speaker_map, open_speaker.as_deref()) {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&speaker);
            out.push_str(":\n");
            open_speaker = Some(speaker);
        }
        out.push_str(seg.text.trim());
        out.push('\n');
    }
    out
}

/// One cue per non-empty final, each labelled with the same resolved identity
/// the `.txt` and `.md` block over it carries.
///
/// This used to read `seg.speaker_id` directly, skipping
/// [`resolve_turn_identities`], and the two answers are not the same answer:
/// measured on the three committed captures, 23 / 5 / 12 cues carried the
/// generic label where the pre-pass — and the screen — names a person. So a
/// reader opening the `.srt` of a meeting they had just watched found 40 cues
/// with the name taken off them, and the `.txt` of the same meeting had the name
/// on. Under the seam rule the screen now ships, **no** cue of any of the three
/// captures carries [`UNKNOWN_SPEAKER_LABEL`] (measured in this tree against
/// `.qa-fixtures/live-sequence`, twice). What still reaches the generic label on
/// a real meeting is a provisional cluster and a transcript that opens with a
/// hole.
fn format_transcript_srt(
    segments: &[TranscriptSegmentRow],
    speaker_map: &HashMap<String, String>,
) -> String {
    let mut out = String::new();
    let mut cue = 1u32;
    let identities = resolve_turn_identities(segments);
    for (index, seg) in segments.iter().enumerate() {
        if seg.text.trim().is_empty() {
            continue;
        }
        let start = ms_to_srt_timestamp(seg.start_ms);
        let end = ms_to_srt_timestamp(seg.end_ms);
        let identity = identities.get(index).cloned().flatten();
        let speaker = speaker_label(&identity, speaker_map);
        out.push_str(&cue.to_string());
        out.push('\n');
        out.push_str(&format!("{start} --> {end}\n"));
        out.push_str(&format!("{speaker}: {}\n\n", seg.text.trim()));
        cue += 1;
    }
    out
}

fn format_transcript_md(
    segments: &[TranscriptSegmentRow],
    speaker_map: &HashMap<String, String>,
    db: &DbHandle,
    meeting_id: &str,
) -> String {
    let title = db
        .get_meeting(meeting_id)
        .ok()
        .flatten()
        .and_then(|m| m.title)
        .unwrap_or_else(|| "Meeting Transcript".to_string());

    let mut out = format!("# {title}\n\n");
    let mut open_speaker: Option<String> = None;
    let identities = resolve_turn_identities(segments);

    for (index, seg) in segments.iter().enumerate() {
        if seg.text.trim().is_empty() {
            continue;
        }
        let start_s = seg.start_ms / 1000;
        let mm = start_s / 60;
        let ss = start_s % 60;

        let identity = identities.get(index).cloned().flatten();
        if let Some(speaker) = turn_heading(&identity, speaker_map, open_speaker.as_deref()) {
            out.push_str(&format!("\n**{speaker}** `[{mm:02}:{ss:02}]`\n\n"));
            open_speaker = Some(speaker);
        }
        out.push_str(seg.text.trim());
        out.push('\n');
    }
    out
}

fn format_transcript_json(
    segments: &[TranscriptSegmentRow],
    speaker_map: &HashMap<String, String>,
    db: &DbHandle,
    meeting_id: &str,
) -> Result<String, String> {
    #[derive(Serialize)]
    struct SegmentJson<'a> {
        speaker: String,
        start_ms: i64,
        end_ms: i64,
        text: &'a str,
        confidence: Option<f64>,
    }

    #[derive(Serialize)]
    struct TranscriptJson<'a> {
        meeting_id: &'a str,
        title: String,
        exported_at: String,
        segments: Vec<SegmentJson<'a>>,
    }

    let title = db
        .get_meeting(meeting_id)
        .ok()
        .flatten()
        .and_then(|m| m.title)
        .unwrap_or_else(|| "Meeting".to_string());

    let exported_at = {
        use std::time::{SystemTime, UNIX_EPOCH};
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // ISO 8601 seconds-precision UTC
        let h = (secs / 3600) % 24;
        let m = (secs / 60) % 60;
        let s = secs % 60;
        // Simple date derivation (days since epoch)
        let days = secs / 86400;
        let (year, month, day) = days_to_ymd(days);
        format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
    };

    // Same resolved identity as every other format — see `format_transcript_srt`
    // for the measurement of what reading the raw field cost here.
    let identities = resolve_turn_identities(segments);
    let seg_list: Vec<SegmentJson<'_>> = segments
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.text.trim().is_empty())
        .map(|(index, s)| SegmentJson {
            speaker: speaker_label(&identities.get(index).cloned().flatten(), speaker_map),
            start_ms: s.start_ms,
            end_ms: s.end_ms,
            text: s.text.trim(),
            confidence: s.confidence,
        })
        .collect();

    let doc = TranscriptJson {
        meeting_id,
        title,
        exported_at,
        segments: seg_list,
    };

    serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Summary formatters
// ---------------------------------------------------------------------------

fn format_summary_md(summary: &SummaryRow, title: &str) -> String {
    let mut out = format!("# {title}\n\n");
    for section in &summary.sections {
        let heading = section.title.trim();
        if !heading.is_empty() {
            out.push_str(&format!("## {heading}\n\n"));
        }
        out.push_str(section.content.trim());
        out.push_str("\n\n");
    }
    if !summary.action_items.is_empty() {
        out.push_str("## Action Items\n\n");
        for item in &summary.action_items {
            out.push_str(&format!("- {item}\n"));
        }
        out.push('\n');
    }
    out
}

fn format_summary_txt(summary: &SummaryRow, title: &str) -> String {
    let bar = "=".repeat(title.len().min(72));
    let mut out = format!("{title}\n{bar}\n\n");
    for section in &summary.sections {
        let heading = section.title.trim();
        if !heading.is_empty() {
            out.push_str(heading);
            out.push('\n');
            out.push_str(&"-".repeat(heading.len().min(40)));
            out.push('\n');
        }
        // Strip markdown from content for plain-text output.
        for line in section.content.lines() {
            let stripped = line
                .trim_start_matches('#')
                .trim_start_matches('*')
                .trim_start_matches('-')
                .trim_start_matches('>')
                .trim();
            out.push_str(stripped);
            out.push('\n');
        }
        out.push('\n');
    }
    if !summary.action_items.is_empty() {
        out.push_str("Action Items\n");
        out.push_str("------------\n");
        for item in &summary.action_items {
            out.push_str(&format!("- {item}\n"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Names for the people the reader actually saw, keyed by speaker id.
///
/// Same rule as `recap_safe_speaker_labels` (post_meeting.rs) and
/// `assistant_speaker_labels` (session_chat_ai.rs): an acoustic cluster id
/// never becomes a person's name. The export used to resolve each segment with
/// `get_speaker` and fall back to `sp.label`, which is the raw engine token —
/// `format!("A{}", …)` for local clusters, `S1`/`S2` for vendor forks — so a
/// file sent to a colleague named people `A3:` and `S7:` while the page it was
/// exported from said "Speaker 1" and "Speaker 2".
///
/// The ordinals come from position in the terminal-visible list, which
/// `get_speakers` already sorts by first-seen, so they match
/// `speakerCaptionName` over `stableSpeakerOrder` (speakerDisplay.ts) name for
/// name. Named people occupy positions there too — numbering only the
/// anonymous ones is the separate off-by-one this must not repeat.
///
/// Provisional clusters are absent by construction: they are hidden from the
/// speaker rail, the voice count, the recap and the Assistant, and the export
/// was the one surface still giving them a heading of their own.
fn build_speaker_map(db: &DbHandle, meeting_id: &str) -> Result<HashMap<String, String>, String> {
    let visible = db
        .get_terminal_visible_speakers(meeting_id)
        .map_err(|e| e.to_string())?;
    Ok(visible
        .into_iter()
        .enumerate()
        .map(|(position, sp)| {
            let display = sp
                .name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(|n| n.to_string())
                .unwrap_or_else(|| format!("Speaker {}", position + 1));
            (sp.id, display)
        })
        .collect())
}

/// What the screen calls a row it cannot name, character for character.
///
/// It used to be `"Speaker"` here and `"Unknown speaker"` on screen, and that
/// gap is measurable: on the three committed vendor captures the last frame
/// renders 17 / 13 / 10 rows of which 4 / 1 / 2 read "Unknown speaker", and
/// `.txt` / `.md` opened a block at exactly those spans under the heading
/// `Speaker:` — **7 rows named differently from the screen** (measured in this
/// tree against `.qa-fixtures/live-sequence`, twice; before the pre-pass landed
/// a hole continued the open block, so the same count was 0). A colleague
/// reading the file met a participant called "Speaker" sitting between
/// "Speaker 2" and "Speaker 4", which reads as a person rather than as an
/// absence.
///
/// One constant answers three questions here, and that is a borrowed decision
/// rather than a shortcut. `speakerDisplay.ts` separates them —
/// `SPEAKER_IDENTITY_GAP_LABELS` names `unattributed` (no id at all),
/// `unpromoted` (a cluster the promotion gate has not cleared) and `unnumbered`
/// (a cluster with no `Speaker N` slot) — and deliberately gives all three the
/// same words. This export reaches all three: a resolved-`None` identity is
/// `unattributed`, and [`build_speaker_map`] omits provisional clusters and
/// speakers with no segment, which are the other two. The recap surface keeps a
/// *different* vocabulary on purpose (`recap_safe_speaker_labels` in
/// `post_meeting.rs` writes "Unidentified speaker" with an ordinal for a durable
/// anonymous voice and without one for a provisional cluster), so do not unify
/// the two: a model-facing label and a label a colleague reads are not the same
/// artefact.
///
/// A literal is not enough to keep two languages together — the comment that
/// claimed these files already agreed was itself wrong — so
/// `the_generic_label_is_the_one_the_screen_shows` reads
/// `apps/desktop/src/lib/speakerDisplay.ts` at test time and fails if any entry
/// in that table stops matching this constant.
const UNKNOWN_SPEAKER_LABEL: &str = "Unknown speaker";

/// The one place any format turns an identity into the words above a row.
///
/// All four formats call this, directly or through {@link turn_heading}, so
/// they cannot disagree with each other about a name. Give it an identity that
/// has been through [`resolve_turn_identities`]: the raw field answers a
/// narrower question, and on the three committed captures the two answers differ
/// on **40 finals** — 23 / 5 / 12 whose raw field is null and whose resolved
/// identity is a person the reader was shown by name (measured in this tree,
/// twice).
fn speaker_label(speaker_id: &Option<String>, map: &HashMap<String, String>) -> String {
    speaker_id
        .as_ref()
        .and_then(|id| map.get(id))
        .cloned()
        .unwrap_or_else(|| UNKNOWN_SPEAKER_LABEL.to_string())
}

/// How many words a hole at a seam may hold and still belong to the turn already
/// open rather than to the one starting after it.
///
/// Mirror of `SEAM_FRAGMENT_MAX_WORDS` (transcriptTurns.ts) — read that
/// declaration for what the two is fitted to and how much confidence that is
/// worth. `the_seam_word_threshold_is_the_screens` fails if the two drift.
const SEAM_FRAGMENT_MAX_WORDS: usize = 2;

/// Words in a stretch of transcript text, counting only tokens that hold a
/// letter or a digit.
///
/// Mirror of `countSpokenWords` (transcriptTurns.ts): vendors emit bare
/// punctuation as its own final routinely, and a hole whose whole text is
/// punctuation must not be counted as speech somebody produced.
fn count_spoken_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|token| token.chars().any(char::is_alphanumeric))
        .count()
}

/// Give a hole in attribution to the neighbour the size of the hole supports.
/// Mirror of `resolveTurnIdentities` (transcriptTurns.ts); read that function's
/// comment for the reasoning and the measurements, which are the screen's and
/// are not restated here.
///
/// This has to exist here, and it has to be a pre-pass. `turn_heading` below is
/// asked one segment at a time with only the heading already open, and the
/// question "is this hole the tail of the turn on screen or the opening of the
/// next one?" cannot be answered from the left alone. The saved transcript is
/// the copy the reader keeps and re-reads, so it is the last place that should
/// be guessing.
///
/// **This mirror had gone stale, twice, and that is the reason for the two guard
/// tests below.** It shipped the arm the screen no longer uses — claim nobody at
/// a seam — while a comment in `transcript.ts` asserted the two files agreed;
/// measured against `.qa-fixtures/live-sequence`, `.txt` and `.md` opened
/// 4 / 1 / 2 blocks under a heading the screen never showed. A comment cannot
/// hold two languages together. The word threshold and the label are both read
/// off the TypeScript at test time now, so a change on screen fails here instead
/// of being discovered on a reader's saved file.
fn resolve_turn_identities(segments: &[TranscriptSegmentRow]) -> Vec<Option<String>> {
    let mut resolved: Vec<Option<String>> = vec![None; segments.len()];
    let mut before: Option<&str> = None;
    let mut index = 0;
    while index < segments.len() {
        if let Some(id) = segments[index].speaker_id.as_deref() {
            resolved[index] = Some(id.to_string());
            before = Some(id);
            index += 1;
            continue;
        }

        // One decision per unattributed *run*: the word count is a property of
        // the whole hole, and deciding member by member would let a run holding
        // one long sentence be split across two answers.
        let mut end = index;
        while end + 1 < segments.len() && segments[end + 1].speaker_id.is_none() {
            end += 1;
        }
        let after = segments[end + 1..]
            .iter()
            .find_map(|seg| seg.speaker_id.as_deref());
        let words: usize = segments[index..=end]
            .iter()
            .map(|seg| count_spoken_words(&seg.text))
            .sum();

        // Nothing named after it: the tail of the transcript, which continues the
        // turn it is in. The same person named on both sides: attribution lag
        // inside one turn. Nothing named before it: the opening of the
        // transcript, with no turn to continue and so no name. Otherwise a seam,
        // decided on the size of the hole.
        let identity = match (after, before) {
            (None, _) => before,
            (Some(ahead), Some(behind)) if ahead == behind => before,
            (Some(_), None) => None,
            (Some(ahead), Some(_)) => {
                if words <= SEAM_FRAGMENT_MAX_WORDS {
                    before
                } else {
                    Some(ahead)
                }
            }
        };
        for slot in &mut resolved[index..=end] {
            *slot = identity.map(str::to_string);
        }
        index = end + 1;
    }
    resolved
}

/// The heading this segment opens, or `None` when it belongs under the one
/// already open.
///
/// Mirrors `opensNewTurn` (transcriptTurns.ts), and must be given an identity
/// that has already been through {@link resolve_turn_identities} — the same
/// contract the TypeScript rule carries. The txt and md formatters open a block
/// whenever the label changes.
///
/// The distinction that matters is between **no id** and **an id the app hides**,
/// and folding them together is a different bug wearing this one's clothes. A
/// row carrying a provisional cluster is a voice the engine positively says is
/// *not* the one currently open, and provisional is the weak-cluster bucket —
/// exactly the short backchannel fragments. Appending those to the open block
/// puts B's "yeah" inside A's paragraph, unmarked. Both cases draw
/// [`UNKNOWN_SPEAKER_LABEL`], which is what the screen does with them too
/// (`speakerCaptionName` returns its own sentinel for a null id, and
/// `buildSpeakerNameMap` maps every provisional cluster onto it), so a block
/// opens either way and the name over it is the name the reader saw.
///
/// **The `None` arm is reversed from what stood here, and it is deliberately
/// almost unreachable now.** It used to be `open.is_none().then(...)`: a segment
/// nobody had attributed continued the open block, under the previous person's
/// name, on the reasoning that an unattributed final is attribution lagging
/// rather than a new person (LUM-0205). That reasoning is right for the hole this
/// engine mostly produces and it belongs one layer up, where both neighbours can
/// be read — so [`resolve_turn_identities`] gives every hole with a named
/// neighbour to one of them, and the identity reaching here is `None` only where
/// the transcript *opens* with a hole. A run of holes before anybody has been
/// named has no turn to continue: it takes the label, and consecutive holes share
/// one block because the heading only opens when the label changes.
///
/// Measured after that layer landed: on the three committed vendor captures the
/// last frame renders 13 / 12 / 8 rows with **no** row showing the sentinel, and
/// `.txt` opens 13 / 12 / 8 blocks with none headed [`UNKNOWN_SPEAKER_LABEL`] —
/// the same spans, the same names (measured in this tree against
/// `.qa-fixtures/live-sequence`, twice). What still reaches this arm on a real
/// meeting is a provisional cluster, which is a positive statement that the voice
/// is not the one already open.
///
/// The three arms this used to have — a named id, an id the map has no entry
/// for, and no id at all — were three ways of writing "open a block when the
/// label changes", with the label spelled out twice. They are one call to
/// [`speaker_label`] now, which is the only way this file can be kept from
/// disagreeing with itself: a heading and a `.srt` cue for the same segment are
/// the same string by construction rather than by two authors agreeing.
fn turn_heading(
    speaker_id: &Option<String>,
    map: &HashMap<String, String>,
    open: Option<&str>,
) -> Option<String> {
    let label = speaker_label(speaker_id, map);
    (open != Some(label.as_str())).then_some(label)
}

fn ms_to_srt_timestamp(ms: i64) -> String {
    let total_s = ms / 1000;
    let millis = ms % 1000;
    let h = total_s / 3600;
    let m = (total_s % 3600) / 60;
    let s = total_s % 60;
    format!("{h:02}:{m:02}:{s:02},{millis:03}")
}

/// Proleptic Gregorian calendar conversion from days-since-epoch.
fn days_to_ymd(mut days: u64) -> (u64, u64, u64) {
    days += 719468; // shift to civil epoch
    let era = days / 146097;
    let doe = days % 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(
        start_ms: i64,
        end_ms: i64,
        text: &str,
        speaker_id: Option<&str>,
    ) -> TranscriptSegmentRow {
        TranscriptSegmentRow {
            id: format!("{start_ms}"),
            meeting_id: "m1".to_string(),
            start_ms,
            end_ms,
            text: text.to_string(),
            language: None,
            confidence: None,
            speaker_id: speaker_id.map(|s| s.to_string()),
            turn_key: None,
            speaker_updated_at: None,
            speaker_update_reason: None,
            created_at: 0,
        }
    }

    fn speakers() -> HashMap<String, String> {
        HashMap::from([
            ("s1".to_string(), "Alice".to_string()),
            ("s2".to_string(), "Bob".to_string()),
        ])
    }

    #[test]
    fn srt_timestamps_use_comma_millis_and_do_not_wrap_hours() {
        assert_eq!(ms_to_srt_timestamp(0), "00:00:00,000");
        assert_eq!(ms_to_srt_timestamp(1500), "00:00:01,500");
        assert_eq!(ms_to_srt_timestamp(3_661_500), "01:01:01,500");
        // A >24h offset must NOT wrap (SRT allows hours beyond 24).
        assert_eq!(ms_to_srt_timestamp(90_061_000), "25:01:01,000");
    }

    #[test]
    fn srt_numbering_stays_contiguous_across_skipped_empty_segments() {
        let segs = [
            seg(0, 1000, "Hello", Some("s1")),
            seg(1000, 2000, "   ", Some("s1")), // whitespace-only → skipped
            seg(2000, 3000, "World", Some("s2")),
        ];
        let out = format_transcript_srt(&segs, &speakers());
        // Blocks are numbered 1 then 2 (the empty one leaves no gap), with `,` millis.
        assert_eq!(
            out,
            "1\n00:00:00,000 --> 00:00:01,000\nAlice: Hello\n\n\
             2\n00:00:02,000 --> 00:00:03,000\nBob: World\n\n"
        );
    }

    #[test]
    fn txt_groups_consecutive_same_speaker_and_skips_empty() {
        let segs = [
            seg(0, 1, "one", Some("s1")),
            seg(1, 2, "two", Some("s1")), // same speaker → no new header
            seg(2, 3, "", Some("s2")),    // empty → skipped
            seg(3, 4, "three", Some("s2")),
        ];
        let out = format_transcript_txt(&segs, &speakers());
        assert_eq!(out, "Alice:\none\ntwo\n\nBob:\nthree\n");
    }

    /// A meeting shaped like an ordinary one: a named person, an anonymous
    /// cluster the app numbers, a provisional cluster it hides everywhere, and
    /// the unattributed row that opens a turn while attribution catches up.
    fn db_with_mixed_speakers() -> (DbHandle, String) {
        let db = DbHandle::open_in_memory().unwrap();
        let mid = "m-export-speakers".to_string();
        db.insert_meeting(&mid).unwrap();
        // Written as a document so `created_at` is explicit: the ordinals below
        // are positions in the first-seen order, and `insert_speaker` stamps
        // `now_ms()`, which ties within a test and then breaks by uuid.
        let doc: crate::db::TranscriptJson = serde_json::from_value(serde_json::json!({
            "schema": 3,
            "speakers": [
                { "id": "spk-named", "label": "S1", "name": "Alice",
                  "match_source": "manual", "created_at": 10, "updated_at": 10 },
                { "id": "spk-anon", "label": "A3",
                  "match_source": "local_acoustic", "created_at": 20, "updated_at": 20 },
                { "id": "spk-prov", "label": "A5",
                  "match_source": "provisional", "created_at": 30, "updated_at": 30 },
            ],
            "segments": [
                { "id": "seg-a", "start_ms": 0, "end_ms": 1_000,
                  "text": "morning all", "speaker_id": "spk-named" },
                { "id": "seg-b", "start_ms": 1_000, "end_ms": 2_000, "text": "and then" },
                { "id": "seg-c", "start_ms": 2_000, "end_ms": 3_000,
                  "text": "morning", "speaker_id": "spk-anon" },
                { "id": "seg-d", "start_ms": 3_000, "end_ms": 4_000,
                  "text": "mm hm", "speaker_id": "spk-prov" },
                { "id": "seg-e", "start_ms": 4_000, "end_ms": 5_000,
                  "text": "shall we start", "speaker_id": "spk-anon" },
            ],
            "metadata": { "source": "live_only" }
        }))
        .unwrap();
        db.apply_transcript_document_with_rebuild(&mid, &doc)
            .unwrap();
        (db, mid)
    }

    #[test]
    fn an_unnamed_speaker_exports_as_speaker_n_not_as_its_engine_cluster_id() {
        let (db, mid) = db_with_mixed_speakers();
        let map = build_speaker_map(&db, &mid).unwrap();
        assert_eq!(map.get("spk-named").map(String::as_str), Some("Alice"));
        // Second position in the visible list, so the same number the page the
        // export button sits on renders — never the cluster id `A3`.
        assert_eq!(map.get("spk-anon").map(String::as_str), Some("Speaker 2"));
        assert!(
            !map.contains_key("spk-prov"),
            "a provisional cluster is not a person the reader was ever shown"
        );
    }

    /// The heading over each block, against what the screen showed for the same
    /// words — the whole of this test's purpose, and it has now been wrong twice
    /// in two different directions.
    ///
    /// **First inversion.** It asserted
    /// `"Alice:\nmorning all\nand then\n\nSpeaker 2:\nmorning\n…"` under the
    /// comment "The unattributed row ('and then') continues Alice's turn, because
    /// nobody has claimed it and attribution lagging is not a new person." That
    /// was green throughout a release in which the screen had stopped agreeing
    /// with it, because no `cargo test` runs in the gates of the unit that changed
    /// the screen.
    ///
    /// **Second inversion, and the reason the expectation below is Alice's block
    /// again.** The replacement gave `seg-b` its own `Speaker:` block, on the
    /// reasoning that a hole between two named people can be claimed by nobody.
    /// The screen's rule no longer says that, and the reason it no longer says it
    /// is a measurement: all seven rows that answer left unnamed on the three
    /// committed captures sat directly beside a row naming their own true speaker,
    /// so "nobody" is not the cautious answer there. That scoring table lives in
    /// `resolveTurnIdentities` (transcriptTurns.ts) and was measured by the unit
    /// that changed the screen — it is not restated as this file's measurement.
    /// What was measured here is the consequence: `and then` is two spoken words,
    /// at or under `SEAM_FRAGMENT_MAX_WORDS`, so the screen reads it as the tail of
    /// Alice's turn and so does this file.
    ///
    /// The `and then` line is therefore back where it started, and the sentence
    /// that used to justify it is still the wrong one: it is Alice's because the
    /// hole is two words long, not because nobody claimed it.
    ///
    /// The provisional row ("mm hm") keeps its own block, and for a reason none of
    /// this touched: the engine has positively said that is a different voice, and
    /// provisional is the weak-cluster bucket — exactly the short backchannel a
    /// colleague must not read inside somebody else's paragraph.
    #[test]
    fn txt_export_reproduces_the_blocks_the_reader_saw_on_screen() {
        let (db, mid) = db_with_mixed_speakers();
        let segments = db.get_transcript_segments(&mid).unwrap();
        let map = build_speaker_map(&db, &mid).unwrap();
        assert_eq!(
            format_transcript_txt(&segments, &map),
            "Alice:\nmorning all\nand then\n\nSpeaker 2:\nmorning\n\n\
             Unknown speaker:\nmm hm\n\nSpeaker 2:\nshall we start\n"
        );
    }

    /// The same shape in Markdown, inverted twice for the same two reasons as the
    /// txt case above.
    #[test]
    fn md_export_gives_a_provisional_row_its_own_heading() {
        let (db, mid) = db_with_mixed_speakers();
        let segments = db.get_transcript_segments(&mid).unwrap();
        let map = build_speaker_map(&db, &mid).unwrap();
        let out = format_transcript_md(&segments, &map, &db, &mid);
        let (heading, body) = out.split_once("\n\n").expect("title line");
        assert!(heading.starts_with("# "), "{heading}");
        assert_eq!(
            body,
            "\n**Alice** `[00:00]`\n\nmorning all\nand then\n\n\
             **Speaker 2** `[00:02]`\n\nmorning\n\n\
             **Unknown speaker** `[00:03]`\n\nmm hm\n\n\
             **Speaker 2** `[00:04]`\n\nshall we start\n"
        );
    }

    /// The arm the two tests above cannot see, because their fixture has no hole
    /// with the same speaker named on both sides of it.
    ///
    /// It is the arm that carries the most weight and the one a simplification
    /// reaches for first: give every hole its own block and one speaker's turn
    /// shatters into timestamped fragments, which is what the screen measured when
    /// it tried — 13 / 12 / 8 rendered rows became 34 / 19 / 19 on the three
    /// committed captures (`resolveTurnIdentities`, transcriptTurns.ts, records
    /// that; measured there, not here).
    #[test]
    fn a_hole_inside_one_speakers_talk_stays_in_their_block() {
        let map = speakers();
        let segs = [
            seg(0, 1, "long stretch by alice", Some("s1")),
            seg(1, 2, "um", None),
            seg(2, 3, "and another thing", Some("s1")),
        ];
        assert_eq!(
            format_transcript_txt(&segs, &map),
            "Alice:\nlong stretch by alice\num\nand another thing\n"
        );
    }

    /// The tail of a recording, where there is no evidence either way yet.
    ///
    /// It continues the turn it is in rather than opening a nameless block, which
    /// is the same answer the live caption tail gives, so the file a reader saves
    /// mid-meeting and the screen they saved it from say the same thing.
    #[test]
    fn a_hole_with_nothing_named_after_it_continues_the_open_block() {
        let map = speakers();
        let segs = [
            seg(0, 1, "long stretch by alice", Some("s1")),
            seg(1, 2, "and then", None),
        ];
        assert_eq!(
            format_transcript_txt(&segs, &map),
            "Alice:\nlong stretch by alice\nand then\n"
        );
    }

    /// A run of holes is one decision, and which way it goes is the run's word
    /// count.
    ///
    /// Both directions in one test so neither can be read as the whole rule.
    /// Speechmatics finalizes word by word, so an unresolved stretch arrives as
    /// several finals: the count has to be summed over the run, and a run may not
    /// be split across two answers.
    ///
    /// Inverted from `"Alice:\nalice speaking\n\nUnknown speaker:\nyeah\nthe
    /// main\n\nBob:\nbob speaking\n"`, which was chosen while a hole between two
    /// named people belonged to nobody. `yeah the main` is three spoken words,
    /// over `SEAM_FRAGMENT_MAX_WORDS`, so the screen reads it as Bob's opening
    /// words — and it is Bob's own text on the capture this fixture is taken from
    /// (speechmatics 15.00-16.00 s, truth B, the row after it Speaker 2, which is
    /// B).
    #[test]
    fn a_run_of_holes_at_a_seam_goes_whole_to_one_side() {
        let map = speakers();
        let over = [
            seg(0, 1, "alice speaking", Some("s1")),
            seg(1, 2, "yeah", None),
            seg(2, 3, "the main", None),
            seg(3, 4, "bob speaking", Some("s2")),
        ];
        assert_eq!(
            format_transcript_txt(&over, &map),
            "Alice:\nalice speaking\n\nBob:\nyeah\nthe main\nbob speaking\n"
        );

        // Two spoken words, and the bare-punctuation token is not one of them —
        // so this run is the tail of Alice's turn, not Bob's opening.
        let under = [
            seg(0, 1, "alice speaking", Some("s1")),
            seg(1, 2, ".", None),
            seg(2, 3, "Right then", None),
            seg(3, 4, "bob speaking", Some("s2")),
        ];
        assert_eq!(
            format_transcript_txt(&under, &map),
            "Alice:\nalice speaking\n.\nRight then\n\nBob:\nbob speaking\n"
        );
    }

    /// The one place a `.txt` heading can still read the sentinel on a meeting
    /// with no provisional cluster: a transcript that opens with a hole.
    ///
    /// There is no turn to continue, so no neighbour rule applies, and consecutive
    /// holes share the one block because a heading opens only when the label
    /// changes.
    #[test]
    fn holes_before_anybody_is_named_share_one_unnamed_block() {
        let map = speakers();
        let segs = [
            seg(0, 1, "opening words nobody", None),
            seg(1, 2, "has been attributed yet", None),
            seg(2, 3, "alice speaking", Some("s1")),
        ];
        assert_eq!(
            format_transcript_txt(&segs, &map),
            "Unknown speaker:\nopening words nobody\nhas been attributed yet\n\n\
             Alice:\nalice speaking\n"
        );
    }

    /// The `.json` half of {@link every_format_names_a_hole_the_same_way}, which
    /// needs a database because the formatter reads the meeting title.
    ///
    /// `um` is bridged by Alice on both sides, and `yeah` is a one-word hole at the
    /// seam into the anonymous speaker, so both are hers — which is the point: the
    /// `.json` of a meeting must not take a name off words the `.txt` of the same
    /// meeting names.
    #[test]
    fn json_export_reads_the_resolved_identity_too() {
        let db = DbHandle::open_in_memory().unwrap();
        let mid = "m-export-json".to_string();
        db.insert_meeting(&mid).unwrap();
        let doc: crate::db::TranscriptJson = serde_json::from_value(serde_json::json!({
            "schema": 3,
            "speakers": [
                { "id": "spk-named", "label": "S1", "name": "Alice",
                  "match_source": "manual", "created_at": 10, "updated_at": 10 },
                { "id": "spk-anon", "label": "A3",
                  "match_source": "local_acoustic", "created_at": 20, "updated_at": 20 },
            ],
            "segments": [
                { "id": "j-a", "start_ms": 0, "end_ms": 1_000,
                  "text": "alice speaking", "speaker_id": "spk-named" },
                { "id": "j-b", "start_ms": 1_000, "end_ms": 2_000, "text": "um" },
                { "id": "j-c", "start_ms": 2_000, "end_ms": 3_000,
                  "text": "and another thing", "speaker_id": "spk-named" },
                { "id": "j-d", "start_ms": 3_000, "end_ms": 4_000, "text": "yeah" },
                { "id": "j-e", "start_ms": 4_000, "end_ms": 5_000,
                  "text": "different voice", "speaker_id": "spk-anon" },
            ],
            "metadata": { "source": "live_only" }
        }))
        .unwrap();
        db.apply_transcript_document_with_rebuild(&mid, &doc)
            .unwrap();

        let segments = db.get_transcript_segments(&mid).unwrap();
        let map = build_speaker_map(&db, &mid).unwrap();
        let json = format_transcript_json(&segments, &map, &db, &mid).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let named: Vec<&str> = parsed["segments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["speaker"].as_str().unwrap())
            .collect();
        assert_eq!(named, vec!["Alice", "Alice", "Alice", "Alice", "Speaker 2"]);
    }

    /// Inverted. It asserted `"Speaker"` for both fallbacks, chosen when this
    /// label only ever appeared inside a `.srt` cue line (`Speaker: …`), where a
    /// bare noun reads as a placeholder rather than as a name.
    ///
    /// It is wrong now for two reasons, one of which was already true when it was
    /// written. The label became a *heading* in `.txt` and `.md` when the `None`
    /// arm of `turn_heading` reversed, and `Speaker:` on its own line between
    /// `Speaker 2:` and `Speaker 4:` reads as a fourth participant — measured on
    /// the committed captures, that happened on 7 rows. And the screen has never
    /// said "Speaker" for either case: `speakerCaptionName` returns
    /// `UNKNOWN_SPEAKER_LABEL` for a null id and for an id it cannot place, so the
    /// file and the page it was exported from disagreed about the name on every one
    /// of those rows.
    #[test]
    fn unknown_or_missing_speaker_falls_back_to_the_screens_label() {
        assert_eq!(speaker_label(&None, &speakers()), "Unknown speaker");
        assert_eq!(
            speaker_label(&Some("ghost".to_string()), &speakers()),
            "Unknown speaker"
        );
        assert_eq!(speaker_label(&Some("s1".to_string()), &speakers()), "Alice");
    }

    /// The export's generic label against the screen's, read off the screen's own
    /// source rather than copied into an expectation here.
    ///
    /// A comment is what this repository tried first, and it failed in both
    /// directions: `transcript.ts` shipped a sentence asserting that this file
    /// read the raw speaker field when it demonstrably read the resolved
    /// identity, while this file shipped a different label from the screen for
    /// seven rows of every measured capture and no test could see it. Reading the
    /// declaration makes the drift a red test in the suite that is cheapest to
    /// run, on the side that is a mirror.
    ///
    /// **What it pins is the collapse, not one string.** `speakerDisplay.ts`
    /// names three reasons a row shows no person — `unattributed` (no id at all),
    /// `unpromoted` (a cluster the promotion gate has not cleared) and
    /// `unnumbered` (a cluster with no `Speaker N` slot) — and gives all three the
    /// same words today. This export reaches all three: a resolved-`None`
    /// identity is `unattributed`, and `build_speaker_map` omits provisional
    /// clusters and speakers with no segment, which are the other two. It answers
    /// them with one constant, which is only correct while that table holds one
    /// string. So the assertion is over every entry: the moment the owner gives
    /// one gap different words on screen, this goes red and the next owner decides
    /// what the saved file should say — instead of the file quietly keeping the
    /// old answer for two of the three.
    ///
    /// If `speakerDisplay.ts` moves or the table is renamed, this fails rather
    /// than silently stopping guarding. That is the intended failure: re-point it,
    /// do not delete it.
    #[test]
    fn the_generic_label_is_the_one_the_screen_shows() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/lib/speakerDisplay.ts")
            .canonicalize()
            .expect("speakerDisplay.ts is the screen's label vocabulary");
        let text = std::fs::read_to_string(&source).expect("read speakerDisplay.ts");
        let table = text
            .split_once("SPEAKER_IDENTITY_GAP_LABELS")
            .and_then(|(_, rest)| rest.split_once("Object.freeze({"))
            .and_then(|(_, rest)| rest.split_once("})"))
            .map(|(body, _)| body)
            .expect("the screen's identity-gap label table");
        for gap in ["unattributed", "unpromoted", "unnumbered"] {
            assert!(
                table.contains(&format!("{gap}: '{UNKNOWN_SPEAKER_LABEL}',")),
                "the screen's {gap} label is no longer {UNKNOWN_SPEAKER_LABEL:?}, \
                 so this export cannot answer all three gaps with one constant \
                 — {}\n{table}",
                source.display()
            );
        }
    }

    /// Every format answers "who spoke here?" with the same name.
    ///
    /// `.srt` and `.json` read `seg.speaker_id` and skipped
    /// `resolve_turn_identities` entirely, so a hole was a person in `.txt` and
    /// nobody in `.srt`. Measured on the committed captures before that changed:
    /// 23 / 5 / 12 cues carried the generic label, 40 in all, and every one of
    /// them sits where the `.txt` of the same meeting — and the screen — names a
    /// person.
    ///
    /// The `.json` case is {@link json_export_reads_the_resolved_identity_too},
    /// which needs a database.
    #[test]
    fn every_format_names_a_hole_the_same_way() {
        let map = speakers();
        let segs = [
            seg(0, 1_000, "alice speaking", Some("s1")),
            // Bridged by Alice on both sides: hers, in every format.
            seg(1_000, 2_000, "um", None),
            seg(2_000, 3_000, "and another thing", Some("s1")),
            // One word at the seam into Bob: the tail of Alice's turn, in every
            // format.
            seg(3_000, 4_000, "yeah", None),
            seg(4_000, 5_000, "bob speaking", Some("s2")),
        ];

        assert_eq!(
            format_transcript_txt(&segs, &map),
            "Alice:\nalice speaking\num\nand another thing\nyeah\n\nBob:\nbob speaking\n"
        );

        let srt = format_transcript_srt(&segs, &map);
        let cues: Vec<&str> = srt.lines().filter(|line| line.contains(": ")).collect();
        assert_eq!(
            cues,
            vec![
                "Alice: alice speaking",
                "Alice: um",
                "Alice: and another thing",
                "Alice: yeah",
                "Bob: bob speaking",
            ]
        );
    }

    /// The word threshold the seam rule turns on, read off the screen's own source.
    ///
    /// Same reason as {@link the_generic_label_is_the_one_the_screen_shows}, and it
    /// is the guard this file most needed: while this unit was working, the screen's
    /// rule changed from "a seam hole belongs to nobody" to "a seam hole belongs to
    /// the side its word count supports", and nothing in the repository would have
    /// told the next reader that the saved transcript was still answering the old
    /// way. Measured before the mirror was updated: the export opened 4 / 1 / 2
    /// blocks under a heading the screen no longer shows at all.
    ///
    /// This cannot catch a change to the *shape* of the rule — only to its number.
    /// A reader changing `resolveTurnIdentities` still has to come here. That is
    /// what the mirror note on {@link resolve_turn_identities} is for.
    #[test]
    fn the_seam_word_threshold_is_the_screens() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/lib/transcriptTurns.ts")
            .canonicalize()
            .expect("transcriptTurns.ts holds the screen's seam rule");
        let text = std::fs::read_to_string(&source).expect("read transcriptTurns.ts");
        assert!(
            text.contains(&format!(
                "export const SEAM_FRAGMENT_MAX_WORDS = {SEAM_FRAGMENT_MAX_WORDS};"
            )),
            "the screen's seam word threshold is no longer {SEAM_FRAGMENT_MAX_WORDS}, \
             so the saved transcript splits turns where the screen does not — {}",
            source.display()
        );
    }

    #[test]
    fn days_to_ymd_matches_known_epochs() {
        assert_eq!(days_to_ymd(0), (1970, 1, 1));
        assert_eq!(days_to_ymd(31), (1970, 2, 1));
        assert_eq!(days_to_ymd(365), (1971, 1, 1)); // 1970 is not a leap year
        assert_eq!(days_to_ymd(59 + 365), (1971, 3, 1));
    }
}

// ---------------------------------------------------------------------------
// Clip export (LUM-0120 / clips C1 — see
// docs/project/research/meeting-clips-requirements-2026-07-25.md)
// ---------------------------------------------------------------------------

/// Breathing room added on each side of the cited range so a clip doesn't cut
/// a word mid-syllable.
const CLIP_PAD_MS: i64 = 2_000;
/// Hard ceiling on one clip — a "moment", not a re-export of the meeting.
const MAX_CLIP_MS: i64 = 10 * 60 * 1_000;

/// Padded, validated clip bounds from a cited range. Pure.
///
/// Pads ±2 s, clamps the start at 0, and rejects inverted or absurd ranges.
/// The END is not clamped here — `extract_wav_range_ms` clamps to the actual
/// audio length, which this layer does not know.
fn clip_bounds(start_ms: i64, end_ms: i64) -> Result<(u32, u32), String> {
    if start_ms < 0 || end_ms < 0 {
        return Err("Clip range cannot be negative.".into());
    }
    if end_ms <= start_ms {
        return Err("Clip end must be after its start.".into());
    }
    if end_ms - start_ms > MAX_CLIP_MS {
        return Err("Clips are limited to 10 minutes. Export the full audio instead.".into());
    }
    let padded_start = (start_ms - CLIP_PAD_MS).max(0);
    let padded_end = end_ms + CLIP_PAD_MS;
    Ok((padded_start as u32, padded_end as u32))
}

/// Export the cited moment of a meeting's recording as a WAV clip.
///
/// Decrypting the recording is a deliberate, user-initiated act (identical in
/// kind to the existing audio-export path): the frontend collects
/// `output_path` via the save dialog, this writes the plaintext clip there and
/// records an `export_log` row (`kind = 'clip'`) for auditability.
#[tauri::command]
pub fn export_clip(
    meeting_id: String,
    start_ms: i64,
    end_ms: i64,
    output_path: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    let (clip_start, clip_end) = clip_bounds(start_ms, end_ms)?;

    let info = db
        .get_meeting_recording_playback_info(&meeting_id)
        .map_err(|e| e.to_string())?;
    let encrypted = info
        .encrypted_path
        .filter(|p| !p.trim().is_empty())
        .ok_or_else(|| "No recording is available for this meeting.".to_string())?;

    let wav_path = crate::crypto::decrypt_to_temp(std::path::Path::new(&encrypted), &meeting_id)
        .map_err(|e| format!("Could not open the recording: {e}"))?;
    let bytes =
        std::fs::read(&wav_path).map_err(|e| format!("Could not read the recording: {e}"))?;

    let clip = crate::audio::wav_slice::extract_wav_range_ms(&bytes, clip_start, clip_end)
        .ok_or_else(|| "The cited range is outside the recorded audio.".to_string())?;

    std::fs::write(&output_path, &clip).map_err(|e| format!("Failed to write the clip: {e}"))?;

    let log_id = Uuid::new_v4().to_string();
    db.insert_export_log(&log_id, &meeting_id, "clip", "wav", &output_path)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Export the full decrypted recording of a meeting as a WAV file.
///
/// Same deliberate decrypt-and-write contract as `export_clip`: the frontend
/// collects `output_path` via the save dialog, this writes the plaintext WAV
/// there and records an `export_log` row (`kind = 'audio'`) for auditability.
#[tauri::command]
pub fn export_audio(
    meeting_id: String,
    output_path: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    let info = db
        .get_meeting_recording_playback_info(&meeting_id)
        .map_err(|e| e.to_string())?;
    let encrypted = info
        .encrypted_path
        .filter(|p| !p.trim().is_empty())
        .ok_or_else(|| "No recording is available for this meeting.".to_string())?;

    let wav_path = crate::crypto::decrypt_to_temp(std::path::Path::new(&encrypted), &meeting_id)
        .map_err(|e| format!("Could not open the recording: {e}"))?;
    std::fs::copy(&wav_path, &output_path)
        .map_err(|e| format!("Failed to write the audio file: {e}"))?;

    let log_id = Uuid::new_v4().to_string();
    db.insert_export_log(&log_id, &meeting_id, "audio", "wav", &output_path)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod clip_tests {
    use super::clip_bounds;

    #[test]
    fn pads_both_sides_and_clamps_start_at_zero() {
        assert_eq!(clip_bounds(1_000, 5_000).unwrap(), (0, 7_000));
        assert_eq!(clip_bounds(10_000, 12_000).unwrap(), (8_000, 14_000));
    }

    #[test]
    fn rejects_inverted_negative_and_marathon_ranges() {
        assert!(clip_bounds(5_000, 5_000).is_err());
        assert!(clip_bounds(5_000, 1_000).is_err());
        assert!(clip_bounds(-1, 1_000).is_err());
        assert!(clip_bounds(0, 10 * 60 * 1_000 + 1).is_err());
    }

    #[test]
    fn exactly_ten_minutes_is_allowed() {
        assert!(clip_bounds(0, 10 * 60 * 1_000).is_ok());
    }
}
