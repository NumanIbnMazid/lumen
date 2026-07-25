use std::sync::Arc;

use tauri::{Emitter, Manager, State};

use crate::{
    audio::RecordingHandle,
    db::{DbHandle, TranscriptSegmentRow},
    ipc::settings::load_settings_from_disk,
    transcription::TranscriptionHandle,
};

/// Case/whitespace-insensitive vendor-string match for routing a managed
/// `LiveGrant` to a streamer. The server sets the grant's vendor when the user
/// switches vendors in the dashboard; comparing it raw (`vendor == "elevenlabs"`)
/// meant any casing/whitespace drift (`"ElevenLabs"`, `"elevenlabs "`) silently
/// fell through to the Speechmatics arm — a wrong-vendor session. This mirrors
/// the BYO path's `eq_ignore_ascii_case` and the settings/batch normalization,
/// so vendor routing is consistently tolerant of the string's exact form.
fn vendor_matches(vendor: &str, expected: &str) -> bool {
    vendor.trim().eq_ignore_ascii_case(expected)
}

/// Accept a managed direct URL only when it is pinned to the selected vendor.
/// The token is short-lived, but sending it to a redirected host would still
/// disclose a live-session credential.
fn validate_direct_wss_url(vendor: &str, wss_url: &str) -> Result<String, String> {
    let url = wss_url.trim();
    let valid = if vendor_matches(vendor, "soniox") {
        url == "wss://stt-rt.soniox.com/transcribe-websocket"
    } else if vendor_matches(vendor, "elevenlabs") {
        const BASE: &str = "wss://api.elevenlabs.io/v1/speech-to-text/realtime";
        url == BASE
            || url
                .strip_prefix(BASE)
                .is_some_and(|tail| tail.starts_with('?'))
    } else if vendor_matches(vendor, "speechmatics") {
        let Some(rest) = url.strip_prefix("wss://") else {
            return Err("Managed live grant URL must use wss://".to_string());
        };
        let Some((host, path)) = rest.split_once('/') else {
            return Err("Managed Speechmatics grant URL is missing /v2".to_string());
        };
        matches!(
            host,
            "global.rt.speechmatics.com"
                | "eu.rt.speechmatics.com"
                | "us.rt.speechmatics.com"
                | "eu2.rt.speechmatics.com"
                | "au.rt.speechmatics.com"
        ) && (path == "v2" || path.starts_with("v2?"))
    } else {
        false
    };
    valid
        .then(|| url.to_string())
        .ok_or_else(|| format!("Managed live grant returned an invalid {vendor} WebSocket URL"))
}

fn emit_live_captions_kickoff_failure(app: &tauri::AppHandle, meeting_id: &str, err: String) {
    if crate::cloud::quota::is_quota_blocked_err(&err) {
        let reason = crate::cloud::quota::parse_quota_blocked(&err);
        log::warn!(
            "[recording] live captions blocked: {}",
            reason.as_deref().unwrap_or("plan_limit")
        );
        let _ = app.emit(
            "live-captions-blocked",
            serde_json::json!({
                "meetingId": meeting_id,
                "reason": reason,
                "message": err,
            }),
        );
    } else {
        log::warn!("[recording] Speechmatics kick-off failed: {err}");
        let _ = app.emit("transcription-error", err);
    }
}

/// Seed the live speaker engine with the acoustic voice library (LUM-0055):
/// each profile's canonical embedding (powers the D-SPK-2 recognition veto +
/// acoustic library matching) and the correction negatives (LUM-0025 —
/// "this voice is NOT profile X" examples from past user corrections).
/// Failures degrade to "no acoustic evidence"; they never block captions.
fn seed_acoustic_voice_library(
    db: &Arc<DbHandle>,
    live_buffer: &Arc<crate::live_transcript_buffer::LiveTranscriptBuffer>,
) {
    let tag = crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
    match db.get_voice_profile_acoustic_embeddings(tag) {
        Ok(rows) => {
            if !rows.is_empty() {
                log::info!(
                    "[speaker-engine] seeded {} acoustic voice-library embedding(s)",
                    rows.len()
                );
            }
            // Names seed the acoustic-recognition path (LUM-0064); embeddings
            // power the veto + match. Keep both from the same rows.
            live_buffer.load_profile_names(
                rows.iter()
                    .map(|(pid, name, _)| (pid.clone(), name.clone()))
                    .collect(),
            );
            live_buffer.load_profile_embeddings(
                rows.into_iter().map(|(pid, _, emb)| (pid, emb)).collect(),
            );
        }
        Err(e) => log::warn!("[speaker-engine] loading acoustic voice library failed: {e}"),
    }
    match db.list_voice_profile_negative_embeddings(tag) {
        Ok(negatives) => live_buffer.load_profile_negative_examples(negatives),
        Err(e) => log::warn!("[speaker-engine] loading negative examples failed: {e}"),
    }
}

/// Interval between live-session heartbeats. Must stay well under the server's
/// `STALE_LIVE_SESSION_TTL_MS` (120 s) so a few missed beats (reconnect backoff,
/// brief network loss) don't free the slot mid-meeting.
const SESSION_HEARTBEAT_INTERVAL_SECS: u64 = 30;

/// Keep the managed live-session slot alive for the duration of the recording.
/// Polls the recording's own lifecycle: the moment capture is no longer active
/// (stop / finalize / crash-unwind) the loop exits, and `close_session` (on
/// graceful stop) or the server TTL (on an ungraceful exit) frees the slot.
fn spawn_session_heartbeat(audio: Arc<RecordingHandle>, meeting_id: String) {
    std::thread::Builder::new()
        .name("lumen-session-heartbeat".into())
        .spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(
                    SESSION_HEARTBEAT_INTERVAL_SECS,
                ));
                // Stop as soon as this meeting is no longer the active capture.
                if !audio.is_active() || audio.active_meeting_id().as_deref() != Some(&meeting_id) {
                    break;
                }
                crate::cloud::api_client::heartbeat_session(&meeting_id);
            }
        })
        .map(|_| ())
        .unwrap_or_else(|e| {
            log::warn!("[lumen] failed to spawn session heartbeat thread: {e}");
        });
}

/// Spawns the Speechmatics streamer for the active recording.
///
/// Network-heavy work (Supabase refresh, Lumen API session token mint) runs on a
/// dedicated thread so sync IPC handlers return immediately and the webview stays
/// responsive.
pub(crate) fn spawn_kick_off_speechmatics(
    app: tauri::AppHandle,
    meeting_id: String,
    transcription: Arc<TranscriptionHandle>,
    audio: Arc<RecordingHandle>,
    db: Arc<DbHandle>,
) {
    if !transcription.try_begin_kickoff() {
        return;
    }
    let trx_for_err = Arc::clone(&transcription);
    std::thread::Builder::new()
        .name("lumen-live-stt-kickoff".into())
        .spawn(move || {
            let result =
                kick_off_speechmatics(app.clone(), meeting_id.clone(), &transcription, &audio, &db);
            transcription.end_kickoff();
            if let Err(e) = result {
                emit_live_captions_kickoff_failure(&app, &meeting_id, e);
            }
        })
        .map_err(|e| {
            trx_for_err.end_kickoff();
            log::warn!("spawn live-stt kickoff thread: {e}");
        })
        .ok();
}

/// Blocking kick-off — used for BYOK (local API key, no cloud round-trip) and from the
/// background thread above for managed cloud.
pub(crate) fn kick_off_speechmatics(
    app: tauri::AppHandle,
    meeting_id: String,
    transcription: &Arc<TranscriptionHandle>,
    audio: &Arc<RecordingHandle>,
    db: &Arc<DbHandle>,
) -> Result<Option<()>, String> {
    let settings = load_settings_from_disk();

    // Managed cloud: mint a short-lived Speechmatics token (no master key on client).
    if crate::cloud::api_client::cloud_platform_configured() {
        crate::cloud::api_client::require_managed_cloud_session()?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if let Some(reason) = crate::cloud::quota::live_block_reason(now_ms) {
            return Err(crate::cloud::quota::quota_blocked_err(&reason));
        }
        let token_resp = crate::cloud::api_client::mint_session_token(&meeting_id)?;
        // Slot reserved server-side: keep it alive with heartbeats so a long
        // meeting is never reaped, and so an ungraceful exit self-heals.
        spawn_session_heartbeat(Arc::clone(audio), meeting_id.clone());
        let uplink = crate::ipc::settings::LiveTranscriptUplinkSettings::from_settings(&settings);
        let managed = crate::cloud::entitlements::trusted_config();
        let live_caption_mode = managed
            .as_ref()
            .map(|c| c.live_accuracy.value.clone())
            .unwrap_or_else(|| {
                crate::ipc::settings::normalize_live_caption_mode(&settings.live_caption_mode)
            });
        let transcript_mode = managed
            .as_ref()
            .map(|c| c.transcript_latency.value.clone())
            .unwrap_or_else(|| {
                crate::ipc::settings::normalize_live_transcript_mode(&settings.live_transcript_mode)
            });
        let speaker_match_threshold = managed
            .as_ref()
            .map(|c| c.speaker_threshold as f32)
            .unwrap_or(settings.speaker_match_threshold);
        let max_speakers = managed
            .as_ref()
            .map(|c| c.max_speakers as u32)
            .unwrap_or(settings.max_speakers);
        let soniox_endpointing = managed
            .as_ref()
            .and_then(|config| config.soniox_endpointing.clone());
        let (live_transcript_max_delay, _) =
            crate::ipc::settings::live_transcript_mode_to_streamer_params(&transcript_mode);
        let configured_language = settings.transcription_language.trim().to_string();
        let configured_language = if configured_language.is_empty() || configured_language == "auto"
        {
            None
        } else {
            Some(configured_language)
        };
        let region = token_resp.region.trim().to_ascii_lowercase();
        let ring = audio.ring_buffer_arc();
        let native_rate = audio.sample_rate();
        let live_buffer = audio
            .live_transcript_buffer()
            .ok_or_else(|| "Start recording before live captions.".to_string())?;
        seed_acoustic_voice_library(db, &live_buffer);
        // Dispatch on the server's LiveGrant (LUM-0062). Relay vendors stream
        // through Lumen with a ticket (no vendor key on the client); direct
        // vendors connect with a short-lived token. Absent grant / Speechmatics
        // → the existing direct Speechmatics path (unchanged).
        use crate::cloud::types::LiveGrant;
        match token_resp.grant.clone() {
            Some(LiveGrant::Relay {
                vendor,
                relay_wss_url,
                relay_ticket,
                ..
            }) => {
                transcription
                    .start_relay(
                        app,
                        meeting_id,
                        ring,
                        native_rate,
                        relay_wss_url,
                        relay_ticket,
                        vendor,
                        uplink,
                        Arc::clone(db),
                        Some(live_buffer),
                    )
                    .map_err(|e| e.to_string())?;
            }
            Some(LiveGrant::Direct {
                vendor,
                token,
                wss_url,
                ..
            }) if vendor_matches(&vendor, "soniox") => {
                let wss_url = validate_direct_wss_url(&vendor, &wss_url)?;
                transcription
                    .start_soniox(
                        app,
                        meeting_id,
                        ring,
                        native_rate,
                        configured_language,
                        token,
                        Some(wss_url),
                        uplink,
                        soniox_endpointing,
                        Arc::clone(db),
                        Some(live_buffer),
                    )
                    .map_err(|e| e.to_string())?;
            }
            Some(LiveGrant::Direct {
                vendor,
                token,
                wss_url,
                ..
            }) if vendor_matches(&vendor, "elevenlabs") => {
                let wss_url = validate_direct_wss_url(&vendor, &wss_url)?;
                transcription
                    .start_elevenlabs(
                        app,
                        meeting_id,
                        ring,
                        native_rate,
                        configured_language,
                        crate::transcription::elevenlabs::ElevenLabsAuth::Token(token),
                        Some(wss_url),
                        uplink,
                        Arc::clone(db),
                        Some(live_buffer),
                    )
                    .map_err(|e| e.to_string())?;
            }
            _ => {
                // Direct Speechmatics (or older API without a grant).
                let (token, wss_url) = match token_resp.grant.clone() {
                    Some(LiveGrant::Direct {
                        vendor,
                        token,
                        wss_url,
                        ..
                    }) => (token, Some(validate_direct_wss_url(&vendor, &wss_url)?)),
                    _ => (token_resp.token, None),
                };
                transcription
                    .start_speechmatics(
                        app,
                        meeting_id,
                        ring,
                        native_rate,
                        configured_language,
                        token,
                        wss_url,
                        region,
                        live_caption_mode,
                        live_transcript_max_delay,
                        transcript_mode,
                        speaker_match_threshold,
                        max_speakers,
                        uplink,
                        Arc::clone(db),
                        Some(live_buffer),
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        crate::cloud::quota::begin_live_session(now_ms);
        crate::cloud::usage::mark_live_stt_started();
        return Ok(Some(()));
    }

    if crate::cloud::api_client::managed_release_build() {
        return Err(crate::cloud::api_client::managed_sign_in_required_message());
    }

    let uplink = crate::ipc::settings::LiveTranscriptUplinkSettings::from_settings(&settings);
    let live_caption_mode =
        crate::ipc::settings::normalize_live_caption_mode(&settings.live_caption_mode);
    // The transcript-mode preset is the single source of truth for max_delay +
    // max_delay_mode. The legacy `live_transcript_max_delay` field is kept on
    // disk for backwards-compat but no longer drives the streamer.
    let transcript_mode =
        crate::ipc::settings::normalize_live_transcript_mode(&settings.live_transcript_mode);
    let (live_transcript_max_delay, _max_delay_mode) =
        crate::ipc::settings::live_transcript_mode_to_streamer_params(&transcript_mode);
    let configured_language = settings.transcription_language.trim().to_string();
    let configured_language = if configured_language.is_empty() || configured_language == "auto" {
        None
    } else {
        Some(configured_language)
    };

    let ring = audio.ring_buffer_arc();
    let native_rate = audio.sample_rate();
    let live_buffer = audio
        .live_transcript_buffer()
        .ok_or_else(|| "Start recording before live captions.".to_string())?;
    seed_acoustic_voice_library(db, &live_buffer);

    // Live backend dispatch (BYO-key / non-managed path). `sanitize_settings`
    // guarantees the value is one of SUPPORTED_LIVE_BACKENDS.
    if settings
        .live_transcription_backend
        .trim()
        .eq_ignore_ascii_case("soniox")
    {
        let Some(key) = settings
            .soniox_api_key
            .clone()
            .filter(|k| !k.trim().is_empty())
        else {
            return Ok(None);
        };
        transcription
            .start_soniox(
                app,
                meeting_id,
                ring,
                native_rate,
                configured_language,
                key,
                None,
                uplink,
                None,
                Arc::clone(db),
                Some(live_buffer),
            )
            .map_err(|e| e.to_string())?;
        return Ok(Some(()));
    }

    if settings
        .live_transcription_backend
        .trim()
        .eq_ignore_ascii_case("elevenlabs")
    {
        let Some(key) = settings
            .elevenlabs_api_key
            .clone()
            .filter(|k| !k.trim().is_empty())
        else {
            return Ok(None);
        };
        transcription
            .start_elevenlabs(
                app,
                meeting_id,
                ring,
                native_rate,
                configured_language,
                crate::transcription::elevenlabs::ElevenLabsAuth::ApiKey(key),
                None,
                uplink,
                Arc::clone(db),
                Some(live_buffer),
            )
            .map_err(|e| e.to_string())?;
        return Ok(Some(()));
    }

    let Some(key) = settings
        .speechmatics_api_key
        .filter(|k| !k.trim().is_empty())
    else {
        return Ok(None);
    };

    let mut region = settings.speechmatics_region.trim().to_ascii_lowercase();
    if region.is_empty() {
        region = "eu1".to_string();
    }

    transcription
        .start_speechmatics(
            app,
            meeting_id,
            ring,
            native_rate,
            configured_language,
            key,
            None,
            region,
            live_caption_mode,
            live_transcript_max_delay,
            transcript_mode,
            settings.speaker_match_threshold,
            settings.max_speakers,
            uplink,
            Arc::clone(db),
            Some(live_buffer),
        )
        .map_err(|e| e.to_string())?;
    Ok(Some(()))
}

#[tauri::command]
pub fn start_transcription(
    app: tauri::AppHandle,
    meeting_id: String,
    _language: Option<String>,
    _model: Option<String>,
    transcription: State<'_, Arc<TranscriptionHandle>>,
    audio: State<'_, Arc<RecordingHandle>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<(), String> {
    // `start_recording` already kicked off Speechmatics on the Rust side as
    // soon as audio capture succeeded. If the streamer is already running for
    // this meeting we return `Ok(())` (idempotent — frontend can call this for
    // backwards compatibility without erroring). Only attempt a fresh start if
    // nothing is running yet (e.g. user toggled live captions off and back on
    // mid-session, or pre-warmed start failed silently because settings
    // weren't loaded yet).
    if transcription.active_backend().is_some() || transcription.kickoff_in_flight() {
        return Ok(());
    }
    if crate::cloud::api_client::cloud_platform_configured() {
        spawn_kick_off_speechmatics(
            app,
            meeting_id,
            Arc::clone(transcription.inner()),
            Arc::clone(audio.inner()),
            Arc::clone(db.inner()),
        );
        return Ok(());
    }
    match kick_off_speechmatics(app, meeting_id, &transcription, &audio, &db)? {
        Some(()) => Ok(()),
        None => Err({
            let batch_hi = load_settings_from_disk()
                .transcription_backend
                .trim()
                .to_ascii_lowercase();
            if batch_hi == "assemblyai" {
                "Speechmatics API key not configured — live captions always use Speechmatics. Offline transcript after recording uses AssemblyAI as configured.".to_string()
            } else {
                "Speechmatics API key not configured. Add it in Settings → Speechmatics."
                    .to_string()
            }
        }),
    }
}

#[tauri::command]
pub fn stop_transcription(transcription: State<'_, Arc<TranscriptionHandle>>) {
    transcription.stop();
}

/// Reads the full transcript for a meeting. The disk read can take hundreds of ms on long
/// sessions; running it on `spawn_blocking` keeps the Tauri IPC worker free so tab swaps and
/// the rest of the UI stay responsive while the (potentially mutex-contended) SQLite read
/// finishes in the background.
#[tauri::command]
pub async fn get_transcript_segments(
    meeting_id: String,
    db: State<'_, Arc<DbHandle>>,
    audio: State<'_, Arc<RecordingHandle>>,
) -> Result<Vec<TranscriptSegmentRow>, String> {
    if let Some(buf) = audio.live_transcript_if_matches(&meeting_id) {
        return Ok(buf.snapshot_segments());
    }
    let db = db.inner().clone();
    tokio::task::spawn_blocking(move || db.get_transcript_segments(&meeting_id))
        .await
        .map_err(|e| format!("get_transcript_segments join: {e}"))?
        .map_err(|e| e.to_string())
}

/// Incremental transcript fetch used by `useTranscript`'s safety-net poll
/// during live recording.
///
/// Returns segments whose `created_at` or `speaker_updated_at` is strictly
/// greater than `cursor_ms`. The frontend keeps a high-water-mark cursor
/// so each poll only ships the delta (0–2 rows in steady state) instead of
/// the entire transcript — the full poll variant would hold the global
/// `Mutex<Connection>` for ~O(transcript length) per tick, which is what
/// caused the Windows live-recording hangs (briefs/0012).
#[tauri::command]
pub async fn get_transcript_segments_since(
    meeting_id: String,
    cursor_ms: i64,
    db: State<'_, Arc<DbHandle>>,
    audio: State<'_, Arc<RecordingHandle>>,
) -> Result<Vec<TranscriptSegmentRow>, String> {
    if let Some(buf) = audio.live_transcript_if_matches(&meeting_id) {
        return Ok(buf.snapshot_segments_since(cursor_ms));
    }
    let db = db.inner().clone();
    tokio::task::spawn_blocking(move || db.get_transcript_segments_since(&meeting_id, cursor_ms))
        .await
        .map_err(|e| format!("get_transcript_segments_since join: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_active_transcription_backend(
    transcription: State<'_, Arc<TranscriptionHandle>>,
) -> Option<String> {
    transcription.active_backend()
}

#[tauri::command]
pub fn open_overlay_window(app: tauri::AppHandle, meeting_id: String) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("overlay") {
        let _ = w.close();
    }

    let url = format!("/?overlay=true&meeting_id={meeting_id}");
    tauri::WebviewWindowBuilder::new(&app, "overlay", tauri::WebviewUrl::App(url.into()))
        .title("Lumen Captions")
        .inner_size(480.0, 420.0)
        .min_inner_size(320.0, 220.0)
        .devtools(false)
        .resizable(true)
        .decorations(true)
        .always_on_top(true)
        .skip_taskbar(false)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn show_overlay_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("overlay") {
        w.show().map_err(|e| e.to_string())?;
        w.set_focus().map_err(|e| e.to_string())
    } else {
        Err("No caption window open".to_string())
    }
}

#[tauri::command]
pub fn close_overlay_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("overlay") {
        if let Err(e) = w.close() {
            log::warn!("close_overlay_window: {e}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{validate_direct_wss_url, vendor_matches};

    #[test]
    fn vendor_matches_is_case_and_whitespace_insensitive() {
        // Exactly what a dashboard vendor switch might send in the grant.
        assert!(vendor_matches("elevenlabs", "elevenlabs"));
        assert!(vendor_matches("ElevenLabs", "elevenlabs"));
        assert!(vendor_matches("ELEVENLABS", "elevenlabs"));
        assert!(vendor_matches("  elevenlabs \t", "elevenlabs"));
    }

    #[test]
    fn vendor_matches_rejects_a_different_vendor() {
        // A non-ElevenLabs Direct grant must NOT match — it routes to the
        // Speechmatics arm, and mis-matching here would send the wrong token.
        assert!(!vendor_matches("speechmatics", "elevenlabs"));
        assert!(!vendor_matches("soniox", "elevenlabs"));
        assert!(!vendor_matches("eleven", "elevenlabs"));
        assert!(!vendor_matches("", "elevenlabs"));
    }

    #[test]
    fn direct_grant_urls_are_scoped_to_the_selected_vendor() {
        assert!(validate_direct_wss_url("speechmatics", "wss://eu.rt.speechmatics.com/v2").is_ok());
        assert!(
            validate_direct_wss_url("soniox", "wss://stt-rt.soniox.com/transcribe-websocket")
                .is_ok()
        );
        assert!(validate_direct_wss_url(
            "elevenlabs",
            "wss://api.elevenlabs.io/v1/speech-to-text/realtime?model_id=scribe_v2_realtime"
        )
        .is_ok());
    }

    #[test]
    fn direct_grant_url_cannot_redirect_a_temporary_token() {
        assert!(validate_direct_wss_url(
            "speechmatics",
            "wss://eu.rt.speechmatics.com.attacker.example/v2"
        )
        .is_err());
        assert!(validate_direct_wss_url(
            "soniox",
            "wss://stt-rt.soniox.com@attacker.example/transcribe-websocket"
        )
        .is_err());
        assert!(validate_direct_wss_url(
            "elevenlabs",
            "https://api.elevenlabs.io/v1/speech-to-text/realtime"
        )
        .is_err());
    }
}
