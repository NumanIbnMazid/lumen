//! Decrypt recording → Speechmatics batch transcription → recap persist (AssemblyAI LLM Gateway).

/// LUM-0152 — durable "why did this session produce nothing". Declared here
/// rather than in `main.rs` because command registration and the module list
/// live in a file another agent owns this round; a child module of
/// `post_meeting` needs no change there and sits next to the code that produces
/// the failure.
pub mod capture_failure;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use tauri::{AppHandle, Emitter};

use crate::{
    assemblyai_gateway_recap, crypto,
    db::{DbHandle, SpeakerRow, SummarySectionDraft, TranscriptSegmentRow},
    ipc::{recap_summary::TranscriptLineJson, settings::Settings},
    meeting_abort::{should_abort_post_processing, POST_PROCESSING_ABORTED_MSG},
    model_transcript::coalesce_db_transcript,
    pipeline::{notify_summary_ready, SummaryCompletePayload},
    speechmatics_batch,
};

/// Model-facing speaker labels must preserve useful turn boundaries without
/// promoting acoustic cluster ids (A1/A2/…) into person-like identity.
///
/// Provisional fragments are deliberately unnumbered because they are not
/// terminal people. Durable anonymous speakers receive stable ordinals so a
/// recap can distinguish turns while never seeing the implementation label.
fn recap_safe_speaker_labels(speakers: &[SpeakerRow]) -> HashMap<String, String> {
    let mut labels = HashMap::with_capacity(speakers.len());
    let mut anonymous_ordinal = 0usize;

    for speaker in speakers {
        let display = if speaker.match_source.eq_ignore_ascii_case("provisional") {
            "Unidentified speaker".to_string()
        } else if let Some(name) = speaker
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            name.to_string()
        } else {
            anonymous_ordinal += 1;
            format!("Unidentified speaker {anonymous_ordinal}")
        };
        labels.insert(speaker.id.clone(), display);
    }

    labels
}

fn transcript_lines_from_db(
    db: &DbHandle,
    meeting_id: &str,
) -> Result<Vec<TranscriptLineJson>, String> {
    let segs = db
        .get_transcript_segments(meeting_id)
        .map_err(|e| e.to_string())?;
    if segs.is_empty() {
        return Ok(Vec::new());
    }

    let speakers = db.get_speakers(meeting_id).unwrap_or_default();
    Ok(transcript_lines_from_rows(&segs, &speakers))
}

fn transcript_lines_from_rows(
    segments: &[TranscriptSegmentRow],
    speakers: &[SpeakerRow],
) -> Vec<TranscriptLineJson> {
    let speaker_labels = recap_safe_speaker_labels(&speakers);
    coalesce_db_transcript(segments)
        .into_iter()
        .map(|turn| {
            let speaker_label = if let Some(ref speaker_id) = turn.raw_speaker_id {
                speaker_labels
                    .get(speaker_id)
                    .cloned()
                    .unwrap_or_else(|| "Unidentified speaker".to_string())
            } else {
                "Unidentified speaker".to_string()
            };
            TranscriptLineJson {
                speaker_label,
                text: turn.text,
                start_s: turn.start_ms as f64 / 1000.0,
                end_s: turn.end_ms as f64 / 1000.0,
            }
        })
        .collect()
}

/// Resolve raw batch speaker labels to certainty-aware model-facing labels.
/// Human names survive; anonymous cluster ids never cross the recap boundary.
fn resolve_speaker_names_for_recap(
    db: &DbHandle,
    meeting_id: &str,
    lines: &[TranscriptLineJson],
) -> Vec<TranscriptLineJson> {
    // Build a label → display name map from the meeting's speaker rows.
    let speakers = match db.get_speakers(meeting_id) {
        Ok(s) => s,
        Err(_) => return lines.to_vec(),
    };

    let labels_by_id = recap_safe_speaker_labels(&speakers);
    let mut label_to_name: HashMap<String, String> = HashMap::new();
    for sp in &speakers {
        let display_name = labels_by_id
            .get(&sp.id)
            .cloned()
            .unwrap_or_else(|| "Unidentified speaker".to_string());
        label_to_name.insert(sp.label.clone(), display_name);
    }

    lines
        .iter()
        .map(|ln| TranscriptLineJson {
            speaker_label: label_to_name
                .get(&ln.speaker_label)
                .cloned()
                .unwrap_or_else(|| ln.speaker_label.clone()),
            text: ln.text.clone(),
            start_s: ln.start_s,
            end_s: ln.end_s,
        })
        .collect()
}

fn primary_recap_section_title(template_id: &str) -> String {
    if template_id.trim().starts_with("custom:") {
        return "Recap".to_string();
    }
    let t = template_id.trim();
    let s = match t {
        "meeting" => "Executive summary",
        "technical_product_meeting" => "Technical & product recap",
        "client_meeting" => "Client recap",
        "product_meeting" => "Product recap",
        "interview" => "Interview recap",
        "sales_discovery" => "Discovery recap",
        "product_demo" => "Demo recap",
        "daily_standup" => "Standup recap",
        "coaching" => "Coaching recap",
        _ => "Recap",
    };
    s.to_string()
}

/// Whether post-meeting batch STT should run. Skips automatic re-transcription
/// when a live transcript already exists (COGS fix — see phase3 desktop spec).
///
/// Two independent reasons to spend on batch ASR:
///
/// * `persist_batch_transcript` — the caller wants batch output to *become* the
///   meeting transcript (explicit re-transcribe). Always runs.
/// * the meeting has no transcript at all — batch is the only way to get one.
///
/// `auto_batch_enabled` ("Automatic batch after stop" / the plan's
/// `postMeetingBatchEnabled`) only ever mattered for that second case, because
/// the `existing_line_count > 0` term already prevents re-doing work that
/// succeeded. Its real meaning is therefore "may the *unattended* post-meeting
/// pass spend minutes on a session that produced nothing" — its own settings
/// copy says "Keep this off to avoid surprise Speechmatics cost. You can still
/// manually re-transcribe from a session when needed."
///
/// So it must gate the automatic pass and must **not** veto a recovery the user
/// explicitly asked for: that is what `user_requested_recovery` carries.
pub fn should_run_batch_stt(
    persist_batch_transcript: bool,
    existing_line_count: usize,
    auto_batch_enabled: bool,
    user_requested_recovery: bool,
) -> bool {
    if persist_batch_transcript {
        return true;
    }
    if existing_line_count > 0 {
        return false;
    }
    auto_batch_enabled || user_requested_recovery
}

fn automatic_post_meeting_batch_enabled(settings: &Settings) -> bool {
    if crate::cloud::api_client::is_managed_mode() {
        return crate::cloud::entitlements::trusted_config()
            .map(|c| c.post_meeting_batch_enabled)
            .unwrap_or(false);
    }
    settings.post_meeting_batch_enabled
}

/// What `meeting.recording_path` actually points at on disk.
///
/// Decided by **content**, never by the file extension: a crash before finalize
/// leaves an unencrypted `.wav` behind, and a later sweep may encrypt orphaned
/// audio in place without renaming. Sniffing keeps recovery correct either way.
///
/// `encrypt_file` writes `[12-byte random nonce][ciphertext||tag]` with no magic
/// bytes, so "starts with `RIFF`…`WAVE`" is a sound discriminator — a nonce
/// colliding with those 8 bytes is a 2^-64 event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingArtifact {
    Encrypted,
    PlaintextWav,
}

pub fn classify_recording_artifact(head: &[u8]) -> RecordingArtifact {
    if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        RecordingArtifact::PlaintextWav
    } else {
        RecordingArtifact::Encrypted
    }
}

/// Rewrite the RIFF and `data` chunk sizes to match the bytes actually present.
///
/// A recording that died before finalize keeps the zero-filled placeholder sizes
/// the writer stamped at open time (`RIFF\0\0\0\0WAVE` — observed on every
/// unfinalized file on disk). `hound` believes those zeroes, so
/// `wav_duration_seconds` returns 0 and managed batch STT bills the job as one
/// second; vendors that trust the header see an empty file. Both failures land
/// on exactly the crashed sessions recovery exists to rescue.
///
/// Operates on the caller's temp copy only. Returns whether anything changed.
fn repair_wav_sizes_in_place(path: &Path) -> std::io::Result<bool> {
    use std::io::{Seek, SeekFrom, Write};

    let file_len = std::fs::metadata(path)?.len();
    if file_len < 44 {
        return Ok(false);
    }
    let bytes = std::fs::read(path)?;
    if classify_recording_artifact(&bytes) != RecordingArtifact::PlaintextWav {
        return Ok(false);
    }

    let u32_at = |off: usize| -> u32 {
        u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    };

    // Walk the chunk list for `fmt ` (block alignment) and `data` (payload).
    let mut pos = 12usize;
    let mut block_align = 0u64;
    let mut data_size_off = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32_at(pos + 4) as usize;
        if id == b"fmt " && pos + 20 <= bytes.len() {
            block_align = u16::from_le_bytes([bytes[pos + 20], bytes[pos + 21]]) as u64;
        }
        if id == b"data" {
            data_size_off = Some(pos + 4);
            break;
        }
        // A zero-length non-`data` chunk would spin forever; treat as corrupt.
        if size == 0 {
            return Ok(false);
        }
        pos += 8 + size + (size & 1);
    }
    let Some(data_size_off) = data_size_off else {
        return Ok(false);
    };

    let data_start = (data_size_off + 4) as u64;
    let mut true_data = file_len.saturating_sub(data_start);
    // Drop a torn trailing frame so decoders never see a partial sample.
    if block_align > 0 {
        true_data -= true_data % block_align;
    }
    let claimed = u32_at(data_size_off) as u64;
    let claimed_riff = u32_at(4) as u64;
    let true_riff = data_start + true_data - 8;
    if claimed == true_data && claimed_riff == true_riff {
        return Ok(false);
    }

    let mut f = std::fs::OpenOptions::new().write(true).open(path)?;
    f.seek(SeekFrom::Start(4))?;
    f.write_all(&(true_riff as u32).to_le_bytes())?;
    f.seek(SeekFrom::Start(data_size_off as u64))?;
    f.write_all(&(true_data as u32).to_le_bytes())?;
    f.flush()?;
    Ok(true)
}

/// Produce a decrypted, well-formed WAV under `~/.lumen/tmp/` for batch STT.
///
/// The source artifact is never modified — a crashed session's only copy of the
/// audio is the thing we are trying to rescue.
fn stage_wav_for_batch(recording_path: &Path, meeting_id: &str) -> Result<PathBuf, String> {
    let mut head = [0u8; 12];
    let read = {
        use std::io::Read;
        let mut f = std::fs::File::open(recording_path)
            .map_err(|e| format!("open recording failed: {e}"))?;
        f.read(&mut head)
            .map_err(|e| format!("read recording failed: {e}"))?
    };

    let staged = match classify_recording_artifact(&head[..read]) {
        RecordingArtifact::Encrypted => crypto::decrypt_to_temp(recording_path, meeting_id)
            .map_err(|e| format!("decrypt failed: {e}"))?,
        RecordingArtifact::PlaintextWav => {
            // Pre-finalize crash: the audio never got encrypted. Recover it, but
            // say so — a plaintext recording at rest is worth noticing.
            log::warn!(
                "[lumen] {meeting_id}: recording is unencrypted on disk (session never finalized); \
                 recovering from a temp copy"
            );
            // Same root as `crypto::decrypt_to_temp` and the startup sweep, via
            // `lumen_data_dir()` — the hard-coded `home_dir().join(".lumen")` form
            // ignored `LUMEN_TEST_DATA_DIR`, so a QA replay in an "isolated" root wrote
            // plaintext meeting audio into the owner's real `~/.lumen/tmp` where the
            // sweep pointed at the isolated root would never find it. `create_private_dir_all`
            // rather than `create_dir_all` so the directory itself is not world-listable.
            // (LUM-0148)
            let dir = crate::runtime_paths::lumen_data_dir().join("tmp");
            crate::crypto::create_private_dir_all(&dir)
                .map_err(|e| format!("create temp dir failed: {e}"))?;
            let safe: String = meeting_id
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .take(160)
                .collect();
            let dst = dir.join(format!("{safe}_{}.wav", uuid::Uuid::new_v4()));
            std::fs::copy(recording_path, &dst)
                .map_err(|e| format!("copy recording failed: {e}"))?;
            dst
        }
    };

    match repair_wav_sizes_in_place(&staged) {
        Ok(true) => log::warn!(
            "[lumen] {meeting_id}: repaired an unfinalized WAV header before batch transcription"
        ),
        Ok(false) => {}
        Err(e) => log::warn!("[lumen] {meeting_id}: WAV header repair skipped: {e}"),
    }
    Ok(staged)
}

fn recap_coverage_for_source(
    uses_batch_transcript: bool,
    stream_evidence: Option<&crate::live_transcript_buffer::TranscriptStreamEvidence>,
) -> crate::transcript_reliability::TranscriptCoverage {
    if uses_batch_transcript {
        crate::transcript_reliability::TranscriptCoverage::NotKnownIncomplete
    } else {
        crate::transcript_reliability::TranscriptCoverage::from_stream_evidence(stream_evidence)
    }
}

fn run_recap_and_persist(
    meeting_id: &str,
    recap_tpl: &str,
    recap_lang: &str,
    recap_detail: &str,
    transcript_lines: &[TranscriptLineJson],
    coverage: crate::transcript_reliability::TranscriptCoverage,
    _replace_existing_recap: bool,
    settings: &Settings,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
    if should_abort_post_processing(db.as_ref(), meeting_id) {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    let is_first_summary = !db
        .meeting_has_summary(meeting_id)
        .map_err(|e| format!("meeting_has_summary: {e}"))?;

    let db_recap_abort = Arc::clone(db);
    let mid_recap_abort = meeting_id.to_string();
    let mut should_abort_recap =
        || should_abort_post_processing(db_recap_abort.as_ref(), mid_recap_abort.as_str());
    let out = assemblyai_gateway_recap::summarize_transcript_via_assembly_gateway(
        meeting_id,
        settings,
        recap_tpl,
        recap_lang,
        recap_detail,
        transcript_lines,
        coverage,
        &mut should_abort_recap,
    )?;

    let session_list_for_meeting = out.session_list_title.clone();
    let title_display = out.title.trim().chars().take(120).collect::<String>();
    let sections = if out.sections.is_empty() {
        vec![SummarySectionDraft {
            title: primary_recap_section_title(recap_tpl),
            content: "(No recap sections returned from LLM Gateway.)".into(),
            speakers: vec![],
            anchor_time_s: None,
            end_time_s: None,
            transcript_context: None,
        }]
    } else {
        out.sections
    };
    let provider = "assemblyai_llm_gateway".to_string();
    let model = {
        let m = settings.assembly_ai_llm_gateway_model.trim().to_string();
        if m.is_empty() {
            None
        } else {
            Some(m)
        }
    };
    // LUM-0171 / LUM-0172: the recap's own degradation signal. `summary.fallback_notice` was
    // already plumbed through the schema, both sync directions and the recap tab
    // (`SessionRecapTab.tsx:1572-1583` renders it as a warning banner) but was written exactly
    // once, as `None` — so every degraded recap shipped looking clean.
    let fallback = out.degradation_notice;
    let action_rows = out.action_items;
    let time_rows = out.key_timestamps;

    if should_abort_post_processing(db.as_ref(), meeting_id) {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    let summary_row = db
        .insert_summary(
            meeting_id,
            &title_display,
            recap_tpl,
            Some(recap_lang),
            Some(recap_detail),
            provider.as_str(),
            model.as_deref(),
            fallback.as_deref(),
            &sections,
            &action_rows,
            &time_rows,
        )
        .map_err(|e| format!("insert_summary: {e}"))?;

    if is_first_summary {
        db.apply_meeting_title_from_first_summary(
            meeting_id,
            title_display.as_str(),
            session_list_for_meeting.as_deref(),
        )
        .map_err(|e| format!("apply_meeting_title_from_first_summary: {e}"))?;
    }

    let _ = app.emit(
        "summary-complete",
        SummaryCompletePayload {
            meeting_id: meeting_id.to_string(),
            summary_id: summary_row.id,
        },
    );
    notify_summary_ready(app, db.as_ref(), meeting_id, title_display.as_str());
    Ok(())
}

/// How one post-meeting pass should behave.
///
/// Split out of the single `replace_live_transcript` boolean because recovery
/// needs the two halves that boolean conflated: *persist the batch transcript*
/// (yes — a zero-segment session has no transcript to lose) and *bill this as a
/// paid reprocess* (no — recovering a session that produced nothing runs on the
/// plan the user already has).
#[derive(Debug, Clone, Copy)]
pub struct PostMeetingRun {
    /// Batch segments replace the meeting transcript. When false the batch
    /// output only feeds the recap and is then **discarded** — nothing is
    /// written to `transcript_segment` (see `speechmatics_batch`, which only
    /// calls `persist_batch_segments_replace_live` on this flag).
    pub persist_batch_transcript: bool,
    pub replace_existing_recap: bool,
    /// Passed to `cloud::quota::batch_block_reason` and to the managed proxy as
    /// `reprocess`; gates on the plan's `batchReprocess` feature.
    pub quota_reprocess: bool,
    /// The user asked for this pass by hand, so the "Automatic batch after
    /// stop" cost preference does not apply.
    pub user_requested_recovery: bool,
}

impl PostMeetingRun {
    /// The unattended / `generate_summary` contract, unchanged.
    pub fn automatic(replace_live_transcript: bool, replace_existing_recap: bool) -> Self {
        Self {
            persist_batch_transcript: replace_live_transcript,
            replace_existing_recap,
            quota_reprocess: replace_live_transcript,
            user_requested_recovery: false,
        }
    }

    /// Zero-segment session: persist the recovered transcript, bill it as a
    /// first-time batch, and ignore the automatic-batch cost preference.
    pub fn recovery() -> Self {
        Self {
            persist_batch_transcript: true,
            replace_existing_recap: true,
            quota_reprocess: false,
            user_requested_recovery: true,
        }
    }

    /// Explicit re-transcribe over a transcript that already exists. Costs money
    /// the user did not previously spend, so it carries the `batchReprocess`
    /// entitlement gate.
    pub fn reprocess() -> Self {
        Self {
            persist_batch_transcript: true,
            replace_existing_recap: true,
            quota_reprocess: true,
            user_requested_recovery: true,
        }
    }
}

pub fn run_post_meeting(
    meeting_id: &str,
    encrypted_path: &Path,
    recap_template_id: &str,
    recap_output_language: &str,
    recap_detail_level: &str,
    replace_live_transcript: bool,
    replace_existing_recap: bool,
    settings: &Settings,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
    run_post_meeting_with_options(
        meeting_id,
        encrypted_path,
        recap_template_id,
        recap_output_language,
        recap_detail_level,
        PostMeetingRun::automatic(replace_live_transcript, replace_existing_recap),
        settings,
        db,
        app,
    )
}

pub fn run_post_meeting_with_options(
    meeting_id: &str,
    encrypted_path: &Path,
    recap_template_id: &str,
    recap_output_language: &str,
    recap_detail_level: &str,
    run: PostMeetingRun,
    settings: &Settings,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
    let PostMeetingRun {
        persist_batch_transcript,
        replace_existing_recap,
        quota_reprocess,
        user_requested_recovery,
    } = run;

    if !encrypted_path.is_file() {
        return Err(format!(
            "Recording not found at {} — the session recording may have been deleted or moved.",
            encrypted_path.display()
        ));
    }

    if should_abort_post_processing(db.as_ref(), meeting_id) {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    let recap_tpl = crate::db::sanitize_recap_template_id(recap_template_id);
    let recap_lang = recap_output_language.trim();
    let recap_lang = if recap_lang.is_empty() {
        "en"
    } else {
        recap_lang
    };
    let recap_detail = recap_detail_level.trim();
    let recap_detail = if recap_detail.is_empty() {
        "standard"
    } else {
        recap_detail
    };

    let existing_lines = transcript_lines_from_db(db.as_ref(), meeting_id).unwrap_or_default();
    let need_stt = should_run_batch_stt(
        persist_batch_transcript,
        existing_lines.len(),
        automatic_post_meeting_batch_enabled(settings),
        user_requested_recovery,
    );

    let transcript_lines = if !need_stt {
        existing_lines
    } else {
        if should_abort_post_processing(db.as_ref(), meeting_id) {
            return Err(POST_PROCESSING_ABORTED_MSG.into());
        }

        let tmp_wav = stage_wav_for_batch(encrypted_path, meeting_id)?;

        let db_abort = Arc::clone(db);
        let mid_abort = meeting_id.to_string();
        let should_abort =
            move || should_abort_post_processing(db_abort.as_ref(), mid_abort.as_str());

        let lines_res = (|| -> Result<Vec<TranscriptLineJson>, String> {
            let managed = crate::cloud::api_client::is_managed_mode();
            let cloud_configured = crate::cloud::api_client::cloud_platform_configured();

            let batch_duration_secs =
                crate::cloud::api_client::wav_duration_seconds(&tmp_wav).max(1) as i64;

            if managed {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                if let Some(reason) =
                    crate::cloud::quota::batch_block_reason(now_ms, quota_reprocess)
                {
                    return Err(crate::cloud::quota::quota_blocked_err(&reason));
                }
                let lang = settings.transcription_language.trim();
                let lang = if lang.is_empty() { "auto" } else { lang };
                let sm_fallback = settings.summary_output_language.trim();
                let sm_fallback = if sm_fallback.is_empty() {
                    "en"
                } else {
                    sm_fallback
                };
                // Managed mode: upload audio to apps/api, which submits the Speechmatics
                // job with the server master key and returns the json-v2 transcript root.
                let transcript_root = crate::cloud::api_client::proxy_batch_transcribe(
                    meeting_id,
                    &tmp_wav,
                    batch_duration_secs as u64,
                    lang,
                    sm_fallback,
                    quota_reprocess,
                )?;
                let outcome = speechmatics_batch::transcribe_from_json_root(
                    meeting_id,
                    transcript_root,
                    settings.transcription_language.as_str(),
                    sm_fallback,
                    persist_batch_transcript,
                    db.as_ref(),
                    app,
                    should_abort,
                )?;
                crate::cloud::usage::record_stt_batch_complete(meeting_id, batch_duration_secs);
                return Ok(outcome.transcript_lines);
            }

            let (api_key, region_override) = if cloud_configured {
                return Err(crate::cloud::api_client::managed_sign_in_required_message());
            } else if crate::cloud::api_client::managed_release_build() {
                return Err(crate::cloud::api_client::managed_sign_in_required_message());
            } else {
                let key = settings
                    .speechmatics_api_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        "Set LUMEN_API_URL and sign in to transcribe with your Lumen plan."
                            .to_string()
                    })?;
                (key.to_string(), None::<String>)
            };

            let sm_fallback = settings.summary_output_language.trim();
            let sm_fallback = if sm_fallback.is_empty() {
                "en"
            } else {
                sm_fallback
            };
            let batch_mode = crate::ipc::settings::normalize_batch_transcription_mode(
                &settings.batch_transcription_mode,
            );

            let outcome = speechmatics_batch::transcribe_wav(
                meeting_id,
                &api_key,
                &tmp_wav,
                settings.transcription_language.as_str(),
                sm_fallback,
                &batch_mode,
                region_override.as_deref(),
                persist_batch_transcript,
                db.as_ref(),
                app,
                should_abort,
            )?;
            Ok(outcome.transcript_lines)
        })();

        let _ = std::fs::remove_file(&tmp_wav);
        lines_res?
    };

    // If the user trashed or permanently removed the session while batch STT was running, STT may
    // still return an empty `transcript_lines` (e.g. silence). Treat that as cooperative cancel so
    // the UI gets `post-processing-cancelled` instead of a scary `summary-error`.
    if should_abort_post_processing(db.as_ref(), meeting_id) {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    if transcript_lines.is_empty() {
        // LUM-0152: the single literal every caller classifies. Kept as a shared
        // constant so a reword cannot silently turn a diagnosed session back
        // into "An unexpected problem occurred."
        return Err(capture_failure::NO_USABLE_LINES_ERR.into());
    }

    // Resolve speaker labels to user-assigned names before generating the recap.
    // Batch transcription returns raw Speechmatics labels (S1, S2, …), but if the
    // user has assigned names to speakers, the LLM should see those names instead.
    let transcript_lines = resolve_speaker_names_for_recap(db, meeting_id, &transcript_lines);

    if should_abort_post_processing(db.as_ref(), meeting_id) {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    let recap_uses_batch_transcript = if need_stt {
        true
    } else {
        match db.transcript_document_source(meeting_id) {
            Ok(source) => source.as_deref() == Some("speechmatics_batch"),
            Err(error) => {
                log::warn!("recap could not read transcript source: {error}");
                false
            }
        }
    };
    let stream_evidence = if recap_uses_batch_transcript {
        None
    } else {
        match db.transcript_document_stream_evidence(meeting_id) {
            Ok(evidence) => evidence,
            Err(error) => {
                log::warn!("recap could not read transcript stream evidence: {error}");
                None
            }
        }
    };
    let coverage = recap_coverage_for_source(recap_uses_batch_transcript, stream_evidence.as_ref());

    run_recap_and_persist(
        meeting_id,
        recap_tpl.as_str(),
        recap_lang,
        recap_detail,
        &transcript_lines,
        coverage,
        replace_existing_recap,
        settings,
        db,
        app,
    )?;

    if !persist_batch_transcript {
        let source = db
            .transcript_document_source(meeting_id)
            .map_err(|e| format!("read transcript document source: {e}"))?
            .unwrap_or_else(|| "live_only".to_string());
        db.sync_transcript_document_snapshot(meeting_id, &source)
            .map_err(|e| format!("sync_transcript_document_snapshot: {e}"))?;
    }

    // This pass produced a transcript and a recap, so any recorded reason for the
    // session being empty is now false. Leaving it behind would be its own
    // dishonesty — the empty-state notice would keep explaining a failure the
    // user has already recovered from.
    capture_failure::clear(meeting_id);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        recap_coverage_for_source, recap_safe_speaker_labels, should_run_batch_stt,
        transcript_lines_from_rows, PostMeetingRun,
    };
    use crate::db::{SpeakerRow, TranscriptSegmentRow};
    use crate::live_transcript_buffer::TranscriptStreamEvidence;
    use crate::transcript_reliability::TranscriptCoverage;

    fn speaker(id: &str, label: &str, name: Option<&str>, match_source: &str) -> SpeakerRow {
        SpeakerRow {
            id: id.into(),
            meeting_id: "m1".into(),
            label: label.into(),
            name: name.map(str::to_string),
            voice_profile_id: None,
            match_source: match_source.into(),
            created_at: 0,
            updated_at: None,
        }
    }

    /// All four corners of the pre-existing (automatic) contract, unchanged.
    #[test]
    fn batch_stt_skipped_when_live_transcript_exists() {
        // persist=false, lines>0 → never (COGS: work already succeeded).
        assert!(!should_run_batch_stt(false, 12, true, false));
        // persist=true → always, whatever the cost preference says.
        assert!(should_run_batch_stt(true, 12, false, false));
        // persist=false, lines=0, auto off → the unattended pass stays off.
        assert!(!should_run_batch_stt(false, 0, false, false));
        // persist=false, lines=0, auto on → the unattended pass runs.
        assert!(should_run_batch_stt(false, 0, true, false));
    }

    /// The whole point of the recovery command: a zero-transcript session must
    /// still be recoverable when the automatic-batch cost preference is off.
    /// That preference gates the *unattended* pass, not an explicit ask.
    #[test]
    fn user_requested_recovery_overrides_the_automatic_batch_cost_preference() {
        assert!(should_run_batch_stt(false, 0, false, true));
        assert!(should_run_batch_stt(true, 0, false, true));
    }

    /// …but it is not a licence to re-transcribe a session that already has a
    /// transcript. That still needs `persist_batch_transcript` (which carries
    /// the `batchReprocess` entitlement gate at the call site).
    #[test]
    fn user_requested_recovery_does_not_re_run_stt_over_an_existing_transcript() {
        assert!(!should_run_batch_stt(false, 1, false, true));
        assert!(!should_run_batch_stt(false, 12, true, true));
    }

    /// `run_post_meeting`'s old single boolean must keep meaning exactly what it
    /// meant, so the two `ipc::pipeline` callers are behaviourally untouched.
    #[test]
    fn automatic_options_preserve_the_legacy_single_boolean_contract() {
        for replace in [false, true] {
            let run = PostMeetingRun::automatic(replace, true);
            assert_eq!(run.persist_batch_transcript, replace);
            assert_eq!(run.quota_reprocess, replace);
            assert!(!run.user_requested_recovery);
        }
    }

    /// Recovery persists the transcript (otherwise batch output is discarded and
    /// the session stays at zero segments) but must **not** be billed as a paid
    /// reprocess — nothing was successfully transcribed the first time.
    #[test]
    fn recovery_persists_transcript_without_the_paid_reprocess_gate() {
        let recovery = PostMeetingRun::recovery();
        assert!(recovery.persist_batch_transcript);
        assert!(!recovery.quota_reprocess);
        assert!(recovery.user_requested_recovery);

        let reprocess = PostMeetingRun::reprocess();
        assert!(reprocess.persist_batch_transcript);
        assert!(reprocess.quota_reprocess);
    }

    /// Artifact kind is decided by content, not by the `.enc` suffix: a crash
    /// before finalize leaves plaintext audio behind, and a later sweep may
    /// encrypt it in place without renaming.
    #[test]
    fn recording_artifact_is_classified_by_content_not_extension() {
        let mut riff = b"RIFF".to_vec();
        riff.extend_from_slice(&0u32.to_le_bytes());
        riff.extend_from_slice(b"WAVE");
        assert_eq!(
            super::classify_recording_artifact(&riff),
            super::RecordingArtifact::PlaintextWav
        );
        // A 12-byte AES-GCM nonce has no magic; anything that is not RIFF/WAVE
        // is treated as ciphertext.
        assert_eq!(
            super::classify_recording_artifact(&[
                0x93, 0xda, 0x2a, 0xf1, 0x30, 0xee, 0xf8, 0x50, 0x9d, 0x6b, 0xf1, 0x6f
            ]),
            super::RecordingArtifact::Encrypted
        );
        assert_eq!(
            super::classify_recording_artifact(b"RIF"),
            super::RecordingArtifact::Encrypted
        );
    }

    /// Build a WAV whose RIFF and `data` sizes are both zero — the exact header
    /// shape every unfinalized recording on disk has.
    fn unfinalized_wav(sample_frames: usize) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&0u32.to_le_bytes()); // lie: never finalized
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&48_000u32.to_le_bytes());
        out.extend_from_slice(&96_000u32.to_le_bytes()); // byte rate
        out.extend_from_slice(&2u16.to_le_bytes()); // block align
        out.extend_from_slice(&16u16.to_le_bytes()); // bits
        out.extend_from_slice(b"data");
        out.extend_from_slice(&0u32.to_le_bytes()); // lie: never finalized
        for i in 0..sample_frames {
            out.extend_from_slice(&((i as i16).wrapping_mul(97)).to_le_bytes());
        }
        out
    }

    /// The failure this guards against is silent: a reader that honours the
    /// `data` size sees **zero samples**, batch STT returns nothing, and the user
    /// gets "Transcription produced no usable lines" — the very bug recovery
    /// exists to fix, wearing a success costume.
    #[test]
    fn unfinalized_wav_header_is_repaired_so_a_real_reader_sees_the_audio() {
        let frames = 48_000usize; // 1.0 s @ 48 kHz mono
        let path =
            std::env::temp_dir().join(format!("lumen-unfinalized-{}.wav", uuid::Uuid::new_v4()));
        std::fs::write(&path, unfinalized_wav(frames)).expect("write fixture");

        // Before: hound believes the zeroed `data` size and reads nothing.
        let before = hound::WavReader::open(&path).expect("open").len();
        assert_eq!(before, 0, "fixture must reproduce the zero-length header");
        assert_eq!(crate::cloud::api_client::wav_duration_seconds(&path), 0);

        assert!(super::repair_wav_sizes_in_place(&path).expect("repair"));

        let after = hound::WavReader::open(&path).expect("reopen");
        assert_eq!(after.len() as usize, frames);
        assert_eq!(crate::cloud::api_client::wav_duration_seconds(&path), 1);

        // Idempotent: a second pass finds nothing left to fix.
        assert!(!super::repair_wav_sizes_in_place(&path).expect("repair again"));
        let _ = std::fs::remove_file(&path);
    }

    /// A correctly finalized recording must not be touched.
    #[test]
    fn well_formed_wav_is_left_alone() {
        let frames = 1_000usize;
        let mut bytes = unfinalized_wav(frames);
        let data_bytes = (frames * 2) as u32;
        bytes[4..8].copy_from_slice(&(36 + data_bytes).to_le_bytes());
        bytes[40..44].copy_from_slice(&data_bytes.to_le_bytes());
        let path =
            std::env::temp_dir().join(format!("lumen-finalized-{}.wav", uuid::Uuid::new_v4()));
        std::fs::write(&path, &bytes).expect("write fixture");

        assert!(!super::repair_wav_sizes_in_place(&path).expect("repair"));
        assert_eq!(std::fs::read(&path).expect("reread"), bytes);
        let _ = std::fs::remove_file(&path);
    }

    /// Ciphertext must never be "repaired" — it is not a WAV.
    #[test]
    fn encrypted_artifact_is_not_treated_as_a_wav() {
        let path = std::env::temp_dir().join(format!("lumen-enc-{}.bin", uuid::Uuid::new_v4()));
        std::fs::write(&path, vec![0xABu8; 4096]).expect("write fixture");
        assert!(!super::repair_wav_sizes_in_place(&path).expect("repair"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn successful_batch_recap_does_not_inherit_stale_live_incompleteness() {
        let incomplete_live = TranscriptStreamEvidence {
            completion_state: "incomplete".into(),
            ..TranscriptStreamEvidence::default()
        };

        assert_eq!(
            recap_coverage_for_source(false, Some(&incomplete_live)),
            TranscriptCoverage::KnownIncomplete
        );
        assert_eq!(
            recap_coverage_for_source(true, Some(&incomplete_live)),
            TranscriptCoverage::NotKnownIncomplete
        );
    }

    #[test]
    fn recap_labels_preserve_names_and_hide_internal_cluster_ids() {
        let speakers = vec![
            speaker("provisional", "A1", Some("Wrong name"), "provisional"),
            speaker("unknown-a", "A2", None, "unknown"),
            speaker("manual", "A3", Some("Rina"), "manual"),
            speaker("unknown-b", "A4", None, "unknown"),
            speaker("library", "A5", Some("Omar"), "voice_library"),
        ];

        let labels = recap_safe_speaker_labels(&speakers);
        assert_eq!(labels["provisional"], "Unidentified speaker");
        assert_eq!(labels["unknown-a"], "Unidentified speaker 1");
        assert_eq!(labels["manual"], "Rina");
        assert_eq!(labels["unknown-b"], "Unidentified speaker 2");
        assert_eq!(labels["library"], "Omar");
        assert!(labels.values().all(|label| !label.contains("A1")));
        assert!(labels.values().all(|label| !label.contains("A2")));
        assert!(labels.values().all(|label| !label.contains("A4")));
    }

    #[test]
    fn recap_coalesces_before_safe_speaker_label_projection() {
        let segments = vec![
            segment("seg-1", "provisional-a", 1_000, 1_300, "Marketing owns"),
            segment("seg-2", "provisional-a", 1_400, 1_800, "the user research."),
            segment("seg-3", "provisional-b", 1_900, 2_100, "Agreed."),
        ];
        let speakers = vec![
            speaker("provisional-a", "A17", None, "provisional"),
            speaker("provisional-b", "A18", None, "provisional"),
        ];

        let lines = transcript_lines_from_rows(&segments, &speakers);

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].speaker_label, "Unidentified speaker");
        assert_eq!(lines[1].speaker_label, "Unidentified speaker");
        assert_eq!(lines[0].text, "Marketing owns the user research.");
        assert_eq!(lines[0].start_s, 1.0);
        assert_eq!(lines[0].end_s, 1.8);
        assert_eq!(lines[1].text, "Agreed.");
    }

    fn segment(
        id: &str,
        speaker_id: &str,
        start_ms: i64,
        end_ms: i64,
        text: &str,
    ) -> TranscriptSegmentRow {
        TranscriptSegmentRow {
            id: id.into(),
            meeting_id: "m1".into(),
            start_ms,
            end_ms,
            text: text.into(),
            language: Some("en".into()),
            confidence: None,
            speaker_id: Some(speaker_id.into()),
            speaker_updated_at: None,
            speaker_update_reason: None,
            created_at: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// W20 real-meeting recap harness
// ---------------------------------------------------------------------------
//
// The unit tests above pin the SHAPE of the speaker projection. They cannot
// answer the question this workstream is about: on the owner's own meetings,
// how much of a generated recap is actually supported by the transcript?
//
// This harness runs the real production entry point
// (`assemblyai_gateway_recap::summarize_transcript_via_assembly_gateway`) over
// the real production transcript projection (`transcript_lines_from_rows`)
// against the live gateway, so the thing measured is the product and not a
// reimplementation of it. It is `#[ignore]`d because it needs a database copy
// and a live provider key; it is never part of the default test run.
//
//   W20_DB        read-only COPY of lumen.db (never the live database)
//   W20_MEETING   meeting id or unique id prefix
//   W20_KEY       LLM gateway key
//   W20_OUT       results JSON to write
//   W20_MODEL     defaults to the shipped default gateway model
//   W20_TEMPLATE  recap template id, defaults to `smart_recap`
//   W20_LANG      `summary_output_language`, defaults to `en`
//   W20_DETAIL    detail level, defaults to `concise`
//   W20_N         generations to run, defaults to 3
//   W20_CUSTOM    optional SummaryCustomTemplate JSON installed into settings
//   W20_COVERAGE  `known_incomplete` to exercise the degraded-capture prompt
#[cfg(test)]
mod w20_real_meeting_recap {
    use super::transcript_lines_from_rows;
    use crate::db::{SpeakerRow, TranscriptSegmentRow};
    use crate::ipc::settings::{Settings, SummaryCustomTemplate};
    use crate::transcript_reliability::TranscriptCoverage;
    use serde_json::{json, Value};

    fn env(key: &str) -> Option<String> {
        std::env::var(key).ok().filter(|v| !v.trim().is_empty())
    }

    /// The harness reads a pre-decoded copy. `long_text_codec` is private to
    /// `db`, so rather than duplicate it here (and risk the copy drifting from
    /// production), refuse to measure compressed text at all — a silently
    /// mis-decoded transcript would corrupt every rate this harness reports.
    fn require_plain_text(text: String) -> String {
        assert!(
            !text.starts_with("LZ1:"),
            "harness refuses compressed transcript text; export a decoded copy"
        );
        text
    }

    fn load_segments(conn: &rusqlite::Connection, meeting_id: &str) -> Vec<TranscriptSegmentRow> {
        let mut stmt = conn
            .prepare(
                "SELECT id, meeting_id, start_ms, end_ms, text, language, confidence, speaker_id,
                        speaker_updated_at, speaker_update_reason, created_at
                 FROM transcript_segment
                 WHERE meeting_id = ?1 AND deleted_at IS NULL
                 ORDER BY start_ms, created_at",
            )
            .expect("segment query");
        stmt.query_map([meeting_id], |row| {
            Ok(TranscriptSegmentRow {
                id: row.get(0)?,
                meeting_id: row.get(1)?,
                start_ms: row.get(2)?,
                end_ms: row.get(3)?,
                text: require_plain_text(row.get(4)?),
                language: row.get(5)?,
                confidence: row.get(6)?,
                speaker_id: row.get(7)?,
                speaker_updated_at: row.get(8)?,
                speaker_update_reason: row.get(9)?,
                created_at: row.get(10)?,
            })
        })
        .expect("segment rows")
        .map(|r| r.expect("segment row"))
        .collect()
    }

    fn load_speakers(conn: &rusqlite::Connection, meeting_id: &str) -> Vec<SpeakerRow> {
        let mut stmt = conn
            .prepare(
                "SELECT id, meeting_id, label, name, voice_profile_id, match_source,
                        created_at, updated_at
                 FROM speaker WHERE meeting_id = ?1 AND deleted_at IS NULL ORDER BY label",
            )
            .expect("speaker query");
        stmt.query_map([meeting_id], |row| {
            Ok(SpeakerRow {
                id: row.get(0)?,
                meeting_id: row.get(1)?,
                label: row.get(2)?,
                name: row.get(3)?,
                voice_profile_id: row.get(4)?,
                match_source: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })
        .expect("speaker rows")
        .map(|r| r.expect("speaker row"))
        .collect()
    }

    #[test]
    #[ignore = "needs a lumen.db copy and a live LLM gateway key"]
    fn w20_generate_real_meeting_recaps() {
        let db_path = env("W20_DB").expect("W20_DB");
        let want = env("W20_MEETING").expect("W20_MEETING");
        let key = env("W20_KEY").expect("W20_KEY");
        let out_path = env("W20_OUT").expect("W20_OUT");
        let template = env("W20_TEMPLATE").unwrap_or_else(|| "smart_recap".to_string());
        let language = env("W20_LANG").unwrap_or_else(|| "en".to_string());
        let detail = env("W20_DETAIL").unwrap_or_else(|| "concise".to_string());
        let runs: usize = env("W20_N")
            .and_then(|v| v.parse().ok())
            .unwrap_or(3usize)
            .max(1);
        let coverage = match env("W20_COVERAGE").as_deref() {
            Some("known_incomplete") => TranscriptCoverage::KnownIncomplete,
            _ => TranscriptCoverage::NotKnownIncomplete,
        };

        let conn = rusqlite::Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .expect("open db copy read-only");

        let meeting_id: String = conn
            .query_row(
                "SELECT id FROM meeting WHERE id = ?1 OR id LIKE ?1 || '%' LIMIT 1",
                [&want],
                |r| r.get(0),
            )
            .expect("resolve meeting id");

        let segments = load_segments(&conn, &meeting_id);
        let speakers = load_speakers(&conn, &meeting_id);
        assert!(!segments.is_empty(), "no transcript rows for {meeting_id}");

        // Production projection: coalescer + certainty-aware speaker labels.
        let lines = transcript_lines_from_rows(&segments, &speakers);

        let mut settings = Settings::default();
        settings.assembly_ai_api_key = Some(key);
        if let Some(model) = env("W20_MODEL") {
            settings.assembly_ai_llm_gateway_model = model;
        }
        settings.summary_output_language = language.clone();
        settings.summary_template = template.clone();
        if let Some(raw) = env("W20_CUSTOM") {
            let tpl: SummaryCustomTemplate =
                serde_json::from_str(&raw).expect("W20_CUSTOM parses as SummaryCustomTemplate");
            settings.summary_custom_templates = vec![tpl];
        }

        let mut results: Vec<Value> = Vec::with_capacity(runs);
        for index in 0..runs {
            let started = std::time::Instant::now();
            let outcome =
                crate::assemblyai_gateway_recap::summarize_transcript_via_assembly_gateway(
                    &meeting_id,
                    &settings,
                    &template,
                    &language,
                    &detail,
                    &lines,
                    coverage,
                    &mut || false,
                );
            let elapsed_ms = started.elapsed().as_millis();
            results.push(match outcome {
                Ok(out) => json!({
                    "run": index,
                    "ok": true,
                    "elapsed_ms": elapsed_ms,
                    "title": out.title,
                    "session_list_title": out.session_list_title,
                    "sections": out.sections.iter().map(|s| json!({
                        "title": s.title,
                        "content": s.content,
                        "speakers": s.speakers,
                        "start_time_s": s.anchor_time_s,
                        "end_time_s": s.end_time_s,
                        "transcript_evidence": s.transcript_context,
                    })).collect::<Vec<_>>(),
                    "action_items": out.action_items,
                    "key_timestamps": out.key_timestamps.iter()
                        .map(|(label, t)| json!({"label": label, "time_s": t}))
                        .collect::<Vec<_>>(),
                }),
                Err(error) => json!({
                    "run": index,
                    "ok": false,
                    "elapsed_ms": elapsed_ms,
                    "error": error,
                }),
            });
            eprintln!(
                "[w20] run {} / {} finished in {} ms",
                index + 1,
                runs,
                elapsed_ms
            );
        }

        let doc = json!({
            "meeting_id": meeting_id,
            "template": template,
            "language": language,
            "detail": detail,
            "coverage": format!("{coverage:?}"),
            "model": settings.assembly_ai_llm_gateway_model,
            "segments": segments.len(),
            "speakers": speakers.len(),
            "transcript_lines": lines.len(),
            "transcript_words": lines.iter()
                .map(|l| l.text.split_whitespace().count()).sum::<usize>(),
            "source_max_s": lines.iter().fold(0.0f64, |a, l| a.max(l.end_s)),
            "runs": results,
        });
        std::fs::write(&out_path, serde_json::to_vec_pretty(&doc).expect("encode"))
            .expect("write W20_OUT");
    }
}
