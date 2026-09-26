//! Paid, held-out synthetic speaker capture. This is the headless native-core
//! lane: real vendor sockets and acoustic engine, without the desktop UI.
//! No recognition-quality threshold is imposed before its first measurement.

use super::*;
use crate::speaker_engine::embedder::{self, SpeakerEmbedder};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};

const FIXTURE_ID: &str = "synthetic-held-out-v1";
const SHORT_FIXTURE_ID: &str = "synthetic-held-out-short-v1";
const MAX_SAMPLES: usize = 180 * RATE as usize;
const MAX_SNAPSHOTS: usize = 2_400;
const MAX_ROWS: usize = 1_000;
const MAX_CAPTURED_ROWS: usize = 300_000;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(100);

#[path = "synthetic_lexical_capture.rs"]
mod lexical;
#[path = "saved_vendor_reliability.rs"]
mod saved;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceClip {
    speaker: String,
    source: String,
    source_start: usize,
    source_end: usize,
    pcm_sha256: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EvaluationTurn {
    #[serde(flatten)]
    clip: SourceClip,
    start_sample: usize,
    end_sample: usize,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureManifest {
    id: String,
    sample_rate: u32,
    samples: usize,
    enrollment: Vec<SourceClip>,
    turns: Vec<EvaluationTurn>,
    clean_pcm_sha256: String,
    adverse_pcm_sha256: String,
}

struct VerifiedFixture {
    manifest: FixtureManifest,
    manifest_sha256: String,
    truth_sha256: String,
    pcm: Vec<i16>,
    enrollment: Vec<(String, Vec<i16>)>,
}

fn pcm_hash(pcm: &[i16]) -> String {
    let mut digest = Sha256::new();
    for sample in pcm {
        digest.update(sample.to_le_bytes());
    }
    format!("{:x}", digest.finalize())
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn enrollment_speaker(value: &str) -> bool {
    matches!(value, "A" | "B" | "C" | "D")
}

fn validate_manifest(manifest: &FixtureManifest) -> Result<(), &'static str> {
    if !matches!(manifest.id.as_str(), FIXTURE_ID | SHORT_FIXTURE_ID)
        || manifest.sample_rate != RATE
        || manifest.samples == 0
        || manifest.samples > MAX_SAMPLES
        || !valid_hash(&manifest.clean_pcm_sha256)
        || !valid_hash(&manifest.adverse_pcm_sha256)
        || manifest.enrollment.len() != 4
        || manifest.turns.is_empty()
        || manifest.turns.len() > 128
    {
        return Err("invalid synthetic fixture contract");
    }
    let mut enrolled = BTreeSet::new();
    for clip in &manifest.enrollment {
        if !enrollment_speaker(&clip.speaker)
            || !enrolled.insert(clip.speaker.as_str())
            || clip.source != format!("enrollment-{}.wav", clip.speaker)
            || clip.source_start != 0
            || clip.source_end == 0
            || clip.source_end > MAX_SAMPLES
            || !valid_hash(&clip.pcm_sha256)
        {
            return Err("invalid enrollment source");
        }
    }
    let mut speakers = BTreeSet::new();
    let mut previous_end = 0;
    for (index, turn) in manifest.turns.iter().enumerate() {
        let clip = &turn.clip;
        if (!enrollment_speaker(&clip.speaker) && clip.speaker != "E")
            || clip.source != format!("evaluation-{index}.wav")
            || clip.source_start >= clip.source_end
            || clip.source_end > MAX_SAMPLES
            || turn.start_sample >= turn.end_sample
            || turn.start_sample < previous_end
            || turn.end_sample > manifest.samples
            || turn.end_sample - turn.start_sample != clip.source_end - clip.source_start
            || !valid_hash(&clip.pcm_sha256)
        {
            return Err("invalid evaluation source or placement");
        }
        for enrollment in &manifest.enrollment {
            if clip.pcm_sha256 == enrollment.pcm_sha256
                || (clip.source == enrollment.source
                    && clip.source_start < enrollment.source_end
                    && enrollment.source_start < clip.source_end)
            {
                return Err("enrollment overlaps evaluation");
            }
        }
        speakers.insert(clip.speaker.as_str());
        previous_end = turn.end_sample;
    }
    if speakers != BTreeSet::from(["A", "B", "C", "D", "E"]) {
        return Err("fixture must include four enrolled voices and an unenrolled control");
    }
    Ok(())
}

/// Names come from the fixed manifest grammar, not an arbitrary profile map.
/// Reject links as well as traversal before opening any audio file.
fn confined_file(root: &Path, name: &str) -> Result<PathBuf, &'static str> {
    if Path::new(name).components().count() != 1
        || !matches!(
            Path::new(name).components().next(),
            Some(std::path::Component::Normal(_))
        )
    {
        return Err("fixture path must be a relative filename");
    }
    let path = root.join(name);
    let metadata = std::fs::symlink_metadata(&path).map_err(|_| "fixture file missing")?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 16 * 1024 * 1024
    {
        return Err("fixture file must be a bounded regular file");
    }
    if path
        .canonicalize()
        .map_err(|_| "fixture file unavailable")?
        .parent()
        != Some(root)
    {
        return Err("fixture file escaped its directory");
    }
    Ok(path)
}

fn read_pcm(root: &Path, name: &str) -> Result<Vec<i16>, &'static str> {
    let path = confined_file(root, name)?;
    let mut reader = hound::WavReader::open(path).map_err(|_| "invalid fixture WAV")?;
    let spec = reader.spec();
    if spec.channels != 1
        || spec.sample_rate != RATE
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
        || reader.duration() as usize > MAX_SAMPLES
    {
        return Err("fixture WAV must be bounded mono PCM16 at 16kHz");
    }
    reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "invalid fixture PCM")
}

fn verify_source(root: &Path, clip: &SourceClip) -> Result<Vec<i16>, &'static str> {
    let source = read_pcm(root, &clip.source)?;
    let pcm = source
        .get(clip.source_start..clip.source_end)
        .ok_or("source range exceeds WAV")?;
    if pcm_hash(pcm) != clip.pcm_sha256 {
        return Err("source PCM hash mismatch");
    }
    Ok(pcm.to_vec())
}

fn load_fixture(root: &Path, variant: &str) -> Result<VerifiedFixture, &'static str> {
    if !matches!(variant, "clean" | "adverse") {
        return Err("variant must be clean or adverse");
    }
    let root = root
        .canonicalize()
        .map_err(|_| "fixture directory missing")?;
    let manifest_path = confined_file(&root, "manifest.json")?;
    let bytes = std::fs::read(manifest_path).map_err(|_| "manifest unreadable")?;
    if bytes.len() > 128 * 1024 {
        return Err("manifest too large");
    }
    let manifest: FixtureManifest =
        serde_json::from_slice(&bytes).map_err(|_| "invalid manifest JSON")?;
    validate_manifest(&manifest)?;
    let truth_name = if variant == "clean" {
        "truth.json"
    } else {
        "truth-adverse.json"
    };
    let truth_bytes =
        std::fs::read(confined_file(&root, truth_name)?).map_err(|_| "truth unreadable")?;
    if truth_bytes.len() > 128 * 1024 {
        return Err("truth too large");
    }
    let clean = read_pcm(&root, "clean.wav")?;
    let adverse = read_pcm(&root, "adverse.wav")?;
    if clean.len() != manifest.samples
        || adverse.len() != manifest.samples
        || pcm_hash(&clean) != manifest.clean_pcm_sha256
        || pcm_hash(&adverse) != manifest.adverse_pcm_sha256
    {
        return Err("evaluation PCM count or hash mismatch");
    }
    let mut enrollment = Vec::new();
    for clip in &manifest.enrollment {
        enrollment.push((clip.speaker.clone(), verify_source(&root, clip)?));
    }
    let mut previous_end = 0;
    for turn in &manifest.turns {
        let source = verify_source(&root, &turn.clip)?;
        if source != clean[turn.start_sample..turn.end_sample]
            || clean[previous_end..turn.start_sample]
                .iter()
                .any(|sample| *sample != 0)
        {
            return Err("clean placement differs from attested source");
        }
        previous_end = turn.end_sample;
    }
    if clean[previous_end..].iter().any(|sample| *sample != 0) {
        return Err("unlabelled audio after final source");
    }
    Ok(VerifiedFixture {
        manifest,
        manifest_sha256: format!("{:x}", Sha256::digest(bytes)),
        truth_sha256: format!("{:x}", Sha256::digest(truth_bytes)),
        pcm: if variant == "clean" { clean } else { adverse },
        enrollment,
    })
}

fn enroll_library(fixture: &VerifiedFixture, buffer: &LiveTranscriptBuffer) {
    let model = embedder::ensure_embedding_model_available().expect("embedding model available");
    let embedder = SpeakerEmbedder::load(&model).expect("embedding model loads");
    buffer.load_profile_embeddings(enrollment_profiles(fixture, &embedder));
    buffer.load_profile_names(
        ["A", "B", "C", "D"]
            .map(|speaker| (speaker.to_string(), format!("Synthetic {speaker}")))
            .to_vec(),
    );
}

fn enrollment_profiles(
    fixture: &VerifiedFixture,
    embedder: &SpeakerEmbedder,
) -> Vec<(String, Vec<f32>)> {
    let mut profiles = Vec::new();
    for (speaker, pcm) in &fixture.enrollment {
        // Match the row/replay harness: separate enrollment file's first half,
        // normalized observations, arithmetic mean, then final normalization.
        let half: Vec<f32> = pcm[..pcm.len() / 2]
            .iter()
            .map(|sample| *sample as f32 / 32768.0)
            .collect();
        let mut sum = Vec::<f32>::new();
        let mut count = 0;
        for chunk in half.chunks(embedder::MAX_EMBED_SAMPLES) {
            if chunk.len() < embedder::MIN_EMBED_SAMPLES {
                continue;
            }
            let Some(mut embedding) = embedder
                .embed_turn_16k(chunk)
                .expect("enrollment inference")
            else {
                continue;
            };
            normalize(&mut embedding);
            if sum.is_empty() {
                sum = vec![0.0; embedding.len()];
            }
            for (total, value) in sum.iter_mut().zip(embedding) {
                *total += value;
            }
            count += 1;
        }
        assert!(count > 0, "enrollment yielded no acoustic evidence");
        normalize(&mut sum);
        profiles.push((speaker.clone(), sum));
    }
    profiles
}

/// Oracle utterance cuts isolate model separability from live segmentation.
/// This is diagnostic evidence only, never a live recognition score.
#[test]
#[ignore = "synthetic oracle diagnostic; needs registered fixture and may download pinned model"]
fn synthetic_utterance_embedding_separability() {
    let root =
        PathBuf::from(std::env::var("LUMEN_RELIABILITY_FIXTURE_DIR").expect("fixture directory"));
    let variant = std::env::var("LUMEN_RELIABILITY_VARIANT").expect("variant");
    let fixture = load_fixture(&root, &variant).expect("verified synthetic fixture");
    let model = embedder::ensure_embedding_model_available().expect("model available");
    let embedder = SpeakerEmbedder::load(&model).expect("model loads");
    let profiles = enrollment_profiles(&fixture, &embedder);
    println!(
        "{}",
        serde_json::json!({
            "diagnostic": "oracle_utterance_embedding_header",
            "variant": variant,
            "manifest_sha256": fixture.manifest_sha256,
            "truth_sha256": fixture.truth_sha256,
            "pcm_sha256": pcm_hash(&fixture.pcm),
            "model_tag": embedder::EMBEDDING_MODEL_TAG,
            "model_sha256": embedder::EMBEDDING_MODEL_SHA256,
            "match_threshold": crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
            "cuts": "ideal_clean_utterance_bounds_excluding_adverse_echo_tails",
            "observations_per_verdict": 1,
        })
    );
    for (index, turn) in fixture.manifest.turns.iter().enumerate() {
        let pcm: Vec<f32> = fixture.pcm[turn.start_sample..turn.end_sample]
            .iter()
            .map(|x| *x as f32 / 32768.0)
            .collect();
        let embedding = embedder.embed_turn_16k(&pcm).expect("utterance inference");
        let verdict = embedding.as_ref().map(|embedding| {
            let engine = crate::speaker_engine::SpeakerEngine::new("oracle-diagnostic".into());
            engine.load_profile_embeddings(profiles.clone());
            let cluster = engine
                .assign_turn_acoustically(embedding)
                .expect("oracle observation");
            match engine.acoustic_library_match(&cluster, &profiles) {
                crate::speaker_engine::LibraryMatchVerdict::Match {
                    profile_id,
                    cosine,
                    normalised,
                } => serde_json::json!({
                    "kind": "match", "profile": profile_id,
                    "cosine": cosine, "normalised": normalised,
                }),
                crate::speaker_engine::LibraryMatchVerdict::Unknown => {
                    serde_json::json!({"kind": "unknown"})
                }
                crate::speaker_engine::LibraryMatchVerdict::NoEvidence => {
                    serde_json::json!({"kind": "no_evidence"})
                }
            }
        });
        let scores: Vec<_> = embedding
            .as_ref()
            .map(|embedding| {
                profiles.iter().map(|(id, profile)| {
                serde_json::json!({
                    "profile": id,
                    "cosine": crate::speaker_engine::gates::cosine_similarity(embedding, profile),
                })
            }).collect()
            })
            .unwrap_or_default();
        println!(
            "{}",
            serde_json::json!({
                "diagnostic": "oracle_utterance_embedding", "variant": variant,
                "turn": index, "truth": turn.clip.speaker,
                "duration_ms": pcm.len() as f64 / 16.0,
                "scores": scores, "library_verdict": verdict,
            })
        );
    }
}

fn normalize(vector: &mut [f32]) {
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    assert!(
        norm.is_finite() && norm > 0.0,
        "invalid enrollment embedding"
    );
    for value in vector {
        *value /= norm;
    }
}

#[derive(Serialize, Debug)]
struct CapturedRow {
    row: u32,
    start_ms: i64,
    end_ms: i64,
    speaker: Option<u32>,
    update_reason: Option<String>,
}

#[derive(Serialize, Debug)]
struct CapturedSpeaker {
    speaker: u32,
    profile_id: Option<String>,
    display_name: Option<String>,
    match_source: String,
}

#[derive(Serialize, Debug)]
struct Snapshot {
    elapsed_ms: u64,
    rows: Vec<CapturedRow>,
    speakers: Vec<CapturedSpeaker>,
    ui_speakers: Vec<CapturedSpeaker>,
}

#[derive(Default)]
struct SnapshotExporter {
    rows: HashMap<String, u32>,
    speakers: HashMap<String, u32>,
    captured_rows: usize,
}

fn ordinal(map: &mut HashMap<String, u32>, raw: &str) -> Result<u32, &'static str> {
    if raw.len() > 256 || map.len() >= 4_096 && !map.contains_key(raw) {
        return Err("capture identifier limit exceeded");
    }
    let next = map.len() as u32 + 1;
    Ok(*map.entry(raw.to_string()).or_insert(next))
}

fn fixed_reason(value: &str) -> String {
    if value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
    {
        value.to_string()
    } else {
        "other".into()
    }
}

impl SnapshotExporter {
    fn speaker(&mut self, speaker: crate::db::SpeakerRow) -> Result<CapturedSpeaker, &'static str> {
        // Preserve false acceptances as evidence without exposing an unexpected
        // vendor identifier or name. Only the seeded synthetic names are public.
        let profile_id = speaker.voice_profile_id.map(|id| {
            if enrollment_speaker(&id) {
                id
            } else {
                "outside_library".into()
            }
        });
        let display_name = speaker.name.map(|name| {
            if ["Synthetic A", "Synthetic B", "Synthetic C", "Synthetic D"].contains(&name.as_str())
            {
                name
            } else {
                "Outside synthetic library".into()
            }
        });
        Ok(CapturedSpeaker {
            speaker: ordinal(&mut self.speakers, &speaker.id)?,
            profile_id,
            display_name,
            match_source: fixed_reason(&speaker.match_source),
        })
    }

    fn snapshot(
        &mut self,
        buffer: &LiveTranscriptBuffer,
        started: Instant,
    ) -> Result<Snapshot, &'static str> {
        self.snapshot_rows(buffer, started, buffer.snapshot_segments())
    }

    fn snapshot_rows(
        &mut self,
        buffer: &LiveTranscriptBuffer,
        started: Instant,
        source_rows: Vec<crate::db::TranscriptSegmentRow>,
    ) -> Result<Snapshot, &'static str> {
        let source_speakers = buffer.snapshot_speakers();
        if source_rows.len() > MAX_ROWS
            || source_speakers.len() > 256
            || self.captured_rows + source_rows.len() > MAX_CAPTURED_ROWS
        {
            return Err("capture row or speaker limit exceeded");
        }
        self.captured_rows += source_rows.len();
        let mut rows = Vec::new();
        for row in source_rows {
            rows.push(CapturedRow {
                row: ordinal(&mut self.rows, &row.id)?,
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                speaker: row
                    .speaker_id
                    .as_deref()
                    .map(|id| ordinal(&mut self.speakers, id))
                    .transpose()?,
                update_reason: row.speaker_update_reason.as_deref().map(fixed_reason),
            });
        }
        let speakers = source_speakers
            .into_iter()
            .map(|speaker| self.speaker(speaker))
            .collect::<Result<Vec<_>, _>>()?;
        let ui_speakers = buffer
            .snapshot_speakers_for_ui()
            .into_iter()
            .map(|speaker| self.speaker(speaker))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Snapshot {
            elapsed_ms: started.elapsed().as_millis() as u64,
            rows,
            speakers,
            ui_speakers,
        })
    }
}

type SampledSnapshots = Result<(SnapshotExporter, Vec<Snapshot>), &'static str>;

struct Sampler {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<SampledSnapshots>>,
}

impl Sampler {
    fn start(buffer: Arc<LiveTranscriptBuffer>, started: Instant) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let mut exporter = SnapshotExporter::default();
        let initial = exporter
            .snapshot(&buffer, started)
            .expect("initial empty capture");
        let thread = std::thread::spawn(move || {
            let mut snapshots = vec![initial];
            while !stopping.load(Ordering::Acquire) {
                std::thread::sleep(SAMPLE_INTERVAL);
                if stopping.load(Ordering::Acquire) {
                    break;
                }
                if snapshots.len() >= MAX_SNAPSHOTS {
                    return Err("snapshot limit exceeded");
                }
                snapshots.push(exporter.snapshot(&buffer, started)?);
            }
            Ok((exporter, snapshots))
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> (SnapshotExporter, Vec<Snapshot>) {
        self.stop.store(true, Ordering::Release);
        self.thread
            .take()
            .unwrap()
            .join()
            .expect("snapshot sampler joined")
            .expect("bounded synthetic snapshots")
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LibraryMode {
    HeldOut,
    None,
}

impl LibraryMode {
    fn parse(value: Option<&str>) -> Result<Self, &'static str> {
        match value {
            None | Some("heldout") => Ok(Self::HeldOut),
            Some("none") => Ok(Self::None),
            _ => Err("library condition must be heldout or none"),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::HeldOut => "heldout",
            Self::None => "none",
        }
    }

    fn output_suffix(self) -> &'static str {
        match self {
            Self::HeldOut => "",
            Self::None => "-no-library",
        }
    }
}

fn run_capture(vendor: VendorStart, label: &str, key_name: &str) {
    assert_eq!(
        std::env::var(SPEND_OPT_IN).as_deref(),
        Ok("1"),
        "paid legs require explicit opt-in"
    );
    let directory = PathBuf::from(
        std::env::var("LUMEN_RELIABILITY_FIXTURE_DIR").expect("set synthetic fixture directory"),
    );
    let variant = std::env::var("LUMEN_RELIABILITY_VARIANT").expect("set clean or adverse variant");
    let fixture = load_fixture(&directory, &variant).expect("verified disjoint synthetic fixture");
    let export_lexical = lexical::enabled().expect("valid lexical export opt-in");
    let library_value = match std::env::var("LUMEN_RELIABILITY_LIBRARY") {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => panic!("library condition must be UTF-8"),
    };
    let library_mode =
        LibraryMode::parse(library_value.as_deref()).expect("valid library condition");
    let match_threshold = std::env::var("LUMEN_ACOUSTIC_MATCH_THRESHOLD")
        .ok()
        .and_then(|raw| raw.trim().parse::<f32>().ok())
        .unwrap_or(crate::speaker_engine::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH)
        .clamp(0.35, 0.90);
    assert!(
        match_threshold.is_finite(),
        "finite acoustic threshold required"
    );
    let output = PathBuf::from(
        std::env::var("LUMEN_RELIABILITY_OUTPUT_DIR").expect("set capture output directory"),
    );
    if export_lexical {
        lexical::confine_output(&output)
            .expect("lexical capture requires an existing cache directory");
    }
    std::fs::create_dir_all(&output).expect("create capture directory");
    let destination = output.join(format!(
        "{label}-{variant}{}.json",
        library_mode.output_suffix()
    ));
    // Reserve before spending: a rerun must use a fresh output directory.
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(destination)
        .expect("reserve fresh capture result");
    let api_key = require_vendor_key(key_name);
    let meeting = format!("synthetic-reliability-{label}");
    let (ring, buffer, db) = session_scaffold(&meeting);
    if library_mode == LibraryMode::HeldOut {
        enroll_library(&fixture, &buffer);
    }
    let app = tauri::test::mock_app();
    let handle = Arc::new(super::super::TranscriptionHandle::new());
    let started = match vendor {
        VendorStart::Soniox => handle.start_soniox(
            app.handle().clone(),
            meeting,
            Arc::clone(&ring),
            RATE,
            Some("en".into()),
            api_key,
            None,
            uplink(),
            None,
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&buffer)),
        ),
        VendorStart::Speechmatics => handle.start_speechmatics(
            app.handle().clone(),
            meeting,
            Arc::clone(&ring),
            RATE,
            Some("en".into()),
            api_key,
            None,
            String::new(),
            "enhanced".into(),
            0.7,
            "speed".into(),
            0.5,
            8,
            uplink(),
            Arc::clone(&db),
            Some(Arc::clone(&buffer)),
        ),
        VendorStart::ElevenLabs => handle.start_elevenlabs(
            app.handle().clone(),
            meeting,
            Arc::clone(&ring),
            RATE,
            Some("en".into()),
            super::super::elevenlabs::ElevenLabsAuth::ApiKey(api_key),
            None,
            uplink(),
            LiveCredentialRenewal::Reusable,
            Arc::clone(&db),
            Some(Arc::clone(&buffer)),
        ),
    };
    assert!(started.is_ok(), "vendor streamer failed to start");
    let started = Instant::now();
    let sampler = Sampler::start(Arc::clone(&buffer), started);
    // The first push and origin share this capture clock. Feed at the mixer's
    // 20 ms cadence; sampling runs independently through vendor finalization.
    let audio_started = Instant::now();
    let audio_origin_elapsed_ms = started.elapsed().as_millis();
    for (index, chunk) in fixture.pcm.chunks(RATE as usize / 50).enumerate() {
        ring.push(chunk);
        let target = Duration::from_millis((index as u64 + 1) * 20);
        if let Some(wait) = target.checked_sub(audio_started.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    handle.stop_and_join();
    let stream_elapsed = started.elapsed();
    let settled = settle_acoustic(&buffer);
    let (mut exporter, snapshots) = sampler.finish();
    let final_snapshot =
        lexical::final_snapshot(&mut exporter, &buffer, started, label, export_lexical)
            .expect("final synthetic snapshot");
    let outcome = observe(&buffer, stream_elapsed, settled);
    let input_ms = fixture.pcm.len() as i64 * 1_000 / RATE as i64;
    let result = serde_json::json!({
        "schema_version": 1,
        "lane": "headless_native_core",
        "vendor": label,
        "route": "direct_vendor_api",
        "variant": variant,
        "library_mode": library_mode.as_str(),
        "runtime_settings": {
            "acoustic_match_threshold": match_threshold,
            "local_context_advance_ms": buffer.local_context_advance_ms(),
            "local_first": buffer.local_first(),
            "embedding_model_tag": embedder::EMBEDDING_MODEL_TAG,
            "embedding_model_sha256": embedder::EMBEDDING_MODEL_SHA256,
        },
        "fixture_id": fixture.manifest.id,
        "manifest_sha256": fixture.manifest_sha256,
        "truth_sha256": fixture.truth_sha256,
        "public_projection": "unlimited_buffer_roster",
        "snapshot_clock": "read_end",
        "clean_pcm_sha256": fixture.manifest.clean_pcm_sha256,
        "adverse_pcm_sha256": fixture.manifest.adverse_pcm_sha256,
        "input_samples": fixture.pcm.len(),
        "sample_rate": RATE,
        "enrollment": fixture.manifest.enrollment.iter().filter(|_| library_mode == LibraryMode::HeldOut).map(|clip| serde_json::json!({
            "profile_id": clip.speaker, "pcm_sha256": clip.pcm_sha256,
            "source_start": clip.source_start, "source_end": clip.source_end,
            "used_start": 0, "used_end": (clip.source_end-clip.source_start)/2
        })).collect::<Vec<_>>(),
        "profile_truth": if library_mode == LibraryMode::HeldOut {
            serde_json::json!({"A": "A", "B": "B", "C": "C", "D": "D"})
        } else { serde_json::json!({}) },
        "profile_display_names": if library_mode == LibraryMode::HeldOut {
            serde_json::json!({"A": "Synthetic A", "B": "Synthetic B", "C": "Synthetic C", "D": "Synthetic D"})
        } else { serde_json::json!({}) },
        "unenrolled_control": "E",
        "audio_origin_elapsed_ms": audio_origin_elapsed_ms,
        "sample_interval_ms": SAMPLE_INTERVAL.as_millis(),
        "stream_elapsed_ms": stream_elapsed.as_millis(),
        "total_elapsed_ms": started.elapsed().as_millis(),
        "sent_audio_ms": outcome.sent_audio_ms,
        "uplink_wire_audio_ms": outcome.uplink_wire_audio_ms,
        "dropped_audio_ms": outcome.dropped_audio_ms,
        "worker_started": outcome.worker_started,
        "embedder_loaded": outcome.embedder_loaded,
        "acoustic_settled": outcome.acoustic_settled,
        "snapshots": snapshots,
        "final_snapshot": final_snapshot,
        "limitations": ["Synthetic voices, not natural conversation.", "Direct paid route does not prove managed account routing or desktop UI.", "Rows and speakers are successive buffer reads, not an atomic UI frame.", "Wire delivery clock is unavailable on vendors that do not report it."]
    });
    if export_lexical {
        let bytes = lexical::encode_capture(&result).expect("bounded lexical capture");
        file.write_all(&bytes).expect("write lexical capture");
    } else {
        serde_json::to_writer(&mut file, &result).expect("write synthetic capture");
    }
    file.write_all(b"\n").expect("finish capture");
    file.sync_all().expect("persist capture before assertions");
    assert_acoustic_engine_was_alive(label, &outcome);
    assert!(outcome.rows > 0, "vendor returned no transcript rows");
    assert!(
        outcome.sent_audio_ms >= input_ms - 100,
        "uplink did not drain all fixture audio"
    );
    assert_eq!(outcome.dropped_audio_ms, 0, "fixture audio dropped");
    if let Some(wire) = outcome.uplink_wire_audio_ms {
        assert!(
            wire >= input_ms - 100,
            "vendor wire did not accept fixture audio"
        );
    }
}

#[test]
#[ignore = "paid synthetic reliability leg; requires LUMEN_LIVE_VENDOR_LEGS=1 and fixture/output directories"]
fn soniox_synthetic_reliability() {
    run_capture(VendorStart::Soniox, "soniox", "LUMEN_SONIOX_API_KEY");
}
#[test]
#[ignore = "paid synthetic reliability leg; requires LUMEN_LIVE_VENDOR_LEGS=1 and fixture/output directories"]
fn speechmatics_synthetic_reliability() {
    run_capture(
        VendorStart::Speechmatics,
        "speechmatics",
        "LUMEN_SPEECHMATICS_API_KEY",
    );
}
#[test]
#[ignore = "paid synthetic reliability leg; requires LUMEN_LIVE_VENDOR_LEGS=1 and fixture/output directories"]
fn elevenlabs_synthetic_reliability() {
    run_capture(
        VendorStart::ElevenLabs,
        "elevenlabs",
        "LUMEN_ELEVENLABS_API_KEY",
    );
}

#[test]
fn snapshot_export_keeps_identity_changes_without_raw_identifiers_or_text() {
    let buffer = LiveTranscriptBuffer::new("private-meeting-id".into());
    let cluster = buffer
        .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
        .unwrap();
    let row = buffer
        .push_final_segment(0, 1_000, "must never be exported".into(), None, None, None)
        .0;
    buffer.assign_segment_speaker(&row.id, &cluster, "acoustic_cluster");
    let mut exporter = SnapshotExporter::default();
    let first = exporter.snapshot(&buffer, Instant::now()).unwrap();
    buffer.load_profile_embeddings(vec![("A".into(), vec![1.0, 0.0, 0.0, 0.0])]);
    buffer.load_profile_names(vec![("A".into(), "Synthetic A".into())]);
    buffer
        .try_acoustic_recognition_for_cluster(&cluster)
        .unwrap();
    let second = exporter
        .snapshot(&buffer, Instant::now() - Duration::from_millis(100))
        .unwrap();
    assert_eq!(first.rows[0].row, second.rows[0].row);
    assert_eq!(first.rows[0].speaker, second.rows[0].speaker);
    assert_eq!(first.speakers[0].profile_id, None);
    assert_eq!(second.speakers[0].profile_id.as_deref(), Some("A"));
    let json = serde_json::to_string(&second).unwrap();
    for forbidden in [
        &cluster,
        &row.id,
        "private-meeting-id",
        "must never be exported",
    ] {
        assert!(!json.contains(forbidden));
    }
    buffer.apply_speaker_name_if_in_buffer(&cluster, "unapproved name");
    let unexpected = exporter.snapshot(&buffer, Instant::now()).unwrap();
    assert_eq!(
        unexpected.speakers[0].display_name.as_deref(),
        Some("Outside synthetic library")
    );
    assert!(!serde_json::to_string(&unexpected)
        .unwrap()
        .contains("unapproved name"));
}

#[test]
fn manifest_rejects_reused_audio_bad_ranges_unknown_enrollment_and_paths() {
    let clip = |speaker: &str, source: String, seed: u8| SourceClip {
        speaker: speaker.into(),
        source,
        source_start: 0,
        source_end: 10,
        pcm_sha256: format!("{seed:064x}"),
    };
    let manifest = FixtureManifest {
        id: FIXTURE_ID.into(),
        sample_rate: RATE,
        samples: 50,
        enrollment: ["A", "B", "C", "D"]
            .iter()
            .enumerate()
            .map(|(i, speaker)| clip(speaker, format!("enrollment-{speaker}.wav"), i as u8))
            .collect(),
        turns: ["A", "B", "C", "D", "E"]
            .iter()
            .enumerate()
            .map(|(i, speaker)| EvaluationTurn {
                clip: clip(speaker, format!("evaluation-{i}.wav"), i as u8 + 10),
                start_sample: i * 10,
                end_sample: (i + 1) * 10,
            })
            .collect(),
        clean_pcm_sha256: "a".repeat(64),
        adverse_pcm_sha256: "b".repeat(64),
    };
    assert!(validate_manifest(&manifest).is_ok());
    let mut supplementary = manifest.clone();
    supplementary.id = SHORT_FIXTURE_ID.into();
    assert!(validate_manifest(&supplementary).is_ok());
    supplementary.id = "unregistered-fixture".into();
    assert!(validate_manifest(&supplementary).is_err());
    let mut bad = manifest.clone();
    bad.turns[0].clip.pcm_sha256 = bad.enrollment[0].pcm_sha256.clone();
    assert_eq!(
        validate_manifest(&bad),
        Err("enrollment overlaps evaluation")
    );
    let mut bad = manifest.clone();
    bad.turns[0].clip.source_end = 11;
    assert!(validate_manifest(&bad).is_err());
    let mut bad = manifest.clone();
    bad.enrollment[0].speaker = "E".into();
    assert!(validate_manifest(&bad).is_err());
    for path in [
        "../enrollment-A.wav",
        "/private/enrollment-A.wav",
        "nested/enrollment-A.wav",
    ] {
        let mut bad = manifest.clone();
        bad.enrollment[0].source = path.into();
        assert!(validate_manifest(&bad).is_err());
    }
}

#[test]
fn fixture_loader_verifies_source_bytes_placement_and_confines_files() {
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let directory = Scratch(std::env::temp_dir().join(format!(
        "lumen-synthetic-validation-{}",
        uuid::Uuid::new_v4()
    )));
    std::fs::create_dir(&directory.0).unwrap();
    let root = directory.0.canonicalize().unwrap();
    let write_wav = |name: &str, samples: &[i16]| {
        let mut wav = hound::WavWriter::create(
            root.join(name),
            hound::WavSpec {
                channels: 1,
                sample_rate: RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for sample in samples {
            wav.write_sample(*sample).unwrap();
        }
        wav.finalize().unwrap();
    };
    let mut enrollment = Vec::new();
    for (index, speaker) in ["A", "B", "C", "D"].iter().enumerate() {
        let pcm = vec![index as i16 + 20; 10];
        let source = format!("enrollment-{speaker}.wav");
        write_wav(&source, &pcm);
        enrollment.push(serde_json::json!({"speaker": speaker, "source": source, "sourceStart": 0, "sourceEnd": 10, "pcmSha256": pcm_hash(&pcm)}));
    }
    let mut clean = Vec::new();
    let mut turns = Vec::new();
    for (index, speaker) in ["A", "B", "C", "D", "E"].iter().enumerate() {
        let pcm = vec![index as i16 + 1; 10];
        let source = format!("evaluation-{index}.wav");
        write_wav(&source, &pcm);
        turns.push(serde_json::json!({"speaker": speaker, "source": source, "sourceStart": 0, "sourceEnd": 10, "startSample": index*10, "endSample": (index+1)*10, "pcmSha256": pcm_hash(&pcm)}));
        clean.extend(pcm);
    }
    write_wav("clean.wav", &clean);
    write_wav("adverse.wav", &clean);
    let manifest = serde_json::json!({"id": FIXTURE_ID, "sampleRate": RATE, "samples": clean.len(), "enrollment": enrollment, "turns": turns, "cleanPcmSha256": pcm_hash(&clean), "adversePcmSha256": pcm_hash(&clean)});
    std::fs::write(
        root.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    std::fs::write(root.join("truth.json"), b"[]\n").unwrap();
    std::fs::write(root.join("truth-adverse.json"), b"[]\n").unwrap();
    assert!(load_fixture(&root, "clean").is_ok());
    assert_eq!(
        load_fixture(&root, "clean").unwrap().truth_sha256,
        format!("{:x}", Sha256::digest(b"[]\n"))
    );
    assert!(load_fixture(&root, "adverse").is_ok());
    assert!(load_fixture(&root, "unknown").is_err());
    for path in ["../outside.wav", "/absolute.wav", "nested/file.wav"] {
        assert!(confined_file(&root, path).is_err());
    }
    write_wav("evaluation-0.wav", &[99; 10]);
    assert!(matches!(
        load_fixture(&root, "clean"),
        Err("source PCM hash mismatch")
    ));
    write_wav("evaluation-0.wav", &[1; 10]);
    write_wav("clean.wav", &[0; 50]);
    assert!(matches!(
        load_fixture(&root, "clean"),
        Err("evaluation PCM count or hash mismatch")
    ));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("adverse.wav"), root.join("linked.wav")).unwrap();
        assert!(confined_file(&root, "linked.wav").is_err());
    }
}

#[test]
fn library_condition_is_explicit_and_keeps_result_files_separate() {
    assert_eq!(LibraryMode::parse(None), Ok(LibraryMode::HeldOut));
    assert_eq!(
        LibraryMode::parse(Some("heldout")),
        Ok(LibraryMode::HeldOut)
    );
    assert_eq!(LibraryMode::parse(Some("none")), Ok(LibraryMode::None));
    for invalid in ["", "unknown", "false", "NONE"] {
        assert!(LibraryMode::parse(Some(invalid)).is_err());
    }
    assert_ne!(
        LibraryMode::HeldOut.output_suffix(),
        LibraryMode::None.output_suffix()
    );
}
