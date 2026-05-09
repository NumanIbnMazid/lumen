//! Speechmatics batch ASR + speaker diarization only (no Speech Intelligence summaries on their side).
//!
//! Recap stays in-app (AssemblyAI LLM Gateway or the local sidecar). See [`crate::post_meeting`].
//!
//! [`operating_point`](https://docs.speechmatics.com/speech-to-text/languages): **`standard`** for speed vs `enhanced`.

use std::{
    collections::HashMap,
    path::Path,
    time::Duration,
};

use reqwest::header::{HeaderValue, CONTENT_TYPE};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

fn batch_base_url() -> String {
    crate::ipc::settings::speechmatics_batch_rest_base_url()
}

fn format_error_chain(e: &dyn std::error::Error) -> String {
    let mut lines = vec![e.to_string()];
    let mut cur = e.source();
    while let Some(n) = cur {
        lines.push(format!("cause: {}", n));
        cur = n.source();
    }
    lines.join(" · ")
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(900))
        .tcp_keepalive(Some(Duration::from_secs(60)))
        .pool_idle_timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())
}

/// Dedicated client for multipart `POST /jobs`. Uses HTTP/1.1 only and no idle pooling —
/// avoids rare reqwest/hyper `send failed because receiver is gone` on large multipart bodies over HTTP/2.
fn http_client_batch_submit() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .http1_only()
        .pool_max_idle_per_host(0)
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(900))
        .tcp_keepalive(Some(Duration::from_secs(60)))
        .build()
        .map_err(|e| e.to_string())
}

/// Builds multipart job JSON per Speechmatics batch transcription docs.
/// RFC 7578 multipart body for `config` + `data_file` — built as one buffer so reqwest does not
/// stream via internal channels (avoids `send failed because receiver is gone` on large WAVs).
fn build_multipart_jobs_body(boundary: &str, config_json: &str, audio_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(config_json.len() + audio_bytes.len() + 384);
    let b = |v: &mut Vec<u8>, s: &[u8]| v.extend_from_slice(s);

    b(&mut out, format!("--{boundary}\r\n").as_bytes());
    b(
        &mut out,
        b"Content-Disposition: form-data; name=\"config\"\r\n\r\n",
    );
    b(&mut out, config_json.as_bytes());
    b(&mut out, b"\r\n");

    b(&mut out, format!("--{boundary}\r\n").as_bytes());
    b(
        &mut out,
        b"Content-Disposition: form-data; name=\"data_file\"; filename=\"session.wav\"\r\n",
    );
    b(&mut out, b"Content-Type: audio/wav\r\n\r\n");
    b(&mut out, audio_bytes);
    b(&mut out, b"\r\n");
    b(&mut out, format!("--{boundary}--\r\n").as_bytes());
    out
}

fn job_config_transcription_only(language: &str) -> Value {
    json!({
        "type": "transcription",
        "transcription_config": {
            "language": language,
            "operating_point": "standard",
            "diarization": "speaker"
        }
    })
}

fn speechmatics_unauthorized_hint() -> &'static str {
    "Verify the API key and set Settings → Speechmatics → Portal region (or SPEECHMATICS_BATCH_BASE_URL) to match where the key was issued — keys are region-scoped (eu1, eu2, us1, …)."
}

fn submit_job(
    api_key: &str,
    wav_path: &Path,
    config: &Value,
) -> Result<String, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("Speechmatics API key is empty.".into());
    }
    let c = http_client_batch_submit()?;
    let wav_metadata = std::fs::metadata(wav_path).map_err(|e| {
        format!(
            "Recording temp file inaccessible ({}): {}",
            wav_path.display(),
            e
        )
    })?;
    if wav_metadata.len() == 0 {
        return Err("Decrypted recording is empty — recording file may be missing or corrupt.".into());
    }
    let audio_bytes = std::fs::read(wav_path).map_err(|e| {
        format!(
            "Failed to read decrypted audio {}: {}",
            wav_path.display(),
            e
        )
    })?;
    let config_str = serde_json::to_string(config).map_err(|e| e.to_string())?;
    let boundary = format!("Lumen{}", uuid::Uuid::new_v4().as_simple());
    let body = build_multipart_jobs_body(&boundary, &config_str, &audio_bytes);
    let ct = format!("multipart/form-data; boundary={boundary}");
    let ct_val =
        HeaderValue::from_str(&ct).map_err(|e| format!("multipart Content-Type header: {e}"))?;
    // Canonical path is `/v2/jobs` (no trailing slash); redirects can break multipart bodies.
    let url = format!("{}/jobs", batch_base_url().trim_end_matches('/'));
    let resp = c
        .post(&url)
        .bearer_auth(api_key)
        .header(CONTENT_TYPE, ct_val)
        .body(body)
        .send()
        .map_err(|e| {
            format!(
                "Speechmatics batch submit: {} · If uploads keep failing, set Portal region in Settings → Speechmatics (or SPEECHMATICS_BATCH_BASE_URL) to match your Speechmatics portal/API key region.",
                format_error_chain(&e)
            )
        })?;
    let status = resp.status();
    let body = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let snippet: String = String::from_utf8_lossy(&body).chars().take(500).collect();
        if status.as_u16() == 401 {
            return Err(format!(
                "Speechmatics batch submit HTTP 401 Unauthorized: {snippet} · {}",
                speechmatics_unauthorized_hint()
            ));
        }
        return Err(format!("Speechmatics batch submit HTTP {status}: {snippet}"));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|e| format!("submit parse: {e}"))?;
    v.get("id")
        .and_then(|x| x.as_str())
        .map(std::string::ToString::to_string)
        .ok_or_else(|| "batch submit: missing job id".to_string())
}

fn job_status(api_key: &str, job_id: &str) -> Result<String, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("Speechmatics API key is empty.".into());
    }
    let c = http_client()?;
    let url = format!("{}/jobs/{}", batch_base_url().trim_end_matches('/'), job_id);
    let resp = c
        .get(&url)
        .bearer_auth(api_key)
        .send()
        .map_err(|e| format!("Speechmatics job status: {e}"))?;
    let status = resp.status();
    let body = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!(
            "Speechmatics job poll HTTP {status}: {}",
            String::from_utf8_lossy(&body).chars().take(400).collect::<String>()
        ));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|e| format!("poll parse: {e}"))?;
    // Response shape: { "job": { "status": "..." } } or top-level status
    v.pointer("/job/status")
        .and_then(|x| x.as_str())
        .map(std::string::ToString::to_string)
        .or_else(|| v.get("status").and_then(|x| x.as_str()).map(std::string::ToString::to_string))
        .ok_or_else(|| "poll: missing status".to_string())
}

fn wait_done(api_key: &str, job_id: &str) -> Result<(), String> {
    let started = std::time::Instant::now();
    let max_wait = Duration::from_secs(3600);
    loop {
        if started.elapsed() > max_wait {
            return Err("Speechmatics batch job timed out".into());
        }
        let st = job_status(api_key, job_id)?;
        match st.to_lowercase().as_str() {
            "done" | "completed" | "finished" => return Ok(()),
            "failed" | "rejected" => return Err(format!("Speechmatics job failed (status={st})")),
            _ => std::thread::sleep(Duration::from_millis(900)),
        }
    }
}

fn fetch_transcript_json(api_key: &str, job_id: &str) -> Result<Value, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("Speechmatics API key is empty.".into());
    }
    let c = http_client()?;
    let url = format!(
        "{}/jobs/{}/transcript?format=json-v2",
        batch_base_url().trim_end_matches('/'),
        job_id
    );
    let resp = c
        .get(&url)
        .bearer_auth(api_key)
        .send()
        .map_err(|e| format!("Speechmatics transcript: {e}"))?;
    let status = resp.status();
    let body = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!(
            "Speechmatics transcript HTTP {status}: {}",
            String::from_utf8_lossy(&body).chars().take(500).collect::<String>()
        ));
    }
    serde_json::from_slice(&body).map_err(|e| format!("transcript json: {e}"))
}

#[derive(Debug, Clone)]
struct Word {
    t: f64,
    end: f64,
    text: String,
    speaker: Option<String>,
}

fn pick_f64(v: &Value, keys: &[&str]) -> Option<f64> {
    for k in keys {
        if let Some(n) = v.get(*k).and_then(|x| x.as_f64()) {
            return Some(n);
        }
    }
    None
}

fn collect_words_from_results(results: &[Value]) -> Vec<Word> {
    let mut out = Vec::new();
    for r in results {
        let row_start = pick_f64(r, &["time", "start_time", "start"]).unwrap_or(0.0);
        let row_end = pick_f64(r, &["end_time", "end"]).unwrap_or(row_start);
        let alts = r
            .get("alternatives")
            .and_then(|x| x.as_array())
            .map_or(&[][..], |v| v.as_slice());
        let Some(alt0) = alts.first() else { continue };
        if let Some(words) = alt0.get("words").and_then(|w| w.as_array()) {
            for w in words {
                let name = w.get("name").or_else(|| w.get("word")).and_then(|x| x.as_str());
                let Some(text) = name else { continue };
                let start = pick_f64(w, &["time", "start_time", "start"]).unwrap_or(row_start);
                let end = pick_f64(w, &["end_time", "end"])
                    .or_else(|| w.get("duration").and_then(|x| x.as_f64()).map(|d| start + d))
                    .unwrap_or(row_end.max(start));
                let sp = w
                    .get("speaker")
                    .and_then(|x| x.as_str())
                    .map(std::string::ToString::to_string);
                out.push(Word {
                    t: start,
                    end,
                    text: text.trim().to_string(),
                    speaker: sp,
                });
            }
        } else if let Some(content) = alt0.get("content").and_then(|x| x.as_str()) {
            let start = pick_f64(alt0, &["time", "start_time", "start"]).unwrap_or(row_start);
            let end = pick_f64(alt0, &["end_time", "end"])
                .or_else(|| alt0.get("duration").and_then(|x| x.as_f64()).map(|d| start + d))
                .unwrap_or(row_end.max(start));
            out.push(Word {
                t: start,
                end,
                text: content.trim().to_string(),
                speaker: alt0
                    .get("speaker")
                    .and_then(|x| x.as_str())
                    .map(std::string::ToString::to_string),
            });
        }
    }
    out.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn words_to_segments(words: &[Word]) -> Vec<(i64, i64, String, Option<String>)> {
    if words.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(i64, i64, String, Option<String>)> = Vec::new();
    let mut cur_s = (words[0].t * 1000.0) as i64;
    let mut cur_e = (words[0].end * 1000.0) as i64;
    let mut buf = words[0].text.clone();
    let mut sp = words[0].speaker.clone();

    for w in words.iter().skip(1) {
        let wm = (w.t * 1000.0) as i64;
        let we = (w.end * 1000.0) as i64;
        let merge = w.speaker == sp && wm.saturating_sub(cur_e) < 1200;
        if merge {
            if !buf.is_empty() && !w.text.is_empty() {
                buf.push(' ');
            }
            buf.push_str(&w.text);
            cur_e = we;
        } else {
            let t = buf.trim().to_string();
            if !t.is_empty() {
                out.push((cur_s, cur_e, t, sp.clone()));
            }
            cur_s = wm;
            cur_e = we;
            buf = w.text.clone();
            sp = w.speaker.clone();
        }
    }
    let t = buf.trim().to_string();
    if !t.is_empty() {
        out.push((cur_s, cur_e, t, sp));
    }
    out
}

pub struct SpeechmaticsTranscribeOutcome {
    pub transcript_lines: Vec<crate::ipc::sidecar_summarize::TranscriptLineJson>,
}

/// Batch Speechmatics ASR + diarization for a decrypted WAV. When `replace_live_transcript` is
/// true, replaces meeting transcript rows in the DB.
pub fn transcribe_wav(
    meeting_id: &str,
    api_key: &str,
    wav_path: &Path,
    transcription_language: &str,
    replace_live_transcript: bool,
    db: &crate::db::DbHandle,
    app: &AppHandle,
) -> Result<SpeechmaticsTranscribeOutcome, String> {
    let asr_lang = transcription_language.trim();
    let asr_lang = if asr_lang.is_empty() || asr_lang == "auto" {
        "en"
    } else {
        asr_lang
    };

    let cfg = job_config_transcription_only(asr_lang);
    let job_id = submit_job(api_key, wav_path, &cfg)?;
    let _ = app.emit(
        "post-processing-started",
        json!({ "meetingId": meeting_id, "phase": "speechmatics_batch", "jobId": job_id }),
    );
    wait_done(api_key, &job_id)?;
    let transcript_root = fetch_transcript_json(api_key, &job_id)?;

    let results = transcript_root
        .get("results")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();

    let words = collect_words_from_results(&results);
    let segments = words_to_segments(&words);
    let transcript_lines =
        crate::ipc::sidecar_summarize::transcript_lines_from_segments(segments.clone());

    if replace_live_transcript {
        db.clear_meeting_live_transcript_and_speakers(meeting_id)
            .map_err(|e| format!("clear transcript: {e}"))?;

        let mut label_to_id: HashMap<String, String> = HashMap::new();
        for (start_ms, end_ms, text, sp_label) in segments {
            let speaker_id = if let Some(ref lab) = sp_label {
                if let Some(id) = label_to_id.get(lab) {
                    Some(id.clone())
                } else {
                    let row = db
                        .upsert_speaker_by_label(meeting_id, lab)
                        .map_err(|e| format!("speaker: {e}"))?;
                    let _ = db.set_speaker_match_source(&row.id, "speechmatics_batch");
                    label_to_id.insert(lab.clone(), row.id.clone());
                    Some(row.id)
                }
            } else {
                None
            };

            let row = db
                .insert_transcript_segment(
                    meeting_id,
                    start_ms,
                    end_ms,
                    &text,
                    Some(asr_lang),
                    None,
                )
                .map_err(|e| format!("insert segment: {e}"))?;
            if let Some(ref sid) = speaker_id {
                db.assign_speaker_to_segment(&row.id, sid, "speechmatics_batch")
                    .map_err(|e| format!("assign speaker: {e}"))?;
            }
        }

        let _ = app.emit("speaker-updated", meeting_id.to_string());
    }

    Ok(SpeechmaticsTranscribeOutcome { transcript_lines })
}
