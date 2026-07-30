//! Speechmatics batch ASR + speaker diarization only (no Speech Intelligence summaries on their side).
//!
//! Recap stays in-app (AssemblyAI LLM Gateway). See [`crate::post_meeting`].
//!
//! Batch jobs use configurable [`operating_point`](https://docs.speechmatics.com/speech-to-text/languages)
//! (`enhanced` or `standard`) based on user settings. Default is `enhanced` for higher quality.
//!
//! [Language identification](https://docs.speechmatics.com/speech-to-text/batch/language-identification): set `transcription_config.language` to `"auto"` and supply `language_identification_config` when the user chooses automatic language detection.

use std::{path::Path, time::Duration};

use reqwest::header::{HeaderValue, CONTENT_TYPE};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::meeting_abort::POST_PROCESSING_ABORTED_MSG;

fn batch_base_url(region_override: Option<&str>) -> String {
    if let Ok(env) = std::env::var("SPEECHMATICS_BATCH_BASE_URL") {
        let t = env.trim().trim_end_matches('/');
        if !t.is_empty() {
            return t.to_string();
        }
    }
    let r = region_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| {
            let s = crate::ipc::settings::load_settings_from_disk();
            let r = s.speechmatics_region.trim().to_ascii_lowercase();
            if r.is_empty() {
                None
            } else {
                Some(r)
            }
        })
        .unwrap_or_else(|| "eu1".to_string());
    format!("https://{}.asr.api.speechmatics.com/v2", r)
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

fn normalize_language_tag(s: &str) -> String {
    let t = s.trim();
    if t.is_empty() {
        "en".to_string()
    } else {
        t.to_string()
    }
}

/// Maps a product language tag to the tag Speechmatics actually accepts, and canonicalises
/// "no selection" to `auto`.
///
/// Both language pickers offer `zh` (`Settings.tsx:1200`, `RecordingInputControls.tsx:60`),
/// but the vendor has no such language pack — verified against the live API 2026-07-29:
/// `zh` -> 400 `Languagepack 'zh' is not supported`, while `cmn` -> 201 (Mandarin) and
/// `yue` -> 201 (Cantonese). Without this mapping a Chinese user's batch transcription
/// fails outright. Mandarin is the safe reading of a bare `zh`.
fn vendor_language_tag(s: &str) -> String {
    let t = s.trim().to_ascii_lowercase();
    if t.is_empty() || t == "auto" {
        return "auto".to_string();
    }
    match t.as_str() {
        "zh" => "cmn".to_string(),
        _ => t,
    }
}

/// Builds batch job JSON: fixed language, or `language: "auto"` plus identification settings per Speechmatics docs.
/// The `operating_point` parameter controls quality vs speed (`enhanced` or `standard`).
fn build_transcription_job_config(
    transcription_language: &str,
    identification_fallback: &str,
    operating_point: &str,
) -> Value {
    let _ = identification_fallback; // see the `default_language` note below
    let raw = vendor_language_tag(transcription_language);
    let auto = raw == "auto";
    // Validate operating_point — fall back to enhanced if invalid
    let op = match operating_point.trim().to_ascii_lowercase().as_str() {
        "standard" => "standard",
        _ => "enhanced",
    };
    if auto {
        json!({
            "type": "transcription",
            "transcription_config": {
                "language": "auto",
                "operating_point": op,
                "diarization": "speaker"
            },
            // `default_language` is deliberately omitted. The vendor supports a NARROWER
            // language set for identification than for transcription and rejects the
            // rest outright — verified against the live API 2026-07-29:
            //   default_language "bn" -> 400 "not supported for language identification"
            //   language "bn" (transcription) -> 201
            // The only value available here is the *recap output* language preference,
            // which says nothing about what was spoken, so asserting it as the ASR
            // fallback was wrong on the merits as well as rejected in practice. Omitting
            // the field is accepted (verified 201) and needs no allowlist to maintain.
            // Same fix as `apps/api/src/providers/batch.ts` (LUM-0153 / LUM-0158).
            "language_identification_config": {
                "low_confidence_action": "allow"
            }
        })
    } else {
        json!({
            "type": "transcription",
            "transcription_config": {
                "language": raw,
                "operating_point": op,
                "diarization": "speaker"
            }
        })
    }
}

fn fetch_job_json(api_key: &str, api_base: &str, job_id: &str) -> Result<Value, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("Speechmatics API key is empty.".into());
    }
    if api_key.starts_with("fake-batch-token") {
        return Err(crate::cloud::api_client::cloud_vendor_unconfigured_message());
    }
    let c = http_client()?;
    let url = format!("{}/jobs/{}", api_base.trim_end_matches('/'), job_id);
    let resp = c
        .get(&url)
        .bearer_auth(api_key)
        .send()
        .map_err(|e| format!("Speechmatics job detail: {e}"))?;
    let status = resp.status();
    let body = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!(
            "Speechmatics job detail HTTP {status}: {}",
            String::from_utf8_lossy(&body)
                .chars()
                .take(400)
                .collect::<String>()
        ));
    }
    serde_json::from_slice(&body).map_err(|e| format!("job detail parse: {e}"))
}

fn format_job_api_errors(v: &Value) -> String {
    let errs = v
        .pointer("/job/errors")
        .and_then(|x| x.as_array())
        .or_else(|| v.get("errors").and_then(|x| x.as_array()));
    let Some(arr) = errs else {
        return String::new();
    };
    let msgs: Vec<&str> = arr
        .iter()
        .filter_map(|e| e.get("message").and_then(|m| m.as_str()))
        .collect();
    if msgs.is_empty() {
        String::new()
    } else {
        format!(" — {}", msgs.join("; "))
    }
}

fn speechmatics_unauthorized_hint(api_base: &str) -> String {
    if crate::cloud::api_client::is_managed_mode() {
        return format!(
            "Your Lumen plan is active, but Speechmatics rejected the batch token for {api_base}. \
             The operator must set LUMEN_SPEECHMATICS_API_KEY on apps/api to a key from the same \
             Speechmatics portal region as the plan (Dashboard → Plans → region, usually eu1 or us1), \
             then restart the API."
        );
    }
    "Verify the API key and set Settings → Speechmatics → Portal region (or SPEECHMATICS_BATCH_BASE_URL) to match where the key was issued — keys are region-scoped (eu1, eu2, us1, …).".to_string()
}

fn submit_job(
    api_key: &str,
    api_base: &str,
    wav_path: &Path,
    config: &Value,
) -> Result<String, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("Speechmatics API key is empty.".into());
    }
    if api_key.starts_with("fake-batch-token") {
        return Err(crate::cloud::api_client::cloud_vendor_unconfigured_message());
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
        return Err(
            "Decrypted recording is empty — recording file may be missing or corrupt.".into(),
        );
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
    let url = format!("{}/jobs", api_base.trim_end_matches('/'));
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
                speechmatics_unauthorized_hint(api_base)
            ));
        }
        return Err(format!(
            "Speechmatics batch submit HTTP {status}: {snippet}"
        ));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|e| format!("submit parse: {e}"))?;
    v.get("id")
        .and_then(|x| x.as_str())
        .map(std::string::ToString::to_string)
        .ok_or_else(|| "batch submit: missing job id".to_string())
}

fn job_status(api_key: &str, api_base: &str, job_id: &str) -> Result<String, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("Speechmatics API key is empty.".into());
    }
    if api_key.starts_with("fake-batch-token") {
        return Err(crate::cloud::api_client::cloud_vendor_unconfigured_message());
    }
    let c = http_client()?;
    let url = format!("{}/jobs/{}", api_base.trim_end_matches('/'), job_id);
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
            String::from_utf8_lossy(&body)
                .chars()
                .take(400)
                .collect::<String>()
        ));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|e| format!("poll parse: {e}"))?;
    // Response shape: { "job": { "status": "..." } } or top-level status
    v.pointer("/job/status")
        .and_then(|x| x.as_str())
        .map(std::string::ToString::to_string)
        .or_else(|| {
            v.get("status")
                .and_then(|x| x.as_str())
                .map(std::string::ToString::to_string)
        })
        .ok_or_else(|| "poll: missing status".to_string())
}

fn wait_done<F: Fn() -> bool>(
    api_key: &str,
    api_base: &str,
    job_id: &str,
    should_abort: &F,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let max_wait = Duration::from_secs(3600);
    loop {
        if should_abort() {
            return Err(POST_PROCESSING_ABORTED_MSG.into());
        }
        if started.elapsed() > max_wait {
            return Err("Speechmatics batch job timed out".into());
        }
        let st = job_status(api_key, api_base, job_id)?;
        match st.to_lowercase().as_str() {
            "done" | "completed" | "finished" => return Ok(()),
            "failed" | "rejected" => {
                let hint = fetch_job_json(api_key, api_base, job_id)
                    .map(|v| format_job_api_errors(&v))
                    .unwrap_or_default();
                return Err(format!("Speechmatics job failed (status={st}){hint}"));
            }
            _ => std::thread::sleep(Duration::from_millis(900)),
        }
    }
}

fn fetch_transcript_json(api_key: &str, api_base: &str, job_id: &str) -> Result<Value, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("Speechmatics API key is empty.".into());
    }
    if api_key.starts_with("fake-batch-token") {
        return Err(crate::cloud::api_client::cloud_vendor_unconfigured_message());
    }
    let c = http_client()?;
    let url = format!(
        "{}/jobs/{}/transcript?format=json-v2",
        api_base.trim_end_matches('/'),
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
            String::from_utf8_lossy(&body)
                .chars()
                .take(500)
                .collect::<String>()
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
    /// Per-word language when using `language: "auto"` (json-v2).
    language: Option<String>,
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
                let name = w
                    .get("name")
                    .or_else(|| w.get("word"))
                    .and_then(|x| x.as_str());
                let Some(text) = name else { continue };
                let start = pick_f64(w, &["time", "start_time", "start"]).unwrap_or(row_start);
                let end = pick_f64(w, &["end_time", "end"])
                    .or_else(|| {
                        w.get("duration")
                            .and_then(|x| x.as_f64())
                            .map(|d| start + d)
                    })
                    .unwrap_or(row_end.max(start));
                let sp = w
                    .get("speaker")
                    .and_then(|x| x.as_str())
                    .map(std::string::ToString::to_string);
                let lang = w
                    .get("language")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(std::string::ToString::to_string);
                out.push(Word {
                    t: start,
                    end,
                    text: text.trim().to_string(),
                    speaker: sp,
                    language: lang,
                });
            }
        } else if let Some(content) = alt0.get("content").and_then(|x| x.as_str()) {
            let start = pick_f64(alt0, &["time", "start_time", "start"]).unwrap_or(row_start);
            let end = pick_f64(alt0, &["end_time", "end"])
                .or_else(|| {
                    alt0.get("duration")
                        .and_then(|x| x.as_f64())
                        .map(|d| start + d)
                })
                .unwrap_or(row_end.max(start));
            let lang = alt0
                .get("language")
                .and_then(|x| x.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(std::string::ToString::to_string);
            out.push(Word {
                t: start,
                end,
                text: content.trim().to_string(),
                speaker: alt0
                    .get("speaker")
                    .and_then(|x| x.as_str())
                    .map(std::string::ToString::to_string),
                language: lang,
            });
        }
    }
    out.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn effective_word_language(w: &Word, default: Option<&str>) -> Option<String> {
    if let Some(ref l) = w.language {
        let t = l.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    default
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn predominant_language_from_transcript_root(root: &Value) -> Option<String> {
    let try_paths = [
        "/metadata/language_identification/detected_language",
        "/metadata/language_identification/language",
        "/job/metadata/language_identification/detected_language",
    ];
    for p in try_paths {
        if let Some(s) = root.pointer(p).and_then(|x| x.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

/// Groups words into segments; splits when speaker, ASR language, or a long pause changes (mixed-language meetings).
#[expect(
    clippy::type_complexity,
    reason = "the tuple is the provider-neutral transcript segment interchange shape"
)]
fn words_to_segments(
    words: &[Word],
    default_language: Option<&str>,
) -> Vec<(i64, i64, String, Option<String>, Option<String>)> {
    if words.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(i64, i64, String, Option<String>, Option<String>)> = Vec::new();
    let mut cur_eff = effective_word_language(&words[0], default_language);
    let mut cur_s = (words[0].t * 1000.0) as i64;
    let mut cur_e = (words[0].end * 1000.0) as i64;
    let mut buf = words[0].text.clone();
    let mut sp = words[0].speaker.clone();

    for w in words.iter().skip(1) {
        let wm = (w.t * 1000.0) as i64;
        let we = (w.end * 1000.0) as i64;
        let w_eff = effective_word_language(w, default_language);
        let merge = w.speaker == sp && w_eff == cur_eff && wm.saturating_sub(cur_e) < 1200;
        if merge {
            if !buf.is_empty() && !w.text.is_empty() {
                buf.push(' ');
            }
            buf.push_str(&w.text);
            cur_e = we;
        } else {
            let t = buf.trim().to_string();
            if !t.is_empty() {
                out.push((cur_s, cur_e, t, sp.clone(), cur_eff.clone()));
            }
            cur_s = wm;
            cur_e = we;
            buf = w.text.clone();
            sp = w.speaker.clone();
            cur_eff = w_eff;
        }
    }
    let t = buf.trim().to_string();
    if !t.is_empty() {
        out.push((cur_s, cur_e, t, sp, cur_eff));
    }
    out
}

pub struct SpeechmaticsTranscribeOutcome {
    pub transcript_lines: Vec<crate::ipc::recap_summary::TranscriptLineJson>,
}

#[allow(clippy::too_many_arguments)]
pub fn transcribe_from_json_root<F: Fn() -> bool>(
    meeting_id: &str,
    transcript_root: Value,
    transcription_language: &str,
    language_identification_fallback: &str,
    replace_live_transcript: bool,
    db: &crate::db::DbHandle,
    app: &AppHandle,
    should_abort: F,
) -> Result<SpeechmaticsTranscribeOutcome, String> {
    let fixed_lang: Option<String> = {
        let t = transcription_language.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("auto") {
            None
        } else {
            Some(t.to_string())
        }
    };
    let fallback_iso = normalize_language_tag(language_identification_fallback);
    let results = transcript_root
        .get("results")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();

    let words = collect_words_from_results(&results);
    let meta_lang = predominant_language_from_transcript_root(&transcript_root);
    let default_for_segments = fixed_lang
        .as_deref()
        .or(meta_lang.as_deref())
        .or(Some(fallback_iso.as_str()));
    let segments = words_to_segments(&words, default_for_segments);
    let transcript_lines =
        crate::ipc::recap_summary::transcript_lines_from_segments(segments.clone());

    if replace_live_transcript {
        if should_abort() {
            return Err(POST_PROCESSING_ABORTED_MSG.into());
        }
        crate::batch_transcript_persist::persist_batch_segments_replace_live(
            db,
            meeting_id,
            segments,
            "speechmatics_batch",
            Some(fallback_iso.as_str()),
            app,
        )?;
        // Persist the language auto-detection resolved to (LUM-0054). Speechmatics only populates
        // `language_identification` metadata when the job ran with `language: "auto"`, so a
        // present `meta_lang` means detection actually ran — preserve the user's declared choice.
        if let Some(detected) = meta_lang.as_deref() {
            let declared = db.meeting_languages(meeting_id).ok().and_then(|(d, _)| d);
            if let Err(e) =
                db.set_meeting_languages(meeting_id, declared.as_deref(), Some(detected))
            {
                log::warn!("[lumen] persist detected language for {meeting_id} failed: {e}");
            }
        }
    }

    Ok(SpeechmaticsTranscribeOutcome { transcript_lines })
}

/// Batch Speechmatics ASR + diarization for a decrypted WAV. When `replace_live_transcript` is
/// true, replaces meeting transcript rows in the DB.
///
/// `language_identification_fallback` sets `language_identification_config.default_language` when
/// `transcription_language` is empty or `auto`, and is used as the ASR language stored in the DB
/// when per-token language is missing.
///
/// `operating_point` controls batch transcription quality: `enhanced` (default, higher quality)
/// or `standard` (faster processing).
#[expect(
    clippy::too_many_arguments,
    reason = "the vendor batch boundary keeps job configuration, persistence, and cancellation explicit"
)]
pub fn transcribe_wav<F: Fn() -> bool>(
    meeting_id: &str,
    api_key: &str,
    wav_path: &Path,
    transcription_language: &str,
    language_identification_fallback: &str,
    operating_point: &str,
    region_override: Option<&str>,
    replace_live_transcript: bool,
    db: &crate::db::DbHandle,
    app: &AppHandle,
    should_abort: F,
) -> Result<SpeechmaticsTranscribeOutcome, String> {
    let api_base = batch_base_url(region_override);
    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }

    let cfg = build_transcription_job_config(
        transcription_language,
        language_identification_fallback,
        operating_point,
    );
    let job_id = submit_job(api_key, &api_base, wav_path, &cfg)?;
    let _ = app.emit(
        "post-processing-started",
        json!({ "meetingId": meeting_id, "phase": "speechmatics_batch", "jobId": job_id }),
    );
    wait_done(api_key, &api_base, &job_id, &should_abort)?;
    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }
    let transcript_root = fetch_transcript_json(api_key, &api_base, &job_id)?;
    transcribe_from_json_root(
        meeting_id,
        transcript_root,
        transcription_language,
        language_identification_fallback,
        replace_live_transcript,
        db,
        app,
        should_abort,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_config_uses_auto_language_id_when_language_is_empty_or_auto() {
        for lang in ["", "  ", "auto", "AUTO"] {
            let cfg = build_transcription_job_config(lang, "es", "enhanced");
            assert_eq!(
                cfg["transcription_config"]["language"], "auto",
                "lang={lang:?}"
            );
            assert_eq!(
                cfg["language_identification_config"]["low_confidence_action"],
                "allow"
            );
            assert_eq!(cfg["transcription_config"]["diarization"], "speaker");
        }
    }

    /// The vendor supports a NARROWER language set for identification than for
    /// transcription and rejects the rest — live-verified 2026-07-29:
    /// `default_language: "bn"` -> 400, while `language: "bn"` -> 201. The value we used
    /// to send came from the *recap output* language preference, so a Bengali recap user
    /// got a hard failure on every batch job. Omitting the field is accepted (201).
    #[test]
    fn job_config_never_sends_a_default_language() {
        for fallback in ["es", "bn", "zh", "en", "", "  ", "auto"] {
            let cfg = build_transcription_job_config("auto", fallback, "enhanced");
            let lid = &cfg["language_identification_config"];
            assert!(
                lid.get("default_language").is_none(),
                "default_language leaked for fallback={fallback:?}: {lid}"
            );
            assert_eq!(lid["low_confidence_action"], "allow");
        }
    }

    /// Both language pickers offer `zh`, which the vendor has no language pack for —
    /// live-verified: `zh` -> 400 `Languagepack 'zh' is not supported`, `cmn` -> 201.
    #[test]
    fn job_config_maps_zh_to_the_tag_the_vendor_accepts() {
        for input in ["zh", "ZH", "  zh  "] {
            assert_eq!(
                build_transcription_job_config(input, "en", "enhanced")["transcription_config"]
                    ["language"],
                "cmn",
                "input={input:?}"
            );
        }
        assert_eq!(vendor_language_tag("zh"), "cmn");
        // Languages the vendor does accept must pass through untouched.
        for input in ["bn", "fr", "cmn", "yue"] {
            assert_eq!(vendor_language_tag(input), input, "input={input:?}");
        }
        // Blank and `auto` both mean "identify it for me".
        for input in ["", "  ", "auto", "AUTO"] {
            assert_eq!(vendor_language_tag(input), "auto", "input={input:?}");
        }
    }

    #[test]
    fn job_config_pins_a_fixed_language_without_identification() {
        let cfg = build_transcription_job_config("fr", "en", "enhanced");
        assert_eq!(cfg["transcription_config"]["language"], "fr");
        assert_eq!(cfg["transcription_config"]["diarization"], "speaker");
        // fixed language → NO language identification block
        assert!(cfg.get("language_identification_config").is_none());
    }

    #[test]
    fn job_config_validates_operating_point_and_defaults_to_enhanced() {
        assert_eq!(
            build_transcription_job_config("en", "en", "standard")["transcription_config"]
                ["operating_point"],
            "standard"
        );
        for bad in ["ENHANCED", "turbo", "", "  Enhanced  "] {
            assert_eq!(
                build_transcription_job_config("en", "en", bad)["transcription_config"]
                    ["operating_point"],
                "enhanced",
                "op={bad:?}"
            );
        }
    }

    #[test]
    fn empty_identification_fallback_normalizes_to_en() {
        assert_eq!(normalize_language_tag("  "), "en");
        assert_eq!(normalize_language_tag(""), "en");
        assert_eq!(normalize_language_tag("  bn "), "bn");
        // `normalize_language_tag` still backs the recap/summary language at :606; it is
        // no longer used for `default_language`, which is not sent at all.
        let cfg = build_transcription_job_config("", "", "enhanced");
        assert!(cfg["language_identification_config"]
            .get("default_language")
            .is_none());
    }

    #[test]
    fn multipart_body_is_well_formed_rfc7578() {
        let body = build_multipart_jobs_body("BOUND", "{\"k\":1}", b"WAV");
        let s = String::from_utf8_lossy(&body);
        assert!(s.starts_with("--BOUND\r\n"));
        assert!(s.contains("Content-Disposition: form-data; name=\"config\"\r\n\r\n{\"k\":1}\r\n"));
        assert!(s.contains(
            "Content-Disposition: form-data; name=\"data_file\"; filename=\"session.wav\"\r\n"
        ));
        assert!(s.contains("Content-Type: audio/wav\r\n\r\nWAV\r\n"));
        assert!(s.ends_with("--BOUND--\r\n")); // closing delimiter
    }
}
