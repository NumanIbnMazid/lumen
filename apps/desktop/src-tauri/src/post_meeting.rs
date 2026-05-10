//! Decrypt recording → optional batch transcription (Speechmatics or AssemblyAI) → recap persist.

use std::{collections::HashMap, path::Path, sync::Arc};

use serde_json::json;
use tauri::{AppHandle, Emitter};

use crate::{
    assemblyai_batch, assemblyai_gateway_recap, batch_transcript_persist, crypto,
    db::{DbHandle, SummarySectionDraft},
    ipc::{
        settings::Settings,
        sidecar_summarize::{
            summarize_transcript, transcript_lines_from_segments, LlmSummaryPack,
            TranscriptLineJson,
        },
    },
    meeting_abort::{should_abort_post_processing, POST_PROCESSING_ABORTED_MSG},
    pipeline::{notify_summary_ready, SummaryCompletePayload},
    speechmatics_batch,
};

fn batch_store_language(settings: &Settings) -> String {
    let l = settings.transcription_language.trim();
    if l.is_empty() || l.eq_ignore_ascii_case("auto") {
        "en".to_string()
    } else {
        l.to_string()
    }
}

fn assembly_language_hint(settings: &Settings) -> Option<&str> {
    let l = settings.transcription_language.trim();
    if l.is_empty() || l.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(l)
    }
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
    let mut speaker_label_cache: HashMap<String, String> = HashMap::new();
    let mut out = Vec::with_capacity(segs.len());
    for s in segs {
        let speaker_label = if let Some(ref sid) = s.speaker_id {
            speaker_label_cache
                .entry(sid.clone())
                .or_insert_with(|| {
                    db.get_speaker(sid)
                        .ok()
                        .flatten()
                        .map(|sp| {
                            sp.name
                                .as_ref()
                                .map(|n| n.trim())
                                .filter(|n| !n.is_empty())
                                .map(|n| n.to_string())
                                .unwrap_or(sp.label)
                        })
                        .unwrap_or_else(|| "Speaker".to_string())
                })
                .clone()
        } else {
            "Speaker".to_string()
        };
        if s.text.trim().is_empty() {
            continue;
        }
        out.push(TranscriptLineJson {
            speaker_label,
            text: s.text,
            start_s: s.start_ms as f64 / 1000.0,
            end_s: s.end_ms as f64 / 1000.0,
        });
    }
    Ok(out)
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

fn recap_sidecar(
    pack: LlmSummaryPack,
    recap_tpl: &str,
) -> (
    String,
    Vec<SummarySectionDraft>,
    String,
    Option<String>,
    Vec<String>,
    Vec<(String, f64)>,
) {
    let mut title = pack.title.trim().to_string();
    if title.is_empty() || title.eq_ignore_ascii_case("meeting recap") {
        if let Some(ref st) = pack.session_list_title {
            let t = st.trim();
            if !t.is_empty() {
                title = t.to_string();
            }
        }
    }
    if title.is_empty() {
        title = pack
            .sections
            .first()
            .map(|s| s.title.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Meeting recap".to_string());
    }
    let title_display = title.chars().take(120).collect::<String>();
    let sections = if pack.sections.is_empty() {
        vec![SummarySectionDraft {
            title: primary_recap_section_title(recap_tpl),
            content: "(LLM returned no sections.)".into(),
            speakers: vec![],
            anchor_time_s: None,
            end_time_s: None,
            transcript_context: None,
        }]
    } else {
        pack.sections
    };
    (
        title_display,
        sections,
        pack.provider_used,
        pack.fallback_notice,
        pack.action_items,
        pack.key_timestamps,
    )
}

fn run_recap_and_persist(
    meeting_id: &str,
    recap_tpl: &str,
    recap_lang: &str,
    recap_detail: &str,
    transcript_lines: &[TranscriptLineJson],
    settings: &Settings,
    sidecar_base_url: Option<&str>,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
    if should_abort_post_processing(db.as_ref(), meeting_id) {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    let mode = settings.recap_summarizer.trim().to_ascii_lowercase();

    let is_first_summary = !db
        .meeting_has_summary(meeting_id)
        .map_err(|e| format!("meeting_has_summary: {e}"))?;

    let (
        title_display,
        sections,
        provider,
        fallback,
        action_rows,
        time_rows,
        session_list_for_meeting,
    ) = if mode == "sidecar_llm" {
        let base =
            sidecar_base_url.ok_or_else(|| {
                "Recap provider is Sidecar — start the desktop sidecar process (packaged with Lumen) or switch Recap to AssemblyAI LLM Gateway in Settings.".to_string()
            })?;
        let pack = summarize_transcript(
            base,
            settings,
            recap_tpl,
            recap_lang,
            recap_detail,
            transcript_lines,
        )?;
        let session_list_for_meeting = pack.session_list_title.clone();
        let tuple = recap_sidecar(pack, recap_tpl);
        (
            tuple.0,
            tuple.1,
            tuple.2,
            tuple.3,
            tuple.4,
            tuple.5,
            session_list_for_meeting,
        )
    } else {
        let out = assemblyai_gateway_recap::summarize_transcript_via_assembly_gateway(
            settings,
            recap_tpl,
            recap_lang,
            recap_detail,
            transcript_lines,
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
        (
            title_display,
            sections,
            "assemblyai_llm_gateway".into(),
            None,
            out.action_items,
            out.key_timestamps,
            session_list_for_meeting,
        )
    };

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

pub fn run_post_meeting(
    meeting_id: &str,
    encrypted_path: &Path,
    recap_template_id: &str,
    recap_output_language: &str,
    recap_detail_level: &str,
    replace_live_transcript: bool,
    settings: &Settings,
    sidecar_base_url: Option<&str>,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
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

    let batch_backend = settings.transcription_backend.trim().to_ascii_lowercase();
    let batch_backend = batch_backend.as_str();

    let existing_lines = transcript_lines_from_db(db.as_ref(), meeting_id).unwrap_or_default();
    let need_stt = replace_live_transcript || existing_lines.is_empty();

    let transcript_lines = if !need_stt {
        existing_lines
    } else {
        if should_abort_post_processing(db.as_ref(), meeting_id) {
            return Err(POST_PROCESSING_ABORTED_MSG.into());
        }

        let tmp_wav = crypto::decrypt_to_temp(encrypted_path, meeting_id)
            .map_err(|e| format!("decrypt failed: {e}"))?;

        let db_abort = Arc::clone(db);
        let mid_abort = meeting_id.to_string();
        let should_abort =
            move || should_abort_post_processing(db_abort.as_ref(), mid_abort.as_str());

        let lines_res = (|| -> Result<Vec<TranscriptLineJson>, String> {
            let store_lang = batch_store_language(settings);
            match batch_backend {
                "assemblyai" => {
                    let key = settings
                        .assembly_ai_api_key
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            "Add your AssemblyAI API key under Settings (post-session transcription is set to AssemblyAI)."
                                .to_string()
                        })?;

                    let _ = app.emit(
                        "post-processing-started",
                        json!({
                            "meetingId": meeting_id,
                            "phase": "assemblyai_batch",
                        }),
                    );

                    let segs = assemblyai_batch::transcribe_wav(
                        key,
                        &tmp_wav,
                        assembly_language_hint(settings),
                        settings.assembly_ai_speech_models.as_slice(),
                        should_abort,
                    )?;

                    let out_lines = transcript_lines_from_segments(segs.clone());
                    if replace_live_transcript {
                        batch_transcript_persist::persist_batch_segments_replace_live(
                            db.as_ref(),
                            meeting_id,
                            segs,
                            "assemblyai_batch",
                            Some(store_lang.as_str()),
                            app,
                        )?;
                    }
                    Ok(out_lines)
                }
                _ => {
                    let key = settings
                        .speechmatics_api_key
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            "Add your Speechmatics API key under Settings (post-session transcription is set to Speechmatics)."
                                .to_string()
                        })?;

                    let sm_fallback = settings.summary_output_language.trim();
                    let sm_fallback = if sm_fallback.is_empty() {
                        "en"
                    } else {
                        sm_fallback
                    };
                    let outcome = speechmatics_batch::transcribe_wav(
                        meeting_id,
                        key,
                        &tmp_wav,
                        settings.transcription_language.as_str(),
                        sm_fallback,
                        replace_live_transcript,
                        db.as_ref(),
                        app,
                        should_abort,
                    )?;
                    Ok(outcome.transcript_lines)
                }
            }
        })();

        let _ = std::fs::remove_file(&tmp_wav);
        lines_res?
    };

    if transcript_lines.is_empty() {
        return Err("Transcription produced no usable lines.".into());
    }

    if should_abort_post_processing(db.as_ref(), meeting_id) {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    run_recap_and_persist(
        meeting_id,
        recap_tpl.as_str(),
        recap_lang,
        recap_detail,
        &transcript_lines,
        settings,
        sidecar_base_url,
        db,
        app,
    )
}
