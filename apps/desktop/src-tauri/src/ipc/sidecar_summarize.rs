//! HTTP client for [`POST /summarize`] — applies Settings recap controls (template, language,
//! detail level, extra instructions) via the sidecar LLM prompts.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::settings::{Settings, SummaryCustomTemplate, SummaryCustomTemplateSection};

#[derive(Debug, Clone, Serialize)]
pub struct TranscriptLineJson {
    pub speaker_label: String,
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
}

#[derive(Debug, Serialize)]
struct SummarizeRequestBody<'a> {
    transcript: &'a [TranscriptLineJson],
    template: &'a str,
    provider: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_key: Option<&'a str>,
    ollama_model: &'a str,
    ollama_host: &'a str,
    openrouter_model: &'a str,
    output_language: &'a str,
    detail_level: &'a str,
    extra_instructions: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    template_extra_guidance: Option<&'a str>,
}

#[derive(Debug, Deserialize)]
pub struct SectionOut {
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub speakers: Vec<String>,
    pub start_time_s: Option<f64>,
    pub end_time_s: Option<f64>,
    pub transcript_evidence: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TimestampOut {
    pub label: String,
    pub time_s: f64,
}

#[derive(Debug, Deserialize)]
pub struct SummarizeResponseBody {
    pub title: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub session_list_title: Option<String>,
    pub sections: Vec<SectionOut>,
    #[serde(default)]
    pub action_items: Vec<String>,
    #[serde(default)]
    pub key_timestamps: Vec<TimestampOut>,
    pub provider_used: String,
    #[serde(default)]
    pub fallback_notice: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LlmSummaryPack {
    pub title: String,
    pub session_list_title: Option<String>,
    pub sections: Vec<crate::db::SummarySectionDraft>,
    pub action_items: Vec<String>,
    pub key_timestamps: Vec<(String, f64)>,
    pub provider_used: String,
    pub fallback_notice: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ManifestSectionRow {
    group: String,
    title: String,
    #[serde(default)]
    details: String,
}

static RECAP_BUILTIN_MANIFEST: OnceLock<HashMap<String, Vec<ManifestSectionRow>>> = OnceLock::new();

fn recap_builtin_manifest() -> &'static HashMap<String, Vec<ManifestSectionRow>> {
    RECAP_BUILTIN_MANIFEST.get_or_init(|| {
        const RAW: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../apps/sidecar/lumen_ai/prompt_library/recap_builtin_manifest.json"
        ));
        serde_json::from_str(RAW).expect("parse recap_builtin_manifest.json")
    })
}

fn format_manifest_contract(rows: &[ManifestSectionRow]) -> String {
    let mut lines: Vec<String> = vec![
        "CRITICAL — TEMPLATE SECTION CONTRACT (highest priority for JSON shape):".to_string(),
        format!(
            "Return EXACTLY {} objects in `sections`, in this exact order. Each `title` MUST match the quoted string byte-for-byte.",
            rows.len()
        ),
        "Do not rename, merge, reorder, skip, or add sections. Put narrative only in `content` (Markdown string); never repeat the section `title` as a heading inside `content`.".to_string(),
        "Each `content` must be a single JSON string (never an array).".to_string(),
        String::new(),
        "Ordered sections (index = position in the JSON `sections` array):".to_string(),
    ];
    for (i, r) in rows.iter().enumerate() {
        let g = r.group.trim();
        let gdisp = if g.is_empty() { "General" } else { g };
        let detail = r.details.trim();
        let hint = if detail.is_empty() {
            String::new()
        } else {
            format!(" — content hint: {detail}")
        };
        lines.push(format!(
            "{}. Category \"{}\" → `title` must be exactly: \"{}\"{}",
            i + 1,
            gdisp,
            r.title,
            hint
        ));
    }
    lines.join("\n")
}

/// Exact section titles + categories for built-in desktop template ids (`meeting`, `daily_standup`, …).
/// Respects `default-edit:<id>` overrides from Settings when present.
#[must_use]
pub fn format_builtin_template_contract(
    settings: &Settings,
    recap_desktop_id: &str,
) -> Option<String> {
    let id = recap_desktop_id.trim();
    if id.starts_with("custom:") {
        return None;
    }
    let override_id = format!("default-edit:{id}");
    if let Some(t) = settings
        .summary_custom_templates
        .iter()
        .find(|x| x.id == override_id)
    {
        let ins = t.instructions.trim();
        if !ins.is_empty() {
            return Some(format!(
                "CRITICAL — Follow this user-edited template guidance exactly:\n\n{ins}"
            ));
        }
        let has_titled = t.sections.iter().any(|s| !s.title.trim().is_empty());
        if has_titled || !t.session_context.trim().is_empty() {
            return Some(format!(
                "CRITICAL — Follow this structured template exactly (same order and section titles):\n\n{}",
                build_instructions_from_custom_template(t)
            ));
        }
    }
    let rows = recap_builtin_manifest().get(id)?;
    Some(format_manifest_contract(rows))
}

pub fn transcript_lines_from_segments(
    segments: Vec<(i64, i64, String, Option<String>, Option<String>)>,
) -> Vec<TranscriptLineJson> {
    segments
        .into_iter()
        .map(
            |(start_ms, end_ms, text, sp, _asr_lang)| TranscriptLineJson {
                speaker_label: sp
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Speaker".to_string()),
                text,
                start_s: start_ms as f64 / 1000.0,
                end_s: end_ms as f64 / 1000.0,
            },
        )
        .filter(|ln| !ln.text.trim().is_empty())
        .collect()
}

/// Session context + grouped section list for LLM prompts (matches desktop `buildInstructions`).
#[must_use]
pub fn build_instructions_from_custom_template(t: &SummaryCustomTemplate) -> String {
    let mut lines: Vec<String> = Vec::new();
    let ctx = t.session_context.trim();
    if !ctx.is_empty() {
        lines.push(format!("Session context:\n{ctx}"));
    }
    let titled: Vec<_> = t
        .sections
        .iter()
        .filter(|s| !s.title.trim().is_empty())
        .collect();
    if titled.is_empty() {
        return lines.join("\n\n");
    }
    lines.push(
        "Sections to include (preserve order within each group; groups are listed in order):"
            .to_string(),
    );
    let mut group_order: Vec<String> = Vec::new();
    let mut by_group: std::collections::HashMap<String, Vec<&SummaryCustomTemplateSection>> =
        std::collections::HashMap::new();
    for s in titled {
        let g = s.group.trim();
        let key = if g.is_empty() {
            "General".to_string()
        } else {
            g.to_string()
        };
        if !by_group.contains_key(&key) {
            group_order.push(key.clone());
            by_group.insert(key.clone(), Vec::new());
        }
        by_group.get_mut(&key).expect("group bucket").push(s);
    }
    let mut n = 1_usize;
    for g in group_order {
        lines.push(String::new());
        lines.push(format!("{g}:"));
        if let Some(rows) = by_group.get(&g) {
            for s in rows {
                let title = s.title.trim();
                let details = s.details.trim();
                let row = if details.is_empty() {
                    format!("{}. {title}", n)
                } else {
                    format!("{}. {title} — {details}", n)
                };
                lines.push(row);
                n += 1;
            }
        }
    }
    lines.join("\n")
}

fn custom_template_guidance(
    settings: &Settings,
    recap_template_id: &str,
) -> Result<String, String> {
    let Some(rest) = recap_template_id.strip_prefix("custom:") else {
        return Err("internal: not a custom template".into());
    };
    let tid = rest.trim();
    let Some(t) = settings
        .summary_custom_templates
        .iter()
        .find(|x| x.id == tid)
    else {
        return Err(
            "Selected custom template was not found in Settings. Save your templates and try again."
                .into(),
        );
    };
    let ins = t.instructions.trim();
    if !ins.is_empty() {
        return Ok(ins.to_string());
    }
    let built = build_instructions_from_custom_template(t);
    if built.trim().is_empty() {
        return Err(
            "Custom recap template has no guidance. Open template settings and add context or sections."
                .into(),
        );
    }
    Ok(built)
}

#[must_use]
pub fn transcript_lines_to_timestamped_transcript(lines: &[TranscriptLineJson]) -> String {
    lines
        .iter()
        .map(|ln| {
            let total = ln.start_s.floor().max(0.0) as i64;
            let mi = total / 60;
            let s = total.rem_euclid(60);
            format!(
                "[{:02}:{:02}] {}: {}",
                mi,
                s,
                ln.speaker_label.trim(),
                ln.text.trim()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Maps persisted recap template ids to sidecar [`VALID_TEMPLATES`] (`apps/sidecar/lumen_ai/api/summarize.py`).
pub fn sidecar_builtin_template_id(recap_template_id: &str) -> &'static str {
    if recap_template_id.trim().starts_with("custom:") {
        return "custom";
    }
    match recap_template_id.trim().to_ascii_lowercase().as_str() {
        "meeting" => "meeting",
        "interview" => "interview",
        "lecture" => "lecture",
        "standup" | "daily_standup" => "standup",
        "brainstorm" => "brainstorm",
        "1on1" | "coaching" => "1on1",
        "client" | "client_meeting" => "client",
        "product" | "product_meeting" | "product_demo" => "product",
        "sales" | "sales_discovery" => "sales",
        "engineering" | "technical_product_meeting" => "engineering",
        "weekly_sync" => "weekly_sync",
        _ => "meeting",
    }
}

fn resolve_provider_and_key(settings: &Settings) -> Result<(String, Option<String>), String> {
    let p = settings.llm_provider.trim().to_ascii_lowercase();
    match p.as_str() {
        "claude" | "anthropic" => {
            let k = settings
                .anthropic_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            k.map(|k| ("claude".to_string(), Some(k.to_string())))
                .ok_or_else(|| "Add an Anthropic API key under Settings → Intelligence (Claude).".into())
        }
        "openai" => {
            let k = settings
                .openai_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            k.map(|k| ("openai".to_string(), Some(k.to_string())))
                .ok_or_else(|| "Add an OpenAI API key under Settings → Intelligence.".into())
        }
        "groq" => {
            let k = settings
                .groq_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            k.map(|k| ("groq".to_string(), Some(k.to_string())))
                .ok_or_else(|| "Add a Groq API key under Settings → Intelligence.".into())
        }
        "openrouter" => {
            let k = settings
                .openrouter_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            k.map(|k| ("openrouter".to_string(), Some(k.to_string())))
                .ok_or_else(|| "Add an OpenRouter API key under Settings → Intelligence.".into())
        }
        "gemini" => {
            let k = settings
                .google_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            k.map(|k| ("gemini".to_string(), Some(k.to_string())))
                .ok_or_else(|| "Add a Google AI (Gemini) API key under Settings → Intelligence.".into())
        }
        "mistral" => {
            let k = settings
                .mistral_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            k.map(|k| ("mistral".to_string(), Some(k.to_string())))
                .ok_or_else(|| "Add a Mistral API key under Settings → Intelligence.".into())
        }
        "ollama" => Ok(("ollama".to_string(), None)),
        "deepgram" => Err(
            "Settings → Intelligence: pick an LLM provider (Claude, OpenAI, Ollama, …) for recap prose. Deepgram is not used for text summaries."
                .into(),
        ),
        _ => Err(format!(
            "Unknown LLM provider {:?}. Choose a supported provider under Settings → Intelligence.",
            settings.llm_provider
        )),
    }
}

fn pack_response(body: SummarizeResponseBody) -> LlmSummaryPack {
    let sections: Vec<crate::db::SummarySectionDraft> = body
        .sections
        .into_iter()
        .map(|s| crate::db::SummarySectionDraft {
            title: s.title,
            content: s.content,
            speakers: s.speakers,
            anchor_time_s: s.start_time_s,
            end_time_s: s.end_time_s,
            transcript_context: s.transcript_evidence,
        })
        .collect();
    let key_timestamps: Vec<(String, f64)> = body
        .key_timestamps
        .into_iter()
        .map(|t| (t.label, t.time_s))
        .collect();
    let session_list_title = body.session_list_title.and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.chars().take(160).collect())
        }
    });
    LlmSummaryPack {
        title: body.title,
        session_list_title,
        sections,
        action_items: body.action_items,
        key_timestamps,
        provider_used: body.provider_used,
        fallback_notice: body.fallback_notice,
    }
}

/// Calls the sidecar LLM route with recap controls from `settings` and per-session overrides.
pub fn summarize_transcript(
    base_url: &str,
    settings: &Settings,
    recap_template_id: &str,
    output_language: &str,
    detail_level: &str,
    transcript: &[TranscriptLineJson],
) -> Result<LlmSummaryPack, String> {
    if transcript.is_empty() {
        return Err("No transcript lines to summarize.".into());
    }

    let (provider, api_key) = resolve_provider_and_key(settings)?;
    let tpl_builtin = sidecar_builtin_template_id(recap_template_id);
    let template_extra_guidance: Option<String> = if tpl_builtin == "custom" {
        Some(custom_template_guidance(settings, recap_template_id)?)
    } else {
        format_builtin_template_contract(settings, recap_template_id)
    };

    let body = SummarizeRequestBody {
        transcript,
        template: tpl_builtin,
        provider: provider.as_str(),
        api_key: api_key.as_deref(),
        ollama_model: settings.ollama_model.trim(),
        ollama_host: settings.ollama_host.trim(),
        openrouter_model: settings.openrouter_model.trim(),
        output_language: output_language.trim(),
        detail_level: detail_level.trim(),
        extra_instructions: settings.summary_extra_instructions.trim(),
        template_extra_guidance: template_extra_guidance.as_deref(),
    };

    let url = format!("{}/summarize", base_url.trim_end_matches('/'));
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .post(&url)
        .json(&body)
        .send()
        .map_err(|e| format!("Sidecar summarize request failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let hint = text.trim();
        let short = if hint.len() > 480 {
            format!("{}…", &hint[..477])
        } else {
            hint.to_string()
        };
        return Err(format!("Sidecar summarize HTTP {status}: {short}"));
    }

    let parsed: SummarizeResponseBody = serde_json::from_str(&text).map_err(|e| {
        let clip: String = text.chars().take(320).collect();
        format!("Sidecar summarize JSON parse: {e} (body prefix: {clip})")
    })?;
    Ok(pack_response(parsed))
}
