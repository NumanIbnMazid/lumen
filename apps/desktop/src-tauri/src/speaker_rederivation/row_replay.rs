//! LUM-0286 — the row-anchored replay source.
//!
//! [`super::engine_replay::EngineReplay`] drives a saved meeting through the
//! **live** engine: a fixed 4 000 ms context grid, segmentation, online
//! clustering, and rows named by span overlap. That engine has to be causal
//! because during a recording it cannot see the future. A re-derivation is not
//! in that situation — the whole recording is on disk and every row is already
//! known — so replaying causally pays an accuracy penalty for a constraint that
//! no longer applies.
//!
//! This source embeds each stored row's own audio and clusters the rows
//! together. Independent local segmentation supplies different-speaker
//! constraints only when the rows also prefer separate acoustic anchor groups.
//! This prevents moderate similarity between two voices from merging them,
//! without treating every noisy segmenter change as a new person. The same
//! readings say how much of each row was two people talking at once, and a
//! group founded only from such rows is no speaker unless the library's naming
//! test approves it (LUM-0311). The enrolled library names the resulting clusters.
//!
//! # What it deliberately does not decide
//!
//! Boundaries. `turn_group` is derived from the owner it just computed —
//! consecutive rows with the same speaker are one turn — and nothing here moves
//! a row's start, end, or text. Re-derivation's own contract already forbids
//! that; this source has no reason to want it.
//!
//! Everything about protecting a reader's correction, planning the rewrite, and
//! the transaction is unchanged: this implements the same
//! [`SpeakerReplaySource`] trait, so `plan_rederivation` and the `manual_`
//! guards apply to its output exactly as they apply to the live engine's.

use super::{RederiveError, ReplayRequest, ReplayedRow, SpeakerReplaySource};
use crate::speaker_engine::row_attribution::{
    admit_meeting, attribute_rows_with_library_evidence, AttributionRow, LibraryEvidence, Opts,
    ReaderRow, Reason, RowVerdict, ATTRIBUTION_LIMIT, SAMPLE_RATE,
};
use crate::speaker_engine::{embedder, segmentation};

/// The longest meeting this pass takes, by the end of its last line. It holds the whole
/// recording in memory: on a 143-minute recording at the capture rate that measured 2 GB for
/// the seconds of decoding and about half that while the pass ran (LUM-0328). A longer meeting
/// is refused, as every meeting past one window used to be. A recording that runs on after its
/// last line is still read whole. The live pass at Stop needs no audio and has no such bound.
pub(crate) const MAX_RECORDING_MS: i64 = 3 * 60 * 60 * 1_000;

/// The offline replay.
#[derive(Default)]
pub struct RowAnchoredReplay {
    pub expected_speaker_count: Option<usize>,
}

impl SpeakerReplaySource for RowAnchoredReplay {
    fn expected_speaker_count(&self) -> Option<usize> {
        self.expected_speaker_count
    }
    fn replay(
        &self,
        request: &ReplayRequest<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<ReplayedRow>, RederiveError> {
        if cancelled() {
            return Err(RederiveError::new("cancelled", "Stopped before starting."));
        }

        let library = LibraryEvidence {
            profiles: &request.profile_embeddings,
            negatives: &request.profile_negatives,
        };
        // A meeting too long for one pass is decided in windows (LUM-0328); only one past
        // every bound, or a library the pass cannot take at all, is refused here.
        admit_meeting(request.finals.len(), library, Opts::default()).map_err(attribution_error)?;
        if request
            .finals
            .iter()
            .any(|row| row.end_ms > MAX_RECORDING_MS)
        {
            return Err(attribution_error(ATTRIBUTION_LIMIT.to_string()));
        }

        let segmentation_path = segmentation::segmentation_model_path()
            .filter(|path| path.is_file())
            .ok_or_else(|| {
                RederiveError::new(
                    "model_missing",
                    "The acoustic turn model is not installed. The transcript is unchanged.",
                )
            })?;

        // No embedder, no opinion. Saying so is important: returning "nothing
        // changed" here would read to the reader as "the fix does not help this
        // meeting", which is a different and untrue statement.
        let model = embedder::embedding_model_path().ok_or_else(|| {
            RederiveError::new(
                "model_missing",
                "The voice model is not installed, so who spoke cannot be re-derived. \
                 The transcript is unchanged.",
            )
        })?;
        let embedder = embedder::SpeakerEmbedder::load(&model).map_err(|error| {
            log::warn!("[rederive] embedder load failed: {error}");
            RederiveError::new(
                "model_unreadable",
                "The voice model could not be loaded. The transcript is unchanged.",
            )
        })?;

        let pcm16 = super::engine_replay::decode_recording(&request.audio_path)?;
        if cancelled() {
            return Err(RederiveError::new(
                "cancelled",
                "Stopped while reading the audio.",
            ));
        }
        let pcm: Vec<f32> = pcm16.iter().map(|s| *s as f32 / 32_768.0).collect();
        drop(pcm16);
        if pcm.len() < SAMPLE_RATE {
            return Err(RederiveError::new(
                "audio_too_short",
                "This session's recording is too short to re-derive who spoke.",
            ));
        }

        let rows: Vec<AttributionRow> = request
            .finals
            .iter()
            .map(|row| AttributionRow {
                id: row.id.clone(),
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                // A reader's correction is evidence, not something to redo. The
                // pass folds it into the cluster it matches so it improves every
                // *other* row's answer, and never rewrites the row itself. The
                // `manual_` guard in `plan_rederivation` and in SQL is still the
                // thing that enforces that; this only stops the pass wasting the
                // best label in the meeting.
                locked_speaker: super::is_manual_reason(row.speaker_update_reason.as_deref())
                    .then(|| row.speaker_id.clone())
                    .flatten(),
            })
            .collect();

        if cancelled() {
            return Err(RederiveError::new("cancelled", "Stopped before deciding."));
        }

        let segmenter =
            segmentation::PyannoteSegmenter::load(&segmentation_path).map_err(|error| {
                log::warn!("[rederive] acoustic turn model load failed: {error}");
                RederiveError::new(
                    "model_unreadable",
                    "The acoustic turn model could not be loaded. The transcript is unchanged.",
                )
            })?;
        let verdicts = attribute_rows_with_library_evidence(
            &pcm,
            &rows,
            library,
            &embedder,
            &segmenter,
            &reader_named_rows(request),
            Opts {
                expected_speaker_count: self.expected_speaker_count,
                ..Opts::default()
            },
            cancelled,
        )
        .map_err(attribution_error)?;
        Ok(project_verdicts(request, &rows, &verdicts))
    }
}

/// For each stored row, in the request's order: the speaker the reader named whose line it is.
fn reader_named_rows(request: &ReplayRequest<'_>) -> Vec<ReaderRow> {
    request
        .finals
        .iter()
        .map(|row| {
            row.speaker_id
                .as_ref()
                .filter(|id| {
                    request
                        .reader_named_speakers
                        .iter()
                        .any(|named| named == *id)
                })
                .cloned()
        })
        .collect()
}

fn attribution_error(error: String) -> RederiveError {
    match error.as_str() {
        "cancelled" => RederiveError::new("cancelled", "Stopped during speaker attribution. The transcript is unchanged."),
        "speaker_count_conflict" => RederiveError::new("speaker_count_conflict", "The recording has more protected speaker identities than the supplied count. Review your speaker corrections or increase the count."),
        ATTRIBUTION_LIMIT => RederiveError::new(ATTRIBUTION_LIMIT, "This transcript exceeds the bounded speaker attribution work limit. The transcript is unchanged."),
        _ => {
            log::warn!("[rederive] speaker attribution or acoustic turn analysis failed: {error}");
            RederiveError::new("acoustic_analysis_failed", "Speaker attribution failed. The transcript is unchanged.")
        }
    }
}

pub(crate) fn project_verdicts(
    request: &ReplayRequest<'_>,
    rows: &[AttributionRow],
    verdicts: &[RowVerdict],
) -> Vec<ReplayedRow> {
    let stored: std::collections::HashMap<_, _> = request
        .finals
        .iter()
        .map(|row| (row.id.as_str(), row))
        .collect();
    let withheld: Vec<_> = rows
        .iter()
        .zip(verdicts)
        .map(|(row, verdict)| {
            stored.get(row.id.as_str()).is_some_and(|source| {
                source.speaker_id.is_none()
                    && matches!(
                        source.speaker_update_reason.as_deref(),
                        Some("acoustic_source_uncertain" | "late_acoustic_boundary_unknown")
                    )
                    && matches!(
                        verdict.reason,
                        Reason::Enclosed
                            | Reason::Ambiguous
                            | Reason::NoVoicedAudio
                            | Reason::UnconfirmedSpeaker
                            | Reason::OutsideSavedRoster
                    )
            })
        })
        .collect();

    // A refusal references the same replay identity as the admitted cluster,
    // even when neither has a library name. Manual labels are not recognitions.
    let cluster_ids: std::collections::HashMap<usize, String> = verdicts
        .iter()
        .filter(|v| v.reason != crate::speaker_engine::row_attribution::Reason::Locked)
        .filter_map(|v| {
            v.cluster.map(|c| {
                (
                    c,
                    v.speaker
                        .clone()
                        .unwrap_or_else(|| format!("row-cluster-{c}")),
                )
            })
        })
        .collect();
    // Profile id -> display name, so a recognised cluster arrives at the
    // planner as a person rather than as another anonymous "Speaker N" —
    // the LUM-0245 loss this boundary used to cause.
    let names: std::collections::HashMap<&str, &str> = request
        .profile_names
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();

    // Turn grouping: consecutive rows in time with the same owner are one
    // turn. Derived from the owner rather than carried over from the
    // capture, so a meeting whose turns were split by a mis-attribution
    // stops being split once the attribution is fixed.
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&i| (rows[i].start_ms, rows[i].end_ms));
    let mut turn_of = vec![String::new(); rows.len()];
    let mut turn_index = 0usize;
    let mut previous: Option<String> = None;
    for &i in &order {
        // A named cluster and an anonymous one both need a stable key, and
        // they must not collide: two rows belong to one turn when they
        // resolve to the same speaker, named or not.
        let key = (!withheld[i])
            .then(|| {
                verdicts[i]
                    .speaker
                    .clone()
                    .or_else(|| verdicts[i].cluster.map(|c| format!("row-cluster-{c}")))
            })
            .flatten();
        // A row the engine formed no opinion about neither continues a turn
        // nor starts one the next row may join. Grouping on an absent owner
        // would be inventing one.
        if key.is_none() || key != previous {
            turn_index += 1;
        }
        turn_of[i] = format!("turn-{turn_index}");
        previous = key;
    }

    {
        let mut tally: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
        for verdict in verdicts {
            *tally.entry(verdict.reason.as_str()).or_default() += 1;
        }
        log::info!(
            "[rederive] row-anchored pass: {} row(s) {tally:?}; {} source-uncertain row(s) withheld",
            verdicts.len(),
            withheld.iter().filter(|value| **value).count()
        );
    }

    // Even a key-only rewrite replaces the stored reason. Omitting this row
    // preserves its uncertainty across repeated passes; its None key above
    // still breaks the surrounding turn. Fresh row evidence remains writable.
    rows.iter()
        .enumerate()
        .filter(|(i, _)| !withheld[*i])
        .map(|(i, row)| {
            let verdict = &verdicts[i];
            // A cluster with no library match still gets a stable
            // replay-local identity, which is what lets the planner mint
            // "Speaker 2" for a genuine participant nobody has enrolled.
            let cluster_id = verdict
                .speaker
                .clone()
                .or_else(|| verdict.cluster.map(|c| format!("row-cluster-{c}")));
            // A row the reader corrected reports **no recognition**.
            //
            // Its `speaker` is the reader's own label, carried in as
            // evidence — not something this pass worked out. Reporting it as
            // a recognition would hand the planner a profile id it may
            // create a speaker row from, so a hand-typed name could mint a
            // voice profile that no audio ever matched. It still reports a
            // `cluster_id`, so the row groups into turns normally, and the
            // `manual_` guard in the planner and in SQL is what keeps its
            // stored speaker untouched.
            let recognised =
                verdict.reason != crate::speaker_engine::row_attribution::Reason::Locked;
            ReplayedRow {
                require_admitted_owner: verdict.reason == Reason::UnconfirmedSpeaker,
                clear_automatic_owner: verdict.reason == Reason::OutsideSavedRoster,
                segment_id: row.id.clone(),
                rejected_profile_ids: verdict.rejected_profile_ids.clone(),
                refused_cluster_ids: verdict
                    .refused_clusters
                    .iter()
                    .filter_map(|c| cluster_ids.get(c).cloned())
                    .collect(),
                turn_group: turn_of[i].clone(),
                recognised_name: verdict
                    .speaker
                    .as_deref()
                    .filter(|_| recognised)
                    .and_then(|profile| names.get(profile).map(|n| (*n).to_string())),
                recognised_profile_id: verdict
                    .speaker
                    .clone()
                    .filter(|id| recognised && names.contains_key(id.as_str())),
                cluster_id,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::TranscriptSegmentRow;

    fn segment(id: &str, start_ms: i64, end_ms: i64) -> TranscriptSegmentRow {
        TranscriptSegmentRow {
            presentation: None,
            id: id.to_string(),
            meeting_id: "m".into(),
            start_ms,
            end_ms,
            text: "words".into(),
            language: Some("en".into()),
            confidence: None,
            speaker_id: None,
            turn_key: None,
            speaker_updated_at: None,
            speaker_update_reason: None,
            created_at: 0,
        }
    }

    #[test]
    fn cancelling_before_the_model_loads_does_not_read_the_recording() {
        let finals = vec![segment("a", 0, 1_000)];
        let request = ReplayRequest {
            meeting_id: "m",
            // Deliberately a path that does not exist: if this is reached, the
            // cancel check did not run first and the test fails with the wrong
            // error code.
            audio_path: std::path::PathBuf::from("/nonexistent/recording.wav"),
            finals: &finals,
            profile_embeddings: Vec::new(),
            profile_names: Vec::new(),
            profile_negatives: Vec::new(),
            reader_named_speakers: Vec::new(),
        };
        let error = RowAnchoredReplay::default()
            .replay(&request, &|| true)
            .expect_err("must refuse");
        assert_eq!(error.code, "cancelled");
    }

    #[test]
    fn the_lines_of_a_speaker_the_reader_named_are_marked_for_the_pass() {
        // LUM-0324: a rename marks the speaker row, not its lines.
        let mut finals = vec![
            segment("a", 0, 1_000),
            segment("b", 1_000, 2_000),
            segment("c", 2_000, 3_000),
        ];
        finals[0].speaker_id = Some("spk-named".into());
        finals[1].speaker_id = Some("spk-other".into());
        let request = ReplayRequest {
            meeting_id: "m",
            audio_path: std::path::PathBuf::from("/nonexistent/recording.wav"),
            finals: &finals,
            profile_embeddings: Vec::new(),
            profile_names: Vec::new(),
            profile_negatives: Vec::new(),
            reader_named_speakers: vec!["spk-named".into()],
        };
        assert_eq!(
            reader_named_rows(&request),
            vec![Some("spk-named".to_string()), None, None]
        );
    }

    #[test]
    fn over_capacity_replay_refuses_before_models_or_recording_and_leaves_rows_unchanged() {
        let mut finals: Vec<_> = (0..=crate::speaker_engine::row_attribution::MAX_MEETING_ROWS)
            .map(|i| {
                segment(
                    &format!("row-{i}"),
                    i as i64 * 1_000,
                    i as i64 * 1_000 + 900,
                )
            })
            .collect();
        finals[0].speaker_id = Some("kept-manual-profile".into());
        finals[0].speaker_update_reason = Some("manual_sentence_assign".into());
        let before = serde_json::to_value(&finals).unwrap();
        let request = ReplayRequest {
            meeting_id: "synthetic-over-capacity",
            audio_path: std::path::PathBuf::from("/nonexistent/recording.wav"),
            finals: &finals,
            profile_embeddings: Vec::new(),
            profile_names: Vec::new(),
            profile_negatives: Vec::new(),
            reader_named_speakers: Vec::new(),
        };
        let error = RowAnchoredReplay::default()
            .replay(&request, &|| false)
            .unwrap_err();
        assert_eq!(error.code, ATTRIBUTION_LIMIT);
        assert!(error.message.contains("unchanged"));
        assert_eq!(serde_json::to_value(&finals).unwrap(), before);
    }

    #[test]
    fn a_meeting_longer_than_one_pass_is_not_refused_for_its_length() {
        // LUM-0328: 1,025 lines is about 35 minutes of meeting. The saved pass refused it with
        // the work-limit message; it now gets as far as needing the models and the recording.
        let finals: Vec<_> = (0..=crate::speaker_engine::row_attribution::MAX_ATTRIBUTION_ROWS)
            .map(|i| {
                segment(
                    &format!("row-{i}"),
                    i as i64 * 1_000,
                    i as i64 * 1_000 + 900,
                )
            })
            .collect();
        let request = ReplayRequest {
            meeting_id: "synthetic-long",
            audio_path: std::path::PathBuf::from("/nonexistent/recording.wav"),
            finals: &finals,
            profile_embeddings: Vec::new(),
            profile_names: Vec::new(),
            profile_negatives: Vec::new(),
            reader_named_speakers: Vec::new(),
        };
        let error = RowAnchoredReplay::default()
            .replay(&request, &|| false)
            .unwrap_err();
        assert_ne!(error.code, ATTRIBUTION_LIMIT);
    }

    #[test]
    fn a_recording_longer_than_the_saved_pass_holds_is_refused_before_it_is_read() {
        let replay = |last_end_ms: i64| {
            let finals = vec![
                segment("first", 0, 1_000),
                segment("last", last_end_ms - 1_000, last_end_ms),
            ];
            let request = ReplayRequest {
                meeting_id: "synthetic-long-recording",
                audio_path: std::path::PathBuf::from("/nonexistent/recording.wav"),
                finals: &finals,
                profile_embeddings: Vec::new(),
                profile_names: Vec::new(),
                profile_negatives: Vec::new(),
                reader_named_speakers: Vec::new(),
            };
            RowAnchoredReplay::default()
                .replay(&request, &|| false)
                .unwrap_err()
                .code
        };
        assert_eq!(replay(MAX_RECORDING_MS + 1), ATTRIBUTION_LIMIT);
        // Up to the bound it gets as far as needing the models and the recording.
        assert_ne!(replay(MAX_RECORDING_MS), ATTRIBUTION_LIMIT);
    }

    /// A row the reader corrected arrives at the pass as `locked_speaker`, so
    /// its label is used as evidence and never recomputed. The guard that stops
    /// it being *written* lives in `plan_rederivation` and in SQL; this pins the
    /// half that belongs here.
    #[test]
    fn a_manual_row_is_carried_in_as_locked() {
        let mut row = segment("a", 0, 1_000);
        row.speaker_id = Some("spk-1".into());
        row.speaker_update_reason = Some("manual_sentence_assign".into());
        assert!(super::super::is_manual_reason(
            row.speaker_update_reason.as_deref()
        ));
        let locked = super::super::is_manual_reason(row.speaker_update_reason.as_deref())
            .then(|| row.speaker_id.clone())
            .flatten();
        assert_eq!(locked.as_deref(), Some("spk-1"));
    }

    /// An automatic row is not locked, however confident the capture was.
    #[test]
    fn an_automatic_row_is_not_locked() {
        let mut row = segment("a", 0, 1_000);
        row.speaker_id = Some("spk-1".into());
        row.speaker_update_reason = Some("local_first_window".into());
        let locked = super::super::is_manual_reason(row.speaker_update_reason.as_deref())
            .then(|| row.speaker_id.clone())
            .flatten();
        assert_eq!(locked, None);
    }
}

/// End-to-end tests of the production replay source: real audio, the real
/// embedder, the real clustering, through [`SpeakerReplaySource::replay`].
///
/// Separate from the unit tests above because these need the ONNX model and the
/// committed fixtures, and they are the only place the *whole* source is
/// exercised rather than its inputs.
#[cfg(test)]
mod end_to_end {
    use super::*;
    use crate::db::TranscriptSegmentRow;
    use crate::speaker_engine::embedder;

    const RATE: usize = 16_000;

    fn fixture(name: &str) -> Vec<i16> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/audio/librispeech")
            .join(name);
        let mut reader = hound::WavReader::open(path).expect("open fixture");
        reader.samples::<i16>().map(|s| s.expect("pcm")).collect()
    }

    /// Two readers alternating, with the turn bounds a vendor would report.
    /// Returns the WAV path, the rows, and who each row really is.
    fn two_speaker_meeting(
        dir: &std::path::Path,
    ) -> (
        std::path::PathBuf,
        Vec<TranscriptSegmentRow>,
        Vec<&'static str>,
    ) {
        let a = fixture("1089.wav");
        let b = fixture("1188.wav");
        // 2 s each, alternating, six turns. Long enough that neither reader
        // depends on the short-row path — this test is about the wiring, and a
        // marginal fixture would make a wiring failure look like a tuning one.
        let turns: [(&str, usize); 6] =
            [("A", 0), ("B", 0), ("A", 1), ("B", 1), ("A", 2), ("B", 2)];
        let mut pcm: Vec<i16> = Vec::new();
        let mut rows = Vec::new();
        let mut truth = Vec::new();
        for (index, (who, slot)) in turns.iter().enumerate() {
            let source = if *who == "A" { &a } else { &b };
            let from = slot * 2 * RATE;
            let start_ms = (pcm.len() * 1000 / RATE) as i64;
            pcm.extend_from_slice(&source[from..from + 2 * RATE]);
            let end_ms = (pcm.len() * 1000 / RATE) as i64;
            rows.push(TranscriptSegmentRow {
                presentation: None,
                id: format!("row-{index}"),
                meeting_id: "m".into(),
                start_ms,
                end_ms,
                text: format!("line {index}"),
                language: Some("en".into()),
                confidence: None,
                // Every row arrives carrying the WRONG speaker, which is the
                // state a re-derivation exists to correct.
                speaker_id: Some("wrong".into()),
                turn_key: Some(format!("t{index}")),
                speaker_updated_at: Some(0),
                speaker_update_reason: Some("local_first_window".into()),
                created_at: 0,
            });
            truth.push(*who);
            pcm.extend(std::iter::repeat_n(0i16, RATE / 2));
        }
        let wav = dir.join("row-replay-e2e.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: RATE as u32,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&wav, spec).expect("create wav");
        for sample in &pcm {
            writer.write_sample(*sample).expect("write");
        }
        writer.finalize().expect("finalize");
        (wav, rows, truth)
    }

    fn enrol(path: &str, embedder: &embedder::SpeakerEmbedder) -> Vec<f32> {
        let pcm: Vec<f32> = fixture(path).iter().map(|s| *s as f32 / 32_768.0).collect();
        let half = &pcm[..pcm.len() / 2];
        let mut e = embedder
            .embed_turn_16k(half)
            .expect("embed")
            .expect("enrolment embedding");
        let norm = e.iter().map(|x| x * x).sum::<f32>().sqrt();
        for x in e.iter_mut() {
            *x /= norm;
        }
        e
    }

    /// The whole source, end to end: real audio off disk, real embedder, real
    /// clustering, real library — and every row comes back as the reader who
    /// actually spoke it.
    #[test]
    #[ignore = "needs the ONNX voice model and the committed fixtures"]
    fn every_row_comes_back_as_the_reader_who_spoke_it() {
        let Ok(model) = embedder::ensure_embedding_model_available() else {
            return;
        };
        let embedder = embedder::SpeakerEmbedder::load(&model).expect("load embedder");
        let dir = std::env::temp_dir().join("lumen-row-replay-e2e");
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let (wav, rows, truth) = two_speaker_meeting(&dir);

        let request = ReplayRequest {
            meeting_id: "m",
            audio_path: wav.clone(),
            finals: &rows,
            profile_embeddings: vec![
                ("profile-a".to_string(), enrol("1089.wav", &embedder)),
                ("profile-b".to_string(), enrol("1188.wav", &embedder)),
            ],
            profile_names: vec![
                ("profile-a".to_string(), "Reader A".to_string()),
                ("profile-b".to_string(), "Reader B".to_string()),
            ],
            profile_negatives: Vec::new(),
            reader_named_speakers: Vec::new(),
        };

        let replayed = RowAnchoredReplay::default()
            .replay(&request, &|| false)
            .expect("replay ran");
        let _ = std::fs::remove_file(&wav);

        assert_eq!(replayed.len(), rows.len());
        for (row, want) in replayed.iter().zip(truth.iter()) {
            let expected = if *want == "A" { "Reader A" } else { "Reader B" };
            assert_eq!(
                row.recognised_name.as_deref(),
                Some(expected),
                "row {} came back as {:?} instead of {expected}",
                row.segment_id,
                row.recognised_name
            );
        }

        // Two readers, two speakers — the source must not invent a third, and
        // must not fold them into one.
        let distinct: std::collections::BTreeSet<_> = replayed
            .iter()
            .filter_map(|r| r.recognised_profile_id.clone())
            .collect();
        assert_eq!(distinct.len(), 2, "two readers, two identities");

        // Consecutive rows by different readers are different turns.
        let turns: Vec<&str> = replayed.iter().map(|r| r.turn_group.as_str()).collect();
        for pair in turns.windows(2) {
            assert_ne!(
                pair[0], pair[1],
                "alternating readers must not share a turn"
            );
        }
    }

    include!("row_replay/public_roster_tests.rs");

    /// The reader's own correction is never overwritten, and it is used as
    /// evidence rather than ignored.
    #[test]
    #[ignore = "needs the ONNX voice model and the committed fixtures"]
    fn a_manual_row_keeps_its_speaker() {
        let Ok(model) = embedder::ensure_embedding_model_available() else {
            return;
        };
        let embedder = embedder::SpeakerEmbedder::load(&model).expect("load embedder");
        let dir = std::env::temp_dir().join("lumen-row-replay-e2e-manual");
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let (wav, mut rows, _) = two_speaker_meeting(&dir);
        // The reader has said row 0 is "somebody-else", against the audio.
        rows[0].speaker_id = Some("somebody-else".into());
        rows[0].speaker_update_reason = Some("manual_sentence_assign".into());

        let request = ReplayRequest {
            meeting_id: "m",
            audio_path: wav.clone(),
            finals: &rows,
            profile_embeddings: vec![
                ("profile-a".to_string(), enrol("1089.wav", &embedder)),
                ("profile-b".to_string(), enrol("1188.wav", &embedder)),
            ],
            profile_names: vec![
                ("profile-a".to_string(), "Reader A".to_string()),
                ("profile-b".to_string(), "Reader B".to_string()),
            ],
            profile_negatives: Vec::new(),
            reader_named_speakers: Vec::new(),
        };
        let replayed = RowAnchoredReplay::default()
            .replay(&request, &|| false)
            .expect("replay ran");
        let _ = std::fs::remove_file(&wav);

        // The pass does not re-decide it: the corrected row carries no
        // recognition of its own for the planner to act on, and the planner's
        // `manual_` guard is what refuses the write. Both halves matter, and
        // this is the half that lives here.
        assert_eq!(replayed[0].recognised_name, None);
        assert_eq!(replayed[0].recognised_profile_id, None);
        // Every other row is still decided normally.
        assert!(replayed[1..].iter().any(|r| r.recognised_name.is_some()));
    }
}

#[cfg(test)]
#[path = "row_replay/source_uncertainty_tests.rs"]
mod source_uncertainty_tests;
