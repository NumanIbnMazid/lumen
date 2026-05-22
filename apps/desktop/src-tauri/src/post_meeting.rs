//! Decrypt recording → Speechmatics batch transcription → recap persist (AssemblyAI LLM Gateway).

use std::{collections::HashMap, path::Path, sync::Arc};

use tauri::{AppHandle, Emitter};

use crate::{
    assemblyai_gateway_recap, crypto,
    db::{DbHandle, SummarySectionDraft},
    ipc::{recap_summary::TranscriptLineJson, settings::Settings},
    meeting_abort::{should_abort_post_processing, POST_PROCESSING_ABORTED_MSG},
    pipeline::{notify_summary_ready, SummaryCompletePayload},
    speechmatics_batch,
};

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

fn run_recap_and_persist(
    meeting_id: &str,
    recap_tpl: &str,
    recap_lang: &str,
    recap_detail: &str,
    transcript_lines: &[TranscriptLineJson],
    replace_existing_recap: bool,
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

    if replace_existing_recap {
        db.soft_delete_summaries_for_meeting_regen(meeting_id)
            .map_err(|e| format!("soft_delete_summaries_for_meeting_regen: {e}"))?;
    }

    let db_recap_abort = Arc::clone(db);
    let mid_recap_abort = meeting_id.to_string();
    let mut should_abort_recap =
        || should_abort_post_processing(db_recap_abort.as_ref(), mid_recap_abort.as_str());
    let out = assemblyai_gateway_recap::summarize_transcript_via_assembly_gateway(
        settings,
        recap_tpl,
        recap_lang,
        recap_detail,
        transcript_lines,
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
    let fallback = None::<String>;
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
            let key = settings
                .speechmatics_api_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    "Add your Speechmatics API key under Settings (live captions and batch transcription)."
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
        replace_existing_recap,
        settings,
        db,
        app,
    )?;

    if !replace_live_transcript {
        db.sync_transcript_document_snapshot(meeting_id, "live_only")
            .map_err(|e| format!("sync_transcript_document_snapshot: {e}"))?;
    }

    Ok(())
}
