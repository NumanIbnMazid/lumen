//! Where a sentence ends — one definition, for every caller (LUM-0283).
//!
//! There were three. `export.rs` carried the correct table (LUM-0278), the
//! TypeScript display layer carried its twin (`transcriptTurns.ts`), and
//! `model_transcript.rs` carried an ASCII-only third that matched `.`, `!` and
//! `?` and nothing else — the same defect LUM-0252 had already fixed on the TS
//! side. That third copy gated the only condition under which an over-long
//! recap turn may split, so for a non-Latin script a turn could never split:
//! measured on identical input, Latin produced 3 turns of at most 399
//! characters and Bengali produced 1 turn of 629.
//!
//! The lesson is in `export.rs`'s own comment, which kept its predicate private
//! "so no caller elsewhere can grow a second, drifting definition" — while a
//! second one already existed a few files away. Privacy did not prevent drift;
//! only a shared definition does.

/// Terminal punctuation, kept in step with `SENTENCE_TERMINATORS` in
/// `transcriptTurns.ts` so the app, its exports and its recap all agree.
///
/// `…` is deliberately excluded: an ellipsis ends a sentence sometimes and
/// trails off mid-thought at least as often, and calling a trailing-off row
/// complete is the same defect pointed the other way.
pub(crate) const SENTENCE_TERMINATORS: [char; 13] = [
    '.', '!', '?',
    '\u{0964}', // । Devanagari danda — Bengali, Hindi, Nepali, Marathi, Sanskrit
    '\u{0965}', // ॥ double danda
    '\u{3002}', // 。 ideographic full stop — Chinese, Japanese
    '\u{FF01}', // ！ fullwidth exclamation
    '\u{FF1F}', // ？ fullwidth question
    '\u{FF0E}', // ． fullwidth full stop
    '\u{061F}', // ؟ Arabic question mark
    '\u{06D4}', // ۔ Arabic full stop — Urdu
    '\u{0589}', // ։ Armenian full stop
    '\u{1362}', // ። Ethiopic full stop
];

/// Closing punctuation allowed to trail a terminator — a quoted sentence still
/// ends. Whitespace may precede it, because French puts a space inside the
/// closing guillemet: `nous l'avons envoyé. »`.
pub(crate) const SENTENCE_TRAILERS: [char; 7] = [
    '"', '\'', '\u{201D}', '\u{2019}', '\u{300D}', '\u{FF09}', '\u{00BB}',
];

/// Does this text end on a finished sentence?
pub(crate) fn ends_sentence(text: &str) -> bool {
    let trimmed = text.trim_end();
    let body = match trimmed.chars().next_back() {
        Some(last) if SENTENCE_TRAILERS.contains(&last) => {
            trimmed[..trimmed.len() - last.len_utf8()].trim_end()
        }
        _ => trimmed,
    };
    body.chars()
        .next_back()
        .is_some_and(|last| SENTENCE_TERMINATORS.contains(&last))
}

#[cfg(test)]
mod tests {
    use super::ends_sentence;

    #[test]
    fn accepts_a_latin_ending() {
        assert!(ends_sentence("Done."));
        assert!(ends_sentence("Really?"));
        assert!(ends_sentence("\u{201C}Done.\u{201D}"));
        assert!(ends_sentence("nous l'avons envoy\u{e9}. \u{bb}"));
    }

    #[test]
    fn accepts_the_endings_the_ascii_only_copy_could_not_see() {
        // Each of these ended a sentence in a language this app supports, and
        // the pre-LUM-0283 predicate in model_transcript.rs said none of them
        // did — which is why a Bengali recap turn could never split.
        assert!(
            ends_sentence("\u{995}\u{9930}\u{9c7}\u{964}"),
            "Devanagari danda"
        );
        assert!(
            ends_sentence("\u{936}\u{94d}\u{932}\u{94b}\u{915}\u{965}"),
            "double danda"
        );
        assert!(
            ends_sentence("\u{4f60}\u{597d}\u{3002}"),
            "ideographic full stop"
        );
        assert!(ends_sentence("\u{c8}\u{ff01}"), "fullwidth exclamation");
        assert!(
            ends_sentence("\u{643}\u{64a}\u{641}\u{61f}"),
            "Arabic question mark"
        );
        assert!(
            ends_sentence("\u{6a9}\u{6cc}\u{627}\u{6d4}"),
            "Urdu full stop"
        );
    }

    #[test]
    fn refuses_an_unfinished_ending() {
        assert!(!ends_sentence("and then we"));
        assert!(
            !ends_sentence("trailing off\u{2026}"),
            "an ellipsis is not an ending"
        );
        assert!(!ends_sentence(""));
    }
}
