use super::*;
use sha2::{Digest, Sha256};

fn voice(cosine_to_first: f32) -> Vec<f32> {
    let mut result = vec![0.0; 256];
    result[0] = cosine_to_first;
    result[1] = (1.0 - cosine_to_first * cosine_to_first).sqrt();
    result
}

#[test]
fn an_overlapping_short_row_cannot_join_a_founder() {
    let rows = vec![
        AttributionRow {
            id: "first".into(),
            start_ms: 0,
            end_ms: 3_000,
            locked_speaker: None,
        },
        AttributionRow {
            id: "overlapping".into(),
            start_ms: 1_000,
            end_ms: 2_000,
            locked_speaker: None,
        },
    ];
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0),
            voiced: 48_000,
        },
        Observed {
            index: 1,
            embedding: voice(0.85),
            voiced: 16_000,
        },
    ];
    let verdicts = attribute_observed_rows(&rows, &[], Opts::default(), &observed);
    assert!(verdicts[0].cluster.is_some());
    assert_ne!(
        verdicts[1].cluster, verdicts[0].cluster,
        "recognition must respect the same overlap cannot-link as founder clustering"
    );

    let mut sequential = rows;
    sequential[1].start_ms = 3_000;
    sequential[1].end_ms = 4_000;
    let control = attribute_observed_rows(&sequential, &[], Opts::default(), &observed);
    assert_eq!(
        control[1].cluster, control[0].cluster,
        "half-open adjoining rows may be the same speaker"
    );
}

// Synthetic native replay at commit 62e53718; only timing bounds are retained.
const SAVED_ROWS: &[(i64, i64)] = &[
    (240, 2520),
    (3180, 4560),
    (5700, 7680),
    (8340, 10200),
    (10920, 12120),
    (12660, 14640),
    (15060, 15120),
    (16620, 19080),
    (19860, 20880),
    (22380, 23520),
    (24240, 26760),
    (27540, 27960),
    (28440, 29760),
    (30420, 32640),
    (34020, 36240),
    (36900, 39720),
    (40980, 41520),
    (42180, 42360),
    (42900, 42960),
    (44340, 46440),
    (46920, 49440),
    (50520, 53160),
    (53700, 55560),
    (56100, 57480),
    (58080, 60360),
    (60900, 60960),
    (62460, 64800),
    (65280, 67200),
    (68580, 68640),
    (69420, 73680),
    (74220, 74640),
    (75300, 79680),
];

#[test]
#[ignore = "registered synthetic row-cut diagnostic; requires the pinned local voice model"]
fn synthetic_saved_row_attribution_diagnostic() {
    let directory = std::path::PathBuf::from(
        std::env::var("LUMEN_RELIABILITY_FIXTURE_DIR")
            .expect("synthetic fixture directory required"),
    )
    .canonicalize()
    .expect("fixture directory exists");
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").expect("home exists")).join(".cache")
        })
        .join("lumen/eval")
        .canonicalize()
        .expect("registered evaluation cache exists");
    assert!(
        directory.starts_with(cache),
        "fixture must be in the evaluation cache"
    );
    let manifest_path = directory
        .join("manifest.json")
        .canonicalize()
        .expect("manifest exists");
    let audio_path = directory
        .join("clean.wav")
        .canonicalize()
        .expect("clean fixture exists");
    assert!(
        manifest_path.starts_with(&directory) && audio_path.starts_with(&directory),
        "fixture files must be confined"
    );
    let manifest_bytes = std::fs::read(manifest_path).expect("read synthetic manifest");
    let manifest_hash = format!("{:x}", Sha256::digest(&manifest_bytes));
    assert_eq!(
        manifest_hash, "eb36d003d0427e27fd148938d25f073f5a0121c10d390b8f6d8d42bd93eaaa47",
        "diagnostic row cuts require the frozen native fixture generation"
    );
    let manifest: serde_json::Value =
        serde_json::from_slice(&manifest_bytes).expect("valid synthetic manifest");
    let mut wav = hound::WavReader::open(audio_path).expect("read synthetic audio");
    assert_eq!(
        (
            wav.spec().sample_rate,
            wav.spec().channels,
            wav.spec().bits_per_sample
        ),
        (16000, 1, 16)
    );
    let pcm16 = wav
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .expect("valid synthetic PCM");
    let pcm_hash = format!(
        "{:x}",
        Sha256::digest(
            pcm16
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect::<Vec<_>>()
        )
    );
    assert_eq!(
        pcm_hash,
        "7c9b9efb0029710d0dd5738bf28ba35e2e3cccbeb435652f71d90833a6a1d444"
    );
    let pcm: Vec<f32> = pcm16.iter().map(|x| *x as f32 / 32768.0).collect();
    let model =
        super::super::embedder::embedding_model_path().expect("pinned model must be installed");
    let model_hash = format!(
        "{:x}",
        Sha256::digest(std::fs::read(&model).expect("read model for provenance"))
    );
    assert_eq!(model_hash, super::super::embedder::EMBEDDING_MODEL_SHA256);
    let embedder = SpeakerEmbedder::load(&model).expect("load pinned model");
    let rows: Vec<_> = SAVED_ROWS
        .iter()
        .enumerate()
        .map(|(index, &(start_ms, end_ms))| AttributionRow {
            id: format!("row-{index}"),
            start_ms,
            end_ms,
            locked_speaker: None,
        })
        .collect();
    let truth: Vec<_> = rows
        .iter()
        .map(|row| {
            manifest["turns"]
                .as_array()
                .unwrap()
                .iter()
                .map(|turn| {
                    let start = turn["startSample"].as_i64().unwrap() / 16;
                    let end = turn["endSample"].as_i64().unwrap() / 16;
                    let overlap = (row.end_ms.min(end) - row.start_ms.max(start)).max(0);
                    (overlap, turn["speaker"].as_str().unwrap())
                })
                .max_by_key(|(overlap, _)| *overlap)
                .filter(|(overlap, _)| *overlap > 0)
                .map(|(_, alias)| alias)
                .unwrap_or("gap")
        })
        .collect();
    let opts = Opts::default();
    let observed = observe_rows(&pcm, &rows, &embedder, opts);
    let verdicts = attribute_observed_rows(&rows, &[], opts, &observed);
    let cohort = super::super::reference_cohort::reference_cohort_for(
        super::super::embedder::EMBEDDING_MODEL_TAG,
    );
    let stats: Vec<_> = observed
        .iter()
        .map(|o| cohort_stats(&o.embedding, cohort, COHORT_TOP_N))
        .collect();
    println!(
        "{}",
        serde_json::json!({"diagnostic":"synthetic_saved_row_header", "manifest_sha256":manifest_hash, "pcm_sha256":pcm_hash, "model_sha256":model_hash, "library_mode":"none", "cuts":"frozen_native_62e53718_scalar_row_bounds", "source_document_sha256":"1d6f597f5b2b62f6646fe02b50276ddd140247783f9c284b6aadb7d2a4a603c3"})
    );
    for (index, verdict) in verdicts.iter().enumerate() {
        println!(
            "{}",
            serde_json::json!({"diagnostic":"synthetic_saved_row", "row":index, "truth":truth[index], "duration_ms":rows[index].end_ms-rows[index].start_ms, "embedded":observed.iter().any(|o| o.index==index), "cluster":verdict.cluster, "reason":verdict.reason.as_str(), "score":verdict.score})
        );
    }
    for (i, a) in observed.iter().enumerate() {
        for (j, b) in observed.iter().enumerate().skip(i + 1) {
            if a.voiced < opts.min_voiced_to_found || b.voiced < opts.min_voiced_to_found {
                continue;
            }
            let raw = cosine(&a.embedding, &b.embedding);
            println!(
                "{}",
                serde_json::json!({"diagnostic":"synthetic_founder_pair", "rows":[a.index,b.index], "truth":[truth[a.index],truth[b.index]], "raw":raw,"z":asnorm(raw,stats[i],stats[j])})
            );
        }
    }
    for (i, a) in observed.iter().enumerate() {
        let mut nearest: Vec<_> = observed
            .iter()
            .enumerate()
            .filter(|(_, b)| b.voiced >= opts.min_voiced_to_found)
            .map(|(j, b)| {
                let raw = cosine(&a.embedding, &b.embedding);
                (asnorm(raw, stats[i], stats[j]), raw, b.index)
            })
            .collect();
        nearest.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!(
            "{}",
            serde_json::json!({"diagnostic":"synthetic_anchor_rank", "row":a.index,"truth":truth[a.index],"top":nearest.iter().take(3).map(|(z,raw,index)|serde_json::json!({"row":index,"truth":truth[*index],"z":z,"raw":raw})).collect::<Vec<_>>()})
        );
    }
    use super::super::segmentation::{
        segmentation_model_path, PyannoteSegmenter, SEG_MODEL_SHA256,
    };
    let segmentation_path = segmentation_model_path().expect("installed segmentation path");
    let segmentation_hash = format!(
        "{:x}",
        Sha256::digest(
            std::fs::read(&segmentation_path).expect("read installed segmentation model")
        )
    );
    assert_eq!(segmentation_hash, SEG_MODEL_SHA256);
    let segmenter =
        PyannoteSegmenter::load(&segmentation_path).expect("load pinned segmentation model");
    println!(
        "{}",
        serde_json::json!({"diagnostic":"synthetic_segmentation_header", "model_sha256":segmentation_hash, "window_samples":160000, "hop_samples":80000})
    );
    for offset in (0..pcm.len()).step_by(80_000) {
        let spans = segmenter
            .speaker_turn_spans_with_origin(&pcm[offset..(offset + 160_000).min(pcm.len())])
            .expect("segment frozen synthetic context");
        let mut supports = vec![[0usize; 3]; rows.len()];
        for span in spans {
            let local = span.origin.local_speaker.trailing_zeros() as usize;
            for (i, row) in rows.iter().enumerate() {
                let start = (row.start_ms as usize * 16).max(offset + span.turn.start);
                let end = (row.end_ms as usize * 16).min(offset + span.turn.end);
                supports[i][local] += end.saturating_sub(start);
            }
        }
        for support_ms in [300, 600, 1200] {
            let owners: Vec<_> = supports
                .iter()
                .map(|s| {
                    let eligible: Vec<_> = s
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| **n >= support_ms * 16)
                        .map(|(i, _)| i)
                        .collect();
                    (eligible.len() == 1).then(|| eligible[0])
                })
                .collect();
            for i in 0..rows.len() {
                for j in i + 1..rows.len() {
                    if matches!((owners[i],owners[j]), (Some(a),Some(b)) if a!=b) {
                        println!(
                            "{}",
                            serde_json::json!({"diagnostic":"synthetic_segmentation_cannot_link", "context_start_ms":offset/16, "support_ms":support_ms, "rows":[i,j], "truth":[truth[i],truth[j]], "founders":observed.iter().any(|o|o.index==i&&o.voiced>=opts.min_voiced_to_found)&&observed.iter().any(|o|o.index==j&&o.voiced>=opts.min_voiced_to_found)})
                        );
                    }
                }
            }
        }
    }
    let local_pairs = local_separation::collect(
        &rows,
        pcm.len(),
        |start, end| segmenter.read_context(&pcm[start..end]),
        &|| false,
    )
    .expect("bounded independent segmentation")
    .separations;
    for &(a, b) in &local_pairs {
        println!(
            "{}",
            serde_json::json!({"diagnostic":"synthetic_retained_local_pair","rows":[a,b],"truth":[truth[a],truth[b]]})
        );
    }
    let corrected =
        attribute_observed_rows_with_separations(&rows, &[], opts, &observed, &local_pairs);
    for (index, verdict) in corrected.iter().enumerate() {
        println!(
            "{}",
            serde_json::json!({"diagnostic":"synthetic_constrained_saved_row","row":index,"truth":truth[index],"cluster":verdict.cluster,"reason":verdict.reason.as_str()})
        );
    }
    assert_ne!(
        corrected[0].cluster, corrected[29].cluster,
        "independent corroborated A/C boundary must survive saved replay"
    );
    assert_eq!(
        corrected[23].cluster, corrected[24].cluster,
        "same-speaker segmentation blip must not split D"
    );
    let public =
        attribute_rows_with_local_turns(&pcm, &rows, &[], &embedder, &segmenter, opts, &|| false)
            .expect("production bounded attribution entry point");
    assert_eq!(
        public
            .iter()
            .map(|v| (v.cluster, v.reason))
            .collect::<Vec<_>>(),
        corrected
            .iter()
            .map(|v| (v.cluster, v.reason))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        attribute_rows_with_local_turns(&pcm, &rows, &[], &embedder, &segmenter, opts, &|| true)
            .unwrap_err(),
        "cancelled"
    );
    assert_eq!(verdicts.len(), rows.len());
}

#[test]
fn local_change_corroborated_by_separate_anchor_groups_prevents_founder_merge() {
    let rows: Vec<_> = (0..5)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4000,
            end_ms: i * 4000 + 3000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<_> = [1.0, 1.0, 0.55, 0.55, 1.0]
        .into_iter()
        .enumerate()
        .map(|(index, c)| Observed {
            index,
            embedding: voice(c),
            voiced: if index == 4 { 20_000 } else { 48_000 },
        })
        .collect();
    let verdicts =
        attribute_observed_rows_with_separations(&rows, &[], Opts::default(), &observed, &[(4, 2)]);
    assert_eq!(verdicts[0].cluster, verdicts[1].cluster);
    assert_eq!(verdicts[2].cluster, verdicts[3].cluster);
    assert_ne!(
        verdicts[0].cluster, verdicts[2].cluster,
        "independent local change plus distinct nearest-anchor groups must survive founder linkage"
    );
    assert_eq!(verdicts[4].cluster, verdicts[0].cluster);
}

#[test]
fn a_talker_the_model_mostly_hears_as_one_is_not_split_by_one_wrong_call() {
    // LUM-0320. One person's six long lines fall in two tight neighbourhoods (0-2 and 3-5)
    // that still sound alike enough to found one speaker. The turn model separated two of
    // the lines once and heard the neighbourhoods as one speaker three times.
    let rows: Vec<_> = (0..6)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4000,
            end_ms: i * 4000 + 3000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<_> = [1.0, 1.0, 1.0, 0.9, 0.9, 0.9]
        .into_iter()
        .enumerate()
        .map(|(index, c)| Observed {
            index,
            embedding: voice(c),
            voiced: 48_000,
        })
        .collect();
    let decide = |opts: Opts| {
        attribute_observed_rows_cancellable(
            &rows,
            LibraryEvidence {
                profiles: &[],
                negatives: &[],
            },
            opts,
            &observed,
            &[(2, 3)],
            &[(0, 4), (1, 5), (2, 4)],
            &[],
            &|| false,
        )
        .unwrap()
    };
    let together = decide(Opts::default());
    assert!(together[0].cluster.is_some());
    assert!(together.iter().all(|v| v.cluster == together[0].cluster));
    let split = decide(Opts {
        turn_agreements: false,
        ..Opts::default()
    });
    assert_eq!(split[0].cluster, split[2].cluster);
    assert_eq!(split[3].cluster, split[5].cluster);
    assert_ne!(
        split[0].cluster, split[3].cluster,
        "without the model's same-speaker readings the one call splits the person"
    );
}

#[test]
fn independent_boundaries_do_not_override_same_voice_acoustic_agreement() {
    let rows: Vec<_> = (0..4)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4000,
            end_ms: i * 4000 + 3000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<_> = (0..4)
        .map(|index| Observed {
            index,
            embedding: voice(1.0),
            voiced: if index == 3 { 20_000 } else { 48_000 },
        })
        .collect();
    let verdicts = attribute_observed_rows_with_separations(
        &rows,
        &[],
        Opts::default(),
        &observed,
        &[(0, 1), (2, 3)],
    );
    assert!(verdicts[0].cluster.is_some());
    assert!(verdicts.iter().all(|v| v.cluster == verdicts[0].cluster));
}

#[test]
fn separations_are_optional_and_do_not_turn_prior_live_labels_into_evidence() {
    let rows: Vec<_> = (0..4)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4000,
            end_ms: i * 4000 + 3000,
            locked_speaker: None,
        })
        .collect();
    // 0.62 sits clearly above the founding floors, so these controls do not hinge on
    // the exact value of either.
    let observed: Vec<_> = [1.0, 1.0, 0.62, 0.62]
        .into_iter()
        .enumerate()
        .map(|(index, c)| Observed {
            index,
            embedding: voice(c),
            voiced: 48_000,
        })
        .collect();
    let unchanged =
        attribute_observed_rows_with_separations(&rows, &[], Opts::default(), &observed, &[]);
    assert_eq!(
        unchanged[0].cluster, unchanged[2].cluster,
        "no independent evidence means no new prohibition"
    );
    let mut corrected = rows.clone();
    corrected[0].locked_speaker = Some("reader-choice".into());
    let locked = attribute_observed_rows_with_separations(
        &corrected,
        &[],
        Opts::default(),
        &observed,
        &[(0, 2)],
    );
    assert_eq!(locked[0].reason, Reason::Locked);
    assert_eq!(locked[0].speaker.as_deref(), Some("reader-choice"));
    assert_eq!(
        locked[1].cluster, locked[2].cluster,
        "a manual name alone does not supply acoustic separation"
    );
}

#[test]
fn local_constraints_preserve_library_names_and_row_order_independence() {
    let original: Vec<_> = (0..4)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4000,
            end_ms: i * 4000 + 3000,
            locked_speaker: None,
        })
        .collect();
    let library = vec![("A".into(), voice(1.0)), ("C".into(), voice(0.55))];
    for order in [[0, 1, 2, 3], [3, 1, 0, 2]] {
        let rows: Vec<_> = order.iter().map(|i| original[*i].clone()).collect();
        let observed: Vec<_> = order
            .iter()
            .enumerate()
            .map(|(index, original)| Observed {
                index,
                embedding: voice(if *original < 2 { 1.0 } else { 0.55 }),
                voiced: 48_000,
            })
            .collect();
        let a = order.iter().position(|i| *i == 0).unwrap();
        let c = order.iter().position(|i| *i == 2).unwrap();
        let verdicts = attribute_observed_rows_with_separations(
            &rows,
            &library,
            Opts::default(),
            &observed,
            &[(a, c)],
        );
        for (index, verdict) in verdicts.iter().enumerate() {
            assert_eq!(
                verdict.speaker.as_deref(),
                Some(if order[index] < 2 { "A" } else { "C" })
            );
        }
        assert_ne!(verdicts[a].cluster, verdicts[c].cluster);
    }
}

#[test]
fn neighbor_fill_cannot_undo_an_overlap_refusal() {
    let rows = vec![
        AttributionRow {
            id: "before".into(),
            start_ms: 0,
            end_ms: 3000,
            locked_speaker: None,
        },
        AttributionRow {
            id: "overlap".into(),
            start_ms: 2500,
            end_ms: 3400,
            locked_speaker: None,
        },
        AttributionRow {
            id: "after".into(),
            start_ms: 3600,
            end_ms: 6600,
            locked_speaker: None,
        },
    ];
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0),
            voiced: 48000,
        },
        Observed {
            index: 1,
            embedding: voice(0.85),
            voiced: 14400,
        },
        Observed {
            index: 2,
            embedding: voice(1.0),
            voiced: 48000,
        },
    ];
    let verdicts = attribute_observed_rows(&rows, &[], Opts::default(), &observed);
    assert_eq!(verdicts[0].cluster, verdicts[2].cluster);
    assert!(verdicts[0].cluster.is_some());
    assert!(
        verdicts[1].cluster.is_none(),
        "negative neighbor gap must not override acoustic overlap exclusion"
    );
}

#[test]
fn library_rescue_cannot_reuse_a_cluster_with_an_overlapping_member() {
    let rows = vec![
        AttributionRow {
            id: "founder".into(),
            start_ms: 0,
            end_ms: 3000,
            locked_speaker: None,
        },
        AttributionRow {
            id: "short-one".into(),
            start_ms: 4000,
            end_ms: 4600,
            locked_speaker: None,
        },
        AttributionRow {
            id: "short-two".into(),
            start_ms: 4300,
            end_ms: 4900,
            locked_speaker: None,
        },
    ];
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0),
            voiced: 48000,
        },
        Observed {
            index: 1,
            embedding: voice(0.0),
            voiced: 9600,
        },
        Observed {
            index: 2,
            embedding: voice(0.0),
            voiced: 9600,
        },
    ];
    let opts = Opts {
        assign_z: f32::INFINITY,
        min_rows_to_corroborate: 3,
        ..Opts::default()
    };
    let library = vec![("C".into(), voice(0.0))];
    let verdicts = attribute_observed_rows(&rows, &library, opts, &observed);
    assert_eq!(verdicts[1].reason, Reason::LibraryVouched);
    assert!(
        verdicts[2].cluster.is_none(),
        "library rescue must honor overlap exclusions before cluster reuse"
    );
    let mut sequential = rows;
    sequential[2].start_ms = 5000;
    sequential[2].end_ms = 5600;
    let control = attribute_observed_rows(&sequential, &library, opts, &observed);
    assert_eq!(control[2].reason, Reason::LibraryVouched);
    assert_eq!(control[1].cluster, control[2].cluster);
}

#[test]
fn separated_anchor_components_also_exclude_decisively_matched_residual_candidates() {
    let rows: Vec<_> = (0..6)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4000,
            end_ms: i * 4000 + 3000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<_> = [1.0, 1.0, 0.55, 0.55, 1.0, 0.55]
        .into_iter()
        .enumerate()
        .map(|(index, c)| Observed {
            index,
            embedding: voice(c),
            voiced: if index >= 4 { 20000 } else { 48000 },
        })
        .collect();
    let cohort = super::super::reference_cohort::reference_cohort_for(
        super::super::embedder::EMBEDDING_MODEL_TAG,
    );
    let stats: Vec<_> = observed
        .iter()
        .map(|o| cohort_stats(&o.embedding, cohort, COHORT_TOP_N))
        .collect();
    let raw: Vec<Vec<_>> = observed
        .iter()
        .map(|a| {
            observed
                .iter()
                .map(|b| cosine(&a.embedding, &b.embedding))
                .collect()
        })
        .collect();
    let sim: Vec<Vec<_>> = raw
        .iter()
        .enumerate()
        .map(|(i, row)| {
            row.iter()
                .enumerate()
                .map(|(j, &r)| asnorm(r, stats[i], stats[j]))
                .collect()
        })
        .collect();
    let constraints = local_separation::corroborate(
        &rows,
        &observed,
        &raw,
        &sim,
        &stats,
        Opts::default(),
        &[(0, 2)],
        &[],
        &|| false,
    )
    .unwrap();
    assert!(constraints.conflicts(0, 2));
    assert!(constraints.conflicts(4,5),"known component exclusions must also gate residual candidates that decisively match those components");
    assert!(!constraints.conflicts(0, 4));
}

// Manual rows that overlap a founder may not join its cluster, so they can
// never vouch for filling the row between them. The fill's own membership
// check is pinned by the next test.
#[test]
fn manual_rows_overlapping_a_founder_cannot_vouch_for_a_fill() {
    let mut rows = vec![
        AttributionRow {
            id: "long".into(),
            start_ms: 0,
            end_ms: 5000,
            locked_speaker: None,
        },
        AttributionRow {
            id: "manual-before".into(),
            start_ms: 3000,
            end_ms: 3400,
            locked_speaker: Some("reader".into()),
        },
        AttributionRow {
            id: "candidate".into(),
            start_ms: 3500,
            end_ms: 4000,
            locked_speaker: None,
        },
        AttributionRow {
            id: "manual-after".into(),
            start_ms: 4100,
            end_ms: 4500,
            locked_speaker: Some("reader".into()),
        },
    ];
    let mut observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0),
            voiced: 80000,
        },
        Observed {
            index: 1,
            embedding: voice(1.0),
            voiced: 6400,
        },
        Observed {
            index: 2,
            embedding: voice(0.85),
            voiced: 8000,
        },
        Observed {
            index: 3,
            embedding: voice(1.0),
            voiced: 6400,
        },
    ];
    // The candidate is heard, so this pins the fill's cannot-link guard on the path that
    // fills heard rows, which is off by default (LUM-0310).
    let opts = Opts {
        assign_z: f32::INFINITY,
        heard_fill: HeardFill::Any,
        ..Opts::default()
    };
    let refused = attribute_observed_rows(&rows, &[], opts, &observed);
    assert!(refused[0].cluster.is_some());
    // The reviewed row-attribution safeguards apply cannot-link to every later
    // join, including a manual row's association: both manual rows overlap the
    // long row, so neither may join its cluster or vouch for a fill.
    assert_ne!(refused[1].cluster, refused[0].cluster);
    assert_ne!(refused[3].cluster, refused[0].cluster);
    assert!(
        refused[2].cluster.is_none(),
        "nearby agreeing rows cannot erase an overlap with another cluster member"
    );
    rows[0].end_ms = 2500;
    observed[0].voiced = 40000;
    let enclosed = attribute_observed_rows(&rows, &[], opts, &observed);
    assert_eq!(enclosed[2].reason, Reason::Enclosed);
    assert_eq!(enclosed[2].cluster, enclosed[0].cluster);
}

#[test]
fn neighbor_fill_checks_nonadjacent_members_of_the_agreed_clusters() {
    // Reviewed cannot-link keeps overlapping rows out of one cluster, so the
    // non-adjacent member must come from the other cluster the agreeing name
    // spans: two manual rows with one owner land in over-split clusters.
    let row = |id: &str, start_ms: i64, end_ms: i64, locked: Option<&str>| AttributionRow {
        id: id.into(),
        start_ms,
        end_ms,
        locked_speaker: locked.map(Into::into),
    };
    for overlaps in [true, false] {
        let member_end = if overlaps { 3_600 } else { 3_450 };
        let rows = vec![
            row("founder-k1", 0, 2_000, None),
            row("member-k2", 2_100, member_end, None),
            row("manual-before-k1", 3_000, 3_400, Some("reader")),
            row("candidate", 3_500, 4_000, None),
            row("manual-after-k2", 4_100, 4_500, Some("reader")),
        ];
        let observed = vec![
            Observed {
                index: 0,
                embedding: voice(1.0),
                voiced: 48_000,
            },
            Observed {
                index: 1,
                embedding: voice(0.0),
                voiced: 48_000,
            },
            Observed {
                index: 2,
                embedding: voice(1.0),
                voiced: 6_400,
            },
            Observed {
                index: 4,
                embedding: voice(0.0),
                voiced: 6_400,
            },
        ];
        let verdicts = attribute_observed_rows(&rows, &[], Opts::default(), &observed);
        assert_eq!(verdicts[2].cluster, verdicts[0].cluster);
        assert_eq!(verdicts[4].cluster, verdicts[1].cluster);
        assert_ne!(verdicts[0].cluster, verdicts[1].cluster);
        if overlaps {
            assert_eq!(
                verdicts[3].cluster, None,
                "agreeing neighbours cannot vouch across a non-adjacent overlapping member"
            );
        } else {
            assert_eq!(verdicts[3].reason, Reason::Enclosed);
            assert_eq!(verdicts[3].cluster, verdicts[0].cluster);
        }
    }
}

#[test]
fn a_heard_line_between_one_speakers_lines_keeps_no_name_when_its_voice_is_someone_else() {
    // LUM-0310: a newcomer's first words between two of the current speaker's lines. Its
    // voice is heard and matches nobody known, so its neighbours may not name it.
    let row = |id: &str, start_ms: i64, end_ms: i64| AttributionRow {
        id: id.into(),
        start_ms,
        end_ms,
        locked_speaker: None,
    };
    let rows = vec![
        row("speaker-a", 0, 3_000),
        row("newcomer", 3_200, 3_900),
        row("speaker-a-again", 4_100, 7_000),
    ];
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0),
            voiced: 48_000,
        },
        Observed {
            index: 1,
            embedding: voice(0.0),
            voiced: 8_000,
        },
        Observed {
            index: 2,
            embedding: voice(1.0),
            voiced: 46_000,
        },
    ];
    let verdicts = attribute_observed_rows(&rows, &[], Opts::default(), &observed);
    assert!(verdicts[0].cluster.is_some());
    assert_eq!(verdicts[2].cluster, verdicts[0].cluster);
    assert_eq!(
        verdicts[1].cluster, None,
        "the newcomer's line keeps no name"
    );
    assert_eq!(verdicts[1].reason, Reason::Ambiguous);

    // Never filling heard rows leaves it unnamed too.
    let never = Opts {
        heard_fill: HeardFill::Never,
        ..Opts::default()
    };
    let unfilled = attribute_observed_rows(&rows, &[], never, &observed);
    assert_eq!(unfilled[1].cluster, None);

    // Filling heard rows as well gives the newcomer the surrounding speaker's name.
    let old_rule = Opts {
        heard_fill: HeardFill::Any,
        ..Opts::default()
    };
    let filled = attribute_observed_rows(&rows, &[], old_rule, &observed);
    assert_eq!(filled[1].reason, Reason::Enclosed);
    assert_eq!(filled[1].cluster, filled[0].cluster);
}

#[test]
fn a_heard_line_may_be_filled_only_when_its_voice_and_its_neighbours_agree() {
    // LUM-0310. `MarginOnly`, the default: a heard row whose voice cleared the recognition
    // bar and whose best match is the group its agreeing neighbours share lost only on the
    // runner-up margin — voice and context point at one person.
    let bar = Opts::default().assign_z;
    let with = |heard_fill| Opts {
        heard_fill,
        ..Opts::default()
    };
    let margin = with(HeardFill::MarginOnly);
    assert_eq!(Opts::default().heard_fill, HeardFill::MarginOnly);
    assert!(heard_row_may_fill(margin, bar, true));
    assert!(heard_row_may_fill(margin, bar + 3.0, true));
    assert!(
        !heard_row_may_fill(margin, bar - 0.01, true),
        "under the bar"
    );
    assert!(!heard_row_may_fill(margin, 0.0, true), "matches nobody");
    assert!(
        !heard_row_may_fill(margin, bar + 3.0, false),
        "neighbours are not its best"
    );
    assert!(heard_row_may_fill(with(HeardFill::Any), -2.0, false));
    assert!(!heard_row_may_fill(with(HeardFill::Never), bar + 3.0, true));
}

#[test]
fn a_heard_line_refused_its_own_group_is_not_named_after_another_groups_neighbours() {
    // The voice matches group c well, but the line overlaps one of c's rows, so cannot-link
    // refuses it; the rows on both sides belong to another group, c'. The old rule named it
    // c'; the default leaves it unnamed.
    let row = |id: &str, start_ms: i64, end_ms: i64| AttributionRow {
        id: id.into(),
        start_ms,
        end_ms,
        locked_speaker: None,
    };
    let rows = vec![
        row("c", 0, 2_000),
        row("c-overlapping-the-candidate", 2_100, 6_600),
        row("c-prime-before", 3_200, 6_200),
        row("candidate", 6_300, 6_800),
        row("c-prime-after", 7_000, 10_000),
    ];
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0),
            voiced: 32_000,
        },
        Observed {
            index: 1,
            embedding: voice(1.0),
            voiced: 64_000,
        },
        Observed {
            index: 2,
            embedding: voice(0.0),
            voiced: 48_000,
        },
        Observed {
            index: 3,
            embedding: voice(1.0),
            voiced: 8_000,
        },
        Observed {
            index: 4,
            embedding: voice(0.0),
            voiced: 48_000,
        },
    ];
    let verdicts = attribute_observed_rows(&rows, &[], Opts::default(), &observed);
    let (c, c_prime) = (verdicts[0].cluster, verdicts[2].cluster);
    assert!(c.is_some() && c_prime.is_some() && c != c_prime);
    assert_eq!(verdicts[1].cluster, c);
    assert_eq!(verdicts[4].cluster, c_prime);
    assert_eq!(
        verdicts[3].cluster, None,
        "refused its own group, not given the neighbours'"
    );
    assert_eq!(verdicts[3].reason, Reason::Ambiguous);

    let old_rule = Opts {
        heard_fill: HeardFill::Any,
        ..Opts::default()
    };
    let filled = attribute_observed_rows(&rows, &[], old_rule, &observed);
    assert_eq!(filled[3].reason, Reason::Enclosed);
    assert_eq!(filled[3].cluster, filled[2].cluster);
}

#[test]
fn an_unheard_line_between_one_speakers_lines_still_takes_their_name() {
    // A line with no voice to judge has only context, and agreeing neighbours with no
    // hand-off between them are that context (LUM-0310 keeps this fill).
    let row = |id: &str, start_ms: i64, end_ms: i64| AttributionRow {
        id: id.into(),
        start_ms,
        end_ms,
        locked_speaker: None,
    };
    let rows = vec![
        row("speaker-a", 0, 3_000),
        row("too-short-to-hear", 3_200, 3_260),
        row("speaker-a-again", 3_400, 6_300),
    ];
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0),
            voiced: 48_000,
        },
        Observed {
            index: 2,
            embedding: voice(1.0),
            voiced: 46_000,
        },
    ];
    let verdicts = attribute_observed_rows(&rows, &[], Opts::default(), &observed);
    assert_eq!(verdicts[1].reason, Reason::Enclosed);
    assert_eq!(verdicts[1].cluster, verdicts[0].cluster);
}

#[test]
fn two_enrolled_people_who_sound_alike_are_not_founded_as_one() {
    // Rows 0-1 are one enrolled person and rows 2-3 another. The two voices
    // are close enough to merge at the founding bar, but each row matches
    // its own library profile decisively, so the library keeps them apart
    // without any boundary evidence.
    let rows: Vec<_> = (0..4)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4000,
            end_ms: i * 4000 + 3000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<_> = (0..4)
        .map(|index| Observed {
            index,
            embedding: voice(if index < 2 { 1.0 } else { 0.62 }),
            voiced: 48_000,
        })
        .collect();
    let library = vec![("A".into(), voice(1.0)), ("C".into(), voice(0.62))];

    let merged = attribute_observed_rows(
        &rows,
        &library,
        Opts {
            library_separates: false,
            ..Opts::default()
        },
        &observed,
    );
    assert_eq!(
        merged[0].cluster, merged[2].cluster,
        "control: without the library the two voices found one speaker"
    );

    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert_ne!(verdicts[0].cluster, verdicts[2].cluster);
    assert_eq!(verdicts[0].cluster, verdicts[1].cluster);
    assert_eq!(verdicts[2].cluster, verdicts[3].cluster);
    for (index, verdict) in verdicts.iter().enumerate() {
        assert_eq!(
            verdict.speaker.as_deref(),
            Some(if index < 2 { "A" } else { "C" })
        );
    }
}

#[test]
fn one_voice_enrolled_twice_stays_one_speaker_with_one_name() {
    // Two enrolments of one voice (cosine 0.97). Its rows sit alternately a
    // little closer to one or the other, so each is "decisively" a different
    // profile — which, ungrouped, split the person in two and alternated
    // the names row by row.
    let unit = |v: [f32; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let mut out = vec![0.0; 256];
        out[0] = v[0] / n;
        out[1] = v[1] / n;
        out[2] = v[2] / n;
        out
    };
    let library = vec![
        ("first".into(), unit([1.0, 0.0, 0.0])),
        ("second".into(), unit([0.97, 0.0, 0.243])),
        ("other".into(), voice(0.2)),
    ];
    let rows: Vec<_> = (0..4)
        .map(|i| AttributionRow {
            id: format!("row-{i}"),
            start_ms: i * 4000,
            end_ms: i * 4000 + 3000,
            locked_speaker: None,
        })
        .collect();
    let observed: Vec<_> = (0..4)
        .map(|index| Observed {
            index,
            embedding: if index % 2 == 0 {
                unit([0.995, 0.0, 0.1])
            } else {
                unit([0.97, 0.0, 0.243])
            },
            voiced: 48_000,
        })
        .collect();
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert!(verdicts.iter().all(|v| v.cluster == verdicts[0].cluster));
    assert!(verdicts[0].cluster.is_some());
    let names: std::collections::BTreeSet<_> = verdicts.iter().map(|v| v.speaker.clone()).collect();
    assert_eq!(names.len(), 1, "one person, one name: {names:?}");
    assert!(names.iter().all(Option::is_some));
}

#[test]
fn a_short_row_that_is_decisively_someone_else_is_not_recognised_into_a_founder() {
    let rows = vec![
        AttributionRow {
            id: "founder".into(),
            start_ms: 0,
            end_ms: 3000,
            locked_speaker: None,
        },
        AttributionRow {
            id: "short".into(),
            start_ms: 4000,
            end_ms: 5000,
            locked_speaker: None,
        },
    ];
    let observed = vec![
        Observed {
            index: 0,
            embedding: voice(1.0),
            voiced: 48_000,
        },
        Observed {
            index: 1,
            embedding: voice(0.55),
            voiced: 16_000,
        },
    ];
    let library = vec![("A".into(), voice(1.0)), ("C".into(), voice(0.55))];
    let control = attribute_observed_rows(
        &rows,
        &library,
        Opts {
            library_separates: false,
            ..Opts::default()
        },
        &observed,
    );
    assert_eq!(
        control[1].cluster, control[0].cluster,
        "control: the short row is recognised into the founder on its voice alone"
    );
    let verdicts = attribute_observed_rows(&rows, &library, Opts::default(), &observed);
    assert_eq!(verdicts[0].speaker.as_deref(), Some("A"));
    assert_ne!(verdicts[1].cluster, verdicts[0].cluster);
    assert_ne!(verdicts[1].speaker.as_deref(), Some("A"));
}
