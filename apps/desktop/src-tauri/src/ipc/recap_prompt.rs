//! Shared recap instructions for AssemblyAI LLM Gateway — sourced from the same Markdown files as the
//! Python sidecar (`apps/sidecar/lumen_ai/prompt_library/summarize/`).

#[must_use]
pub fn system_role_block() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/system_role.md"
    ))
}

#[must_use]
pub fn json_schema_instructions() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/json_contract.md"
    ))
}

#[must_use]
pub fn recap_user_turn_prefix_block() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/user_non_interactive.md"
    ))
}

const DETAIL_CONCISE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/detail_concise.md"
));
const DETAIL_STANDARD: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/detail_standard.md"
));
const DETAIL_DETAILED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/detail_detailed.md"
));

const TPL_MEETING: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/meeting.md"
));
const TPL_INTERVIEW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/interview.md"
));
const TPL_LECTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/lecture.md"
));
const TPL_STANDUP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/standup.md"
));
const TPL_BRAINSTORM: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/brainstorm.md"
));
const TPL_1ON1: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/1on1.md"
));
const TPL_CLIENT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/client.md"
));
const TPL_PRODUCT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/product.md"
));
const TPL_SALES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/sales.md"
));
const TPL_ENGINEERING: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/engineering.md"
));
const TPL_WEEKLY_SYNC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../apps/sidecar/lumen_ai/prompt_library/summarize/template_guidance/weekly_sync.md"
));

#[must_use]
pub fn builtin_template_notes(template_slug: &str) -> &'static str {
    match template_slug.trim() {
        "interview" => TPL_INTERVIEW,
        "lecture" => TPL_LECTURE,
        "standup" => TPL_STANDUP,
        "brainstorm" => TPL_BRAINSTORM,
        "1on1" => TPL_1ON1,
        "client" => TPL_CLIENT,
        "product" => TPL_PRODUCT,
        "sales" => TPL_SALES,
        "engineering" => TPL_ENGINEERING,
        "weekly_sync" => TPL_WEEKLY_SYNC,
        _ => TPL_MEETING,
    }
}

#[must_use]
pub fn detail_block(detail: &str) -> String {
    match detail.trim().to_ascii_lowercase().as_str() {
        "concise" => DETAIL_CONCISE.to_string(),
        "detailed" => DETAIL_DETAILED.to_string(),
        _ => DETAIL_STANDARD.to_string(),
    }
}

#[must_use]
pub fn language_instruction(iso639: &str) -> String {
    format!(
        "Write recap prose (titles, bullets, action items, timestamp labels) in the language identified by ISO-639 code `{}`. Preserve proper nouns.",
        iso639.trim()
    )
}

#[cfg(test)]
mod recap_prompt_tests {
    use super::*;

    #[test]
    fn builtin_template_notes_unknown_falls_back_to_meeting() {
        assert!(builtin_template_notes("unknown-slug").len() > 50);
        assert_eq!(
            builtin_template_notes("unknown-slug").len(),
            builtin_template_notes("meeting").len()
        );
    }

    #[test]
    fn builtin_template_notes_standup_distinct_from_meeting() {
        assert_ne!(
            builtin_template_notes("standup"),
            builtin_template_notes("meeting")
        );
    }

    #[test]
    fn detail_block_branches() {
        assert_ne!(detail_block("concise"), detail_block("detailed"));
        assert_eq!(detail_block("standard"), detail_block("STANDARD"));
        assert_eq!(detail_block("weird"), detail_block("standard"));
    }

    #[test]
    fn language_instruction_embeds_iso_code() {
        let s = language_instruction("bn");
        assert!(s.contains("`bn`"));
    }
}
