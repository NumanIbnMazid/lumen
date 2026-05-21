//! Transcript line helpers for recap — shared by Speechmatics batch output
//! and the AssemblyAI LLM Gateway. Built-in template contract text is
//! embedded from `apps/desktop/src-tauri/prompts/recap_builtin_manifest.json`.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::settings::{Settings, SummaryCustomTemplate, SummaryCustomTemplateSection};

#[derive(Debug, Clone, Serialize)]
pub struct TranscriptLineJson {
    pub speaker_label: String,
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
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
            "/prompts/recap_builtin_manifest.json"
        ));
        serde_json::from_str(RAW).expect("parse recap_builtin_manifest.json")
    })
}

/// Bare built-in ids (`meeting`, `interview`, …) from the desktop catalog/manifest.
pub fn is_builtin_recap_template_id(id: &str) -> bool {
    let id = id.trim();
    if id.is_empty() || id.starts_with("default-edit:") {
        return false;
    }
    recap_builtin_manifest().contains_key(id)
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
/// Prefers per-user stored rows (bare id), then legacy `default-edit:<id>` overrides, then manifest.
#[must_use]
pub fn format_builtin_template_contract(
    settings: &Settings,
    recap_desktop_id: &str,
) -> Option<String> {
    let id = recap_desktop_id.trim();
    if id.starts_with("custom:") {
        return None;
    }
    if let Some(t) = settings
        .summary_custom_templates
        .iter()
        .find(|x| x.id == id)
    {
        if let Some(contract) = builtin_contract_from_stored_template(t) {
            return Some(contract);
        }
    }
    let override_id = format!("default-edit:{id}");
    if let Some(t) = settings
        .summary_custom_templates
        .iter()
        .find(|x| x.id == override_id)
    {
        if let Some(contract) = builtin_contract_from_stored_template(t) {
            return Some(contract);
        }
    }
    let rows = recap_builtin_manifest().get(id)?;
    Some(format_manifest_contract(rows))
}

fn builtin_contract_from_stored_template(t: &SummaryCustomTemplate) -> Option<String> {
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
    None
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

/// Session context + grouped section list for LLM prompts.
/// Keep semantics aligned with `buildInstructions` in `apps/desktop/src/lib/summaryTemplateCatalog.ts`
/// (Vitest + `apps/desktop/fixtures/recap-template-contract-fixtures.json` golden cases).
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

/// Maps persisted recap template ids to prompt-library template slugs.
pub fn recap_builtin_template_id(recap_template_id: &str) -> &'static str {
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

#[cfg(test)]
mod recap_summary_unit_tests {
    use super::{
        recap_builtin_template_id, transcript_lines_from_segments,
        transcript_lines_to_timestamped_transcript, TranscriptLineJson,
    };

    #[test]
    fn recap_builtin_maps_daily_standup_and_custom() {
        assert_eq!(recap_builtin_template_id("daily_standup"), "standup");
        assert_eq!(recap_builtin_template_id("custom:x"), "custom");
        assert_eq!(recap_builtin_template_id("sales_discovery"), "sales");
    }

    #[test]
    fn transcript_lines_skips_empty_text() {
        let lines = transcript_lines_from_segments(vec![
            (
                0_i64,
                1000_i64,
                "Hello".to_string(),
                Some("SPK".into()),
                None,
            ),
            (
                1000_i64,
                2000_i64,
                "   ".to_string(),
                Some("SPK".into()),
                None,
            ),
        ]);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello");
    }

    #[test]
    fn transcript_timestamp_format_round_trips_content() {
        let json = vec![TranscriptLineJson {
            speaker_label: "A".into(),
            text: "Hi.".into(),
            start_s: 65.0,
            end_s: 66.0,
        }];
        let s = transcript_lines_to_timestamped_transcript(&json);
        assert!(s.contains("[01:05]"));
        assert!(s.contains("A: Hi."));
    }
}

#[cfg(test)]
mod recap_template_contract_fixture_tests {
    use super::build_instructions_from_custom_template;
    use crate::ipc::settings::SummaryCustomTemplate;

    const RAW_FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fixtures/recap-template-contract-fixtures.json"
    ));

    #[test]
    fn build_instructions_match_ts_golden_fixture() {
        let root: serde_json::Value =
            serde_json::from_str(RAW_FIXTURE).expect("parse recap-template-contract-fixtures.json");
        let cases = root["buildInstructionsGolden"]
            .as_array()
            .expect("buildInstructionsGolden array");
        for case in cases {
            let tmpl: SummaryCustomTemplate =
                serde_json::from_value(case["template"].clone()).expect("deserialize template");
            let expected = case["expected"].as_str().expect("expected string");
            let actual = build_instructions_from_custom_template(&tmpl);
            assert_eq!(
                actual,
                expected,
                "fixture id {:?}",
                case["id"].as_str().unwrap_or("?")
            );
        }
    }
}
