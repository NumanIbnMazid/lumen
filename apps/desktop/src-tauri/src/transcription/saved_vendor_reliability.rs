//! Saved acoustic decisions over frozen vendor rows; no vendor socket or UI.
use super::*;
use crate::speaker_engine::{row_attribution, segmentation};

#[derive(Clone, Deserialize, Serialize)]
struct SourceRow {
    row: u32,
    start_ms: i64,
    end_ms: i64,
}

fn source_rows(
    capture: &Value,
    fixture: &VerifiedFixture,
    variant: &str,
) -> Result<Vec<SourceRow>, &'static str> {
    if capture["schema_version"] != 1
        || capture["lane"] != "headless_native_core"
        || capture["fixture_id"] != fixture.manifest.id
        || capture["variant"] != variant
        || capture["manifest_sha256"] != fixture.manifest_sha256
        || capture["truth_sha256"] != fixture.truth_sha256
        || capture["input_samples"] != fixture.pcm.len()
        || capture["sample_rate"] != RATE
        || capture["clean_pcm_sha256"] != fixture.manifest.clean_pcm_sha256
        || capture["adverse_pcm_sha256"] != fixture.manifest.adverse_pcm_sha256
        || !matches!(
            capture["vendor"].as_str(),
            Some("soniox" | "speechmatics" | "elevenlabs")
        )
        || !matches!(capture["library_mode"].as_str(), Some("none" | "heldout"))
    {
        return Err("source capture generation differs from fixture");
    }
    let duration = fixture.pcm.len() as u64 * 1000 / u64::from(RATE);
    let drained = |value: &Value| {
        value
            .as_u64()
            .is_some_and(|ms| ms >= duration.saturating_sub(100))
    };
    if ["worker_started", "embedder_loaded", "acoustic_settled"]
        .iter()
        .any(|key| capture[key] != true)
        || capture["dropped_audio_ms"] != 0
        || !drained(&capture["sent_audio_ms"])
        || (!capture["uplink_wire_audio_ms"].is_null()
            && !drained(&capture["uplink_wire_audio_ms"]))
        || (capture["vendor"] == "soniox" && !drained(&capture["uplink_wire_audio_ms"]))
    {
        return Err("source capture is unhealthy");
    }
    let rows: Vec<SourceRow> = serde_json::from_value(capture["final_snapshot"]["rows"].clone())
        .map_err(|_| "invalid source rows")?;
    let mut ids = BTreeSet::new();
    if rows.is_empty()
        || rows.len() > MAX_ROWS
        || rows.iter().any(|row| {
            !ids.insert(row.row)
                || row.start_ms < 0
                || row.end_ms <= row.start_ms
                || row.start_ms as u64 >= duration
        })
    {
        return Err("source row bounds or identities invalid");
    }
    Ok(rows)
}

fn cache_directory(key: &str) -> PathBuf {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().expect("home").join(".cache"))
        .join("lumen/eval")
        .canonicalize()
        .expect("evaluation cache");
    let path = PathBuf::from(std::env::var_os(key).expect("evaluation directory required"))
        .canonicalize()
        .expect("evaluation directory exists");
    assert!(
        path.starts_with(cache),
        "evaluation must remain in its cache"
    );
    path
}

#[test]
#[ignore = "frozen synthetic vendor capture and installed pinned models required"]
fn synthetic_saved_speaker_reliability() {
    let directory = cache_directory("LUMEN_SAVED_RELIABILITY_DIR");
    let fixture_directory = cache_directory("LUMEN_RELIABILITY_FIXTURE_DIR");
    let capture_path = confined_file(&directory, "capture.json").expect("confined source capture");
    assert!(
        std::fs::metadata(&capture_path)
            .expect("capture metadata")
            .len()
            <= 64 * 1024 * 1024
    );
    let capture_bytes = std::fs::read(capture_path).expect("source capture");
    let capture: Value = serde_json::from_slice(&capture_bytes).expect("valid capture JSON");
    let variant = capture["variant"].as_str().expect("capture variant");
    let fixture = load_fixture(&fixture_directory, variant).expect("verified disjoint fixture");
    let source = source_rows(&capture, &fixture, variant).expect("healthy generation-bound rows");
    let mode =
        std::env::var("LUMEN_SAVED_RELIABILITY_LIBRARY").expect("explicit saved library mode");
    let mode = LibraryMode::parse(Some(&mode)).expect("saved heldout or none");
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("saved.json"))
        .expect("fresh saved output");
    let embedding_path = embedder::embedding_model_path().expect("installed embedding model");
    let segmentation_path = segmentation::segmentation_model_path().expect("installed turn model");
    let file_hash = |path: &Path| {
        format!(
            "{:x}",
            Sha256::digest(std::fs::read(path).expect("model bytes"))
        )
    };
    let embedding_hash = file_hash(&embedding_path);
    let segmentation_hash = file_hash(&segmentation_path);
    assert_eq!(embedding_hash, embedder::EMBEDDING_MODEL_SHA256);
    assert_eq!(segmentation_hash, segmentation::SEG_MODEL_SHA256);
    let embedder = SpeakerEmbedder::load(&embedding_path).expect("load embedder");
    let segmenter =
        segmentation::PyannoteSegmenter::load(&segmentation_path).expect("load segmenter");
    let library = if mode == LibraryMode::HeldOut {
        enrollment_profiles(&fixture, &embedder)
    } else {
        Vec::new()
    };
    let rows: Vec<_> = source
        .iter()
        .map(|row| row_attribution::AttributionRow {
            id: format!("r{}", row.row),
            start_ms: row.start_ms,
            end_ms: row.end_ms,
            locked_speaker: None,
        })
        .collect();
    let pcm: Vec<_> = fixture.pcm.iter().map(|s| *s as f32 / 32768.0).collect();
    let verdicts = row_attribution::attribute_rows_with_local_turns(
        &pcm,
        &rows,
        &library,
        &embedder,
        &segmenter,
        row_attribution::Opts::default(),
        &|| false,
    )
    .expect("production saved attribution");
    assert_eq!(verdicts.len(), rows.len());
    let decisions: Vec<_> = rows.iter().zip(&source).zip(&verdicts).map(|((row, source), verdict)| {
        assert_eq!(verdict.id, row.id);
        serde_json::json!({"row":source.row,"start_ms":row.start_ms,"end_ms":row.end_ms,
            "cluster":verdict.cluster,"profile_id":verdict.speaker,"reason":verdict.reason.as_str()})
    }).collect();
    let result = serde_json::json!({
        "schema_version":1,"lane":"offline_saved_acoustic_attribution",
        "source_capture_sha256":format!("{:x}",Sha256::digest(&capture_bytes)),
        "source_vendor":capture["vendor"],"source_library_mode":capture["library_mode"],
        "fixture_id":fixture.manifest.id,"variant":variant,"library_mode":mode.as_str(),
        "manifest_sha256":fixture.manifest_sha256,"truth_sha256":fixture.truth_sha256,
        "embedding_model_sha256":embedding_hash,"segmentation_model_sha256":segmentation_hash,
        "enrollment":fixture.manifest.enrollment.iter().filter(|_|mode==LibraryMode::HeldOut).map(|clip|serde_json::json!({
            "profile_id":clip.speaker,"pcm_sha256":clip.pcm_sha256,"source_start":clip.source_start,
            "source_end":clip.source_end,"used_start":0,"used_end":(clip.source_end-clip.source_start)/2
        })).collect::<Vec<_>>(),
        "profiles":library.iter().map(|(id,_)|id).collect::<Vec<_>>(),"rows":decisions,
        "limitations":["Frozen captured rows, not a new vendor session", "Algorithmic saved decisions, not persistence or native UI", "No live latency or dwell measurement"]
    });
    serde_json::to_writer(&mut output, &result).expect("write scalar saved result");
    output.write_all(b"\n").expect("finish result");
    output.sync_all().expect("persist result");
    println!("saved speaker decisions captured for {} rows", rows.len());
}

#[test]
fn frozen_saved_capture_rejects_drops_bad_generation_and_mutated_row_ids() {
    let fixture = VerifiedFixture {
        manifest: FixtureManifest {
            id: FIXTURE_ID.into(),
            sample_rate: RATE,
            samples: 16000,
            enrollment: Vec::new(),
            turns: Vec::new(),
            clean_pcm_sha256: "a".repeat(64),
            adverse_pcm_sha256: "b".repeat(64),
        },
        manifest_sha256: "c".repeat(64),
        truth_sha256: "d".repeat(64),
        pcm: vec![0; 16000],
        enrollment: Vec::new(),
    };
    let capture = serde_json::json!({"schema_version":1,"lane":"headless_native_core","fixture_id":FIXTURE_ID,
        "variant":"clean","manifest_sha256":fixture.manifest_sha256,"truth_sha256":fixture.truth_sha256,
        "clean_pcm_sha256":fixture.manifest.clean_pcm_sha256,"adverse_pcm_sha256":fixture.manifest.adverse_pcm_sha256,
        "input_samples":16000,"sample_rate":RATE,"vendor":"soniox","library_mode":"none",
        "worker_started":true,"embedder_loaded":true,"acoustic_settled":true,"dropped_audio_ms":0,
        "sent_audio_ms":1000,"uplink_wire_audio_ms":1000,
        "final_snapshot":{"rows":[{"row":1,"start_ms":0,"end_ms":500},{"row":2,"start_ms":500,"end_ms":1000}]}});
    assert_eq!(source_rows(&capture, &fixture, "clean").unwrap().len(), 2);
    for (key, value) in [
        ("dropped_audio_ms", serde_json::json!(20)),
        ("manifest_sha256", serde_json::json!("wrong")),
        ("uplink_wire_audio_ms", Value::Null),
        ("acoustic_settled", serde_json::json!(false)),
    ] {
        let mut bad = capture.clone();
        bad[key] = value;
        assert!(source_rows(&bad, &fixture, "clean").is_err());
    }
    let mut duplicate = capture;
    duplicate["final_snapshot"]["rows"][1]["row"] = serde_json::json!(1);
    assert!(source_rows(&duplicate, &fixture, "clean").is_err());
}
