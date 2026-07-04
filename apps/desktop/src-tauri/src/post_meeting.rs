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

    // Build a speaker-id → display name map.
    // Priority: speaker.name (user-assigned) > speaker.label (S1, S2, …)
    // This ensures the LLM sees human names when the user has assigned them.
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
                                .unwrap_or_else(|| {
                                    // No name assigned — use the raw label (S1, S2, …)
                                    sp.label.clone()
                                })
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

/// Resolve raw Speechmatics speaker labels (S1, S2, …) to user-assigned names
/// for recap generation. Batch transcription returns raw labels, but if the
/// user has named speakers, the LLM should see those names.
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

    let mut label_to_name: HashMap<String, String> = HashMap::new();
    for sp in &speakers {
        let display_name = sp
            .name
            .as_ref()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty())
            .map(|n| n.to_string())
            .unwrap_or_else(|| sp.label.clone());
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
pub fn should_run_batch_stt(
    replace_live_transcript: bool,
    existing_line_count: usize,
    auto_batch_enabled: bool,
) -> bool {
    replace_live_transcript || (auto_batch_enabled && existing_line_count == 0)
}

fn automatic_post_meeting_batch_enabled(settings: &Settings) -> bool {
    if crate::cloud::api_client::is_managed_mode() {
        return crate::cloud::entitlements::trusted_config()
            .map(|c| c.post_meeting_batch_enabled)
            .unwrap_or(false);
    }
    settings.post_meeting_batch_enabled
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
        meeting_id,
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
    let need_stt = should_run_batch_stt(
        replace_live_transcript,
        existing_lines.len(),
        automatic_post_meeting_batch_enabled(settings),
    );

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
                    crate::cloud::quota::batch_block_reason(now_ms, replace_live_transcript)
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
                    replace_live_transcript,
                )?;
                let outcome = speechmatics_batch::transcribe_from_json_root(
                    meeting_id,
                    transcript_root,
                    settings.transcription_language.as_str(),
                    sm_fallback,
                    replace_live_transcript,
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

    // Resolve speaker labels to user-assigned names before generating the recap.
    // Batch transcription returns raw Speechmatics labels (S1, S2, …), but if the
    // user has assigned names to speakers, the LLM should see those names instead.
    let transcript_lines = resolve_speaker_names_for_recap(db, meeting_id, &transcript_lines);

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

#[cfg(test)]
mod tests {
    use super::should_run_batch_stt;

    #[test]
    fn batch_stt_skipped_when_live_transcript_exists() {
        assert!(!should_run_batch_stt(false, 12, true));
        assert!(should_run_batch_stt(true, 12, false));
        assert!(!should_run_batch_stt(false, 0, false));
        assert!(should_run_batch_stt(false, 0, true));
    }
}
