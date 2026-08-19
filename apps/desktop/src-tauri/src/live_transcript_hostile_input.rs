//! What the live transcript buffer does when a vendor sends garbage.
//!
//! Every scenario here is something a real speech vendor has been observed to
//! do at least once: timestamps that walk backwards after a reconnect, a final
//! repeated because the socket retried, `start == end == 0` because the vendor
//! only timestamps on request, a single "final" carrying a whole paragraph
//! because an endpointer never fired. The buffer is the last thing standing
//! between that and the user's transcript, so its contract under garbage is
//! worth stating explicitly rather than discovering in a meeting.
//!
//! The bar is: never panic, never lose a caller's text, never emit a row whose
//! own fields contradict each other, and never let one bad frame poison the
//! rows around it.

use crate::live_transcript_buffer::{LiveTranscriptBuffer, LocalRangeEvidence, TurnEvidence};

fn buffer(name: &str) -> LiveTranscriptBuffer {
    LiveTranscriptBuffer::new(name.to_string())
}

/// Commit a final the way a sub-word-token vendor does, stating whether it
/// resumes a word the previous final left open.
fn commit_word_split(
    buffer: &LiveTranscriptBuffer,
    epoch: &crate::live_transcript_buffer::VendorEpoch,
    start_ms: i64,
    end_ms: i64,
    text: &str,
    speaker: Option<&str>,
    continues_previous_word: bool,
) -> crate::db::TranscriptSegmentRow {
    let evidence = TurnEvidence {
        epoch: epoch.clone(),
        provider_token: speaker.map(str::to_string),
        local_evidence: LocalRangeEvidence::None,
        continues_previous_word,
    };
    buffer
        .push_final_segment_with_turn_evidence(
            start_ms,
            end_ms,
            text.to_string(),
            None,
            None,
            speaker,
            Vec::new(),
            Some(&evidence),
        )
        .0
}

fn lexical_unit(
    text: &str,
    start_ms: i64,
    end_ms: i64,
) -> crate::db::TranscriptLexicalEvidenceJson {
    crate::db::TranscriptLexicalEvidenceJson {
        text: text.to_string(),
        start_ms,
        end_ms,
        score: None,
    }
}

fn commit_word_split_with_evidence(
    buffer: &LiveTranscriptBuffer,
    epoch: &crate::live_transcript_buffer::VendorEpoch,
    start_ms: i64,
    end_ms: i64,
    text: &str,
    continues_previous_word: bool,
    lexical_evidence: Vec<crate::db::TranscriptLexicalEvidenceJson>,
) -> crate::db::TranscriptSegmentRow {
    let evidence = TurnEvidence {
        epoch: epoch.clone(),
        provider_token: Some("1".to_string()),
        local_evidence: LocalRangeEvidence::None,
        continues_previous_word,
    };
    buffer
        .push_final_segment_with_turn_evidence(
            start_ms,
            end_ms,
            text.to_string(),
            None,
            None,
            Some("1"),
            lexical_evidence,
            Some(&evidence),
        )
        .0
}

fn push(buffer: &LiveTranscriptBuffer, start_ms: i64, end_ms: i64, text: &str) {
    buffer.push_final_segment(start_ms, end_ms, text.to_string(), None, None, None);
}

/// Every row a consumer can see must be internally coherent, whatever went in.
fn assert_rows_are_coherent(buffer: &LiveTranscriptBuffer) {
    for row in buffer.snapshot_segments() {
        assert!(
            !row.id.is_empty(),
            "a row without an id cannot be corrected or reassigned later"
        );
        assert!(
            row.end_ms >= row.start_ms,
            "row {} spans backwards in time: {}..{}",
            row.id,
            row.start_ms,
            row.end_ms
        );
        assert!(
            row.start_ms >= 0,
            "row {} starts before the meeting did: {}",
            row.id,
            row.start_ms
        );
    }
}

#[test]
fn finals_arriving_out_of_order_do_not_reorder_or_drop_earlier_text() {
    let buffer = buffer("m-out-of-order");
    push(&buffer, 5_000, 6_000, "third in time");
    push(&buffer, 1_000, 2_000, "first in time");
    push(&buffer, 3_000, 4_000, "second in time");

    let rows = buffer.snapshot_segments();
    assert_eq!(
        rows.len(),
        3,
        "an out-of-order final must not overwrite one already committed"
    );
    let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    assert!(texts.contains(&"first in time"));
    assert!(texts.contains(&"second in time"));
    assert!(texts.contains(&"third in time"));
    assert_rows_are_coherent(&buffer);
}

#[test]
fn a_repeated_final_does_not_double_the_transcript() {
    let buffer = buffer("m-duplicate");
    for _ in 0..4 {
        push(&buffer, 1_000, 2_000, "the socket retried this line");
    }

    let rows = buffer.snapshot_segments();
    assert_eq!(
        rows.len(),
        1,
        "four identical finals produced {} rows — a reconnect would visibly stutter the transcript",
        rows.len()
    );
    assert_rows_are_coherent(&buffer);
}

/// Blank finals are filtered by each vendor before they reach the buffer, and
/// again by the grouping layer before they reach the screen (`transcript.ts`
/// skips a segment whose trimmed text is empty). This pins what the buffer
/// itself does with one that slips through: it stores it verbatim rather than
/// inventing a repair. Recorded so the next reader knows the blank-row defence
/// lives at the edges, not here.
#[test]
fn a_blank_final_is_stored_verbatim_and_filtered_by_the_layers_around_it() {
    let buffer = buffer("m-empty");
    push(&buffer, 1_000, 2_000, "");
    push(&buffer, 2_000, 3_000, "   ");
    push(&buffer, 3_000, 4_000, "real text");

    let rows = buffer.snapshot_segments();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().any(|r| r.text == "real text"));
    assert_rows_are_coherent(&buffer);
}

#[test]
fn an_inverted_span_is_repaired_rather_than_stored_backwards() {
    let buffer = buffer("m-inverted");
    push(&buffer, 9_000, 1_000, "end before start");

    assert_rows_are_coherent(&buffer);
    let rows = buffer.snapshot_segments();
    assert_eq!(rows.len(), 1, "the text itself must survive the repair");
    assert_eq!(rows[0].text, "end before start");
}

#[test]
fn negative_timestamps_are_clamped_not_propagated() {
    let buffer = buffer("m-negative");
    push(&buffer, -5_000, -1_000, "before the meeting started");
    push(&buffer, -1_000, 2_000, "straddling zero");

    assert_rows_are_coherent(&buffer);
    assert_eq!(buffer.snapshot_segments().len(), 2);
}

#[test]
fn saturating_timestamps_do_not_overflow_the_buffer() {
    let buffer = buffer("m-saturating");
    push(&buffer, i64::MAX, i64::MAX, "at the end of time");
    push(&buffer, i64::MAX - 1, i64::MAX, "just before it");
    push(&buffer, i64::MIN, i64::MAX, "the whole of it");

    assert_rows_are_coherent(&buffer);
}

#[test]
fn a_vendor_that_never_timestamps_still_produces_usable_rows() {
    let buffer = buffer("m-zero-stamps");
    for line in ["first line", "second line", "third line"] {
        push(&buffer, 0, 0, line);
    }

    let rows = buffer.snapshot_segments();
    assert_eq!(
        rows.len(),
        3,
        "all-zero timestamps collapsed distinct lines into {} row(s)",
        rows.len()
    );
    assert_rows_are_coherent(&buffer);
}

#[test]
fn a_paragraph_sized_final_is_kept_whole_and_bounded() {
    let buffer = buffer("m-paragraph");
    let paragraph = "and then he said that ".repeat(2_000);
    push(&buffer, 0, 120_000, &paragraph);

    let rows = buffer.snapshot_segments();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].text.chars().count(),
        paragraph.chars().count(),
        "a long final must not be silently truncated — the words are the product"
    );
    assert_rows_are_coherent(&buffer);
}

#[test]
fn text_the_tokenizer_did_not_expect_survives_intact() {
    let buffer = buffer("m-unicode");
    let hostile = [
        "مرحبا بالعالم",               // RTL
        "🎙️ 👩‍👩‍👧‍👦 family emoji with ZWJ", // multi-codepoint graphemes
        "e\u{0301}\u{0301}\u{0301} stacked combining marks",
        "line\u{2028}separator\u{2029}paragraph",
        "\u{202E}reversed override",
        "null-ish \u{0000} byte",
        "ＦＵＬＬＷＩＤＴＨ",
    ];
    for (index, text) in hostile.iter().enumerate() {
        let start = index as i64 * 1_000;
        push(&buffer, start, start + 900, text);
    }

    let rows = buffer.snapshot_segments();
    assert_eq!(
        rows.len(),
        hostile.len(),
        "a row was lost to its own characters"
    );
    for (index, text) in hostile.iter().enumerate() {
        assert_eq!(
            &rows[index].text, text,
            "row {index} was mangled in transit"
        );
    }
    assert_rows_are_coherent(&buffer);
}

#[test]
fn a_burst_of_finals_stays_bounded_and_ordered() {
    let buffer = buffer("m-burst");
    for index in 0..2_000_i64 {
        push(
            &buffer,
            index * 100,
            index * 100 + 90,
            &format!("burst line {index}"),
        );
    }

    let rows = buffer.snapshot_segments();
    assert_eq!(
        rows.len(),
        2_000,
        "a fast vendor lost lines: {} of 2000",
        rows.len()
    );
    for pair in rows.windows(2) {
        assert!(
            pair[1].start_ms >= pair[0].start_ms,
            "the transcript came back out of order at {}",
            pair[1].start_ms
        );
    }
    assert_rows_are_coherent(&buffer);
}

#[test]
fn a_hostile_speaker_label_cannot_corrupt_attribution() {
    let buffer = buffer("m-labels");
    let labels = [
        "",
        " ",
        "\u{0000}",
        &"S".repeat(4_096),
        "../../etc/passwd",
        "1; DROP TABLE",
    ];
    for (index, label) in labels.iter().enumerate() {
        let start = index as i64 * 1_000;
        buffer.push_final_segment(
            start,
            start + 900,
            format!("line {index}"),
            None,
            None,
            Some(label),
        );
    }

    assert_rows_are_coherent(&buffer);
    for speaker in buffer.snapshot_speakers() {
        assert!(
            !speaker.id.is_empty(),
            "a speaker without an id cannot be renamed or merged"
        );
        assert!(
            !speaker.label.trim().is_empty(),
            "a blank speaker label renders as an invisible chip in the caption row"
        );
    }
}

#[test]
fn confidence_outside_its_range_does_not_escape_the_buffer() {
    let buffer = buffer("m-confidence");
    for (index, confidence) in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -5.0, 42.0]
        .into_iter()
        .enumerate()
    {
        let start = index as i64 * 1_000;
        buffer.push_final_segment(
            start,
            start + 900,
            format!("line {index}"),
            None,
            Some(confidence),
            None,
        );
    }

    for row in buffer.snapshot_segments() {
        if let Some(confidence) = row.confidence {
            assert!(
                confidence.is_finite() && (0.0..=1.0).contains(&confidence),
                "row {} carries confidence {confidence}, which no consumer can render or compare",
                row.id
            );
        }
    }
}

/// The duplicate guard added for LUM-0198 was too broad, and an independent
/// review caught it before it reached anyone.
///
/// It keys on `(start_ms, end_ms, text)`. ElevenLabs commits with the timestamps
/// left zeroed when a final carries no word timing, and Soniox and the relay
/// both fall back to `0` — so for those vendors every final is `(0, 0)` and the
/// only discriminator left is the exact text. Any short line repeated inside the
/// lookback window is then silently dropped, which is real transcript loss in
/// exchange for a cosmetic stutter that was never observed in production.
#[test]
fn a_line_repeated_by_a_vendor_that_does_not_timestamp_is_not_dropped() {
    let buffer = buffer("m-zero-stamp-repeat");
    push(&buffer, 0, 0, "Yeah.");
    push(&buffer, 0, 0, "That makes sense.");
    push(&buffer, 0, 0, "Yeah.");

    let rows = buffer.snapshot_segments();
    assert_eq!(
        rows.len(),
        3,
        "a repeated short line was dropped: {:?}",
        rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>()
    );
}

/// An untimed final whose stamps were normalized off zero is still not a
/// replay.
///
/// This is the line that a "duplicate short word" fix crossed and had to be
/// walked back. `normalize_provider_ms` adds the epoch's `audio_origin_ms` to
/// every provider stamp, so a vendor that sends no timing at all — `(0, 0)` —
/// reaches the buffer as `(300000, 300000)` five minutes in, or after any
/// reconnect. Treating a zero-length span at a non-zero instant as "the vendor
/// named the moment" therefore silently collapsed two distinct utterances.
///
/// A visible stutter is worth strictly less than a line nobody said twice
/// disappearing.
#[test]
fn an_untimed_final_normalized_off_zero_is_still_not_a_replay() {
    use std::sync::Arc;
    let buffer = LiveTranscriptBuffer::new("m-untimed-normalized".to_string());
    let tap = Arc::new(crate::speaker_engine::turn_audio::TurnAudioTap::new(
        1_000, 10,
    ));
    tap.push(&vec![0i16; 300_000]);
    buffer.attach_turn_tap(Arc::clone(&tap));
    let epoch = buffer.begin_vendor_epoch("elevenlabs");

    // What an untimed vendor actually sends, through the normalization every
    // adapter applies.
    let start = buffer.normalize_provider_ms(&epoch, 0);
    let end = buffer.normalize_provider_ms(&epoch, 0);
    assert_ne!(
        start, 0,
        "precondition: normalization must move an untimed stamp off zero, or \
         this test proves nothing"
    );
    assert_eq!(start, end, "precondition: an untimed final is zero-length");

    let evidence = TurnEvidence {
        epoch: epoch.clone(),
        provider_token: None,
        local_evidence: LocalRangeEvidence::None,
        continues_previous_word: false,
    };
    for _ in 0..2 {
        buffer.push_final_segment_with_turn_evidence(
            start,
            end,
            "Yeah.".to_string(),
            None,
            None,
            None,
            Vec::new(),
            Some(&evidence),
        );
    }

    assert_eq!(
        buffer.snapshot_segments().len(),
        2,
        "somebody said it twice and the vendor gave no timing to prove otherwise"
    );
}

/// A word split across two finals is put back together, not printed with a
/// space in the middle.
///
/// This is the "inc lined" the reader reported. 172 confirmed splits on the
/// local corpus. Keeping the two halves in one row is not enough on its own:
/// everything downstream joins segments with an unconditional space, so a
/// fragment left on its own reappears as "inc lined" whichever row it lands in.
/// The halves have to become one segment.
#[test]
fn a_word_split_across_two_finals_is_rejoined_into_one() {
    let buffer = LiveTranscriptBuffer::new("m-split-word".into());
    let epoch = buffer.begin_vendor_epoch("soniox");

    commit_word_split(&buffer, &epoch, 1_000, 2_000, "I was inc", Some("1"), false);
    commit_word_split(
        &buffer,
        &epoch,
        2_000,
        3_000,
        "lined to agree",
        Some("2"),
        true,
    );

    let texts: Vec<String> = buffer
        .snapshot_segments()
        .iter()
        .map(|r| r.text.clone())
        .collect();
    assert_eq!(
        texts,
        vec!["I was inclined to agree".to_string()],
        "the two halves of a word must come back as one word"
    );
}

/// The merged row keeps the first half's identity and grows to cover both
/// spans, because the caller re-emits it and the live store has to recognise it
/// as the row it already has.
#[test]
fn a_rejoined_word_keeps_the_first_halfs_row_and_extends_its_span() {
    let buffer = LiveTranscriptBuffer::new("m-split-span".into());
    let epoch = buffer.begin_vendor_epoch("soniox");

    let first = commit_word_split(&buffer, &epoch, 1_000, 2_000, "I was inc", Some("1"), false);
    let merged = commit_word_split(&buffer, &epoch, 2_000, 3_000, "lined", Some("1"), true);

    assert_eq!(merged.id, first.id, "the rest of a word is not a new row");
    assert_eq!(merged.start_ms, 1_000);
    assert_eq!(merged.end_ms, 3_000, "the row covers both halves");
}

/// The rejoin must not quietly drop the evidence that came with the second
/// half.
///
/// The normal commit path attaches `lexical_evidence` to the segment it
/// creates. The rejoin path creates no segment, so without carrying it across
/// the evidence for half a word is computed and then discarded — silently, and
/// only for the fragments this rule touches, which is the hardest kind of loss
/// to notice later.
#[test]
fn a_rejoined_word_keeps_the_lexical_evidence_of_both_halves() {
    let buffer = LiveTranscriptBuffer::new("m-split-evidence".into());
    let epoch = buffer.begin_vendor_epoch("soniox");

    let first = commit_word_split_with_evidence(
        &buffer,
        &epoch,
        1_000,
        2_000,
        "I was inc",
        false,
        vec![lexical_unit("inc", 1_800, 2_000)],
    );
    commit_word_split_with_evidence(
        &buffer,
        &epoch,
        2_000,
        3_000,
        "lined",
        true,
        vec![lexical_unit("lined", 2_000, 2_400)],
    );

    let evidence = buffer.snapshot_lexical_evidence();
    let carried = evidence
        .iter()
        .find(|(id, _)| id.as_str() == first.id.as_str())
        .map(|(_, units)| units.len())
        .unwrap_or(0);
    assert_eq!(
        carried, 2,
        "the row that absorbed the word must hold the evidence for both halves"
    );
}

/// The counterweight. An ordinary word boundary must still be free to open a
/// row, or this rule would weld the whole meeting into one.
#[test]
fn an_ordinary_word_boundary_can_still_open_a_row() {
    let buffer = LiveTranscriptBuffer::new("m-ordinary-boundary".into());
    let epoch = buffer.begin_vendor_epoch("soniox");

    let first = commit_word_split(
        &buffer,
        &epoch,
        1_000,
        2_000,
        "I was inclined",
        Some("1"),
        false,
    );
    let second = commit_word_split(
        &buffer,
        &epoch,
        2_000,
        3_000,
        "Absolutely",
        Some("2"),
        false,
    );

    assert_ne!(
        first.turn_key, second.turn_key,
        "a different speaker starting a new word must still get their own row"
    );
}

/// A reconnect restarts the vendor's token stream, so a half-word left open
/// before the break is not continued by the first fragment after it.
#[test]
fn a_word_is_not_rejoined_across_a_reconnect() {
    let buffer = LiveTranscriptBuffer::new("m-split-reconnect".into());
    let first_epoch = buffer.begin_vendor_epoch("soniox");
    commit_word_split(
        &buffer,
        &first_epoch,
        1_000,
        2_000,
        "I was inc",
        Some("1"),
        false,
    );

    let second_epoch = buffer.begin_vendor_epoch("soniox");
    commit_word_split(
        &buffer,
        &second_epoch,
        2_000,
        3_000,
        "lined",
        Some("1"),
        true,
    );

    assert_eq!(
        buffer.snapshot_segments().len(),
        2,
        "text from before a reconnect must not absorb text from after it"
    );
}

/// Clamping runs before the duplicate check, so two spans that were distinct on
/// the wire can collapse onto each other and the second is discarded.
#[test]
fn two_distinct_negative_spans_are_not_collapsed_into_one() {
    let buffer = buffer("m-negative-collapse");
    push(&buffer, -5_000, -1_000, "okay");
    push(&buffer, -3_000, -2_000, "okay");

    assert_eq!(
        buffer.snapshot_segments().len(),
        2,
        "clamping made two distinct finals look identical"
    );
}

/// A genuine replay is what the guard exists for: the same positioned span, sent
/// again after a reconnect. That must still collapse.
#[test]
fn a_positioned_span_sent_twice_is_still_recognised_as_a_replay() {
    let buffer = buffer("m-real-replay");
    push(&buffer, 4_000, 6_000, "the socket retried this line");
    push(&buffer, 4_000, 6_000, "the socket retried this line");

    assert_eq!(buffer.snapshot_segments().len(), 1);
}
