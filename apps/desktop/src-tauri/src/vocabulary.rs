//! The custom vocabulary library (LUM-0251).
//!
//! Every vendor here accepts a biasing hint and Lumen sent none of them, so
//! product names, colleagues, acronyms and internal jargon were guessed from
//! acoustics alone every meeting — and each wrong guess also poisoned the recap
//! built on top of it.
//!
//! This module is the part with no I/O in it: what counts as a usable term, and
//! what each vendor's parameter should contain. Kept pure so the limits can be
//! tested, because the failure mode here is quiet. A list that is too long is
//! truncated or rejected by the vendor, and the feature then does nothing at all
//! while appearing to be on.
//!
//! # Privacy
//!
//! A vocabulary is a list of the user's colleagues, customers and internal
//! project names — among the most identifying data in the product. Nothing here
//! logs a term, and nothing here should ever be added that does. Counts are
//! safe to report; contents are not. Sending them to a vendor is a real
//! disclosure and is the user's decision, not a default.

use serde::{Deserialize, Serialize};

/// Terms shorter than this bias toward common words and cause the recogniser to
/// hear them where they were not said. "AI" is a real term; "a" is not.
const MIN_TERM_CHARS: usize = 2;

/// Long enough for "Northwind Traders Migration Programme", short enough that a
/// pasted paragraph cannot become one term.
const MAX_TERM_CHARS: usize = 64;

/// Conservative per-vendor ceilings.
///
/// These are **our** limits, not transcriptions of each vendor's documented
/// maximum, which is not verifiable from here. They are deliberately low: a
/// larger library raises false positives (the recogniser hearing a term nobody
/// said), so the ceiling is a product decision as much as a protocol one. If a
/// vendor's real ceiling turns out to be lower, that is a bug to fix with a
/// measurement, not a number to guess upward.
const SONIOX_MAX_TERMS: usize = 100;
const SPEECHMATICS_MAX_TERMS: usize = 200;
// Not test scaffolding: this and `elevenlabs_keyterms` are finished, tested
// production code with no caller yet, because ElevenLabs configures a realtime
// session through URL query parameters and the exact keyterms parameter could
// not be verified (LUM-0251). Guessing it either does nothing silently or
// breaks transcription outright. `allow` rather than `cfg(test)` so the next
// person sees code awaiting a caller, not a test helper.
#[allow(dead_code)]
const ELEVENLABS_MAX_TERMS: usize = 100;

/// Soniox takes free text, so cap the whole payload as well as the term count.
const SONIOX_MAX_CONTEXT_CHARS: usize = 8_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VocabularyTerm {
    pub term: String,
    /// Optional pronunciations, for a term the recogniser cannot reach from its
    /// spelling ("Numan" heard as "new man"). Empty is the common case.
    #[serde(default)]
    pub sounds_like: Vec<String>,
}

/// What was actually sent, so the caller can tell the user when their library
/// outgrew what a vendor will accept. Silent truncation is the failure this
/// exists to prevent: it looks identical to the feature working.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VocabularyPayload<T> {
    pub payload: Option<T>,
    pub included: usize,
    pub dropped: usize,
}

impl<T> VocabularyPayload<T> {
    fn none() -> Self {
        Self {
            payload: None,
            included: 0,
            dropped: 0,
        }
    }

    pub fn truncated(&self) -> bool {
        self.dropped > 0
    }
}

/// Fold a raw user-typed term into the one form we store and send, or reject it.
///
/// Rejects rather than silently repairs, because a term the user cannot see the
/// effect of is worse than one they were told was unusable.
pub fn normalize_term(raw: &str) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().any(|c| c.is_control()) {
        return None;
    }
    let chars = collapsed.chars().count();
    if !(MIN_TERM_CHARS..=MAX_TERM_CHARS).contains(&chars) {
        return None;
    }
    // A term with no letter or digit anywhere biases nothing and is almost
    // always a paste accident.
    if !collapsed.chars().any(|c| c.is_alphanumeric()) {
        return None;
    }
    Some(collapsed)
}

/// Normalize, drop the unusable, and remove case-insensitive duplicates while
/// keeping the user's original ordering and spelling of the first occurrence.
pub fn usable_terms(terms: &[VocabularyTerm]) -> Vec<VocabularyTerm> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for entry in terms {
        let Some(term) = normalize_term(&entry.term) else {
            continue;
        };
        let key = term.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let sounds_like = entry
            .sounds_like
            .iter()
            .filter_map(|alt| normalize_term(alt))
            .collect();
        out.push(VocabularyTerm { term, sounds_like });
    }
    out
}

/// Soniox `context`: free text listing the terms to expect.
pub fn soniox_context(terms: &[VocabularyTerm]) -> VocabularyPayload<String> {
    let usable = usable_terms(terms);
    if usable.is_empty() {
        return VocabularyPayload::none();
    }
    let total = usable.len();
    let mut included = 0usize;
    let mut context = String::new();
    for entry in usable.iter().take(SONIOX_MAX_TERMS) {
        let candidate_len = entry.term.chars().count() + 2;
        if context.chars().count() + candidate_len > SONIOX_MAX_CONTEXT_CHARS {
            break;
        }
        if !context.is_empty() {
            context.push_str(", ");
        }
        context.push_str(&entry.term);
        included += 1;
    }
    if included == 0 {
        return VocabularyPayload::none();
    }
    VocabularyPayload {
        payload: Some(context),
        included,
        dropped: total - included,
    }
}

/// Speechmatics `additional_vocab`: objects carrying an optional `sounds_like`.
pub fn speechmatics_additional_vocab(
    terms: &[VocabularyTerm],
) -> VocabularyPayload<serde_json::Value> {
    let usable = usable_terms(terms);
    if usable.is_empty() {
        return VocabularyPayload::none();
    }
    let total = usable.len();
    let kept: Vec<serde_json::Value> = usable
        .iter()
        .take(SPEECHMATICS_MAX_TERMS)
        .map(|entry| {
            if entry.sounds_like.is_empty() {
                serde_json::json!({ "content": entry.term })
            } else {
                serde_json::json!({
                    "content": entry.term,
                    "sounds_like": entry.sounds_like,
                })
            }
        })
        .collect();
    let included = kept.len();
    VocabularyPayload {
        payload: Some(serde_json::Value::Array(kept)),
        included,
        dropped: total - included,
    }
}

/// ElevenLabs `keyterms`: plain strings, no pronunciation channel.
#[allow(dead_code)]
pub fn elevenlabs_keyterms(terms: &[VocabularyTerm]) -> VocabularyPayload<Vec<String>> {
    let usable = usable_terms(terms);
    if usable.is_empty() {
        return VocabularyPayload::none();
    }
    let total = usable.len();
    let kept: Vec<String> = usable
        .iter()
        .take(ELEVENLABS_MAX_TERMS)
        .map(|entry| entry.term.clone())
        .collect();
    let included = kept.len();
    VocabularyPayload {
        payload: Some(kept),
        included,
        dropped: total - included,
    }
}

/// The block appended to a recap prompt so the summary spells what the
/// transcript now gets right. Without this the recap keeps re-misspelling terms
/// the transcription just fixed.
pub fn recap_prompt_block(terms: &[VocabularyTerm]) -> Option<String> {
    let usable = usable_terms(terms);
    if usable.is_empty() {
        return None;
    }
    let listed = usable
        .iter()
        .take(SPEECHMATICS_MAX_TERMS)
        .map(|entry| entry.term.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "These names and terms belong to this meeting's domain. Spell them exactly \
         as written here when they appear, and never introduce one that was not \
         said: {listed}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(t: &str) -> VocabularyTerm {
        VocabularyTerm {
            term: t.to_string(),
            sounds_like: Vec::new(),
        }
    }

    #[test]
    fn a_single_letter_is_rejected_because_it_biases_common_words() {
        assert_eq!(normalize_term("a"), None);
        assert_eq!(normalize_term("I"), None);
        assert_eq!(normalize_term("AI"), Some("AI".to_string()));
    }

    #[test]
    fn whitespace_is_collapsed_not_preserved() {
        assert_eq!(
            normalize_term("  Northwind   Traders \n"),
            Some("Northwind Traders".to_string())
        );
    }

    #[test]
    fn a_pasted_paragraph_cannot_become_one_term() {
        assert_eq!(normalize_term(&"word ".repeat(50)), None);
    }

    #[test]
    fn punctuation_only_and_control_characters_are_rejected() {
        assert_eq!(normalize_term("---"), None);
        assert_eq!(normalize_term("!!!"), None);
        assert_eq!(normalize_term("bad\u{0}term"), None);
    }

    #[test]
    fn duplicates_are_folded_case_insensitively_keeping_the_first_spelling() {
        let usable = usable_terms(&[term("Contoso"), term("contoso"), term("CONTOSO")]);
        assert_eq!(usable.len(), 1);
        assert_eq!(usable[0].term, "Contoso");
    }

    #[test]
    fn an_empty_library_sends_nothing_at_all() {
        // Not an empty string or empty array — the parameter must be absent, so
        // a user with no vocabulary gets exactly today's behaviour.
        assert_eq!(soniox_context(&[]).payload, None);
        assert_eq!(speechmatics_additional_vocab(&[]).payload, None);
        assert_eq!(elevenlabs_keyterms(&[]).payload, None);
        assert_eq!(recap_prompt_block(&[]), None);
    }

    #[test]
    fn a_library_of_only_unusable_terms_also_sends_nothing() {
        let junk = vec![term("a"), term("-"), term("")];
        assert_eq!(soniox_context(&junk).payload, None);
        assert_eq!(elevenlabs_keyterms(&junk).payload, None);
    }

    /// The failure this module exists to prevent: a list too long for the vendor
    /// is cut down, and the caller can see that it was.
    #[test]
    fn an_oversized_library_reports_what_it_dropped() {
        let many: Vec<VocabularyTerm> = (0..500).map(|i| term(&format!("Term{i:04}"))).collect();

        let soniox = soniox_context(&many);
        assert_eq!(soniox.included, SONIOX_MAX_TERMS);
        assert_eq!(soniox.dropped, 500 - SONIOX_MAX_TERMS);
        assert!(soniox.truncated());

        let sm = speechmatics_additional_vocab(&many);
        assert_eq!(sm.included, SPEECHMATICS_MAX_TERMS);
        assert_eq!(sm.dropped, 500 - SPEECHMATICS_MAX_TERMS);

        let el = elevenlabs_keyterms(&many);
        assert_eq!(el.included, ELEVENLABS_MAX_TERMS);
        assert_eq!(el.dropped, 500 - ELEVENLABS_MAX_TERMS);
    }

    #[test]
    fn a_library_within_every_limit_reports_no_drops() {
        let few: Vec<VocabularyTerm> = (0..20).map(|i| term(&format!("Term{i:02}"))).collect();
        for truncated in [
            soniox_context(&few).truncated(),
            speechmatics_additional_vocab(&few).truncated(),
            elevenlabs_keyterms(&few).truncated(),
        ] {
            assert!(!truncated);
        }
    }

    #[test]
    fn soniox_context_is_bounded_by_characters_as_well_as_count() {
        // Sixty terms of maximum length would blow the character budget long
        // before the term ceiling.
        let long = "N".repeat(MAX_TERM_CHARS);
        let many: Vec<VocabularyTerm> = (0..SONIOX_MAX_TERMS)
            .map(|i| term(&format!("{i:03}{long}")[..MAX_TERM_CHARS]))
            .collect();
        let built = soniox_context(&many);
        let text = built.payload.expect("some terms fit");
        assert!(
            text.chars().count() <= SONIOX_MAX_CONTEXT_CHARS,
            "context is {} chars",
            text.chars().count()
        );
    }

    #[test]
    fn speechmatics_carries_pronunciations_and_omits_the_key_when_there_are_none() {
        let terms = vec![
            VocabularyTerm {
                term: "Numan".to_string(),
                sounds_like: vec!["new man".to_string()],
            },
            term("Contoso"),
        ];
        let value = speechmatics_additional_vocab(&terms).payload.unwrap();
        let arr = value.as_array().unwrap();
        assert_eq!(arr[0]["content"], "Numan");
        assert_eq!(arr[0]["sounds_like"][0], "new man");
        assert!(
            arr[1].get("sounds_like").is_none(),
            "a term with no pronunciation must not send an empty one"
        );
    }

    #[test]
    fn an_unusable_pronunciation_is_dropped_without_dropping_its_term() {
        let terms = vec![VocabularyTerm {
            term: "Contoso".to_string(),
            sounds_like: vec!["x".to_string(), "con toe so".to_string()],
        }];
        let usable = usable_terms(&terms);
        assert_eq!(usable[0].term, "Contoso");
        assert_eq!(usable[0].sounds_like, vec!["con toe so".to_string()]);
    }

    #[test]
    fn the_recap_block_tells_the_model_not_to_invent_terms() {
        let block = recap_prompt_block(&[term("Contoso")]).unwrap();
        assert!(block.contains("Contoso"));
        assert!(
            block.contains("never introduce one that was not said"),
            "biasing a summary toward terms invites exactly that failure"
        );
    }
}
