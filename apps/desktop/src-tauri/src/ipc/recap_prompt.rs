//! Shared recap instructions for the AssemblyAI LLM Gateway. Sourced from
//! Markdown files under `apps/desktop/src-tauri/prompts/summarize/` and
//! embedded into the binary via `include_str!` at compile time.

#[must_use]
pub fn system_role_block() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/prompts/summarize/system_role.md"
    ))
}

#[must_use]
pub fn json_schema_instructions() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/prompts/summarize/json_contract.md"
    ))
}

#[must_use]
pub fn recap_user_turn_prefix_block() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/prompts/summarize/user_non_interactive.md"
    ))
}

const DETAIL_CONCISE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/detail_concise.md"
));
const DETAIL_STANDARD: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/detail_standard.md"
));
const DETAIL_DETAILED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/detail_detailed.md"
));

const TPL_MEETING: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/meeting.md"
));
const TPL_INTERVIEW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/interview.md"
));
const TPL_LECTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/lecture.md"
));
const TPL_STANDUP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/standup.md"
));
const TPL_BRAINSTORM: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/brainstorm.md"
));
const TPL_1ON1: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/1on1.md"
));
const TPL_CLIENT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/client.md"
));
const TPL_PRODUCT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/product.md"
));
const TPL_SALES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/sales.md"
));
const TPL_ENGINEERING: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/engineering.md"
));
const TPL_WEEKLY_SYNC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/prompts/summarize/template_guidance/weekly_sync.md"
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

    #[test]
    fn recap_contract_rejects_decorative_citations_and_preserves_late_topics() {
        let role = system_role_block();
        let json = json_schema_instructions();
        let meeting = builtin_template_notes("meeting");

        assert!(role.contains("A timestamp citation is necessary but never sufficient"));
        assert!(role.contains("A first-person conditional statement can be"));
        assert!(role.contains("A participant reporting"));
        assert!(role.contains("Do not invent a possible downstream impact"));
        assert!(role.contains("a late topic that remains unresolved"));
        assert!(json.contains("a valid timestamp attached to an invented consequence"));
        assert!(json.contains("beginning, middle, and final source spans"));
        assert!(meeting.contains("substantive topic near the end"));
    }
}
