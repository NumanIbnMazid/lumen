//! Opt-in retained word evidence for registered synthetic replay fixtures.
use super::*;
use crate::db::{TranscriptLexicalEvidenceJson, TranscriptSegmentRow};

const TEXT_LIMIT: usize = 8 * 1024 * 1024;
const ARTIFACT_LIMIT: usize = 64 * 1024 * 1024;

fn parse_flag(value: Option<&str>) -> Result<bool, &'static str> {
    match value {
        None => Ok(false),
        Some("1") => Ok(true),
        _ => Err("lexical export flag must be absent or 1"),
    }
}

pub(super) fn enabled() -> Result<bool, &'static str> {
    match std::env::var("LUMEN_RELIABILITY_EXPORT_LEXICAL") {
        Ok(value) => parse_flag(Some(&value)),
        Err(std::env::VarError::NotPresent) => parse_flag(None),
        Err(_) => Err("lexical export flag must be UTF-8"),
    }
}

fn confine(path: &Path, cache: &Path) -> Result<(), &'static str> {
    let cache = cache.canonicalize().map_err(|_| "cache missing")?;
    let path = path
        .canonicalize()
        .map_err(|_| "output must already exist")?;
    if !path.is_dir() || !path.starts_with(cache) {
        return Err("output is outside evaluation cache");
    }
    Ok(())
}

pub(super) fn confine_output(path: &Path) -> Result<(), &'static str> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".cache")))
        .ok_or("cache root unavailable")?
        .join("lumen/eval");
    confine(path, &cache)
}

fn project_rows(
    exporter: &mut SnapshotExporter,
    rows: &[TranscriptSegmentRow],
    mut evidence: HashMap<String, Vec<TranscriptLexicalEvidenceJson>>,
    text_limit: usize,
) -> Result<Vec<Value>, &'static str> {
    if rows.len() > MAX_ROWS {
        return Err("lexical row limit exceeded");
    }
    let mut text_bytes = 0usize;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let units = evidence.remove(&row.id).unwrap_or_default();
        if row.text.len() > 64 * 1024 || units.len() > 512 {
            return Err("lexical source limit exceeded");
        }
        for text in std::iter::once(row.text.as_str()).chain(units.iter().map(|u| u.text.as_str()))
        {
            text_bytes = text_bytes
                .checked_add(text.len())
                .ok_or("text size overflow")?;
            if text_bytes > text_limit {
                return Err("lexical text limit exceeded");
            }
        }
        if units
            .iter()
            .any(|u| u.score.is_some_and(|s| !s.is_finite()))
        {
            return Err("nonfinite retained lexical score");
        }
        result.push(serde_json::json!({
            "row": ordinal(&mut exporter.rows, &row.id)?,
            "start_ms": row.start_ms, "end_ms": row.end_ms, "text": row.text,
            "units": units.iter().map(|u| serde_json::json!({
                "text":u.text,"start_ms":u.start_ms,"end_ms":u.end_ms,"score":u.score
            })).collect::<Vec<_>>()
        }));
    }
    if !evidence.is_empty() {
        return Err("lexical evidence has no source row");
    }
    Ok(result)
}

pub(super) fn final_snapshot(
    exporter: &mut SnapshotExporter,
    buffer: &LiveTranscriptBuffer,
    started: Instant,
    vendor: &str,
    include_lexical: bool,
) -> Result<Value, &'static str> {
    if !include_lexical {
        return serde_json::to_value(exporter.snapshot(buffer, started)?)
            .map_err(|_| "snapshot serialization failed");
    }
    let score_kind = match vendor {
        "speechmatics" => "speechmatics_final_alternative_confidence",
        "soniox" => "soniox_final_token_confidence",
        "elevenlabs" => "elevenlabs_final_word_logprob",
        _ => return Err("unsupported lexical vendor"),
    };
    let (rows, evidence) = buffer.snapshot_segments_with_lexical_evidence();
    let lexical_rows = project_rows(exporter, &rows, evidence, TEXT_LIMIT)?;
    let mut snapshot = serde_json::to_value(exporter.snapshot_rows(buffer, started, rows)?)
        .map_err(|_| "snapshot serialization failed")?;
    snapshot["lexical_schema_version"] = serde_json::json!(1);
    snapshot["lexical_score_kind"] = serde_json::json!(score_kind);
    snapshot["lexical_rows"] = serde_json::json!(lexical_rows);
    Ok(snapshot)
}

fn encode_limited(value: &Value, limit: usize) -> Result<Vec<u8>, &'static str> {
    struct Limited {
        bytes: Vec<u8>,
        limit: usize,
    }
    impl Write for Limited {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
                return Err(std::io::Error::other("capture byte limit exceeded"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut output = Limited {
        bytes: Vec::new(),
        limit: limit.saturating_sub(1),
    };
    serde_json::to_writer(&mut output, value)
        .map_err(|_| "capture serialization or size failed")?;
    Ok(output.bytes)
}

pub(super) fn encode_capture(value: &Value) -> Result<Vec<u8>, &'static str> {
    // Reserve one byte for the newline written by the caller.
    encode_limited(value, ARTIFACT_LIMIT)
}

#[test]
fn lexical_capture_retains_unicode_empty_and_saturated_evidence_without_raw_ids() {
    let buffer = LiveTranscriptBuffer::new("lexical-capture-test".into());
    buffer.push_final_segment(
        0,
        1000,
        "  café, café!".into(),
        Some("en".into()),
        None,
        None,
    );
    buffer.push_final_segment(1000, 1200, "end".into(), Some("en".into()), None, None);
    let rows = buffer.snapshot_segments();
    let units = vec![
        TranscriptLexicalEvidenceJson {
            text: "café".into(),
            start_ms: 80,
            end_ms: 350,
            score: Some(-0.25),
        };
        512
    ];
    let mut exporter = SnapshotExporter::default();
    let exported = project_rows(
        &mut exporter,
        &rows,
        HashMap::from([(rows[0].id.clone(), units.clone())]),
        TEXT_LIMIT,
    )
    .unwrap();
    assert_eq!(exported[0]["text"], rows[0].text);
    assert_eq!(exported[0]["units"].as_array().unwrap().len(), 512);
    assert_eq!(exported[0]["units"][0]["score"], -0.25);
    assert_eq!(exported[1]["units"], serde_json::json!([]));
    let serialized = serde_json::to_string(&exported).unwrap();
    for row in &rows {
        assert!(!serialized.contains(&row.id));
    }
    let scalar = exporter
        .snapshot_rows(&buffer, Instant::now(), rows.clone())
        .unwrap();
    for (scalar, lexical) in scalar.rows.iter().zip(&exported) {
        assert_eq!(scalar.row, lexical["row"].as_u64().unwrap() as u32);
        assert_eq!(scalar.start_ms, lexical["start_ms"].as_i64().unwrap());
        assert_eq!(scalar.end_ms, lexical["end_ms"].as_i64().unwrap());
    }
    let mut excessive = units;
    excessive.push(excessive[0].clone());
    assert!(project_rows(
        &mut exporter,
        &rows,
        HashMap::from([(rows[0].id.clone(), excessive)]),
        TEXT_LIMIT
    )
    .is_err());
    let default = final_snapshot(&mut exporter, &buffer, Instant::now(), "soniox", false).unwrap();
    assert!(default.get("lexical_rows").is_none());
    assert!(!serde_json::to_string(&default).unwrap().contains("café"));
}

#[test]
fn lexical_capture_rejects_unit_only_overflow_nonfinite_and_escaped_artifact_overflow() {
    let buffer = LiveTranscriptBuffer::new("lexical-capture-limits".into());
    buffer.push_final_segment(0, 1000, "x".into(), Some("en".into()), None, None);
    let rows = buffer.snapshot_segments();
    let mut unit = TranscriptLexicalEvidenceJson {
        text: "y".repeat(100),
        start_ms: 0,
        end_ms: 1000,
        score: None,
    };
    let mut exporter = SnapshotExporter::default();
    assert!(project_rows(
        &mut exporter,
        &rows,
        HashMap::from([(rows[0].id.clone(), vec![unit.clone()])]),
        100
    )
    .is_err());
    unit.score = Some(f64::NAN);
    assert!(project_rows(
        &mut exporter,
        &rows,
        HashMap::from([(rows[0].id.clone(), vec![unit])]),
        TEXT_LIMIT
    )
    .is_err());
    let escaped = serde_json::json!({"snapshots":["\u{0001}".repeat(20)]});
    assert!(encode_limited(&escaped, 64).is_err());
    let complete = serde_json::to_vec(&escaped).unwrap();
    assert_eq!(
        encode_limited(&escaped, complete.len() + 1).unwrap(),
        complete
    );
    assert!(encode_limited(&escaped, complete.len()).is_err());
    assert!(!parse_flag(None).unwrap());
    assert!(parse_flag(Some("1")).unwrap());
    for invalid in ["0", "true", "", " 1"] {
        assert!(parse_flag(Some(invalid)).is_err());
    }
}

#[test]
fn lexical_capture_exports_the_retained_pair_with_provider_score_semantics() {
    let buffer = LiveTranscriptBuffer::new("lexical-retained-pair".into());
    buffer.push_final_segment_with_lexical_evidence(
        0,
        1000,
        "Hello, café!".into(),
        Some("en".into()),
        None,
        None,
        vec![
            TranscriptLexicalEvidenceJson {
                text: "Hello,".into(),
                start_ms: 50,
                end_ms: 400,
                score: Some(-0.3),
            },
            TranscriptLexicalEvidenceJson {
                text: " café!".into(),
                start_ms: 450,
                end_ms: 900,
                score: None,
            },
        ],
    );
    let (rows, retained) = buffer.snapshot_segments_with_lexical_evidence();
    for (vendor, kind) in [
        ("soniox", "soniox_final_token_confidence"),
        ("speechmatics", "speechmatics_final_alternative_confidence"),
        ("elevenlabs", "elevenlabs_final_word_logprob"),
    ] {
        let value = final_snapshot(
            &mut SnapshotExporter::default(),
            &buffer,
            Instant::now(),
            vendor,
            true,
        )
        .unwrap();
        assert_eq!(value["lexical_schema_version"], 1);
        assert_eq!(value["lexical_score_kind"], kind);
        assert_eq!(value["lexical_rows"][0]["row"], value["rows"][0]["row"]);
        assert_eq!(value["lexical_rows"][0]["text"], rows[0].text);
        let units = value["lexical_rows"][0]["units"].as_array().unwrap();
        assert_eq!(units.len(), retained[&rows[0].id].len());
        for (unit, original) in units.iter().zip(&retained[&rows[0].id]) {
            assert_eq!(unit["text"], original.text);
            assert_eq!(unit["start_ms"], original.start_ms);
            assert_eq!(unit["end_ms"], original.end_ms);
            assert_eq!(unit["score"].as_f64(), original.score);
        }
    }
}

#[test]
fn lexical_capture_confines_existing_output() {
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let scratch = Scratch(
        std::env::temp_dir().join(format!("lumen-lexical-output-{}", uuid::Uuid::new_v4())),
    );
    let cache = scratch.0.join("cache");
    let output = cache.join("run");
    let outside = scratch.0.join("outside");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::create_dir(&outside).unwrap();
    assert!(confine(&output, &cache).is_ok());
    assert!(confine(&outside, &cache).is_err());
    assert!(confine(&cache.join("not-created"), &cache).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, cache.join("escape")).unwrap();
        assert!(confine(&cache.join("escape"), &cache).is_err());
    }
}
