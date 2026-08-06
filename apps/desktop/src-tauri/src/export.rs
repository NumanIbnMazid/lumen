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
    for seg in segments {
        if seg.text.trim().is_empty() {
            continue;
        }
        if let Some(speaker) = turn_heading(&seg.speaker_id, speaker_map, open_speaker.as_deref()) {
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

fn format_transcript_srt(
    segments: &[TranscriptSegmentRow],
    speaker_map: &HashMap<String, String>,
) -> String {
    let mut out = String::new();
    let mut index = 1u32;
    for seg in segments {
        if seg.text.trim().is_empty() {
            continue;
        }
        let start = ms_to_srt_timestamp(seg.start_ms);
        let end = ms_to_srt_timestamp(seg.end_ms);
        let speaker = speaker_label(&seg.speaker_id, speaker_map);
        out.push_str(&index.to_string());
        out.push('\n');
        out.push_str(&format!("{start} --> {end}\n"));
        out.push_str(&format!("{speaker}: {}\n\n", seg.text.trim()));
        index += 1;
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

    for seg in segments {
        if seg.text.trim().is_empty() {
            continue;
        }
        let start_s = seg.start_ms / 1000;
        let mm = start_s / 60;
        let ss = start_s % 60;

        if let Some(speaker) = turn_heading(&seg.speaker_id, speaker_map, open_speaker.as_deref()) {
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

    let seg_list: Vec<SegmentJson<'_>> = segments
        .iter()
        .filter(|s| !s.text.trim().is_empty())
        .map(|s| SegmentJson {
            speaker: speaker_label(&s.speaker_id, speaker_map),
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

fn speaker_label(speaker_id: &Option<String>, map: &HashMap<String, String>) -> String {
    speaker_id
        .as_ref()
        .and_then(|id| map.get(id))
        .cloned()
        .unwrap_or_else(|| "Speaker".to_string())
}

/// The heading this segment opens, or `None` when it belongs under the one
/// already open.
///
/// Mirrors `opensNewTurn` (transcriptTurns.ts): a segment nobody has attributed
/// yet is attribution lagging, not a new person — on this engine that is the
/// first second or two of every turn (LUM-0205). The txt and md formatters open
/// a block whenever the label changes, so without this an ordinary meeting
/// exported a nameless `Speaker:` block into the middle of somebody's turn.
///
/// The distinction that matters is between **no id** and **an id the app hides**,
/// and folding them together is a different bug wearing this one's clothes. A
/// row carrying a provisional cluster is a voice the engine positively says is
/// *not* the one currently open, and provisional is the weak-cluster bucket —
/// exactly the short backchannel fragments. Appending those to the open block
/// puts B's "yeah" inside A's paragraph, unmarked, which is precisely what
/// `coalesceTrailingProvisionalTurn` was changed to stop doing on screen
/// (`runIsUnclaimed`, transcriptTailView.ts). It would also split this file
/// against itself: `speaker_label` is unchanged, so .srt and .json emit a
/// separate cue for that row while .txt and .md would attribute the words to
/// the person before it — four formats, two answers to who spoke.
///
/// So: `None` continues the open turn, and an unhidden id opens its own block
/// under the generic heading, matching both `speaker_label` and the "Unknown
/// speaker" row the reader saw.
fn turn_heading(
    speaker_id: &Option<String>,
    map: &HashMap<String, String>,
    open: Option<&str>,
) -> Option<String> {
    match speaker_id.as_deref() {
        Some(id) => match map.get(id) {
            Some(name) if open != Some(name.as_str()) => Some(name.clone()),
            Some(_) => None,
            None => (open != Some("Speaker")).then(|| "Speaker".to_string()),
        },
        // Nothing is open yet, so the words need some heading; the generic
        // fallback is the honest one.
        None => open.is_none().then(|| "Speaker".to_string()),
    }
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

    #[test]
    fn txt_export_reproduces_the_blocks_the_reader_saw_on_screen() {
        let (db, mid) = db_with_mixed_speakers();
        let segments = db.get_transcript_segments(&mid).unwrap();
        let map = build_speaker_map(&db, &mid).unwrap();
        // The unattributed row ("and then") continues Alice's turn, because
        // nobody has claimed it and attribution lagging is not a new person.
        // The provisional row ("mm hm") does NOT continue Speaker 2's: the
        // engine has positively said that is a different voice, and provisional
        // is the weak-cluster bucket, so it is exactly the short backchannel a
        // colleague must not read as part of somebody else's paragraph. It gets
        // its own generic block, which is what the reader saw as an "Unknown
        // speaker" row and what .srt and .json already emit for it.
        assert_eq!(
            format_transcript_txt(&segments, &map),
            "Alice:\nmorning all\nand then\n\nSpeaker 2:\nmorning\n\n\
             Speaker:\nmm hm\n\nSpeaker 2:\nshall we start\n"
        );
    }

    #[test]
    fn md_export_gives_no_heading_to_an_unattributed_row_and_its_own_to_a_provisional_one() {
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
             **Speaker** `[00:03]`\n\nmm hm\n\n\
             **Speaker 2** `[00:04]`\n\nshall we start\n"
        );
    }

    #[test]
    fn unknown_or_missing_speaker_falls_back_to_generic_label() {
        assert_eq!(speaker_label(&None, &speakers()), "Speaker");
        assert_eq!(
            speaker_label(&Some("ghost".to_string()), &speakers()),
            "Speaker"
        );
        assert_eq!(speaker_label(&Some("s1".to_string()), &speakers()), "Alice");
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
