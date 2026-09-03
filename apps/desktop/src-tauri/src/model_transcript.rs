//! Shared transcript-turn shaping for model-facing recap and Assistant context.

use crate::db::TranscriptSegmentRow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelTranscriptFragment {
    pub raw_speaker_id: Option<String>,
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelTranscriptTurn {
    pub raw_speaker_id: Option<String>,
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

const MODEL_TURN_PAUSE_MS: i64 = 1_500;
const MODEL_TURN_MAX_CHARS: usize = 360;

/// Where a sentence ends, from the one definition every caller shares
/// (`crate::sentence`). This used to be an ASCII-only copy matching `.`, `!`
/// and `?` alone, which meant an over-long turn in any non-Latin script could
/// never reach its split condition — measured, a Bengali turn grew to 629
/// characters where the identical Latin input produced three turns of at most
/// 399 (LUM-0283).
use crate::sentence::ends_sentence as ends_natural_sentence;

#[must_use]
pub fn coalesce_model_transcript(
    fragments: impl IntoIterator<Item = ModelTranscriptFragment>,
) -> Vec<ModelTranscriptTurn> {
    let mut turns: Vec<ModelTranscriptTurn> = Vec::new();

    for fragment in fragments {
        let text = fragment.text.trim();
        if text.is_empty() {
            continue;
        }

        let starts_new_turn = turns.last().is_none_or(|current| {
            current.raw_speaker_id != fragment.raw_speaker_id
                || (fragment.start_ms > current.end_ms
                    && fragment.start_ms - current.end_ms > MODEL_TURN_PAUSE_MS)
                || (current.text.chars().count() >= MODEL_TURN_MAX_CHARS
                    && ends_natural_sentence(&current.text))
        });

        if starts_new_turn {
            turns.push(ModelTranscriptTurn {
                raw_speaker_id: fragment.raw_speaker_id,
                text: text.to_string(),
                start_ms: fragment.start_ms,
                end_ms: fragment.end_ms,
            });
            continue;
        }

        let current = turns
            .last_mut()
            .expect("a continuation always has an existing transcript turn");
        current.text.push(' ');
        current.text.push_str(text);
        current.end_ms = current.end_ms.max(fragment.end_ms);
    }

    turns
}

#[must_use]
pub fn coalesce_db_transcript(segments: &[TranscriptSegmentRow]) -> Vec<ModelTranscriptTurn> {
    coalesce_model_transcript(segments.iter().map(|segment| ModelTranscriptFragment {
        raw_speaker_id: segment.speaker_id.clone(),
        text: segment.text.clone(),
        start_ms: segment.start_ms,
        end_ms: segment.end_ms,
    }))
}

#[cfg(test)]
mod tests {
    use super::{coalesce_model_transcript, ModelTranscriptFragment, ModelTranscriptTurn};

    /// LUM-0283. An over-long turn may split only at a sentence end, so a
    /// predicate that cannot see one keeps the turn growing forever. Same
    /// fragment count, same shape, different script: before the shared
    /// predicate, Latin produced 3 turns of at most 399 characters and Bengali
    /// produced 1 of 629.
    #[test]
    fn an_over_long_turn_splits_in_a_non_latin_script_too() {
        fn frags(sentence: &str) -> Vec<ModelTranscriptFragment> {
            (0..30)
                .map(|i| ModelTranscriptFragment {
                    raw_speaker_id: Some("s1".into()),
                    text: sentence.to_string(),
                    // Contiguous, so the pause rule never fires and the length
                    // rule is the only thing that can split the turn.
                    start_ms: i as i64 * 1_000,
                    end_ms: i as i64 * 1_000 + 900,
                })
                .collect()
        }
        let longest = |turns: &[ModelTranscriptTurn]| {
            turns
                .iter()
                .map(|t| t.text.chars().count())
                .max()
                .unwrap_or(0)
        };

        let latin = coalesce_model_transcript(frags("This is a sentence of some length here."));
        // "সে একটি বাক্য বলেছি।" — ends on a Devanagari danda.
        let bengali = coalesce_model_transcript(frags(
            "\u{9b8}\u{9c7} \u{98f}\u{995}\u{99f}\u{9bf} \u{9ac}\u{9be}\u{995}\u{9cd}\u{9af} \u{9ac}\u{9b2}\u{9c7}\u{99b}\u{9bf}\u{964}",
        ));

        assert!(latin.len() > 1, "the Latin control must split");
        assert!(
            bengali.len() > 1,
            "a danda ends a sentence: the turn must split, got {} turn(s) of {} chars",
            bengali.len(),
            longest(&bengali)
        );
        assert!(
            longest(&bengali) < 629,
            "the turn must stop growing past the limit, got {} chars",
            longest(&bengali)
        );
    }

    fn fragment(
        speaker: Option<&str>,
        start_ms: i64,
        end_ms: i64,
        text: &str,
    ) -> ModelTranscriptFragment {
        ModelTranscriptFragment {
            raw_speaker_id: speaker.map(str::to_string),
            text: text.to_string(),
            start_ms,
            end_ms,
        }
    }

    #[test]
    fn joins_adjacent_fragments_for_the_same_raw_speaker() {
        let turns = coalesce_model_transcript([
            fragment(Some("A1"), 1_000, 1_250, "We chose"),
            fragment(Some("A1"), 1_700, 2_200, "the universal remote."),
        ]);

        assert_eq!(
            turns,
            vec![ModelTranscriptTurn {
                raw_speaker_id: Some("A1".to_string()),
                text: "We chose the universal remote.".to_string(),
                start_ms: 1_000,
                end_ms: 2_200,
            }]
        );
    }

    #[test]
    fn never_merges_distinct_raw_speakers_that_may_share_a_safe_label() {
        let turns = coalesce_model_transcript([
            fragment(Some("A17"), 1_000, 1_250, "Marketing owns"),
            fragment(Some("A18"), 1_260, 1_700, "the user research."),
        ]);

        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].raw_speaker_id.as_deref(), Some("A17"));
        assert_eq!(turns[1].raw_speaker_id.as_deref(), Some("A18"));
    }

    #[test]
    fn splits_the_same_speaker_after_a_real_pause_but_not_at_the_boundary() {
        let turns = coalesce_model_transcript([
            fragment(Some("A1"), 0, 1_000, "First"),
            fragment(Some("A1"), 2_500, 2_800, "boundary"),
            fragment(Some("A1"), 4_301, 4_600, "new turn"),
        ]);

        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].text, "First boundary");
        assert_eq!(turns[1].text, "new turn");
    }

    #[test]
    fn splits_a_long_turn_only_after_a_natural_sentence_boundary() {
        let long_sentence = format!("{}.", "a".repeat(360));
        let long_unfinished = "b".repeat(361);
        let turns = coalesce_model_transcript([
            fragment(Some("A1"), 0, 1_000, &long_sentence),
            fragment(Some("A1"), 1_100, 1_300, "Next sentence."),
            fragment(Some("A2"), 2_000, 2_500, &long_unfinished),
            fragment(Some("A2"), 2_600, 3_000, "still same turn"),
        ]);

        assert_eq!(turns.len(), 3);
        assert_eq!(turns[0].text, long_sentence);
        assert_eq!(turns[1].text, "Next sentence.");
        assert_eq!(turns[2].text, format!("{long_unfinished} still same turn"));
    }

    #[test]
    fn skips_blank_fragments_without_losing_text_or_time_bounds() {
        let turns = coalesce_model_transcript([
            fragment(None, 100, 150, "  "),
            fragment(None, 200, 900, "  price "),
            fragment(None, 850, 1_200, " is €25  "),
        ]);

        assert_eq!(
            turns,
            vec![ModelTranscriptTurn {
                raw_speaker_id: None,
                text: "price is €25".to_string(),
                start_ms: 200,
                end_ms: 1_200,
            }]
        );
    }

    #[test]
    fn overlapping_fragments_never_move_the_turn_end_backwards() {
        let turns = coalesce_model_transcript([
            fragment(Some("A1"), 1_000, 2_000, "Earlier"),
            fragment(Some("A1"), 1_500, 1_800, "overlap"),
        ]);

        assert_eq!(turns[0].start_ms, 1_000);
        assert_eq!(turns[0].end_ms, 2_000);
    }
}
