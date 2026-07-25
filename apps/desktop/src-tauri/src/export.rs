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

    let speaker_map = build_speaker_map(&db, &segments);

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
    let mut last_speaker = String::new();
    for seg in segments {
        if seg.text.trim().is_empty() {
            continue;
        }
        let speaker = speaker_label(&seg.speaker_id, speaker_map);
        if speaker != last_speaker {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&speaker);
            out.push_str(":\n");
            last_speaker = speaker;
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
    let mut last_speaker = String::new();

    for seg in segments {
        if seg.text.trim().is_empty() {
            continue;
        }
        let speaker = speaker_label(&seg.speaker_id, speaker_map);
        let start_s = seg.start_ms / 1000;
        let mm = start_s / 60;
        let ss = start_s % 60;

        if speaker != last_speaker {
            out.push_str(&format!("\n**{speaker}** `[{mm:02}:{ss:02}]`\n\n"));
            last_speaker = speaker;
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

fn build_speaker_map(db: &DbHandle, segments: &[TranscriptSegmentRow]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for seg in segments {
        if let Some(ref sid) = seg.speaker_id {
            map.entry(sid.clone()).or_insert_with(|| {
                db.get_speaker(sid)
                    .ok()
                    .flatten()
                    .map(|sp| {
                        sp.name
                            .as_ref()
                            .map(|n| n.trim())
                            .filter(|n| !n.is_empty())
                            .map(|n| n.to_string())
                            .unwrap_or(sp.label)
                    })
                    .unwrap_or_else(|| "Speaker".to_string())
            });
        }
    }
    map
}

fn speaker_label(speaker_id: &Option<String>, map: &HashMap<String, String>) -> String {
    speaker_id
        .as_ref()
        .and_then(|id| map.get(id))
        .cloned()
        .unwrap_or_else(|| "Speaker".to_string())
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
