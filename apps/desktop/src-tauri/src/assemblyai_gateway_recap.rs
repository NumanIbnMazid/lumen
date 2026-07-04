//! Meeting recap via AssemblyAI unified LLM Gateway (OpenAI-compatible chat completions).

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};

use crate::ipc::{
    recap_prompt::{
        builtin_template_notes, detail_block, json_schema_instructions, language_instruction,
        recap_user_turn_prefix_block, system_role_block,
    },
    recap_summary::{
        build_instructions_from_custom_template, format_builtin_template_contract,
        recap_builtin_template_id, transcript_lines_to_timestamped_transcript, TranscriptLineJson,
    },
    settings::{Settings, SummaryCustomTemplate},
};
use crate::{db::SummarySectionDraft, meeting_abort::POST_PROCESSING_ABORTED_MSG};

/// LLMs sometimes return `content` as a JSON array of strings/blocks instead of one Markdown string.
fn markdown_content_from_value(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(items) => items
            .iter()
            .map(markdown_content_from_value)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        serde_json::Value::Object(map) => map
            .get("content")
            .or_else(|| map.get("text"))
            .or_else(|| map.get("body"))
            .map(|inner| markdown_content_from_value(inner))
            .unwrap_or_default(),
        serde_json::Value::Null => String::new(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
    }
}

fn deserialize_section_markdown<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let v = serde_json::Value::deserialize(deserializer)?;
    Ok(markdown_content_from_value(&v))
}

/// Models often emit **raw newlines / control chars inside JSON string values**, which is invalid
/// JSON and makes `serde_json` fail (e.g. "EOF while parsing a string"). This escapes them.
fn escape_control_chars_in_json_strings(s: &str) -> String {
    let mut out = String::with_capacity(s.len().saturating_mul(2));
    let mut it = s.chars().peekable();
    let mut in_string = false;
    let mut escape = false;
    while let Some(c) = it.next() {
        if escape {
            out.push(c);
            escape = false;
            continue;
        }
        if c == '\\' && in_string {
            escape = true;
            out.push(c);
            continue;
        }
        if c == '"' {
            in_string = !in_string;
            out.push(c);
            continue;
        }
        if in_string {
            if c == '\r' {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push_str("\\n");
                continue;
            }
            match c {
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                c if c < ' ' => {
                    out.push_str(&format!("\\u{:04x}", c as u32));
                }
                c => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn gateway_base_url(region: &str) -> &'static str {
    match region.trim().to_ascii_lowercase().as_str() {
        "eu" => "https://llm-gateway.eu.assemblyai.com/v1/chat/completions",
        _ => "https://llm-gateway.assemblyai.com/v1/chat/completions",
    }
}

#[derive(Debug, Serialize)]
struct ChatReq<'a> {
    model: &'a str,
    messages: Vec<Msg<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<Value>,
}

#[derive(Debug, Serialize)]
struct Msg<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Deserialize)]
struct ChatRespChoice {
    message: ChatMsgBody,
}

#[derive(Debug, Deserialize)]
struct ChatMsgBody {
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatRespWrap {
    choices: Vec<ChatRespChoice>,
}

#[derive(Debug, Deserialize)]
struct SummaryJsonSection {
    #[serde(default)]
    title: String,
    #[serde(default, deserialize_with = "deserialize_section_markdown")]
    content: String,
    #[serde(default)]
    speakers: Vec<String>,
    start_time_s: Option<f64>,
    end_time_s: Option<f64>,
    #[serde(default)]
    transcript_evidence: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct SummaryJsonTs {
    label: String,
    time_s: f64,
}

#[derive(Debug, Deserialize)]
struct SummaryJson {
    title: Option<String>,
    #[serde(default)]
    session_list_title: Option<String>,
    #[serde(default)]
    sections: Vec<SummaryJsonSection>,
    #[serde(default)]
    action_items: Vec<String>,
    #[serde(default)]
    key_timestamps: Vec<SummaryJsonTs>,
}

fn custom_guidance(settings: &Settings, recap_template_id: &str) -> Option<String> {
    let rest = recap_template_id.strip_prefix("custom:")?.trim();
    let t = settings
        .summary_custom_templates
        .iter()
        .find(|x| x.id == rest)?;
    let ins = t.instructions.trim();
    if !ins.is_empty() {
        return Some(ins.to_string());
    }
    build_custom_from_sections(t)
}

fn build_custom_from_sections(t: &SummaryCustomTemplate) -> Option<String> {
    let s = build_instructions_from_custom_template(t);
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

fn strip_json_fence(raw: &str) -> String {
    let mut s = raw.trim();
    if s.starts_with("```") {
        if let Some(i) = s.find('\n') {
            s = s[i + 1..].trim();
        }
        if let Some(j) = s.rfind("```") {
            s = s[..j].trim();
        }
    }
    s.to_string()
}

pub struct GatewayRecapOut {
    pub title: String,
    /// Short label for session list / meeting row when present (JSON `session_list_title`).
    pub session_list_title: Option<String>,
    pub sections: Vec<SummarySectionDraft>,
    pub action_items: Vec<String>,
    pub key_timestamps: Vec<(String, f64)>,
}

pub fn summarize_transcript_via_assembly_gateway(
    meeting_id: &str,
    settings: &Settings,
    recap_template_id: &str,
    output_language: &str,
    detail_level: &str,
    transcript: &[TranscriptLineJson],
    should_abort: &mut impl FnMut() -> bool,
) -> Result<GatewayRecapOut, String> {
    if crate::cloud::api_client::cloud_platform_configured()
        && !crate::cloud::api_client::is_managed_mode()
    {
        return Err(crate::cloud::api_client::managed_sign_in_required_message());
    }

    if transcript.is_empty() {
        return Err("No transcript lines to recap.".into());
    }

    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.to_string());
    }

    let tpl = recap_builtin_template_id(recap_template_id);
    let contract = format_builtin_template_contract(settings, recap_template_id);
    let desktop_trim = recap_template_id.trim();
    if !desktop_trim.to_ascii_lowercase().starts_with("custom:") && contract.is_none() {
        log::warn!(
            "recap: built-in template id {:?} missing from recap_builtin_manifest; JSON section contract skipped",
            desktop_trim
        );
    }
    let tmpl_note = builtin_template_notes(tpl);
    let extras = settings.summary_extra_instructions.trim();
    let custom_hint = custom_guidance(settings, recap_template_id);
    let user_guidance_block = match tpl {
        "custom" => custom_hint
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "Custom recap template has no usable guidance.".to_string())?,
        _ => {
            let mut s = tmpl_note.to_string();
            if let Some(contract_text) = contract {
                s.push_str("\n\n");
                s.push_str(&contract_text);
            }
            s
        }
    };

    let transcript_txt = transcript_lines_to_timestamped_transcript(transcript);
    // Fast path: truncate very long payloads for latency (Unicode scalars).
    let transcript_eff = truncate_transcript_for_latency(&transcript_txt, 115_000);

    let sys = vec![
        system_role_block().trim().to_string(),
        json_schema_instructions().to_string(),
        detail_block(detail_level),
        language_instruction(output_language),
        format!(
            "Desktop recap template id: `{}`. Prompt-library slug for built-ins: `{}`. Emphasis:\n{}",
            recap_template_id.trim(),
            tpl,
            user_guidance_block
        ),
    ]
    .join("\n\n");

    if !extras.is_empty() {
        let sys_ex = sys + &format!("\n\nAdditional user instructions:\n{extras}");
        return finish_chat(meeting_id, settings, transcript_eff, sys_ex, should_abort);
    }
    finish_chat(meeting_id, settings, transcript_eff, sys, should_abort)
}

fn finish_chat(
    meeting_id: &str,
    settings: &Settings,
    transcript_eff: String,
    system: String,
    should_abort: &mut impl FnMut() -> bool,
) -> Result<GatewayRecapOut, String> {
    let nip = recap_user_turn_prefix_block().trim();
    let user = format!(
        "{nip}\n\nProduce the JSON recap now.\n\nTranscript:\n{}",
        transcript_eff
    );

    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.to_string());
    }

    let raw = if crate::cloud::api_client::is_managed_mode() {
        crate::cloud::api_client::proxy_recap(meeting_id, &[("system", &system), ("user", &user)])?
    } else if crate::cloud::api_client::cloud_platform_configured() {
        return Err(crate::cloud::api_client::managed_sign_in_required_message());
    } else if crate::cloud::api_client::managed_release_build() {
        return Err(crate::cloud::api_client::managed_sign_in_required_message());
    } else {
        let key = settings
            .assembly_ai_api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                "Lumen cloud is not configured. Set LUMEN_API_URL and sign in to generate recaps."
                    .to_string()
            })?;
        finish_chat_direct(key, settings, &system, &user, should_abort)?
    };

    parse_recap_json_response(&raw)
}

fn finish_chat_direct(
    key: &str,
    settings: &Settings,
    system: &str,
    user: &str,
    should_abort: &mut impl FnMut() -> bool,
) -> Result<String, String> {
    let region = settings.assembly_ai_llm_gateway_region.as_str();
    let url = gateway_base_url(region);
    let model = settings.assembly_ai_llm_gateway_model.trim();
    let model_use = if model.is_empty() {
        "gpt-5-nano"
    } else {
        model
    };

    let req = ChatReq {
        model: model_use,
        messages: vec![
            Msg {
                role: "system",
                content: system,
            },
            Msg {
                role: "user",
                content: user,
            },
        ],
        temperature: Some(0.25),
        // Long structured recaps + strict section contracts need headroom; truncation mid-string
        // surfaces as JSON parse errors ("EOF while parsing a string").
        max_tokens: 16_384,
        response_format: Some(json!({"type": "json_object"})),
    };

    let mut hdr = HeaderMap::new();
    hdr.insert(
        AUTHORIZATION,
        HeaderValue::from_str(key).map_err(|e| format!("bad key header: {e}"))?,
    );
    hdr.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.to_string());
    }

    let c = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = c
        .post(url)
        .headers(hdr)
        .json(&req)
        .send()
        .map_err(|e| format!("AssemblyAI LLM Gateway: {e}"))?;

    if should_abort() {
        drop(resp);
        return Err(POST_PROCESSING_ABORTED_MSG.to_string());
    }

    let status = resp.status();
    let body_txt = resp.text().map_err(|e| e.to_string())?;

    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.to_string());
    }
    if !status.is_success() {
        let hint = body_txt.trim();
        let short = if hint.len() > 600 {
            format!("{}…", &hint[..597])
        } else {
            hint.to_string()
        };
        return Err(format!("AssemblyAI LLM Gateway HTTP {status}: {short}"));
    }

    let wrap: ChatRespWrap = serde_json::from_str(&body_txt).map_err(|e| {
        let clip: String = body_txt.chars().take(220).collect();
        format!("LLM Gateway response parse {e}: {clip}")
    })?;
    Ok(wrap
        .choices
        .first()
        .and_then(|c| c.message.content.clone())
        .unwrap_or_default())
}

fn parse_recap_json_response(raw: &str) -> Result<GatewayRecapOut, String> {
    let clipped = strip_json_fence(raw);
    let trim = clipped.trim();
    let SummaryJson {
        title: title_opt,
        session_list_title,
        sections: sec_rows,
        action_items,
        key_timestamps,
    } = parse_summary_json_payload(trim)?;

    let session_list_title_out = session_list_title.as_ref().and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.chars().take(160).collect::<String>())
        }
    });

    let mut title = title_opt.unwrap_or_default().trim().to_string();
    if title.is_empty() {
        if let Some(ref st) = session_list_title {
            title = st.trim().to_string();
        }
    }
    if title.is_empty() || title.eq_ignore_ascii_case("meeting recap") {
        if let Some(ref st) = session_list_title {
            let t = st.trim();
            if !t.is_empty() {
                title = t.to_string();
            }
        }
    }
    if title.is_empty() {
        title = "Meeting recap".to_string();
    }
    let title = title.chars().take(120).collect::<String>();

    let sections: Vec<SummarySectionDraft> = sec_rows
        .into_iter()
        .map(|s| {
            let ev = s.transcript_evidence.and_then(|v| {
                let t = markdown_content_from_value(&v);
                if t.trim().is_empty() {
                    None
                } else {
                    Some(t)
                }
            });
            let section_title = {
                let t = s.title.trim();
                if t.is_empty() {
                    "Section".to_string()
                } else {
                    t.to_string()
                }
            };
            SummarySectionDraft {
                title: section_title,
                content: s.content,
                speakers: s.speakers,
                anchor_time_s: s.start_time_s,
                end_time_s: s.end_time_s,
                transcript_context: ev,
            }
        })
        .collect();

    let key_timestamps_mapped: Vec<(String, f64)> = key_timestamps
        .into_iter()
        .map(|t| (t.label, t.time_s))
        .collect();

    Ok(GatewayRecapOut {
        title,
        session_list_title: session_list_title_out,
        sections,
        action_items,
        key_timestamps: key_timestamps_mapped,
    })
}

fn parse_summary_json_payload(trim: &str) -> Result<SummaryJson, String> {
    // Parse through `Value` first instead of deserializing directly into `SummaryJson`.
    // Some LLMs emit recoverable duplicate object keys (for example two
    // `transcript_evidence` fields inside one section). Direct struct
    // deserialization rejects those as duplicate fields, while Value parsing
    // collapses to the last value and lets us keep the recap.
    let value: Value = serde_json::from_str(trim).or_else(|first_err| {
        let escaped = escape_control_chars_in_json_strings(trim);
        serde_json::from_str(&escaped).map_err(|second_err| {
            let pre: String = trim.chars().take(240).collect();
            format!(
                "Recap JSON: {second_err} after escaping control characters; first parse error: {first_err} (prefix {pre})"
            )
        })
    })?;

    serde_json::from_value(value).map_err(|e| {
        let pre: String = trim.chars().take(240).collect();
        format!("Recap JSON shape: {e} (prefix {pre})")
    })
}

/// Keep the first and last `max_chars / 2` Unicode scalars when the transcript exceeds `max_chars`.
fn truncate_transcript_for_latency(transcript: &str, max_chars: usize) -> String {
    let char_count = transcript.chars().count();
    if char_count <= max_chars {
        return transcript.to_string();
    }
    let half = max_chars / 2;
    let head: String = transcript.chars().take(half).collect();
    let tail: String = transcript
        .chars()
        .skip(char_count.saturating_sub(half))
        .collect();
    format!(
        "{head}\n\n[… transcript truncated for latency; prioritize decisions and endings …]\n\n{tail}"
    )
}

#[cfg(test)]
mod tests {
    use super::{parse_recap_json_response, truncate_transcript_for_latency};

    #[test]
    fn parse_recap_json_response_allows_duplicate_transcript_evidence() {
        let raw = r#"{
          "title": "Loan-status alignment and admin dashboard enhancements",
          "session_list_title": "Status Alignment & Admin Dashboard",
          "sections": [
            {
              "title": "Executive Summary",
              "content": "- The team aligned on status governance. [00:01-00:20]",
              "speakers": ["Alex"],
              "start_time_s": 1,
              "end_time_s": 20,
              "transcript_evidence": "first emitted value",
              "transcript_evidence": ["second emitted value", "final support quote"]
            }
          ],
          "action_items": [],
          "key_timestamps": [{ "label": "Status alignment", "time_s": 1 }]
        }"#;

        let parsed = parse_recap_json_response(raw).expect("duplicate evidence should recover");

        assert_eq!(
            parsed.title,
            "Loan-status alignment and admin dashboard enhancements"
        );
        assert_eq!(
            parsed.session_list_title.as_deref(),
            Some("Status Alignment & Admin Dashboard")
        );
        assert_eq!(parsed.sections.len(), 1);
        assert_eq!(
            parsed.sections[0].transcript_context.as_deref(),
            Some("second emitted value\n\nfinal support quote")
        );
    }

    #[test]
    fn parse_recap_json_response_still_escapes_raw_newlines_in_strings() {
        let raw = r#"{
          "title": "Meeting recap",
          "session_list_title": "Parser recovery",
          "sections": [
            {
              "title": "Summary",
              "content": "Line one
Line two",
              "speakers": [],
              "start_time_s": null,
              "end_time_s": null,
              "transcript_evidence": "Quote one
Quote two"
            }
          ],
          "action_items": [],
          "key_timestamps": []
        }"#;

        let parsed = parse_recap_json_response(raw).expect("raw newlines should recover");

        assert_eq!(parsed.sections[0].content, "Line one\nLine two");
        assert_eq!(
            parsed.sections[0].transcript_context.as_deref(),
            Some("Quote one\nQuote two")
        );
    }

    #[test]
    fn truncate_transcript_for_latency_splits_on_char_boundaries() {
        let bengali_line = "[00:23] S2: আচ্ছা , আমরা মনে হয় মোটামুটি সবাই চলে আসছি । নজরুল ভাই প্রভাবশালী । আজকে জয়েন করবেন না । ডিক";
        let mut transcript = String::new();
        while transcript.chars().count() < 120_000 {
            transcript.push_str(bengali_line);
            transcript.push('\n');
        }
        let truncated = truncate_transcript_for_latency(&transcript, 115_000);
        assert!(truncated
            .contains("[… transcript truncated for latency; prioritize decisions and endings …]"));
        assert!(truncated.is_char_boundary(truncated.len()));
        assert!(truncated.starts_with("[00:23] S2: আচ্ছা"));
        assert!(truncated.ends_with("ডিক\n"));
    }

    #[test]
    fn truncate_transcript_for_latency_leaves_short_text_unchanged() {
        let short = "Hello, short transcript.";
        assert_eq!(
            truncate_transcript_for_latency(short, 115_000),
            short.to_string()
        );
    }
}
