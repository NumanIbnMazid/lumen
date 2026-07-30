//! Transcript line helpers for recap — shared by Speechmatics batch output
//! and the AssemblyAI LLM Gateway. Built-in template contract text is
//! embedded from `apps/desktop/meeting-intelligence/recap_builtin_manifest.json`.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::model_transcript::{coalesce_model_transcript, ModelTranscriptFragment};

use super::settings::{Settings, SummaryCustomTemplate, SummaryCustomTemplateSection};

#[derive(Debug, Clone, Serialize)]
pub struct TranscriptLineJson {
    pub speaker_label: String,
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestSectionRow {
    group: String,
    title: String,
    #[serde(default)]
    details: String,
    required: bool,
    max_words: usize,
    empty_behavior: String,
    evidence_policy: String,
}

#[derive(Debug, Clone)]
pub struct RecapSectionContract {
    pub title: String,
    pub required: bool,
    pub max_words: usize,
    pub empty_behavior: String,
    pub evidence_policy: String,
}

static RECAP_BUILTIN_MANIFEST: OnceLock<HashMap<String, Vec<ManifestSectionRow>>> = OnceLock::new();

fn recap_builtin_manifest() -> &'static HashMap<String, Vec<ManifestSectionRow>> {
    RECAP_BUILTIN_MANIFEST.get_or_init(|| {
        const RAW: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../meeting-intelligence/recap_builtin_manifest.json"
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
        "When a section has no supported content, use an empty string unless its hint explicitly requires a visible `Not discussed` field. Never fill an empty section with generic advice or plausible completion.".to_string(),
        "Every listed section object marked required is required in the JSON shape. Obey each section's word maximum and empty-evidence behavior. These are maximums, not targets.".to_string(),
        "Every factual claim, decision, action, risk, number, date, owner, deadline, or quotation inside a section must carry narrow transcript evidence. Unsupported content must be omitted.".to_string(),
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
            "{}. Category \"{}\" → `title` must be exactly: \"{}\"; required: {}; maximum: {} words; empty evidence: {}; evidence policy: {}{}",
            i + 1,
            gdisp,
            r.title,
            r.required,
            r.max_words,
            r.empty_behavior,
            r.evidence_policy,
            hint
        ));
    }
    lines.join("\n")
}

/// Machine-readable form of the same immutable contract embedded in the prompt.
/// The provider response validator consumes this before any generated recap is stored.
#[must_use]
pub fn builtin_template_section_contract(
    recap_desktop_id: &str,
) -> Option<Vec<RecapSectionContract>> {
    let id = recap_desktop_id.trim();
    if id.starts_with("custom:") {
        return None;
    }
    let canonical = crate::db::sanitize_recap_template_id(id);
    recap_builtin_manifest().get(&canonical).map(|rows| {
        rows.iter()
            .map(|row| RecapSectionContract {
                title: row.title.clone(),
                required: row.required,
                max_words: row.max_words,
                empty_behavior: row.empty_behavior.clone(),
                evidence_policy: row.evidence_policy.clone(),
            })
            .collect()
    })
}

/// Exact immutable section contract for built-in desktop template ids and aliases.
/// Personal templates use `custom:<id>` and take the separate structured path.
#[must_use]
pub fn format_builtin_template_contract(
    _settings: &Settings,
    recap_desktop_id: &str,
) -> Option<String> {
    let id = recap_desktop_id.trim();
    if id.starts_with("custom:") {
        return None;
    }
    let canonical = crate::db::sanitize_recap_template_id(id);
    let rows = recap_builtin_manifest().get(&canonical)?;
    Some(format_manifest_contract(rows))
}

#[expect(
    clippy::type_complexity,
    reason = "the tuple is the provider-neutral transcript segment interchange shape"
)]
pub fn transcript_lines_from_segments(
    segments: Vec<(i64, i64, String, Option<String>, Option<String>)>,
) -> Vec<TranscriptLineJson> {
    coalesce_model_transcript(segments.into_iter().map(
        |(start_ms, end_ms, text, raw_speaker_id, _asr_lang)| ModelTranscriptFragment {
            raw_speaker_id,
            text,
            start_ms,
            end_ms,
        },
    ))
    .into_iter()
    .map(|turn| TranscriptLineJson {
        speaker_label: turn
            .raw_speaker_id
            .filter(|speaker| !speaker.trim().is_empty())
            .unwrap_or_else(|| "Speaker".to_string()),
        text: turn.text,
        start_s: turn.start_ms as f64 / 1000.0,
        end_s: turn.end_ms as f64 / 1000.0,
    })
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
        "meeting" | "smart_recap" | "meeting_minutes" | "retrospective" | "executive_review" => {
            "meeting"
        }
        "interview" | "candidate_interview" | "user_research" => "interview",
        "lecture" | "training_lecture" => "lecture",
        "standup" | "daily_standup" | "team_sync" => "standup",
        "brainstorm" | "brainstorm_workshop" => "brainstorm",
        "1on1" | "coaching" | "one_on_one" => "1on1",
        "client" | "client_meeting" | "client_call" | "customer_discovery" => "client",
        "product" | "product_demo" | "project_review" => "product",
        "sales" | "sales_discovery" => "sales",
        "engineering"
        | "technical_product_meeting"
        | "product_meeting"
        | "design_engineering_review"
        | "incident_postmortem" => "engineering",
        "weekly_sync" => "weekly_sync",
        _ => "meeting",
    }
}

#[cfg(test)]
mod recap_summary_unit_tests {
    use super::{
        format_builtin_template_contract, recap_builtin_template_id,
        transcript_lines_from_segments, transcript_lines_to_timestamped_transcript,
        TranscriptLineJson,
    };
    use crate::ipc::settings::{Settings, SummaryCustomTemplate};

    #[test]
    fn recap_builtin_maps_daily_standup_and_custom() {
        assert_eq!(recap_builtin_template_id("daily_standup"), "standup");
        assert_eq!(recap_builtin_template_id("smart_recap"), "meeting");
        assert_eq!(
            recap_builtin_template_id("candidate_interview"),
            "interview"
        );
        assert_eq!(
            recap_builtin_template_id("incident_postmortem"),
            "engineering"
        );
        assert_eq!(recap_builtin_template_id("custom:x"), "custom");
        assert_eq!(recap_builtin_template_id("sales_discovery"), "sales");
    }

    #[test]
    fn builtins_and_aliases_always_use_the_immutable_manifest_contract() {
        let settings = Settings {
            summary_custom_templates: vec![SummaryCustomTemplate {
                id: "smart_recap".into(),
                name: "Edited".into(),
                icon: "flag".into(),
                created_by: "lumen".into(),
                session_context: "legacy".into(),
                sections: vec![],
                instructions: "IGNORE THE MANIFEST".into(),
            }],
            ..Settings::default()
        };
        let canonical = format_builtin_template_contract(&settings, "smart_recap").unwrap();
        let alias = format_builtin_template_contract(&settings, "meeting").unwrap();
        assert_eq!(canonical, alias);
        assert!(canonical.contains("`title` must be exactly: \"At a glance\""));
        assert!(canonical.contains("maximum: 120 words"));
        assert!(canonical.contains("evidence policy: all-factual-claims"));
        assert!(!canonical.contains("IGNORE THE MANIFEST"));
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
    fn batch_recap_lines_coalesce_only_the_same_raw_speaker() {
        let lines = transcript_lines_from_segments(vec![
            (0, 400, "Marketing owns".into(), Some("S1".into()), None),
            (
                500,
                900,
                "the user research.".into(),
                Some("S1".into()),
                None,
            ),
            (910, 1_200, "Agreed.".into(), Some("S2".into()), None),
        ]);

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].speaker_label, "S1");
        assert_eq!(lines[0].text, "Marketing owns the user research.");
        assert_eq!(lines[0].start_s, 0.0);
        assert_eq!(lines[0].end_s, 0.9);
        assert_eq!(lines[1].speaker_label, "S2");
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
