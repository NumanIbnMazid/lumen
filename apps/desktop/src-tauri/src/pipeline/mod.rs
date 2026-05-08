use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};

use serde::{Deserialize, Deserializer, Serialize};
use tauri::{AppHandle, Emitter};

use crate::{
    crypto,
    db::{DbHandle, SummarySectionDraft},
    ipc::settings::{get_settings, Settings},
};

/// Native OS toast so users see completion when Lumen is in the background.
fn notify_summary_ready(
    app: &AppHandle,
    db: &DbHandle,
    meeting_id: &str,
    recap_title_display: &str,
) {
    use tauri_plugin_notification::NotificationExt;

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

// ---------------------------------------------------------------------------
// Sidecar response shapes
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct SpeakerSegment {
    speaker_label: String,
    start_s: f64,
    end_s: f64,
}

#[derive(Debug, Deserialize)]
struct DiarizeResponse {
    segments: Vec<SpeakerSegment>,
    #[serde(default)]
    speaker_embeddings: HashMap<String, Vec<f32>>,
}

#[derive(Debug, Serialize)]
struct DiarizeRequest<'a> {
    audio_path: &'a str,
    hf_token: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_speakers: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
struct TranscriptLine<'a> {
    speaker_label: &'a str,
    text: &'a str,
    start_s: f64,
    end_s: f64,
}

#[derive(Debug, Serialize)]
struct SummarizeRequest<'a> {
    transcript: Vec<TranscriptLine<'a>>,
    template: &'a str,
    provider: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_key: Option<&'a str>,
    ollama_model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    ollama_host: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    openrouter_model: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_language: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail_level: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extra_instructions: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    template_extra_guidance: Option<&'a str>,
}

const CUSTOM_TEMPLATE_PREFIX: &str = "custom:";
const DEFAULT_OVERRIDE_PREFIX: &str = "default-edit:";

#[derive(Debug, Clone)]
struct ResolvedSummaryTemplate {
    sidecar_template: String,
    template_extra_guidance: Option<String>,
    template_recorded: String,
}

fn resolve_summary_template(selection: &str, settings: &Settings) -> ResolvedSummaryTemplate {
    fn map_sidecar_template_id(sel: &str) -> &str {
        match sel {
            // Existing sidecar-native ids
            "meeting" | "interview" | "lecture" | "standup" | "brainstorm" | "1on1"
            | "client" | "product" | "sales" | "engineering" | "weekly_sync" => sel,
            // Desktop default catalog ids -> closest sidecar-native equivalent
            "technical_product_meeting" => "engineering",
            "client_meeting" => "client",
            "product_meeting" => "product",
            "sales_discovery" => "sales",
            "product_demo" => "sales",
            "daily_standup" => "standup",
            "coaching" => "1on1",
            // Unknown ids should never 422 the sidecar
            _ => "meeting",
        }
    }

    fn build_guidance_from_template(ct: &crate::ipc::settings::SummaryCustomTemplate) -> Option<String> {
        let mut instructions = ct.instructions.trim().to_string();
        if instructions.is_empty() {
            let mut built = String::new();
            if !ct.session_context.trim().is_empty() {
                built.push_str("Session context:\n");
                built.push_str(ct.session_context.trim());
                built.push_str("\n\n");
            }
            if !ct.sections.is_empty() {
                built.push_str("Sections to include (in order):\n");
                for (idx, s) in ct.sections.iter().enumerate() {
                    let title = s.title.trim();
                    if title.is_empty() {
                        continue;
                    }
                    built.push_str(format!("{}. {}", idx + 1, title).as_str());
                    let details = s.details.trim();
                    if !details.is_empty() {
                        built.push_str(" — ");
                        built.push_str(details);
                    }
                    built.push('\n');
                }
            }
            instructions = built.trim().to_string();
        }
        if instructions.trim().is_empty() {
            None
        } else {
            Some(instructions)
        }
    }

    let sel = selection.trim();
    if let Some(id) = sel.strip_prefix(CUSTOM_TEMPLATE_PREFIX) {
        let id = id.trim();
        if id.is_empty() {
            return ResolvedSummaryTemplate {
                sidecar_template: "meeting".to_string(),
                template_extra_guidance: None,
                template_recorded: sel.to_string(),
            };
        }
        let recorded = format!("{CUSTOM_TEMPLATE_PREFIX}{id}");
        if let Some(ct) = settings.summary_custom_templates.iter().find(|t| t.id == id) {
            let Some(instructions) = build_guidance_from_template(ct) else {
                return ResolvedSummaryTemplate {
                    sidecar_template: "meeting".to_string(),
                    template_extra_guidance: None,
                    template_recorded: recorded,
                };
            };
            return ResolvedSummaryTemplate {
                sidecar_template: "custom".to_string(),
                template_extra_guidance: Some(instructions),
                template_recorded: recorded,
            };
        }
        return ResolvedSummaryTemplate {
            sidecar_template: "meeting".to_string(),
            template_extra_guidance: None,
            template_recorded: sel.to_string(),
        };
    }

    if !sel.is_empty() {
        let override_id = format!("{DEFAULT_OVERRIDE_PREFIX}{sel}");
        if let Some(ct) = settings
            .summary_custom_templates
            .iter()
            .find(|t| t.id == override_id)
        {
            if let Some(instructions) = build_guidance_from_template(ct) {
                return ResolvedSummaryTemplate {
                    sidecar_template: "custom".to_string(),
                    template_extra_guidance: Some(instructions),
                    template_recorded: sel.to_string(),
                };
            }
        }
    }

    ResolvedSummaryTemplate {
        sidecar_template: map_sidecar_template_id(sel).to_string(),
        template_extra_guidance: None,
        template_recorded: sel.to_string(),
    }
}

fn deserialize_snippet(body: &[u8], max_chars: usize) -> String {
    let s = String::from_utf8_lossy(body);
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn deserialize_json_string_coerce<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    use serde::de::Error;
    let v = serde_json::Value::deserialize(deserializer)?;
    match v {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        serde_json::Value::Bool(b) => Ok(b.to_string()),
        serde_json::Value::Null => Ok(String::new()),
        other => serde_json::to_string(&other).map_err(D::Error::custom),
    }
}

fn deserialize_speakers_flex<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let v = serde_json::Value::deserialize(deserializer)?;
    match v {
        serde_json::Value::Array(items) => Ok(items
            .into_iter()
            .filter_map(|i| match i {
                serde_json::Value::String(s) => Some(s),
                serde_json::Value::Number(n) => Some(n.to_string()),
                serde_json::Value::Bool(b) => Some(b.to_string()),
                _ => None,
            })
            .collect()),
        serde_json::Value::String(s) => {
            if s.is_empty() {
                Ok(vec![])
            } else {
                Ok(vec![s])
            }
        }
        serde_json::Value::Null => Ok(vec![]),
        _ => Ok(vec![]),
    }
}

#[derive(Debug, Deserialize)]
struct SectionOut {
    #[serde(default, deserialize_with = "deserialize_json_string_coerce")]
    title: String,
    #[serde(default, deserialize_with = "deserialize_json_string_coerce")]
    content: String,
    #[serde(default, deserialize_with = "deserialize_speakers_flex")]
    speakers: Vec<String>,
    #[serde(default, alias = "startTimeS")]
    start_time_s: Option<f64>,
    #[serde(default, alias = "endTimeS")]
    end_time_s: Option<f64>,
    #[serde(default, alias = "transcript_evidence", alias = "transcriptEvidence")]
    transcript_context: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TimestampOut {
    #[serde(default, deserialize_with = "deserialize_json_string_coerce")]
    label: String,
    #[serde(default, alias = "timeS")]
    time_s: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct SummarizeResponse {
    #[serde(default, deserialize_with = "deserialize_json_string_coerce")]
    title: String,
    #[serde(default, alias = "sessionListTitle", alias = "session_title")]
    session_list_title: Option<String>,
    #[serde(default)]
    sections: Vec<SectionOut>,
    #[serde(default, alias = "actionItems")]
    action_items: Vec<String>,
    #[serde(default, alias = "keyTimestamps")]
    key_timestamps: Vec<TimestampOut>,
    #[serde(default, alias = "providerUsed")]
    provider_used: Option<String>,
    #[serde(default, alias = "fallbackNotice")]
    fallback_notice: Option<String>,
}

// ---------------------------------------------------------------------------
// Diarization pipeline
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct DiarizationCompletePayload {
    pub meeting_id: String,
    pub speaker_count: usize,
}

pub fn run_diarization(
    meeting_id: &str,
    encrypted_path: &Path,
    hf_token: &str,
    sidecar_base_url: &str,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
    // 1. Decrypt to temp WAV.
    let tmp_wav = crypto::decrypt_to_temp(encrypted_path, meeting_id)
        .map_err(|e| format!("decrypt failed: {e}"))?;

    let result = diarize_and_assign(meeting_id, &tmp_wav, hf_token, sidecar_base_url, db);

    // Always clean up the temp file.
    let _ = std::fs::remove_file(&tmp_wav);

    let speaker_count = result?;

    app.emit(
        "diarization-complete",
        DiarizationCompletePayload {
            meeting_id: meeting_id.to_string(),
            speaker_count,
        },
    )
    .map_err(|e| format!("emit failed: {e}"))?;

    Ok(())
}

fn diarize_and_assign(
    meeting_id: &str,
    wav_path: &Path,
    hf_token: &str,
    base_url: &str,
    db: &Arc<DbHandle>,
) -> Result<usize, String> {
    let wav_str = wav_path.to_str().ok_or("temp path is not valid UTF-8")?;

    let resp: DiarizeResponse = reqwest::blocking::Client::new()
        .post(format!("{base_url}/diarize"))
        .json(&DiarizeRequest {
            audio_path: wav_str,
            hf_token,
            num_speakers: None,
        })
        .send()
        .map_err(|e| format!("diarize request failed: {e}"))?
        .json()
        .map_err(|e| format!("diarize response parse failed: {e}"))?;

    let known_profiles = db
        .get_voice_profile_embeddings()
        .map_err(|e| format!("get_voice_profile_embeddings failed: {e}"))?;
    let settings = get_settings();
    let threshold = settings.speaker_match_threshold.clamp(0.6, 0.95);

    // Collect unique speaker labels and insert speaker rows.
    let mut label_to_id: HashMap<String, String> = HashMap::new();
    for seg in &resp.segments {
        if !label_to_id.contains_key(&seg.speaker_label) {
            let row = db
                .upsert_speaker_by_label(meeting_id, &seg.speaker_label)
                .map_err(|e| format!("insert_speaker failed: {e}"))?;
            if let Some(embedding) = resp.speaker_embeddings.get(&seg.speaker_label) {
                if let Some(best) = best_voice_profile_match(embedding, &known_profiles, threshold) {
                    let _ = db.link_speaker_to_voice_profile(&row.id, &best.voice_profile_id);
                    let _ = db.update_speaker_name(&row.id, &best.profile_name);
                    let _ = db.set_speaker_match_source(&row.id, "auto");
                    let _ = db.insert_voice_embedding(&best.voice_profile_id, embedding);
                } else {
                    let _ = db.set_speaker_match_source(&row.id, "unknown");
                    let _ = db.upsert_speaker_embedding(&row.id, embedding);
                }
            }
            label_to_id.insert(seg.speaker_label.clone(), row.id);
        }
    }

    // Assign speaker_id to each transcript segment by largest time overlap.
    let segments = db
        .get_transcript_segments(meeting_id)
        .map_err(|e| format!("get_transcript_segments failed: {e}"))?;

    for seg in &segments {
        let seg_start = seg.start_ms as f64 / 1000.0;
        let seg_end = seg.end_ms as f64 / 1000.0;

        let best = resp.segments.iter().max_by_key(|d| {
            let overlap = f64::min(seg_end, d.end_s) - f64::max(seg_start, d.start_s);
            (overlap * 1000.0) as i64
        });

        if let Some(d) = best {
            let overlap = f64::min(seg_end, d.end_s) - f64::max(seg_start, d.start_s);
            if overlap > 0.0 {
                if let Some(speaker_id) = label_to_id.get(&d.speaker_label) {
                    let _ = db.assign_speaker_to_segment(&seg.id, speaker_id, "diarization_overlap");
                }
            }
        }
    }

    Ok(label_to_id.len())
}

struct VoiceMatch {
    voice_profile_id: String,
    profile_name: String,
}

fn best_voice_profile_match(
    candidate: &[f32],
    profiles: &[crate::db::VoiceProfileEmbedding],
    min_similarity: f32,
) -> Option<VoiceMatch> {
    let mut best_score = f32::MIN;
    let mut best: Option<VoiceMatch> = None;
    for p in profiles {
        let score = cosine_similarity(candidate, &p.embedding);
        if score > best_score {
            best_score = score;
            best = Some(VoiceMatch {
                voice_profile_id: p.voice_profile_id.clone(),
                profile_name: p.profile_name.clone(),
            });
        }
    }
    if best_score >= min_similarity {
        best
    } else {
        None
    }
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || b.is_empty() || a.len() != b.len() {
        return -1.0;
    }
    let mut dot = 0.0_f32;
    let mut an = 0.0_f32;
    let mut bn = 0.0_f32;
    for i in 0..a.len() {
        dot += a[i] * b[i];
        an += a[i] * a[i];
        bn += b[i] * b[i];
    }
    let denom = (an.sqrt() * bn.sqrt()).max(1e-8);
    dot / denom
}

// ---------------------------------------------------------------------------
// Summary pipeline
// ---------------------------------------------------------------------------

const MIN_SUMMARY_SENTENCE_UNITS: usize = 3;
const MIN_SUMMARY_CHAR_COUNT: usize = 120;

fn estimated_sentence_units(text: &str) -> usize {
    text.split(|c: char| matches!(c, '.' | '!' | '?' | '\n'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .count()
}

fn transcript_is_too_short_for_summary(segments: &[crate::db::TranscriptSegmentRow]) -> bool {
    let total_chars: usize = segments.iter().map(|s| s.text.trim().chars().count()).sum();
    if total_chars < MIN_SUMMARY_CHAR_COUNT {
        return true;
    }
    let units: usize = segments
        .iter()
        .map(|s| estimated_sentence_units(s.text.as_str()))
        .sum();
    units < MIN_SUMMARY_SENTENCE_UNITS
}

fn truncate_meeting_title_candidate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    s.chars().take(max_chars).collect()
}

/// Generic recap titles where we keep the existing meeting row title (e.g. transcript auto-title).
fn is_placeholder_session_list_title(normalized_lower: &str) -> bool {
    matches!(
        normalized_lower,
        ""
            | "meeting recap"
            | "summary"
            | "meeting summary"
            | "recap"
            | "meeting"
            | "(empty)"
    ) || normalized_lower.len() < 2
}

/// Label for `meeting.title` from the LLM — prefers `session_list_title`, else a substantive recap `title`.
fn summarize_session_title_candidate(resp: &SummarizeResponse) -> Option<String> {
    if let Some(ref raw) = resp.session_list_title {
        let s = raw.trim();
        if !s.is_empty() {
            let lower = s.to_ascii_lowercase();
            if !is_placeholder_session_list_title(lower.as_str()) {
                return Some(truncate_meeting_title_candidate(s, 160));
            }
        }
    }
    let doc = resp.title.trim();
    let lower_doc = doc.to_ascii_lowercase();
    if doc.is_empty() || is_placeholder_session_list_title(lower_doc.as_str()) {
        return None;
    }
    Some(truncate_meeting_title_candidate(doc, 160))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCompletePayload {
    pub meeting_id: String,
    pub summary_id: String,
}

#[allow(clippy::too_many_arguments)]
pub fn run_summary(
    meeting_id: &str,
    template: &str,
    provider: &str,
    api_key: Option<&str>,
    ollama_model: &str,
    ollama_host: &str,
    openrouter_model: &str,
    output_language: &str,
    detail_level: &str,
    extra_instructions: &str,
    sidecar_base_url: &str,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
    let segments = db
        .get_transcript_segments(meeting_id)
        .map_err(|e| format!("get_transcript_segments failed: {e}"))?;
    if transcript_is_too_short_for_summary(&segments) {
        return Err(format!(
            "Need a bit more transcript before generating a summary. Capture at least about {} sentences (roughly {}+ characters), then try again.",
            MIN_SUMMARY_SENTENCE_UNITS, MIN_SUMMARY_CHAR_COUNT
        ));
    }

    let speakers = db
        .get_speakers(meeting_id)
        .map_err(|e| format!("get_speakers failed: {e}"))?;

    let id_to_label: HashMap<String, String> = speakers
        .iter()
        .map(|s| {
            let display = s.name.clone().unwrap_or_else(|| s.label.clone());
            (s.id.clone(), display)
        })
        .collect();

    let transcript_lines: Vec<TranscriptLine<'_>> = segments
        .iter()
        .map(|seg| {
            let label = seg
                .speaker_id
                .as_ref()
                .and_then(|id| id_to_label.get(id))
                .map(|s| s.as_str())
                .unwrap_or("Unknown");
            TranscriptLine {
                speaker_label: label,
                text: &seg.text,
                start_s: seg.start_ms as f64 / 1000.0,
                end_s: seg.end_ms as f64 / 1000.0,
            }
        })
        .collect();
    let max_transcript_time_s = segments
        .iter()
        .map(|s| s.end_ms.max(s.start_ms) as f64 / 1000.0)
        .fold(0.0_f64, f64::max);

    let settings_snap = get_settings();
    let resolved = resolve_summary_template(template, &settings_snap);

    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(150))
        .build()
        .map_err(|e| format!("summarize client init failed: {e}"))?;
    let mut response_opt = None;
    let mut last_send_err = None;
    for attempt in 0..2 {
        let req = client
            .post(format!("{sidecar_base_url}/summarize"))
            .json(&SummarizeRequest {
                transcript: transcript_lines.clone(),
                template: resolved.sidecar_template.as_str(),
                provider,
                api_key,
                ollama_model,
                ollama_host: Some(ollama_host),
                openrouter_model: Some(openrouter_model),
                output_language: Some(output_language),
                detail_level: Some(detail_level),
                extra_instructions: if extra_instructions.trim().is_empty() {
                    None
                } else {
                    Some(extra_instructions)
                },
                template_extra_guidance: resolved
                    .template_extra_guidance
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
            })
            .send();
        match req {
            Ok(r) => {
                response_opt = Some(r);
                break;
            }
            Err(e) => {
                last_send_err = Some(e);
                if attempt == 0 {
                    std::thread::sleep(Duration::from_millis(650));
                }
            }
        }
    }
    let response = response_opt.ok_or_else(|| {
        let e = last_send_err
            .map(|x| x.to_string())
            .unwrap_or_else(|| "unknown transport error".to_string());
        format!(
            "summarize request failed: {}. The sidecar may be restarting or unavailable; try again in a moment.",
            e
        )
    })?;

    let status = response.status();
    let bytes = response
        .bytes()
        .map_err(|e| format!("summarize read body failed: {e}"))?;

    if !status.is_success() {
        let snippet = deserialize_snippet(&bytes, 800);
        return Err(format!(
            "summarize sidecar returned HTTP {status}: {snippet}"
        ));
    }

    let resp: SummarizeResponse = serde_json::from_slice(&bytes).map_err(|e| {
        let snippet = deserialize_snippet(&bytes, 800);
        format!("summarize response parse failed: {e}; body prefix: {snippet}")
    })?;

    let title_display = if resp.title.trim().is_empty() {
        "Meeting recap"
    } else {
        resp.title.trim()
    };

    let mut sections_vec: Vec<SummarySectionDraft> = resp
        .sections
        .iter()
        .map(|s| SummarySectionDraft {
            title: s.title.clone(),
            content: s.content.clone(),
            speakers: s.speakers.clone(),
            anchor_time_s: s
                .start_time_s
                .or(s.end_time_s)
                .map(|t| t.max(0.0).min(max_transcript_time_s)),
            transcript_context: s.transcript_context.clone(),
        })
        .collect();

    if sections_vec.is_empty() {
        sections_vec.push(SummarySectionDraft {
            title: "Summary".into(),
            content: "(empty)".into(),
            speakers: vec![],
            anchor_time_s: None,
            transcript_context: None,
        });
    }

    let timestamps: Vec<(String, f64)> = resp
        .key_timestamps
        .iter()
        .filter_map(|t| {
            let ts = t.time_s?;
            let label = t.label.trim();
            if label.is_empty() {
                return None;
            }
            if max_transcript_time_s <= 0.0 {
                return Some((label.to_owned(), ts.max(0.0)));
            }
            // Reject clearly out-of-range model timestamps instead of showing impossible chips.
            if ts < 0.0 || ts > max_transcript_time_s + 2.0 {
                return None;
            }
            Some((label.to_owned(), ts.min(max_transcript_time_s)))
        })
        .collect();

    let provider_saved = resp
        .provider_used
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(provider);
    let fallback_stored = resp
        .fallback_notice
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(std::string::ToString::to_string);

    let had_summary_before = db
        .meeting_has_summary(meeting_id)
        .map_err(|e| format!("meeting_has_summary failed: {e}"))?;
    let manual_title_locked = db
        .meeting_title_is_manual_locked(meeting_id)
        .map_err(|e| format!("meeting_title_is_manual_locked failed: {e}"))?;

    let row = db
        .insert_summary(
            meeting_id,
            title_display,
            resolved.template_recorded.as_str(),
            Some(output_language),
            Some(detail_level),
            provider_saved,
            fallback_stored.as_deref(),
            &sections_vec,
            &resp.action_items,
            &timestamps,
        )
        .map_err(|e| format!("insert_summary failed: {e}"))?;

    if !had_summary_before && !manual_title_locked {
        if let Some(label) = summarize_session_title_candidate(&resp) {
            if let Err(e) = db.rename_meeting(meeting_id, &label) {
                eprintln!("[lumen] meeting title from summary not applied: {e}");
            }
        }
    }

    app.emit(
        "summary-complete",
        SummaryCompletePayload {
            meeting_id: meeting_id.to_string(),
            summary_id: row.id,
        },
    )
    .map_err(|e| format!("emit failed: {e}"))?;

    notify_summary_ready(app, db.as_ref(), meeting_id, title_display);

    Ok(())
}
