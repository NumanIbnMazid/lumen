use std::{collections::HashMap, path::Path, sync::Arc};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::{crypto, db::DbHandle, ipc::settings::get_settings};

// ---------------------------------------------------------------------------
// Sidecar response shapes
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct SpeakerSegment {
    speaker_label: String,
    start_s: f64,
    end_s: f64,
}

#[derive(Debug, Deserialize)]
struct DiarizeResponse {
    segments: Vec<SpeakerSegment>,
    #[serde(default)]
    speaker_embeddings: HashMap<String, Vec<f32>>,
}

#[derive(Debug, Serialize)]
struct DiarizeRequest<'a> {
    audio_path: &'a str,
    hf_token: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_speakers: Option<u32>,
}

#[derive(Debug, Serialize)]
struct TranscriptLine<'a> {
    speaker_label: &'a str,
    text: &'a str,
    start_s: f64,
    end_s: f64,
}

#[derive(Debug, Serialize)]
struct SummarizeRequest<'a> {
    transcript: Vec<TranscriptLine<'a>>,
    template: &'a str,
    provider: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_key: Option<&'a str>,
    ollama_model: &'a str,
}

#[derive(Debug, Deserialize)]
struct SectionOut {
    title: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct TimestampOut {
    label: String,
    time_s: f64,
}

#[derive(Debug, Deserialize)]
struct SummarizeResponse {
    title: String,
    sections: Vec<SectionOut>,
    action_items: Vec<String>,
    key_timestamps: Vec<TimestampOut>,
}

// ---------------------------------------------------------------------------
// Diarization pipeline
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct DiarizationCompletePayload {
    pub meeting_id: String,
    pub speaker_count: usize,
}

pub fn run_diarization(
    meeting_id: &str,
    encrypted_path: &Path,
    hf_token: &str,
    sidecar_base_url: &str,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
    // 1. Decrypt to temp WAV.
    let tmp_wav = crypto::decrypt_to_temp(encrypted_path, meeting_id)
        .map_err(|e| format!("decrypt failed: {e}"))?;

    let result = diarize_and_assign(meeting_id, &tmp_wav, hf_token, sidecar_base_url, db);

    // Always clean up the temp file.
    let _ = std::fs::remove_file(&tmp_wav);

    let speaker_count = result?;

    app.emit(
        "diarization-complete",
        DiarizationCompletePayload {
            meeting_id: meeting_id.to_string(),
            speaker_count,
        },
    )
    .map_err(|e| format!("emit failed: {e}"))?;

    Ok(())
}

fn diarize_and_assign(
    meeting_id: &str,
    wav_path: &Path,
    hf_token: &str,
    base_url: &str,
    db: &Arc<DbHandle>,
) -> Result<usize, String> {
    let wav_str = wav_path.to_str().ok_or("temp path is not valid UTF-8")?;

    let resp: DiarizeResponse = reqwest::blocking::Client::new()
        .post(format!("{base_url}/diarize"))
        .json(&DiarizeRequest {
            audio_path: wav_str,
            hf_token,
            num_speakers: None,
        })
        .send()
        .map_err(|e| format!("diarize request failed: {e}"))?
        .json()
        .map_err(|e| format!("diarize response parse failed: {e}"))?;

    let known_profiles = db
        .get_voice_profile_embeddings()
        .map_err(|e| format!("get_voice_profile_embeddings failed: {e}"))?;
    let settings = get_settings();
    let threshold = settings.speaker_match_threshold.clamp(0.6, 0.95);

    // Collect unique speaker labels and insert speaker rows.
    let mut label_to_id: HashMap<String, String> = HashMap::new();
    for seg in &resp.segments {
        if !label_to_id.contains_key(&seg.speaker_label) {
            let row = db
                .upsert_speaker_by_label(meeting_id, &seg.speaker_label)
                .map_err(|e| format!("insert_speaker failed: {e}"))?;
            if let Some(embedding) = resp.speaker_embeddings.get(&seg.speaker_label) {
                if let Some(best) = best_voice_profile_match(embedding, &known_profiles, threshold) {
                    let _ = db.link_speaker_to_voice_profile(&row.id, &best.voice_profile_id);
                    let _ = db.update_speaker_name(&row.id, &best.profile_name);
                    let _ = db.set_speaker_match_source(&row.id, "auto");
                    let _ = db.insert_voice_embedding(&best.voice_profile_id, embedding);
                } else {
                    let _ = db.set_speaker_match_source(&row.id, "unknown");
                    let _ = db.upsert_speaker_embedding(&row.id, embedding);
                }
            }
            label_to_id.insert(seg.speaker_label.clone(), row.id);
        }
    }

    // Assign speaker_id to each transcript segment by largest time overlap.
    let segments = db
        .get_transcript_segments(meeting_id)
        .map_err(|e| format!("get_transcript_segments failed: {e}"))?;

    for seg in &segments {
        let seg_start = seg.start_ms as f64 / 1000.0;
        let seg_end = seg.end_ms as f64 / 1000.0;

        let best = resp.segments.iter().max_by_key(|d| {
            let overlap = f64::min(seg_end, d.end_s) - f64::max(seg_start, d.start_s);
            (overlap * 1000.0) as i64
        });

        if let Some(d) = best {
            let overlap = f64::min(seg_end, d.end_s) - f64::max(seg_start, d.start_s);
            if overlap > 0.0 {
                if let Some(speaker_id) = label_to_id.get(&d.speaker_label) {
                    let _ = db.assign_speaker_to_segment(&seg.id, speaker_id, "diarization_overlap");
                }
            }
        }
    }

    Ok(label_to_id.len())
}

struct VoiceMatch {
    voice_profile_id: String,
    profile_name: String,
}

fn best_voice_profile_match(
    candidate: &[f32],
    profiles: &[crate::db::VoiceProfileEmbedding],
    min_similarity: f32,
) -> Option<VoiceMatch> {
    let mut best_score = f32::MIN;
    let mut best: Option<VoiceMatch> = None;
    for p in profiles {
        let score = cosine_similarity(candidate, &p.embedding);
        if score > best_score {
            best_score = score;
            best = Some(VoiceMatch {
                voice_profile_id: p.voice_profile_id.clone(),
                profile_name: p.profile_name.clone(),
            });
        }
    }
    if best_score >= min_similarity {
        best
    } else {
        None
    }
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || b.is_empty() || a.len() != b.len() {
        return -1.0;
    }
    let mut dot = 0.0_f32;
    let mut an = 0.0_f32;
    let mut bn = 0.0_f32;
    for i in 0..a.len() {
        dot += a[i] * b[i];
        an += a[i] * a[i];
        bn += b[i] * b[i];
    }
    let denom = (an.sqrt() * bn.sqrt()).max(1e-8);
    dot / denom
}

// ---------------------------------------------------------------------------
// Summary pipeline
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct SummaryCompletePayload {
    pub meeting_id: String,
    pub summary_id: String,
}

#[allow(clippy::too_many_arguments)]
pub fn run_summary(
    meeting_id: &str,
    template: &str,
    provider: &str,
    api_key: Option<&str>,
    ollama_model: &str,
    sidecar_base_url: &str,
    db: &Arc<DbHandle>,
    app: &AppHandle,
) -> Result<(), String> {
    let segments = db
        .get_transcript_segments(meeting_id)
        .map_err(|e| format!("get_transcript_segments failed: {e}"))?;

    let speakers = db
        .get_speakers(meeting_id)
        .map_err(|e| format!("get_speakers failed: {e}"))?;

    let id_to_label: HashMap<String, String> = speakers
        .iter()
        .map(|s| {
            let display = s.name.clone().unwrap_or_else(|| s.label.clone());
            (s.id.clone(), display)
        })
        .collect();

    let transcript_lines: Vec<TranscriptLine<'_>> = segments
        .iter()
        .map(|seg| {
            let label = seg
                .speaker_id
                .as_ref()
                .and_then(|id| id_to_label.get(id))
                .map(|s| s.as_str())
                .unwrap_or("Unknown");
            TranscriptLine {
                speaker_label: label,
                text: &seg.text,
                start_s: seg.start_ms as f64 / 1000.0,
                end_s: seg.end_ms as f64 / 1000.0,
            }
        })
        .collect();

    let resp: SummarizeResponse = reqwest::blocking::Client::new()
        .post(format!("{sidecar_base_url}/summarize"))
        .json(&SummarizeRequest {
            transcript: transcript_lines,
            template,
            provider,
            api_key,
            ollama_model,
        })
        .send()
        .map_err(|e| format!("summarize request failed: {e}"))?
        .json()
        .map_err(|e| format!("summarize response parse failed: {e}"))?;

    let sections: Vec<(String, String)> = resp
        .sections
        .iter()
        .map(|s| (s.title.clone(), s.content.clone()))
        .collect();
    let timestamps: Vec<(String, f64)> = resp
        .key_timestamps
        .iter()
        .map(|t| (t.label.clone(), t.time_s))
        .collect();

    let row = db
        .insert_summary(
            meeting_id,
            &resp.title,
            template,
            provider,
            &sections,
            &resp.action_items,
            &timestamps,
        )
        .map_err(|e| format!("insert_summary failed: {e}"))?;

    app.emit(
        "summary-complete",
        SummaryCompletePayload {
            meeting_id: meeting_id.to_string(),
            summary_id: row.id,
        },
    )
    .map_err(|e| format!("emit failed: {e}"))?;

    Ok(())
}
