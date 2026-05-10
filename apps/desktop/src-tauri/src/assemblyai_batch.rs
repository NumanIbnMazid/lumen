//! AssemblyAI batch speech-to-text (upload → transcript poll). Speaker labels only — no summaries.

use std::path::Path;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use serde_json::{json, Value};

use crate::meeting_abort::POST_PROCESSING_ABORTED_MSG;

const BASE: &str = "https://api.assemblyai.com/v2";

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|e| e.to_string())
}

fn auth_header(api_key: &str) -> Result<HeaderMap, String> {
    let mut h = HeaderMap::new();
    h.insert(
        AUTHORIZATION,
        HeaderValue::from_str(api_key.trim()).map_err(|e| format!("invalid API key: {e}"))?,
    );
    Ok(h)
}

fn upload_audio(api_key: &str, audio_bytes: &[u8]) -> Result<String, String> {
    let c = client()?;
    let url = format!("{BASE}/upload");
    let resp = c
        .post(&url)
        .headers(auth_header(api_key)?)
        .body(audio_bytes.to_vec())
        .send()
        .map_err(|e| format!("AssemblyAI upload: {e}"))?;
    let status = resp.status();
    let body = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let snip = String::from_utf8_lossy(&body)
            .chars()
            .take(400)
            .collect::<String>();
        return Err(format!("AssemblyAI upload HTTP {status}: {snip}"));
    }
    let v: Value =
        serde_json::from_slice(&body).map_err(|e| format!("AssemblyAI upload parse: {e}"))?;
    v.get("upload_url")
        .and_then(|x| x.as_str())
        .map(std::string::ToString::to_string)
        .ok_or_else(|| "AssemblyAI upload: missing upload_url".to_string())
}

fn transcript_status(api_key: &str, id: &str) -> Result<String, String> {
    let c = client()?;
    let url = format!("{BASE}/transcript/{id}");
    let resp = c
        .get(&url)
        .headers(auth_header(api_key)?)
        .send()
        .map_err(|e| format!("AssemblyAI poll: {e}"))?;
    let status = resp.status();
    let body = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let snip = String::from_utf8_lossy(&body)
            .chars()
            .take(400)
            .collect::<String>();
        return Err(format!("AssemblyAI poll HTTP {status}: {snip}"));
    }
    let v: Value =
        serde_json::from_slice(&body).map_err(|e| format!("AssemblyAI poll parse: {e}"))?;
    v.get("status")
        .and_then(|x| x.as_str())
        .map(std::string::ToString::to_string)
        .ok_or_else(|| "AssemblyAI: missing transcript status".to_string())
}

fn fetch_transcript_result(api_key: &str, id: &str) -> Result<Value, String> {
    let c = client()?;
    let url = format!("{BASE}/transcript/{id}");
    let resp = c
        .get(&url)
        .headers(auth_header(api_key)?)
        .send()
        .map_err(|e| format!("AssemblyAI fetch: {e}"))?;
    let status = resp.status();
    let body = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let snip = String::from_utf8_lossy(&body)
            .chars()
            .take(400)
            .collect::<String>();
        return Err(format!("AssemblyAI fetch HTTP {status}: {snip}"));
    }
    serde_json::from_slice(&body).map_err(|e| format!("AssemblyAI transcript parse: {e}"))
}

fn wait_completed<F: Fn() -> bool>(
    api_key: &str,
    id: &str,
    should_abort: &F,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let max_wait = Duration::from_secs(3600);
    loop {
        if should_abort() {
            return Err(POST_PROCESSING_ABORTED_MSG.into());
        }
        if started.elapsed() > max_wait {
            return Err("AssemblyAI transcript timed out".into());
        }
        let st = transcript_status(api_key, id)?;
        match st.to_lowercase().as_str() {
            "completed" => return Ok(()),
            "error" => {
                let v = fetch_transcript_result(api_key, id)?;
                let err = v
                    .get("error")
                    .and_then(|e| e.as_str())
                    .unwrap_or("unknown error");
                return Err(format!("AssemblyAI transcript failed: {err}"));
            }
            _ => std::thread::sleep(Duration::from_millis(900)),
        }
    }
}

/// Full path: WAV bytes → transcript job → segments `(start_ms, end_ms, text, speaker_tag, asr_language)`.
/// `speech_models` must be non-empty; matches AssemblyAI’s `speech_models` array (routing order).
pub fn transcribe_wav<F: Fn() -> bool>(
    api_key: &str,
    wav_path: &Path,
    language_hint: Option<&str>,
    speech_models: &[String],
    should_abort: F,
) -> Result<Vec<(i64, i64, String, Option<String>, Option<String>)>, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("AssemblyAI API key is empty.".into());
    }
    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }
    let md = std::fs::metadata(wav_path).map_err(|e| format!("recording file: {e}"))?;
    if md.len() == 0 {
        return Err("Recording file is empty.".into());
    }
    let bytes = std::fs::read(wav_path).map_err(|e| format!("read audio: {e}"))?;
    let upload_url = upload_audio(api_key, &bytes)?;

    let models: Vec<&str> = speech_models.iter().map(|s| s.as_str()).collect();
    if models.is_empty() {
        return Err("AssemblyAI speech_models is empty.".into());
    }

    let mut body = json!({
        "audio_url": upload_url,
        "speaker_labels": true,
        "speech_models": models,
    });
    if let Some(lang) = language_hint {
        let l = lang.trim();
        if !l.is_empty() && !l.eq_ignore_ascii_case("auto") {
            body["language_code"] = json!(l);
        }
    }

    let c = client()?;
    let resp = c
        .post(format!("{}/transcript", BASE))
        .headers(auth_header(api_key)?)
        .json(&body)
        .send()
        .map_err(|e| format!("AssemblyAI submit: {e}"))?;
    let status = resp.status();
    let raw = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let snip = String::from_utf8_lossy(&raw)
            .chars()
            .take(450)
            .collect::<String>();
        return Err(format!("AssemblyAI submit HTTP {status}: {snip}"));
    }
    let v: Value =
        serde_json::from_slice(&raw).map_err(|e| format!("AssemblyAI submit parse: {e}"))?;
    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "AssemblyAI submit: missing id".to_string())?;

    wait_completed(api_key, id, &should_abort)?;
    let root = fetch_transcript_result(api_key, id)?;

    let mut segments: Vec<(i64, i64, String, Option<String>, Option<String>)> = Vec::new();
    if let Some(arr) = root.get("utterances").and_then(|x| x.as_array()) {
        for u in arr {
            let text = u
                .get("text")
                .and_then(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let Some(text) = text else { continue };

            let start_ms = u
                .get("start")
                .and_then(|x| x.as_i64())
                .or_else(|| u.get("start").and_then(|x| x.as_f64()).map(|x| x as i64))
                .unwrap_or(0);
            let end_ms = u
                .get("end")
                .and_then(|x| x.as_i64())
                .or_else(|| u.get("end").and_then(|x| x.as_f64()).map(|x| x as i64))
                .unwrap_or(start_ms);

            let sp = u.get("speaker").and_then(|x| {
                if let Some(s) = x.as_str() {
                    let t = s.trim();
                    return Some(if t.eq_ignore_ascii_case("speaker") {
                        "Speaker".to_string()
                    } else {
                        format!("Speaker {}", t)
                    });
                }
                x.as_i64().map(|n| format!("Speaker {n}"))
            });

            segments.push((start_ms, end_ms.max(start_ms), text, sp, None));
        }
    }

    if segments.is_empty() {
        if let Some(t) = root.get("text").and_then(|x| x.as_str()) {
            let t = t.trim().to_string();
            if !t.is_empty() {
                segments.push((0, 0, t, None, None));
            }
        }
    }

    Ok(segments)
}
