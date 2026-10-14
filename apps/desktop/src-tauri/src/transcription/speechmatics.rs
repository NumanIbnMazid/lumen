use std::{
    future::Future,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

use futures_util::{
    stream::{SplitSink, SplitStream},
    SinkExt, StreamExt,
};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    tungstenite::{
        client::IntoClientRequest,
        http::header::{HeaderValue, AUTHORIZATION},
        protocol::WebSocketConfig,
        Message,
    },
    MaybeTlsStream, WebSocketStream,
};

type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type WsSource = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

use super::live_common::{
    acknowledge_pending_audio, backoff_for_class, classify_live_error, emit_nonblocking,
    emit_ordered_lossless, emit_ordered_partial, new_pending_audio, note_pending_audio,
    parse_bounded_provider_json, record_cancelled_pending_audio, report_hard_limit_drops,
    report_terminal_audio_loss, should_shed_uplink, stream_was_productive, uplink_ring_cap_seconds,
    uplink_ring_ceiling_seconds, LiveErrorClass, ReconnectBudget, RECONNECT_MAX_CONSECUTIVE,
    UPLINK_SHED_KEEP_FRACTION,
};
use super::TranscriptSegmentEvent;
use crate::{
    audio::AudioRingBuffer,
    db::{DbHandle, SpeakerRow, VoiceProfileLinkDecision},
    ipc::settings::LiveTranscriptUplinkSettings,
    live_transcript_buffer::{LiveTranscriptBuffer, TurnEvidence, VendorEpoch},
    speaker_engine::{gates, RecognitionSource},
};

const UPLINK_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const FINAL_TRANSCRIPT_TIMEOUT: Duration = Duration::from_secs(6);

/// Maps **batch** portal region (e.g. `eu1`, `us1`) to the **realtime** hostname.
/// Batch uses `{region}.asr.api.speechmatics.com` but RT uses fixed hosts per Speechmatics docs
/// (`global.rt`, `eu.rt`, `us.rt`) — *not* `{region}.rt`, so `eu1.rt` fails DNS.
fn realtime_ws_host_for_batch_region(batch_region_slug: &str) -> &'static str {
    match batch_region_slug.trim().to_ascii_lowercase().as_str() {
        // SaaS RT endpoints (see Speechmatics Authentication → Supported endpoints).
        "eu1" | "eu2" | "uk" => "eu.rt.speechmatics.com",
        "us1" | "us2" => "us.rt.speechmatics.com",
        // Realtime SaaS no longer publishes a dedicated AU host. Global is
        // the documented latency-aware route for the retained batch setting.
        "au1" => "global.rt.speechmatics.com",
        // Unknown slug: default to EU RT (same family as eu1 keys).
        _ => "eu.rt.speechmatics.com",
    }
}

fn realtime_ws_endpoint(region_slug: &str) -> String {
    let trimmed = region_slug.trim();
    let region = if trimmed.is_empty() { "eu1" } else { trimmed };
    let host = realtime_ws_host_for_batch_region(region);
    format!("wss://{}/v2", host)
}
// The mixer supplies audio at 20 ms cadence, but the Speechmatics wire
// protocol accepts binary chunks. Sending each mixer tick as an individually
// flushed WebSocket message made a real 160 s replay drain at only ~75% of
// real time, after which the two-second ring cap silently discarded speech.
// Batch five capture ticks into a 100 ms message: it stays inside the
// documented 20–100 ms streaming range while cutting websocket flushes 5×.
const CAPTURE_TICK_MS: u64 = 20;
const UPLINK_BATCH_MS: u64 = CAPTURE_TICK_MS * 5;
/// Each audio message remains a supported 100 ms frame, while flushing two at
/// once avoids waiting for a socket flush after every message. This adds at
/// most one 100 ms frame of transport batching under normal capture.
const UPLINK_FLUSH_BATCHES: usize = 2;
/// Safety-net wake when no audio has arrived for a while: lets the loop run
/// its periodic backlog-management and stop checks even if the mixer is
/// silent. The real driver is `AudioRingBuffer::wait_for_push`, which fires
/// within microseconds of every mixer push.
const SAFETY_WAKE_MS: u64 = 200;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const RECONNECT_BASE_BACKOFF_MS: u64 = 500;
const RECONNECT_MAX_BACKOFF_MS: u64 = 8_000;
/// Keep control-plane renewal comfortably inside recording stop's 30 s ASR
/// drain allowance. The async request is also dropped immediately when stop
/// wins, so runtime teardown never waits on detached blocking HTTP work.
const MANAGED_REGRANT_TIMEOUT: Duration = Duration::from_secs(5);
/// Speechmatics caps total `speaker_identifiers` across the enrollment payload at 50.
const MAX_SPEECHMATICS_ENROLLMENT_IDENTIFIERS: usize = 50;

/// Maximum identifiers contributed by a single voice profile. Kept modest so the
/// global 50-print Speechmatics cap can cover more distinct voices per session.
const MAX_PER_PROFILE_ENROLLMENT_IDENTIFIERS: usize = 4;
/// Opaque wire-label prefix for Speechmatics enrollment. We deliberately do NOT
/// ship display names or durable profile ids as enrollment labels. Legacy
/// profile-bearing labels remain parseable for stored sessions, but new vendor
/// requests use a fresh session pseudonym.
pub use crate::speaker_engine::{parse_enrollment_wire_label, ENROLLMENT_WIRE_LABEL_PREFIX};

#[cfg(test)]
pub fn enrollment_wire_label(profile_id: &str) -> String {
    format!("{ENROLLMENT_WIRE_LABEL_PREFIX}{profile_id}")
}

fn session_enrollment_wire_label() -> String {
    format!(
        "{ENROLLMENT_WIRE_LABEL_PREFIX}{}",
        uuid::Uuid::new_v4().simple()
    )
}

#[derive(Clone)]
struct Enrollment {
    label: String,
    identifiers: Vec<String>,
}

enum StreamExit {
    Stopped,
    Reconnect,
}

enum ManagedCredentialRefresh {
    Fresh(crate::cloud::types::FreshDirectCredential),
    Stopped,
}

#[derive(Clone, serde::Serialize)]
struct TranscriptPartialEvent {
    meeting_id: String,
    start_ms: i64,
    end_ms: i64,
    text: String,
    language: String,
    speaker_id: Option<String>,
    turn_key: Option<String>,
    owner_id: Option<String>,
    owner_provenance: Option<String>,
    assignment_reason: Option<String>,
    provider_turn_token: Option<String>,
    local_candidate_id: Option<String>,
    local_candidate_result: Option<String>,
    server_emitted_at_ms: i64,
}

fn wall_clock_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct SpeechmaticsStreamer {
    api_key: String,
    managed_wss_url: Option<String>,
    region: String,
    /// Speechmatics `operating_point` (`enhanced` or `standard`), validated at
    /// construction so we never send an unknown value to the realtime API
    /// (which would 400 the handshake).
    operating_point: String,
    /// Speechmatics `max_delay` seconds — derived from the transcript-mode
    /// preset (`speed` = 0.7, `balanced` = 1.5, `accuracy` = 3.0).
    max_delay: f64,
    /// `max_delay_mode` Speechmatics handshake field — `"fixed"` for
    /// speed/balanced, `"flexible"` for accuracy (allows up to ~4 s on
    /// ambiguous speech for the best wording).
    max_delay_mode: String,
    /// User/plan strictness slider (0.60..0.95) remapped to Speechmatics speaker_sensitivity.
    speaker_match_threshold: f32,
    /// Maximum generic speakers to ask Speechmatics diarization to expose.
    max_speakers: u32,
    uplink: LiveTranscriptUplinkSettings,
}

fn duration_ms_to_samples(ms: f64, sample_rate: u32) -> usize {
    ((ms.max(0.0) / 1_000.0) * sample_rate as f64).ceil() as usize
}

/// Dropping audio is a conscious product choice, never a hidden consequence of
/// a small queue. The configured cap bounds the user-selected skip point; it
/// does not apply when completeness is selected.
fn should_skip_to_live(
    uplink: LiveTranscriptUplinkSettings,
    queued_samples: usize,
    native_rate: u32,
) -> bool {
    let configured_cap = duration_ms_to_samples(uplink.max_ring_seconds * 1_000.0, native_rate);
    let requested_after = duration_ms_to_samples(uplink.skip_after_seconds * 1_000.0, native_rate);
    uplink.skip_to_live_enabled && queued_samples >= requested_after.min(configured_cap)
}

impl SpeechmaticsStreamer {
    #[expect(
        clippy::too_many_arguments,
        reason = "the constructor mirrors the persisted live-transcription settings contract"
    )]
    pub fn new(
        api_key: String,
        managed_wss_url: Option<String>,
        region: String,
        live_caption_mode: String,
        live_transcript_max_delay: f64,
        transcript_mode: String,
        speaker_match_threshold: f32,
        max_speakers: u32,
        uplink: LiveTranscriptUplinkSettings,
    ) -> Self {
        // `enhanced` is the long-standing Lumen default and what the
        // post-meeting batch job also uses. We fall back to it whenever the
        // caller passes anything other than the explicit string `"standard"`.
        let operating_point = match live_caption_mode.trim().to_ascii_lowercase().as_str() {
            "standard" => "standard".to_string(),
            _ => "enhanced".to_string(),
        };
        // Derive both `max_delay` and `max_delay_mode` from the transcript-mode
        // preset. The IPC layer also sends `live_transcript_max_delay` but it's
        // legacy — the preset is the single source of truth.
        let (mode_delay, mode_kind) =
            crate::ipc::settings::live_transcript_mode_to_streamer_params(&transcript_mode);
        let _ = live_transcript_max_delay;
        Self {
            api_key,
            managed_wss_url,
            region,
            operating_point,
            max_delay: mode_delay,
            max_delay_mode: mode_kind.to_string(),
            speaker_match_threshold,
            max_speakers,
            uplink,
        }
    }

    /// Blocks the calling thread until the stream ends (EndOfTranscript) or
    /// an unrecoverable error occurs.  Errors are emitted as Tauri events so
    /// the UI can surface them.
    #[allow(clippy::too_many_arguments)]
    pub fn run<R: tauri::Runtime>(
        self,
        app: tauri::AppHandle<R>,
        meeting_id: String,
        ring: Arc<AudioRingBuffer>,
        native_rate: u32,
        language: Option<String>,
        db: Arc<DbHandle>,
        live_buffer: Option<Arc<LiveTranscriptBuffer>>,
        stop_rx: mpsc::Receiver<()>,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("speechmatics tokio rt");

        let renewal =
            speechmatics_credential_renewal(self.managed_wss_url.as_deref(), meeting_id.as_str());

        if let Err(e) = rt.block_on(stream_with_reconnect(
            self.api_key,
            self.managed_wss_url,
            renewal,
            app.clone(),
            meeting_id,
            ring,
            native_rate,
            language,
            self.region.clone(),
            self.operating_point.clone(),
            self.max_delay,
            self.max_delay_mode.clone(),
            self.speaker_match_threshold,
            self.max_speakers,
            self.uplink,
            db,
            live_buffer,
            stop_rx,
        )) {
            log::error!("[speechmatics] stream failed: {}", e);
            emit_nonblocking(&app, "transcription-error", e);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn stream_with_reconnect<R: tauri::Runtime>(
    mut api_key: String,
    mut managed_wss_url: Option<String>,
    renewal: crate::cloud::types::LiveCredentialRenewal,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    region_slug: String,
    operating_point: String,
    max_delay: f64,
    max_delay_mode: String,
    speaker_match_threshold: f32,
    max_speakers: u32,
    uplink: LiveTranscriptUplinkSettings,
    db: Arc<DbHandle>,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_rx: mpsc::Receiver<()>,
) -> Result<(), String> {
    let stop_thread_exit = Arc::new(AtomicBool::new(false));
    let stop_thread_exit_clone = Arc::clone(&stop_thread_exit);
    let (stop_tx, mut stop_signal) = tokio::sync::watch::channel(false);
    let stop_thread = std::thread::spawn(move || {
        while !stop_thread_exit_clone.load(Ordering::Relaxed) {
            match stop_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = stop_tx.send(true);
                    break;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    });

    // Consecutive failures, not a per-meeting allowance (LUM-0248).
    let mut budget = ReconnectBudget::new(RECONNECT_MAX_CONSECUTIVE);
    // What the last connection's ending says about the account. Every ending
    // sets it, a clean one included (LUM-0338).
    let mut last_error_class: LiveErrorClass;
    'reconnect: loop {
        if *stop_signal.borrow() {
            break;
        }

        let carried_data = Arc::new(AtomicBool::new(false));
        let attempt_started = std::time::Instant::now();
        let attempt_outcome = stream_once(
            api_key.clone(),
            managed_wss_url.clone(),
            app.clone(),
            meeting_id.clone(),
            ring.clone(),
            native_rate,
            language.clone(),
            region_slug.clone(),
            operating_point.clone(),
            max_delay,
            max_delay_mode.clone(),
            speaker_match_threshold,
            max_speakers,
            uplink,
            db.clone(),
            live_buffer.clone(),
            &mut stop_signal,
            carried_data.clone(),
        )
        .await;

        let productive = stream_was_productive(
            carried_data.load(Ordering::Acquire),
            attempt_started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        );
        budget.attempt_finished(productive);

        match attempt_outcome {
            Ok(StreamExit::Stopped) => break,
            // A connection that ended without an error says nothing about the
            // account: the next one waits the ordinary time even after an
            // earlier capacity refusal (LUM-0338).
            Ok(StreamExit::Reconnect) => last_error_class = LiveErrorClass::Transient,
            Err(err) => {
                if *stop_signal.borrow() {
                    break;
                }
                if is_non_retryable_error(&err) {
                    report_terminal_audio_loss(
                        &ring,
                        live_buffer.as_ref(),
                        native_rate,
                        "speechmatics_uplink_hard_limit_terminal",
                        "speechmatics_terminal_undelivered_audio",
                    );
                    stop_thread_exit.store(true, Ordering::Relaxed);
                    let _ = stop_thread.join();
                    return Err(err);
                }
                last_error_class = classify_live_error(&err);
                if last_error_class == LiveErrorClass::Capacity {
                    log::warn!(
                        "[speechmatics] the vendor asked us to wait; backing off: {}",
                        err
                    );
                } else {
                    log::warn!("[speechmatics] live stream dropped: {}", err);
                }
            }
        }

        if *stop_signal.borrow() {
            break;
        }
        if budget.exhausted() {
            report_terminal_audio_loss(
                &ring,
                live_buffer.as_ref(),
                native_rate,
                "speechmatics_uplink_hard_limit_terminal",
                "speechmatics_terminal_undelivered_audio",
            );
            stop_thread_exit.store(true, Ordering::Relaxed);
            let _ = stop_thread.join();
            return Err(format!(
                "Speechmatics reconnect exhausted after {} consecutive attempts",
                budget.consecutive_failures()
            ));
        }

        // A capacity refusal waits far longer than a dropped socket: retrying
        // a full account every 500 ms is queue-jumping against the very limit
        // that is the problem (LUM-0257).
        let backoff = backoff_for_class(last_error_class, budget.next_backoff_ms());
        let sleep = tokio::time::sleep(Duration::from_millis(backoff));
        tokio::pin!(sleep);
        tokio::select! {
            _ = &mut sleep => {}
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    break;
                }
            }
        }

        // Managed Speechmatics grants have a 60-second session-start window.
        // Reusing the initial credential after a long-lived socket drops can
        // therefore make every reconnect fail even though the session remains
        // entitled. Refresh before opening the next socket; reusable BYO keys
        // deliberately skip this path.
        if matches!(
            renewal,
            crate::cloud::types::LiveCredentialRenewal::Managed { .. }
        ) {
            match refresh_managed_speechmatics_credential(
                &renewal,
                &mut budget,
                &mut stop_signal,
                |meeting_id| async move { remint_speechmatics_session_token(&meeting_id).await },
                |attempt| Duration::from_millis(reconnect_backoff_ms(attempt)),
            )
            .await
            {
                Ok(ManagedCredentialRefresh::Fresh(fresh)) => {
                    api_key = fresh.token;
                    managed_wss_url = Some(fresh.wss_url);
                }
                Ok(ManagedCredentialRefresh::Stopped) => break 'reconnect,
                Err(error) => {
                    report_terminal_audio_loss(
                        &ring,
                        live_buffer.as_ref(),
                        native_rate,
                        "speechmatics_uplink_hard_limit_terminal",
                        "speechmatics_terminal_undelivered_audio",
                    );
                    stop_thread_exit.store(true, Ordering::Relaxed);
                    let _ = stop_thread.join();
                    return Err(error);
                }
            }
        }
    }

    report_terminal_audio_loss(
        &ring,
        live_buffer.as_ref(),
        native_rate,
        "speechmatics_uplink_hard_limit_terminal",
        "speechmatics_terminal_undelivered_audio",
    );
    stop_thread_exit.store(true, Ordering::Relaxed);
    let _ = stop_thread.join();
    Ok(())
}

fn speechmatics_credential_renewal(
    managed_wss_url: Option<&str>,
    meeting_id: &str,
) -> crate::cloud::types::LiveCredentialRenewal {
    let is_managed_direct = managed_wss_url.is_some_and(|url| {
        let Some(rest) = url.trim().strip_prefix("wss://") else {
            return false;
        };
        let Some((host, path)) = rest.split_once('/') else {
            return false;
        };
        host.ends_with(".rt.speechmatics.com") && (path == "v2" || path.starts_with("v2?"))
    });
    if is_managed_direct {
        crate::cloud::types::LiveCredentialRenewal::Managed {
            meeting_id: meeting_id.to_string(),
        }
    } else {
        crate::cloud::types::LiveCredentialRenewal::Reusable
    }
}

fn fresh_speechmatics_reconnect_credential(
    renewal: &crate::cloud::types::LiveCredentialRenewal,
    mint: &dyn Fn(&str) -> Result<crate::cloud::types::SessionTokenResponse, String>,
) -> Result<Option<crate::cloud::types::FreshDirectCredential>, String> {
    crate::cloud::types::fresh_direct_credential(renewal, "speechmatics", mint)
}

/// Request a fresh Speechmatics direct grant without entering Tokio's
/// non-cancellable blocking pool. Dropping this future closes the in-flight
/// request when recording stop wins the reconnect select.
async fn remint_speechmatics_session_token(
    meeting_id: &str,
) -> Result<crate::cloud::types::SessionTokenResponse, String> {
    let base = crate::cloud::api_client::api_base_url()
        .ok_or_else(|| "LUMEN_API_URL not configured".to_string())?;
    let bearer = crate::cloud::api_client::bearer_token()?;
    let client = reqwest::Client::builder()
        .timeout(MANAGED_REGRANT_TIMEOUT)
        .build()
        .map_err(|error| format!("session token client: {error}"))?;
    let url = format!("{}/session/token", base.trim_end_matches('/'));
    let response = tokio::time::timeout(
        MANAGED_REGRANT_TIMEOUT,
        client
            .post(url)
            .header("Authorization", format!("Bearer {bearer}"))
            .header("Content-Type", "application/json")
            .json(&json!({
                "sessionId": meeting_id,
                "expectedVendor": "speechmatics",
            }))
            .send(),
    )
    .await
    .map_err(|_| {
        format!(
            "session token request timed out after {:?}",
            MANAGED_REGRANT_TIMEOUT
        )
    })?
    .map_err(|error| format!("session token request failed: {error}"))?;
    let status = response.status();
    if status.as_u16() == 402 || status.as_u16() == 429 {
        return Err("quota_blocked".to_string());
    }
    if !status.is_success() {
        return Err(format!("session token http {status}"));
    }
    response
        .json()
        .await
        .map_err(|error| format!("session token json: {error}"))
}

/// Refresh one managed credential, retrying only inside the reconnect loop's
/// shared bounded attempt budget. Both the request and backoff remain owned by
/// this future, so stop cancels either one without leaving Tokio work behind.
async fn refresh_managed_speechmatics_credential<M, F, B>(
    renewal: &crate::cloud::types::LiveCredentialRenewal,
    budget: &mut ReconnectBudget,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
    mut mint: M,
    backoff: B,
) -> Result<ManagedCredentialRefresh, String>
where
    M: FnMut(String) -> F,
    F: Future<Output = Result<crate::cloud::types::SessionTokenResponse, String>>,
    B: Fn(u32) -> Duration,
{
    let crate::cloud::types::LiveCredentialRenewal::Managed { meeting_id } = renewal else {
        return Err("managed Speechmatics refresh requires managed renewal policy".to_string());
    };

    loop {
        if *stop_signal.borrow() {
            return Ok(ManagedCredentialRefresh::Stopped);
        }
        let request = mint(meeting_id.clone());
        tokio::pin!(request);
        let response = tokio::select! {
            response = &mut request => Some(response),
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    return Ok(ManagedCredentialRefresh::Stopped);
                }
                None
            }
        };
        let Some(response) = response else {
            continue;
        };
        let fresh = response.and_then(|response| {
            fresh_speechmatics_reconnect_credential(renewal, &|_| Ok(response.clone()))?
                .ok_or_else(|| "managed Speechmatics refresh returned no credential".to_string())
        });
        match fresh {
            Ok(fresh) => return Ok(ManagedCredentialRefresh::Fresh(fresh)),
            Err(error) => {
                log::warn!(
                    "[speechmatics] managed re-grant failed (attempt {}): {error}",
                    budget.consecutive_failures()
                );
                // A re-grant failure is a failed reconnect: during an outage the
                // credential API is unreachable too.
                budget.attempt_finished(false);
                if budget.exhausted() {
                    return Err(format!(
                        "Speechmatics reconnect exhausted after {} consecutive attempts",
                        budget.consecutive_failures()
                    ));
                }
                let sleep = tokio::time::sleep(backoff(budget.consecutive_failures()));
                tokio::pin!(sleep);
                tokio::select! {
                    _ = &mut sleep => {}
                    changed = stop_signal.changed() => {
                        if changed.is_err() || *stop_signal.borrow() {
                            return Ok(ManagedCredentialRefresh::Stopped);
                        }
                    }
                }
            }
        }
    }
}

/// The dashboard value is a ceiling for generic vendor diarization, regardless
/// of how many historical voice-library profiles are supplied as hints.
fn generic_diarization_speaker_cap(max_speakers: u32) -> u32 {
    crate::ipc::settings::normalize_max_speakers(max_speakers)
}

fn build_speechmatics_diarization_config(
    allow_vendor_identity: bool,
    speaker_sensitivity: f32,
    max_speakers: u32,
    enrollments: &[Enrollment],
) -> Value {
    let mut config = json!({
        "speaker_sensitivity": speaker_sensitivity,
        "prefer_current_speaker": true,
        "max_speakers": max_speakers,
    });
    if !allow_vendor_identity {
        return config;
    }

    config["get_speakers"] = Value::Bool(true);
    if !enrollments.is_empty() {
        config["speakers"] = Value::Array(
            enrollments
                .iter()
                .map(|enrollment| {
                    json!({
                        "label": enrollment.label,
                        "speaker_identifiers": enrollment.identifiers,
                    })
                })
                .collect(),
        );
        log::info!(
            "[speechmatics] shipping {} consented enrollment(s) with session-only labels",
            enrollments.len()
        );
    }
    config
}

#[allow(clippy::too_many_arguments)]
async fn stream_once<R: tauri::Runtime>(
    api_key: String,
    managed_wss_url: Option<String>,
    app: tauri::AppHandle<R>,
    meeting_id: String,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    language: Option<String>,
    region_slug: String,
    operating_point: String,
    max_delay: f64,
    max_delay_mode: String,
    speaker_match_threshold: f32,
    max_speakers: u32,
    uplink: LiveTranscriptUplinkSettings,
    db: Arc<DbHandle>,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
    carried_data: Arc<AtomicBool>,
) -> Result<StreamExit, String> {
    // Use the caller-supplied language as the primary, ignoring stale "auto"
    // values. Fall back to "en" when nothing is set.
    // NOTE: language_identification_config (code-switching) is a batch-API-only
    // feature; it is not accepted by the real-time endpoint. Mixed-language
    // support is tracked in docs/12-FUTURE_IMPROVEMENTS.md.
    let primary = language
        .as_deref()
        .filter(|l| !l.is_empty() && *l != "auto")
        .unwrap_or("en");

    // `SPEECHMATICS_RT_URL` overrides wss host (same region-scoping rules as batch).
    let endpoint_url = match managed_wss_url {
        Some(url) => url,
        None => match std::env::var("SPEECHMATICS_RT_URL") {
            Ok(s) => {
                let t = s.trim();
                if t.is_empty() {
                    realtime_ws_endpoint(&region_slug)
                } else {
                    t.to_string()
                }
            }
            Err(_) => realtime_ws_endpoint(&region_slug),
        },
    };

    // Build the WebSocket upgrade request with the auth header.
    let mut request = endpoint_url
        .into_client_request()
        .map_err(|e| format!("Speechmatics URL: {e}"))?;
    request.headers_mut().insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {api_key}"))
            .map_err(|_| "Invalid Speechmatics API key format".to_string())?,
    );

    if *stop_signal.borrow() {
        return Ok(StreamExit::Stopped);
    }
    // `disable_nagle = true` → set TCP_NODELAY on the underlying socket. Without
    // this the kernel will coalesce our 20 ms PCM frames (640 bytes each) with
    // Nagle's algorithm, adding **up to ~40 ms of pure-kernel buffering** to
    // every send and corresponding lag to every partial we get back. This is
    // the single biggest wire-side latency knob on the audio uplink — bigger
    // than the mixer tick, bigger than the WASAPI hint, bigger than the chunk
    // size — and Speechmatics' own SDKs all set it. See
    // <https://docs.rs/tokio-tungstenite/0.21.0/tokio_tungstenite/fn.connect_async_with_config.html>
    // for the parameter semantics.
    let connect = tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        tokio_tungstenite::connect_async_with_config(
            request,
            Some(WebSocketConfig {
                max_message_size: Some(super::live_common::MAX_INBOUND_EVENT_BYTES),
                max_frame_size: Some(super::live_common::MAX_INBOUND_EVENT_BYTES),
                ..WebSocketConfig::default()
            }),
            true,
        ),
    );
    tokio::pin!(connect);
    let (ws, _) = tokio::select! {
        connected = &mut connect => {
            connected
                .map_err(|_| format!("Speechmatics connect timed out after {HANDSHAKE_TIMEOUT:?}"))?
                .map_err(|e| format!("Speechmatics connect: {e}"))?
        }
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::Reconnect);
        }
    };

    let (mut ws_tx, mut ws_rx) = ws.split();

    // ── 1. Handshake ────────────────────────────────────────────────────────

    // The default local-first path keeps the on-device acoustic engine as the
    // only identity authority. It must not even load the stored biometric
    // enrollment library for a vendor request. The explicit vendor-authority
    // rollback remains separately consented and additionally passes the
    // voiceprint egress-scope gate inside `build_speechmatics_enrollments`.
    let allow_vendor_identity = live_buffer
        .as_ref()
        .is_some_and(|buffer| !buffer.local_first());
    let known_speakers = load_speechmatics_enrollments_or_empty(
        allow_vendor_identity,
        || build_speechmatics_enrollments(&db),
        |message| log::error!("{message}"),
    );
    // Speechmatics' realtime API field is `speaker_sensitivity` (not
    // `speakers_sensitivity` — that typo made StartRecognition return
    // `invalid_config` and live captions never started).
    //
    // Vendor semantics: 0..1 with engine default 0.5; HIGHER values make
    // diarization more eager to declare a NEW speaker (more splits). The
    // user's "speaker match strictness" slider (0.60..0.95, default 0.82)
    // used to ship raw — pinning every session far above the vendor default
    // and biasing diarization toward over-detection (5 people → 9 clusters).
    // Remap the slider linearly onto 0.30..0.70 so the default lands at
    // ~0.55, straddling the vendor operating point while preserving the
    // slider's direction (raise = split more readily).
    let strictness = speaker_match_threshold.clamp(0.6, 0.95);
    let speaker_sensitivity = 0.30 + (strictness - 0.60) * (0.40 / 0.35);
    let configured_max_speakers = generic_diarization_speaker_cap(max_speakers);
    // Speechmatics treats `max_speakers` as a cap for generic diarization clusters;
    // enrolled speakers supplied in `speakers` can appear in addition to that.
    // Do NOT reserve generic slots for the voice library: enrolled profiles are
    // recognition hints, not known participants. Reserving them made a 20-person
    // call with 16 historical voice profiles request only two generic speakers,
    // guaranteeing missing/unstable attribution before the local engine could
    // correct it. The configured budget is therefore the generic cap itself.
    let generic_max_speakers = configured_max_speakers;

    let diarization_cfg = build_speechmatics_diarization_config(
        allow_vendor_identity,
        speaker_sensitivity,
        generic_max_speakers,
        &known_speakers,
    );
    // The model comes from signed managed config (or local BYOK settings),
    // validated by `SpeechmaticsStreamer::new`. Plan defaults can still choose
    // enhanced for stronger cross-session speaker identifiers, but the runtime
    // must honor the signed value it displays to users/admins.
    //
    // `max_delay_mode` comes from the transcript-mode preset:
    //   - speed (default) and balanced use `"fixed"` so the worst-case
    //     server-side budget is strictly `max_delay` seconds.
    //   - accuracy uses `"flexible"`, which lets Speechmatics stretch toward
    //     ~4 s on ambiguous speech for the best wording (the user opted into
    //     "accuracy over speed" — bigger caption chunks are an acceptable cost).
    let effective_operating_point = operating_point.as_str();

    // Bias recognition toward this user's own names and jargon (LUM-0251).
    // Read here rather than per reconnect: the library does not change
    // mid-meeting, and failing to read it must never stop a recording.
    let vocabulary_additional_vocab = {
        let terms = db
            .load_vocabulary(crate::sync::supabase_auth::session_user_id().as_deref())
            .unwrap_or_default();
        let built = crate::vocabulary::speechmatics_additional_vocab(&terms);
        if built.truncated() {
            // Counts only — never the terms themselves.
            log::warn!(
                "[speechmatics] custom vocabulary too large for one request: sending {} terms, {} left out",
                built.included,
                built.dropped
            );
        }
        built.payload
    };

    let start_recognition = tokio::time::timeout(
        UPLINK_WRITE_TIMEOUT,
        ws_tx.send(Message::Text(
            start_recognition_message(
                primary,
                effective_operating_point,
                diarization_cfg,
                max_delay,
                max_delay_mode.as_str(),
                vocabulary_additional_vocab.clone(),
            )
            .to_string(),
        )),
    );
    tokio::pin!(start_recognition);
    tokio::select! {
        result = &mut start_recognition => {
            result
                .map_err(|_| "speechmatics StartRecognition write timed out".to_string())?
                .map_err(|e| e.to_string())?;
        }
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::Reconnect);
        }
    }

    let wait_for_handshake = async {
        loop {
            match ws_rx.next().await {
                Some(Ok(Message::Text(t))) => {
                    let Ok(v) = parse_bounded_provider_json(&t) else {
                        if let Some(buffer) = live_buffer.as_ref() {
                            buffer.mark_stream_incomplete("speechmatics_provider_event_rejected");
                        }
                        continue;
                    };
                    match v["message"].as_str() {
                        Some("RecognitionStarted") => return Ok::<(), String>(()),
                        // The vendor's own name for the error goes in the text,
                        // so the reconnect loop reads the type (LUM-0338).
                        Some("Error") => {
                            return Err(super::live_common::vendor_error_text(
                                "Speechmatics",
                                speechmatics_error_kind(&v),
                                v["reason"].as_str().unwrap_or("unknown error"),
                            ))
                        }
                        _ => {}
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(format!("Speechmatics handshake receive: {e}")),
                None => return Err("Speechmatics: connection closed during handshake".into()),
            }
        }
    };

    tokio::pin!(wait_for_handshake);
    tokio::select! {
        handshake = tokio::time::timeout(HANDSHAKE_TIMEOUT, &mut wait_for_handshake) => {
            match handshake {
                Ok(result) => result?,
                Err(_) => return Err(format!("Speechmatics handshake timed out after {:?}", HANDSHAKE_TIMEOUT)),
            }
        }
        changed = stop_signal.changed() => {
            if changed.is_err() || *stop_signal.borrow() {
                return Ok(StreamExit::Stopped);
            }
            return Ok(StreamExit::Reconnect);
        }
    };
    let vendor_epoch = live_buffer
        .as_ref()
        .map(|buffer| buffer.begin_vendor_epoch("speechmatics"));

    // ── 2. Stream audio + receive transcripts ────────────────────────────────
    //
    // Send and receive run as separate tokio tasks. Combining them into one
    // `tokio::select!` loop would mean every `ws_tx.send().await` yielded
    // but the receive arm could not be polled until the send arm returned —
    // worst-case that delays incoming partials by ~5-25 ms per drain pass.
    // Split tasks let the receive loop service partials with zero wait on
    // the send side.
    let send_signal = stop_signal.clone();
    let pending_audio = new_pending_audio();
    let mut send_handle = tokio::spawn(send_audio_loop(
        ws_tx,
        Arc::clone(&ring),
        native_rate,
        uplink,
        live_buffer.clone(),
        send_signal,
        Arc::clone(&pending_audio),
    ));

    let stream_state_signal = stop_signal.clone();
    let recv_messages = recv_messages_loop(
        ws_rx,
        meeting_id.clone(),
        Arc::clone(&db),
        app.clone(),
        live_buffer.clone(),
        vendor_epoch.clone(),
        stop_signal,
        carried_data.clone(),
    );
    tokio::pin!(recv_messages);

    // Whichever half discovers failure first owns the session outcome. In
    // particular, a timed-out sender must cancel a receiver blocked on a
    // silent peer; previously the sender ended but this function awaited the
    // receiver forever, so Stop could never join the worker.
    let stream_result = tokio::select! {
        recv_result = &mut recv_messages => {
            if !send_handle.is_finished() {
                send_handle.abort();
                let _ = (&mut send_handle).await;
            }
            record_cancelled_pending_audio(
                &pending_audio,
                live_buffer.as_ref(),
                native_rate,
                "speechmatics_receive_cancelled_pending_audio",
            );
            recv_result
        }
        send_result = &mut send_handle => {
            match send_result {
                Ok(Ok(())) if *stream_state_signal.borrow() => {
                    match tokio::time::timeout(FINAL_TRANSCRIPT_TIMEOUT, &mut recv_messages).await {
                        Ok(result) => result,
                        Err(_) => {
                            if let Some(buffer) = live_buffer.as_ref() {
                                buffer.mark_stream_incomplete(
                                    "speechmatics_end_of_transcript_timeout",
                                );
                            }
                            Ok(StreamExit::Stopped)
                        }
                    }
                }
                Ok(Ok(())) => Ok(StreamExit::Reconnect),
                Ok(Err(error)) => {
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.mark_stream_incomplete("speechmatics_uplink_write_failed");
                    }
                    Err(error)
                }
                Err(error) => Err(format!("speechmatics send join: {error}")),
            }
        }
    };

    // The receive loop has exited (clean Stopped, Reconnect, or error). If
    // the send task is still mid-flight, abort it so its `ws_tx` drops and
    // the underlying WebSocket closes promptly.
    if !send_handle.is_finished() {
        send_handle.abort();
        let _ = send_handle.await;
    }

    if let (Some(buffer), Some(epoch)) = (live_buffer.as_ref(), vendor_epoch.as_ref()) {
        buffer.close_epoch_turns(epoch, "speechmatics_socket_terminal");
    }

    stream_result
}

/// Current Speechmatics realtime handshake. `operating_point` is deprecated
/// by the vendor; using `model` makes the signed dashboard choice explicit in
/// job metadata and avoids a server-side fallback being billed as enhanced.
fn start_recognition_message(
    language: &str,
    model: &str,
    diarization_cfg: Value,
    max_delay: f64,
    max_delay_mode: &str,
    additional_vocab: Option<Value>,
) -> Value {
    let mut message = json!({
        "message": "StartRecognition",
        "audio_format": {
            "type": "raw",
            "encoding": "pcm_s16le",
            "sample_rate": 16000
        },
        "transcription_config": {
            "language": language,
            "model": model,
            "diarization": "speaker",
            "speaker_diarization_config": diarization_cfg,
            "enable_partials": true,
            "max_delay": max_delay,
            "max_delay_mode": max_delay_mode
        }
    });
    // Absent rather than empty when there is no library, so a user without one
    // sends exactly the request they sent before this existed (LUM-0251).
    if let Some(vocab) = additional_vocab {
        message["transcription_config"]["additional_vocab"] = vocab;
    }
    message
}

/// The first audio accumulated while the realtime connection is negotiating is
/// meeting content, not stale backlog. Steady-state overload protection begins
/// only after the first frame has crossed the wire.
fn should_apply_uplink_backlog_limits(sent_initial_audio: bool) -> bool {
    sent_initial_audio
}

/// Drains the audio ring buffer into Speechmatics. Owns the WebSocket sink
/// for the lifetime of this task.
///
/// The loop is **notify-driven**: it awaits `AudioRingBuffer::wait_for_push`
/// which the mixer fires (via `notify_one`) every time it pushes a fresh
/// chunk. That eliminates the up-to-20 ms alignment lag the prior
/// fixed-ticker design carried (mixer ticks at 20 ms, send ticked at 20 ms,
/// independent clocks → avg 10 ms of pure waiting per chunk).
///
/// A slow safety-net interval (`SAFETY_WAKE_MS`) still fires so backlog
/// management (an explicit `skip_to_live`) runs even during
/// long silences, and the stop signal is responded to within ~200 ms.
///
/// Exits cleanly after sending `EndOfStream` when `stop_signal` flips, or
/// returns on a send error (caller aborts on receive-side exit anyway).
async fn send_audio_loop(
    mut ws_tx: WsSink,
    ring: Arc<AudioRingBuffer>,
    native_rate: u32,
    uplink: LiveTranscriptUplinkSettings,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    mut stop_signal: tokio::sync::watch::Receiver<bool>,
    pending_audio: Arc<AtomicUsize>,
) -> Result<(), String> {
    let frame_samples = duration_ms_to_samples(UPLINK_BATCH_MS as f64, native_rate);
    let max_ring_samples = duration_ms_to_samples(
        uplink_ring_cap_seconds(uplink.max_ring_seconds) * 1_000.0,
        native_rate,
    );
    let ceiling_samples = duration_ms_to_samples(
        uplink_ring_ceiling_seconds(uplink.max_ring_seconds) * 1_000.0,
        native_rate,
    );
    let skip_keep_samples = duration_ms_to_samples(uplink.skip_keep_ms as f64, native_rate);
    let safety_wake = Duration::from_millis(SAFETY_WAKE_MS);
    let mut seq_no = 0u64;
    // Do not apply the normal stale-audio cap before the first uplink frame.
    // WebSocket/auth/StartRecognition setup routinely takes longer than the
    // user's steady-state ring limit (4 s by default). Trimming here used to
    // discard the beginning of a meeting, shift the local acoustic clock by
    // that amount, and turn exact speaker handoffs into mixed windows. Once
    // one frame has left the process, the configured cap again protects live
    // latency exactly as before.
    let mut sent_initial_audio = false;
    let mut last_backlog_log = std::time::Instant::now() - Duration::from_secs(10);

    loop {
        let dropped = report_hard_limit_drops(
            &ring,
            live_buffer.as_ref(),
            native_rate,
            "speechmatics_uplink_hard_limit",
        );
        if dropped > 0 {
            log::error!(
                "[speechmatics] producer-side hard limit discarded {:.2}s while the socket was blocked",
                dropped as f64 / native_rate.max(1) as f64
            );
        }
        if *stop_signal.borrow() {
            flush_eos_bounded(
                &mut ws_tx,
                &ring,
                native_rate,
                &mut seq_no,
                live_buffer.as_ref(),
                &pending_audio,
            )
            .await?;
            return Ok(());
        }

        // NOTE: we deliberately do NOT send explicit `GetSpeakers` polls
        // mid-session. The default local-first handshake does not request or
        // enroll speakers at all. The consented rollback relies only on the
        // automatic SpeakersResult stream, which carries detected voices.

        if frame_samples > 0 {
            let mut queued_samples = ring.len();
            if should_apply_uplink_backlog_limits(sent_initial_audio)
                && should_skip_to_live(uplink, queued_samples, native_rate)
            {
                let skipped = ring.skip_to_live(skip_keep_samples);
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.record_dropped_audio(
                        skipped.saturating_mul(1_000) as i64 / native_rate.max(1) as i64,
                        "speechmatics_dropped_audio",
                    );
                }
                if skipped > 0 && last_backlog_log.elapsed() >= Duration::from_secs(1) {
                    log::warn!(
                        "[speechmatics] explicit skip-to-live: dropped {:.2}s backlog",
                        skipped as f64 / native_rate as f64
                    );
                    last_backlog_log = std::time::Instant::now();
                }
                queued_samples = ring.len();
            }
            if should_shed_uplink(
                queued_samples,
                max_ring_samples,
                ceiling_samples,
                native_rate,
                sent_initial_audio.then_some(0.0),
            ) {
                let keep = ((max_ring_samples as f64) * UPLINK_SHED_KEEP_FRACTION) as usize;
                let skipped = ring.skip_to_live(keep.max(skip_keep_samples));
                if let Some(buffer) = live_buffer.as_ref() {
                    buffer.record_dropped_audio(
                        skipped.saturating_mul(1_000) as i64 / native_rate.max(1) as i64,
                        "speechmatics_uplink_shed",
                    );
                }
                if skipped > 0 && last_backlog_log.elapsed() >= Duration::from_secs(1) {
                    log::warn!(
                        "[speechmatics] uplink shed {:.2}s to preserve liveness",
                        skipped as f64 / native_rate as f64
                    );
                    last_backlog_log = std::time::Instant::now();
                }
                queued_samples = ring.len();
            }

            let backlog_frames = queued_samples.checked_div(frame_samples).unwrap_or(0);

            // `SinkExt::send` feeds *and flushes* each message. Under a real
            // TLS socket that made 50 flushes/s at the old 20 ms frame size
            // and still 10 flushes/s at 100 ms, allowing capture to outrun
            // the uplink. Feed a tiny group of valid 100 ms messages, then
            // flush once. This preserves Speechmatics' individual-message
            // pacing and keeps the extra capture-to-wire wait below 100 ms.
            let send_now = backlog_frames.min(UPLINK_FLUSH_BATCHES);
            let mut drained_for_flush = 0usize;
            for _ in 0..send_now {
                let Some(samples) = ring.try_drain_chunk(frame_samples) else {
                    break;
                };
                drained_for_flush = drained_for_flush.saturating_add(samples.len());
                note_pending_audio(&pending_audio, samples.len());
                if let Err(error) = tokio::time::timeout(
                    UPLINK_WRITE_TIMEOUT,
                    ws_tx.feed(Message::Binary(encode_frame_bytes(&samples, native_rate))),
                )
                .await
                .map_err(|_| "speechmatics uplink write timed out".to_string())
                .and_then(|result| result.map_err(|e| e.to_string()))
                {
                    record_cancelled_pending_audio(
                        &pending_audio,
                        live_buffer.as_ref(),
                        native_rate,
                        "speechmatics_uplink_write_dropped_audio",
                    );
                    return Err(error);
                }
                sent_initial_audio = true;
                seq_no += 1;
            }
            if drained_for_flush > 0 {
                if let Err(error) = tokio::time::timeout(UPLINK_WRITE_TIMEOUT, ws_tx.flush())
                    .await
                    .map_err(|_| "speechmatics uplink flush timed out".to_string())
                    .and_then(|result| result.map_err(|e| e.to_string()))
                {
                    record_cancelled_pending_audio(
                        &pending_audio,
                        live_buffer.as_ref(),
                        native_rate,
                        "speechmatics_uplink_flush_dropped_audio",
                    );
                    return Err(error);
                }
                acknowledge_pending_audio(&pending_audio, drained_for_flush);
            }
        }

        // Wait for the next mixer push, a stop, or a safety wake (~200 ms)
        // so backlog management still runs during long silences.
        let sleep = tokio::time::sleep(safety_wake);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            changed = stop_signal.changed() => {
                if changed.is_err() || *stop_signal.borrow() {
                    flush_eos_bounded(
                        &mut ws_tx,
                        &ring,
                        native_rate,
                        &mut seq_no,
                        live_buffer.as_ref(),
                        &pending_audio,
                    )
                    .await?;
                    return Ok(());
                }
            }
            _ = ring.wait_for_push() => {}
            _ = &mut sleep => {}
        }
    }
}

async fn flush_eos_bounded(
    ws_tx: &mut WsSink,
    ring: &AudioRingBuffer,
    native_rate: u32,
    seq_no: &mut u64,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    pending_samples: &AtomicUsize,
) -> Result<(), String> {
    let result = tokio::time::timeout(
        UPLINK_WRITE_TIMEOUT,
        flush_eos(ws_tx, ring, native_rate, seq_no, pending_samples),
    )
    .await
    .map_err(|_| "speechmatics stop flush timed out".to_string())
    .and_then(|result| result);

    if result.is_err() {
        record_cancelled_pending_audio(
            pending_samples,
            live_buffer,
            native_rate,
            "speechmatics_stop_flush_dropped_audio",
        );
    }
    result
}

/// Flushes any remaining ring-buffered audio and emits the `EndOfStream`
/// control frame so Speechmatics can drain its server-side buffer and reply
/// with `EndOfTranscript`.
async fn flush_eos(
    ws_tx: &mut WsSink,
    ring: &AudioRingBuffer,
    native_rate: u32,
    seq_no: &mut u64,
    pending_samples: &AtomicUsize,
) -> Result<(), String> {
    let tail = ring.drain_all();
    note_pending_audio(pending_samples, tail.len());
    if !tail.is_empty() {
        let frame_samples = duration_ms_to_samples(UPLINK_BATCH_MS as f64, native_rate).max(1);
        let mut queued_since_flush = 0usize;
        let mut queued_samples = 0usize;
        for frame in tail.chunks(frame_samples) {
            ws_tx
                .feed(Message::Binary(encode_frame_bytes(frame, native_rate)))
                .await
                .map_err(|e| e.to_string())?;
            *seq_no += 1;
            queued_since_flush += 1;
            queued_samples = queued_samples.saturating_add(frame.len());
            if queued_since_flush == UPLINK_FLUSH_BATCHES {
                ws_tx.flush().await.map_err(|e| e.to_string())?;
                acknowledge_pending_audio(pending_samples, queued_samples);
                queued_since_flush = 0;
                queued_samples = 0;
            }
        }
        if queued_since_flush > 0 {
            ws_tx.flush().await.map_err(|e| e.to_string())?;
            acknowledge_pending_audio(pending_samples, queued_samples);
        }
    }
    ws_tx
        .send(Message::Text(
            json!({ "message": "EndOfStream", "last_seq_no": *seq_no }).to_string(),
        ))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Processes incoming Speechmatics messages with no contention from the
/// send path. Each `AddPartialTranscript` reaches the WebView in the same
/// tick it arrives on the WebSocket.
#[allow(clippy::too_many_arguments)]
async fn recv_messages_loop<R: tauri::Runtime>(
    mut ws_rx: WsSource,
    meeting_id: String,
    db: Arc<DbHandle>,
    app: tauri::AppHandle<R>,
    live_buffer: Option<Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<VendorEpoch>,
    stop_signal: &mut tokio::sync::watch::Receiver<bool>,
    carried_data: Arc<AtomicBool>,
) -> Result<StreamExit, String> {
    // Last partial text we forwarded to the WebView. Speechmatics re-emits
    // partials on its own internal cadence — when no new word has been
    // recognised the body is byte-identical to the previous one. Filtering
    // those here avoids ~30-50% of the Tauri IPC volume during fast speech
    // (where each duplicate would otherwise wake every transcript subscriber
    // and force a React render the frontend would then short-circuit again).
    let mut last_partial_text: String = String::new();
    let mut last_partial_speaker: Option<String> = None;
    loop {
        // Stop is owned by the sender: it first drains PCM and writes
        // EndOfStream. Returning here on the same signal races that drain and
        // loses both tail audio and EndOfTranscript. `stream_once` applies the
        // bounded final-response deadline after the sender completes.
        let next_message = ws_rx.next().await;
        match next_message {
            Some(Ok(Message::Text(t))) => {
                // Evidence this connection worked (LUM-0248).
                carried_data.store(true, Ordering::Release);
                let Ok(v) = parse_bounded_provider_json(&t) else {
                    if let Some(buffer) = live_buffer.as_ref() {
                        buffer.mark_stream_incomplete("speechmatics_provider_event_rejected");
                    }
                    continue;
                };
                match v["message"].as_str() {
                    Some("AddTranscript") => {
                        // A final lands → reset partial-dedupe state. The next
                        // partial belongs to a new in-flight utterance.
                        last_partial_text.clear();
                        last_partial_speaker = None;
                        emit_segment(
                            &v,
                            &meeting_id,
                            &db,
                            &app,
                            live_buffer.as_ref(),
                            vendor_epoch.as_ref(),
                        );
                    }
                    Some("AddPartialTranscript") => {
                        let text = v["metadata"]["transcript"]
                            .as_str()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let speaker = diarization_label_from_partial(&v);
                        if text.is_empty() {
                            continue;
                        }
                        if text == last_partial_text && speaker == last_partial_speaker {
                            continue;
                        }
                        last_partial_text = text;
                        last_partial_speaker = speaker;
                        emit_partial(
                            &v,
                            &meeting_id,
                            &db,
                            &app,
                            live_buffer.as_ref(),
                            vendor_epoch.as_ref(),
                        );
                    }
                    Some("SpeakersResult") => {
                        persist_speakers_result(
                            &v,
                            &meeting_id,
                            &db,
                            live_buffer.as_ref(),
                            Some(&app),
                            vendor_epoch.as_ref(),
                        );
                    }
                    Some("EndOfTranscript") => {
                        if let Some(buffer) = live_buffer.as_ref() {
                            buffer.mark_stream_complete("speechmatics_end_of_transcript");
                        }
                        return Ok(StreamExit::Stopped);
                    }
                    Some("Error") => {
                        let kind = speechmatics_error_kind(&v);
                        if let Some(buffer) = live_buffer.as_ref() {
                            buffer.mark_stream_incomplete(
                                &super::live_common::stable_stream_signal(
                                    "speechmatics",
                                    Some(kind),
                                ),
                            );
                        }
                        return Err(super::live_common::vendor_error_text(
                            "Speechmatics",
                            kind,
                            v["reason"].as_str().unwrap_or("unknown"),
                        ));
                    }
                    _ => {}
                }
            }
            None | Some(Err(_)) => {
                if let Some(buffer) = live_buffer.as_ref() {
                    if *stop_signal.borrow() {
                        buffer.mark_stream_incomplete(
                            "speechmatics_closed_without_end_of_transcript",
                        );
                    } else {
                        buffer.note_stream_degradation("speechmatics_socket_closed");
                    }
                }
                if *stop_signal.borrow() {
                    return Ok(StreamExit::Stopped);
                }
                return Ok(StreamExit::Reconnect);
            }
            _ => {}
        }
    }
}

fn reconnect_backoff_ms(attempt: u32) -> u64 {
    if attempt == 0 {
        return 0;
    }
    let shift = attempt.saturating_sub(1).min(16);
    let factor = 1u64 << shift;
    (RECONNECT_BASE_BACKOFF_MS.saturating_mul(factor)).min(RECONNECT_MAX_BACKOFF_MS)
}

/// Only a credential problem is terminal. A capacity refusal is retryable, but
/// on a much longer interval — see `backoff_for_class` (LUM-0257).
fn is_non_retryable_error(err: &str) -> bool {
    classify_live_error(err) == LiveErrorClass::Auth
}

/// Speechmatics' own name for an error, the `type` of its `Error` message
/// (realtime API reference, read 2026-10-14).
fn speechmatics_error_kind(v: &Value) -> &str {
    v["type"]
        .as_str()
        .or_else(|| v["error_type"].as_str())
        .unwrap_or("error")
}

/// Build the explicitly consented `speakers` enrollment array. Each selected
/// profile gets a fresh session pseudonym; neither its durable id nor display
/// name leaves the device in the label.
fn build_speechmatics_enrollments(db: &Arc<DbHandle>) -> Result<Vec<Enrollment>, String> {
    let user_id = crate::sync::cloud_sync_actor_user_id();
    let allowed_profile_id = crate::crypto::voiceprint_key::voiceprint_egress_scope(db, &user_id)
        .map_err(|e| e.to_string())?;
    build_speechmatics_enrollments_for_scope(db, allowed_profile_id.as_deref())
}

/// Enforce the local-first read boundary before the enrollment loader is even
/// invoked. Keeping policy outside the DB function makes a restored accidental
/// read observable to the zero-call regression.
fn load_speechmatics_enrollments_for_policy<F>(
    allow_vendor_identity: bool,
    load: F,
) -> Result<Vec<Enrollment>, String>
where
    F: FnOnce() -> Result<Vec<Enrollment>, String>,
{
    if allow_vendor_identity {
        load()
    } else {
        Ok(Vec::new())
    }
}

fn report_speechmatics_fixed_failure<L>(operation: &'static str, report: L)
where
    L: FnOnce(&str),
{
    let message = format!("[speechmatics] {operation} failed: database operation rejected");
    report(&message);
}

/// Load explicitly consented enrollment hints while keeping database failure
/// payloads outside logs. The reporter receives only a fixed operation and
/// failure class; it cannot access the loader's dynamic error.
fn load_speechmatics_enrollments_or_empty<F, L>(
    allow_vendor_identity: bool,
    load: F,
    report: L,
) -> Vec<Enrollment>
where
    F: FnOnce() -> Result<Vec<Enrollment>, String>,
    L: FnOnce(&str),
{
    match load_speechmatics_enrollments_for_policy(allow_vendor_identity, load) {
        Ok(enrollments) => enrollments,
        Err(_) => {
            report_speechmatics_fixed_failure("consented enrollment load", report);
            Vec::new()
        }
    }
}

/// Build vendor enrollments only for the explicitly consented account-holder
/// profile. `None` is the production default and returns no biometric payload.
fn build_speechmatics_enrollments_for_scope(
    db: &Arc<DbHandle>,
    allowed_profile_id: Option<&str>,
) -> Result<Vec<Enrollment>, String> {
    let Some(allowed_profile_id) = allowed_profile_id else {
        return Ok(Vec::new());
    };
    let raw = db
        .get_voice_profiles_with_speechmatics_identifiers()
        .map_err(|e| e.to_string())?;
    let mut candidates: Vec<(String, Vec<String>)> = raw
        .into_iter()
        .filter(|(profile_id, _, identifiers)| {
            profile_id == allowed_profile_id
                && !profile_id.trim().is_empty()
                && !identifiers.is_empty()
        })
        .map(|(profile_id, _, identifiers)| (profile_id, identifiers))
        .collect();
    // User-named profiles first so the 50-print global cap still ships the voices
    // people actually labelled, even when other profiles have longer histories.
    candidates.sort_by(|(a_id, a_ids), (b_id, b_ids)| {
        let a_conf = db
            .voice_profile_has_user_confirmation(a_id)
            .unwrap_or(false);
        let b_conf = db
            .voice_profile_has_user_confirmation(b_id)
            .unwrap_or(false);
        b_conf
            .cmp(&a_conf)
            .then_with(|| b_ids.len().cmp(&a_ids.len()))
            .then_with(|| a_id.cmp(b_id))
    });
    let mut out: Vec<Enrollment> = Vec::new();
    let mut seen_identifiers: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut total_identifiers = 0usize;
    for (profile_id, identifiers) in candidates {
        // Precision-first: only ship profiles the user has named/confirmed, or
        // profiles with enough stored prints. Thin auto-only enrollments are the
        // main source of false wire-label matches between similar voices.
        let user_confirmed = db
            .voice_profile_has_user_confirmation(&profile_id)
            .unwrap_or(false);
        if !user_confirmed && identifiers.len() < gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY {
            log::debug!(
                "[speechmatics] skip unconfirmed enrollment with {} print(s) (need {})",
                identifiers.len(),
                gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY
            );
            continue;
        }
        let label = session_enrollment_wire_label();
        let mut chosen: Vec<String> = Vec::new();
        for id in identifiers {
            let trimmed = id.trim();
            if trimmed.is_empty() || seen_identifiers.contains(trimmed) {
                continue;
            }
            if chosen.len() >= MAX_PER_PROFILE_ENROLLMENT_IDENTIFIERS {
                break;
            }
            if total_identifiers >= MAX_SPEECHMATICS_ENROLLMENT_IDENTIFIERS {
                break;
            }
            seen_identifiers.insert(trimmed.to_string());
            chosen.push(trimmed.to_string());
            total_identifiers += 1;
        }
        if chosen.is_empty() {
            continue;
        }
        log::debug!(
            "[speechmatics] prepared consented enrollment with {} print(s)",
            chosen.len()
        );
        out.push(Enrollment {
            label,
            identifiers: chosen,
        });
        if total_identifiers >= MAX_SPEECHMATICS_ENROLLMENT_IDENTIFIERS {
            break;
        }
    }
    Ok(out)
}

fn speechmatics_item_identifiers(item: &Value) -> Vec<String> {
    item["speaker_identifiers"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn persist_speakers_result<R: tauri::Runtime>(
    v: &Value,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    app: Option<&tauri::AppHandle<R>>,
    vendor_epoch: Option<&VendorEpoch>,
) {
    let mut ui_refresh = false;
    let mut healed = false;
    if let Some(buf) = live_buffer {
        // In local-first mode Speechmatics is transcription-only authority.
        // A SpeakersResult has no time span that can safely map its S1/S2 label
        // onto an acoustic A1/A2 cluster. Observing it here would therefore
        // create a second, provider-only identity namespace at stop time—the
        // source of late phantom speakers after the live UI had already settled.
        if buf.local_first() {
            return;
        }
        // The engine accumulates every print this session; flush carries them
        // into SQLite inside the transcript document, so no raw-payload
        // replay queue is needed (brief 0024 phase 3).
        let outcome =
            apply_speakers_result_to_live_buffer_in_epoch(v, meeting_id, db, buf, vendor_epoch);
        ui_refresh |= outcome.changed;
        healed |= outcome.healed;
    } else {
        ui_refresh |= persist_speakers_result_db_in_epoch(v, meeting_id, db, vendor_epoch);
    }
    if ui_refresh {
        if let Some(app) = app {
            let _ = emit_ordered_lossless(
                app,
                live_buffer.map(Arc::as_ref),
                "speaker-updated",
                meeting_id.to_string(),
            );
            // A vendor-print recognition/consolidation merge reassigned
            // already-committed rows to a different speaker. `speaker-updated`
            // is a no-op while live (anti-flicker), so without a distinct
            // `speaker-heal` the healed row would stay mislabeled until the
            // recording stops — the exact G1 defect, previously only fixed on
            // the acoustic-embedding path (embedding_worker.rs), not this
            // Speechmatics SpeakersResult path (LUM-0091/0101, iter62).
            if healed {
                let _ = emit_ordered_lossless(
                    app,
                    live_buffer.map(Arc::as_ref),
                    "speaker-heal",
                    meeting_id.to_string(),
                );
            }
        }
    }
}

fn trimmed_identifiers(identifiers: &[String]) -> Vec<String> {
    identifiers
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Execute one voice-identity persistence operation while keeping all
/// linkable identity context outside the warning boundary. Callers capture
/// profile ids, provider labels, and biometric values only in `persist`; the
/// reporter receives only a bounded operation name and static failure class.
fn persist_speechmatics_identity_value<F, E, L>(
    operation: &'static str,
    persist: F,
    report: L,
) -> bool
where
    F: FnOnce() -> Result<(), E>,
    L: FnOnce(&str),
{
    match persist() {
        Ok(()) => true,
        Err(_) => {
            report_speechmatics_fixed_failure(operation, report);
            false
        }
    }
}

fn persist_speechmatics_identity_value_logged<F, E>(operation: &'static str, persist: F) -> bool
where
    F: FnOnce() -> Result<(), E>,
{
    persist_speechmatics_identity_value(operation, persist, |warning| log::warn!("{warning}"))
}

/// Precision-first print-overlap gate — rejects ambiguous and weak matches.
/// DB-coupled wrapper: fetches the strongest stored candidate and feeds the
/// pure gate in [`gates::evaluate_print_overlap_candidate`].
fn evaluate_print_overlap_match(
    db: &DbHandle,
    identifiers: &[String],
    min_hits: usize,
) -> Option<(String, String)> {
    let trimmed = trimmed_identifiers(identifiers);
    if trimmed.len() < gates::MIN_INCOMING_IDENTIFIERS {
        return None;
    }
    let (best_id, best_name, best_hits, second_hits) =
        db.strongest_voice_profile_match_top_two(&trimmed).ok()??;
    let stored = db
        .speechmatics_identifiers_for_profile(&best_id)
        .unwrap_or_default();
    match gates::evaluate_print_overlap_candidate(
        &trimmed,
        best_hits,
        second_hits,
        &stored,
        min_hits,
    ) {
        gates::OverlapVerdict::Match => Some((best_id, best_name)),
        gates::OverlapVerdict::Reject => {
            log::debug!(
                "[speechmatics] print-overlap gate rejected candidate \
                 (best={best_hits}, second={second_hits}, incoming={})",
                trimmed.len()
            );
            None
        }
    }
}

/// When may we trust a Speechmatics enrollment wire-label echo (`lumen-{pid}`)?
///
/// **User-confirmed profiles** (renamed in a prior session): trust the vendor's
/// biometric match whenever we shipped enrollment (≥1 stored print). Cross-session
/// `speaker_identifiers` never overlap — overlap gates cannot apply here.
///
/// **Enrolled auto-established profiles** (≥ `MIN_STORED_PRINTS_FOR_WIRE_ONLY` stored
/// prints): the wire-label echo *is* the cross-session signal. Require ≥2 session
/// prints on the `SpeakersResult` path; word-stream finals may name immediately.
///
/// **Thin profiles**: fall back to within-session overlap gates.
fn wire_label_recognition_allowed(db: &DbHandle, profile_id: &str, identifiers: &[String]) -> bool {
    let user_confirmed = db
        .voice_profile_has_user_confirmation(profile_id)
        .unwrap_or(false);
    let stored = db
        .count_speechmatics_identifiers_for_profile(profile_id)
        .unwrap_or(0);
    if gates::wire_echo_trusted(user_confirmed, stored) {
        if user_confirmed && stored >= 1 {
            return true;
        }
        if identifiers.is_empty() {
            return true;
        }
        return identifiers.len() >= gates::MIN_WIRE_SESSION_PRINTS;
    }
    if identifiers.len() < gates::MIN_WIRE_SESSION_PRINTS {
        return false;
    }
    if let Some((matched_id, _)) =
        evaluate_print_overlap_match(db, identifiers, gates::MIN_PRINTS_FOR_AUTO_RECOGNITION)
    {
        return matched_id == profile_id;
    }
    false
}

/// Result of folding a `SpeakersResult` into the live buffer.
/// `changed` = the live buffer changed at all (a UI refresh is warranted).
/// `healed`  = a merge REASSIGNED already-committed rows to a different speaker
/// (recognition redirect or consolidation), so the frontend must poll delta even
/// while live — `speaker-updated` alone is suppressed during live (LUM-0091/0101).
#[derive(Default)]
struct SpeakersApplyOutcome {
    changed: bool,
    healed: bool,
}

#[cfg(test)]
fn apply_speakers_result_to_live_buffer(
    v: &Value,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    buf: &LiveTranscriptBuffer,
) -> SpeakersApplyOutcome {
    apply_speakers_result_to_live_buffer_in_epoch(v, meeting_id, db, buf, None)
}

fn apply_speakers_result_to_live_buffer_in_epoch(
    v: &Value,
    _meeting_id: &str,
    db: &Arc<DbHandle>,
    buf: &LiveTranscriptBuffer,
    vendor_epoch: Option<&VendorEpoch>,
) -> SpeakersApplyOutcome {
    let Some(items) = v["speakers"].as_array() else {
        return SpeakersApplyOutcome::default();
    };
    let mut changed = false;
    let mut healed = false;
    for item in items {
        let Some(label) = LiveTranscriptBuffer::validated_provider_label_for_vendor(
            "speechmatics",
            item["label"].as_str(),
        ) else {
            continue;
        };
        let identifiers = speechmatics_item_identifiers(item);
        if identifiers.is_empty() {
            continue;
        }

        let raw_label = label;
        let Some(identity_label) =
            LiveTranscriptBuffer::vendor_identity_label(vendor_epoch, Some(raw_label))
        else {
            continue;
        };
        let label = identity_label.as_str();

        // Stash the per-session voice-prints on this label's cluster so a
        // later `speaker_rename` can promote them to the voice library.
        // The epoch alias prevents a reconnect from donating a new speaker's
        // prints to the old socket's person. Within one socket, conflicting
        // prints can still fork the alias before recognition below.
        let Some(outcome) = buf.observe_prints_for_label(label, &identifiers) else {
            continue;
        };
        changed |= outcome.changed;

        if let Some(pid) = parse_enrollment_wire_label(raw_label) {
            if let Ok(Some(name)) = db.voice_profile_display_name(pid) {
                if wire_label_recognition_allowed(db, pid, &identifiers)
                    && buf.apply_voice_profile_recognition_for_label(
                        label,
                        pid,
                        &name,
                        RecognitionSource::WireEcho,
                    )
                {
                    changed = true;
                    healed = true; // recognition merge reassigned committed rows
                    for ident in &identifiers {
                        persist_speechmatics_identity_value_logged(
                            "strengthen enrollment insert",
                            || db.insert_voice_profile_identifier(pid, "speechmatics", ident),
                        );
                    }
                } else {
                    log::debug!(
                        "[speechmatics] withheld wire-label recognition: insufficient confidence"
                    );
                }
                continue;
            }
        }

        // Manual-name-before-SpeakersResult path: if the speaker was named (or
        // voice-profile-linked) before this SpeakersResult arrived, the
        // wire-label path above won't fire (S1/S2 are native labels, not
        // `lumen-{pid}`). Write the incoming prints straight to
        // `voice_profile_identifier` now so the next session's
        // `build_speechmatics_enrollments` can ship them. This is the primary
        // fix for the "speaker renamed during session but not recognised in
        // next session" failure mode.
        if let Some(existing_vp_id) = buf.voice_profile_id_for_label(label) {
            for ident in &identifiers {
                persist_speechmatics_identity_value_logged("early enrollment insert", || {
                    db.insert_voice_profile_identifier(&existing_vp_id, "speechmatics", ident)
                });
            }
            // No `continue` here — fall through to the overlap check so that
            // the overlap path can still strengthen the profile name or
            // recognise sibling clusters in case of a false-positive guard.
        }

        let cluster_already_linked = buf.voice_profile_id_for_label(label).is_some();
        let min_required = if cluster_already_linked {
            gates::MIN_PRINTS_FOR_RECONFIRMATION
        } else {
            gates::MIN_PRINTS_FOR_AUTO_RECOGNITION
        };
        let Some((vp_id, vp_name)) = evaluate_print_overlap_match(db, &identifiers, min_required)
        else {
            continue;
        };

        if buf.apply_voice_profile_recognition_for_label(
            label,
            &vp_id,
            &vp_name,
            RecognitionSource::PrintOverlap,
        ) {
            changed = true;
            healed = true; // recognition merge reassigned committed rows
        }
        for ident in &identifiers {
            persist_speechmatics_identity_value_logged("strengthen enrollment insert", || {
                db.insert_voice_profile_identifier(&vp_id, "speechmatics", ident)
            });
        }
    }
    // With all of this result's prints stashed, fold together clusters whose
    // prints say they are the same physical voice (vendor label churn /
    // warm-up clusters before a biometric lock). This is the main defence
    // against "5 people in the meeting, 9 speakers identified" — identity
    // guards inside the engine ensure two distinct people never collapse.
    if buf.consolidate_speaker_clusters() {
        changed = true;
        healed = true; // consolidation folded clusters, reassigning committed rows
    }
    SpeakersApplyOutcome { changed, healed }
}

#[cfg(test)]
fn persist_speakers_result_db(v: &Value, meeting_id: &str, db: &Arc<DbHandle>) -> bool {
    persist_speakers_result_db_in_epoch(v, meeting_id, db, None)
}

fn persist_speakers_result_db_in_epoch(
    v: &Value,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    vendor_epoch: Option<&VendorEpoch>,
) -> bool {
    let Some(items) = v["speakers"].as_array() else {
        return false;
    };
    let mut changed = false;
    for item in items {
        let Some(label) = LiveTranscriptBuffer::validated_provider_label_for_vendor(
            "speechmatics",
            item["label"].as_str(),
        ) else {
            continue;
        };
        let identifiers = speechmatics_item_identifiers(item);
        if identifiers.is_empty() {
            continue;
        }
        // New records retain the epoch-scoped engine key as either the
        // speaker's primary label or an alias moved by a verified merge.
        // Legacy callbacks without an epoch retain the older profile fallback.
        let Some(identity_label) =
            LiveTranscriptBuffer::vendor_identity_label(vendor_epoch, Some(label))
        else {
            continue;
        };
        let speaker_row_lookup = db.get_speaker_by_label(meeting_id, &identity_label);
        let speaker = match speaker_row_lookup {
            Ok(Some(row)) => row,
            Ok(None) | Err(_) => {
                let mut found: Option<SpeakerRow> = None;
                if vendor_epoch.is_some() {
                    // Never reconstruct identity from the recycled raw label.
                    // Refuse an ambiguous or unreadable persisted alias index.
                    found = (|| {
                        let mut matched = None;
                        for row in db.get_speakers(meeting_id).ok()? {
                            let aliases = db.get_speaker_aliases(&row.id).ok()?;
                            if aliases.iter().any(|alias| alias == &identity_label) {
                                if matched.is_some() {
                                    return None;
                                }
                                matched = Some(row);
                            }
                        }
                        matched
                    })();
                }
                // Legacy records used a session-local display label for wire
                // enrollment. An explicit epoch must never fall back to a
                // different socket's profile when its own alias is missing.
                if let Some(pid) = vendor_epoch
                    .is_none()
                    .then(|| parse_enrollment_wire_label(label))
                    .flatten()
                {
                    if let Ok(rows) = db.get_speakers(meeting_id) {
                        found = rows
                            .into_iter()
                            .find(|r| r.voice_profile_id.as_deref() == Some(pid));
                    }
                }
                match found {
                    Some(row) => row,
                    None => continue,
                }
            }
        };

        // Always stash the identifiers on the speaker row, even if the speaker is still
        // anonymous. Previously the function returned early for nameless speakers, which
        // is the common case for the live finalize path — diarization gives us "Speaker 1"
        // long before the user opens the UI to name them. Throwing the identifiers away at
        // this point silently broke next-session auto-recognition: by the time
        // `speaker_rename` runs, there is nothing left to enroll with Speechmatics.
        persist_speechmatics_identity_value_logged("stash session identifiers", || {
            db.merge_pending_speechmatics_identifiers_for_speaker(&speaker.id, &identifiers)
        });

        // If the speaker is already named or linked, take the immediate fast path —
        // create the `voice_profile_identifier` rows now so the very next session
        // benefits without waiting for another user action. Anonymous speakers fall
        // through with their identifiers safely stashed for `speaker_rename` to
        // consume later.
        let speaker_had_no_prior_link = speaker.voice_profile_id.is_none();
        let profile_id = if let Some(existing) = speaker.voice_profile_id.clone() {
            existing
        } else if let Some(name) = speaker.name.clone() {
            match db.upsert_voice_profile_by_name(&name) {
                Ok(id) if !id.is_empty() => id,
                _ => continue,
            }
        } else {
            continue;
        };
        if db
            .meeting_voice_profile_claimed_by_other_speaker(meeting_id, &profile_id, &speaker.id)
            .unwrap_or(false)
        {
            // Only a link this call is about to CREATE (the row had no
            // voice_profile_id before this iteration) can safely become a
            // consolidation or have its name cleared — see
            // `DbHandle::resolve_voice_profile_collision`. A row that
            // already carried a link reached the guard through state this
            // function never wrote, so it is left exactly as the guard has
            // always left it: refused, untouched.
            let consolidated = speaker_had_no_prior_link
                && matches!(
                    db.resolve_voice_profile_collision(meeting_id, &speaker.id, &profile_id),
                    Ok(VoiceProfileLinkDecision::Consolidated { .. })
                );
            if consolidated {
                log::info!(
                    "[speechmatics] consolidated speaker into the existing claimant of the \
                     candidate profile — stored prints confidently agree it is the same voice"
                );
                changed = true;
            } else {
                log::warn!(
                    "[speechmatics] skipped identity link: another meeting cluster already holds the candidate profile"
                );
            }
            continue;
        }
        let _ = db.link_speaker_to_voice_profile(&speaker.id, &profile_id);
        // Take the stash (now containing the identifiers we just merged plus any older
        // ones from earlier `SpeakersResult` deliveries this session) so we don't double-
        // process them if the user later calls `speaker_rename` on an already-named
        // speaker. `insert_voice_profile_identifier` is idempotent (INSERT OR IGNORE),
        // so this is belt-and-braces, not load-bearing.
        let to_emit = match db.take_pending_speechmatics_identifiers_for_speaker(&speaker.id) {
            Ok(v) if !v.is_empty() => v,
            _ => identifiers,
        };
        for identifier in to_emit {
            let _ = db.insert_voice_profile_identifier(&profile_id, "speechmatics", &identifier);
        }
        changed = true;
    }
    changed
}

/// After the live flush materialises engine state into SQLite (speaker rows
/// carry names, profile links, and the full print stash from the transcript
/// document), promote what the engine learned into the cross-session voice
/// library:
///
/// - named / profile-linked speakers get their stashed prints written to
///   `voice_profile_identifier` so the next session can enroll them;
/// - speakers linked to a profile but missing a display name pick it up
///   from the profile row.
///
/// This replaces the old raw-`SpeakersResult` replay queue: the engine
/// snapshot in the flush document is already the consolidated truth, so
/// re-running vendor payloads against SQLite (with brittle label → row
/// lookups) is unnecessary.
pub fn finalize_speaker_enrollment_after_flush(db: &Arc<DbHandle>) -> bool {
    let mut changed = false;
    let promoted_idents = db
        .backfill_voice_identifiers_from_pending_speakers()
        .unwrap_or(0);
    if promoted_idents > 0 {
        changed = true;
    }
    let promoted_names = db.backfill_speaker_names_from_voice_profiles().unwrap_or(0);
    if promoted_names > 0 {
        changed = true;
    }
    changed
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn emit_segment<R: tauri::Runtime>(
    v: &Value,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    app: &tauri::AppHandle<R>,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
) {
    let meta = &v["metadata"];
    let start_ms = (meta["start_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let end_ms = (meta["end_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let text = meta["transcript"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return;
    }
    // Punctuation-only finals (no `type == "word"` results) carry no
    // diarization label and would render as a speaker-less "Speaker" row
    // containing just "." — transcript noise. Drop them.
    if !final_has_word_results(v) {
        return;
    }

    // With language_identification_config enabled, each word alternative
    // carries its own "language" tag. Use the first word's tag as a proxy
    // for the whole segment; fall back to "en" when absent.
    let lang = v["results"]
        .as_array()
        .and_then(|r| r.iter().find(|w| w["type"] == "word"))
        .and_then(|w| w["alternatives"][0]["language"].as_str())
        .unwrap_or("en")
        .to_string();
    let speaker_label = diarization_label_from_final(v);
    let confidence = mean_word_confidence(v);
    let lexical_evidence = lexical_evidence_from_results(v);

    // Speechmatics can send a completed handoff in a *single* AddTranscript:
    // the tail of the outgoing speaker followed by words from the incoming
    // speaker. Assigning the whole message to its dominant label puts valid
    // words on the wrong line and is especially confusing while following a
    // live meeting. Split only a genuine contiguous handoff; ordinary
    // one-speaker messages retain Speechmatics' original transcript string.
    // LUM-0133: sub-splitting this further on the LOCAL acoustic timeline was
    // implemented and measured as a REGRESSION — see the note on
    // `acoustic_speaker_text_spans` below. The vendor pass stands.
    let split_spans = contiguous_speaker_text_spans(v);
    if split_spans.len() > 1 {
        for span in split_spans {
            let confidence = span.confidence();
            emit_segment_values(
                span.start_ms,
                span.end_ms,
                span.text,
                span.language,
                confidence,
                span.lexical_evidence,
                span.speaker_label,
                meeting_id,
                db,
                app,
                live_buffer,
                vendor_epoch,
            );
        }
        return;
    }

    emit_segment_values(
        start_ms,
        end_ms,
        text,
        lang,
        confidence,
        lexical_evidence,
        speaker_label,
        meeting_id,
        db,
        app,
        live_buffer,
        vendor_epoch,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "the emit boundary carries one complete vendor transcript event plus app context"
)]
fn emit_segment_values<R: tauri::Runtime>(
    mut start_ms: i64,
    mut end_ms: i64,
    text: String,
    lang: String,
    confidence: Option<f64>,
    mut lexical_evidence: Vec<crate::db::TranscriptLexicalEvidenceJson>,
    speaker_label: Option<String>,
    meeting_id: &str,
    db: &Arc<DbHandle>,
    app: &tauri::AppHandle<R>,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
) {
    let speaker_label = LiveTranscriptBuffer::validated_provider_label_for_vendor(
        "speechmatics",
        speaker_label.as_deref(),
    )
    .map(str::to_string);
    if let Some(buf) = live_buffer {
        if let Some(epoch) = vendor_epoch {
            start_ms = buf.normalize_provider_ms(epoch, start_ms);
            end_ms = buf.normalize_provider_ms(epoch, end_ms);
            for unit in &mut lexical_evidence {
                unit.start_ms = buf.normalize_provider_ms(epoch, unit.start_ms);
                unit.end_ms = buf.normalize_provider_ms(epoch, unit.end_ms);
            }
        }
        let local_evidence = buf.local_range_evidence(start_ms, end_ms);
        let local_candidate_id = buf.local_candidate_evidence_token(local_evidence.candidate_id());
        let local_candidate_result = Some(local_evidence.candidate_result().to_string());
        let turn_evidence = vendor_epoch.map(|epoch| TurnEvidence {
            epoch: epoch.clone(),
            provider_token: speaker_label.clone(),
            local_evidence: local_evidence.clone(),
            // Speechmatics is asked the same question and answers no, for a
            // reason in this file rather than a guess: `append_speechmatics_token`
            // assembles the segment itself, trimming each token and pushing a
            // space before every non-punctuation one. A word therefore never
            // leaves one of these finals half-written — if the vendor ever
            // splits one, this adapter glues it with a space at ingest, which is
            // a defect on the other side of the same problem and is tracked in
            // LUM-0227 rather than papered over here.
            continues_previous_word: false,
        });
        // The engine resolves the diarization tag — native `S{n}` or the
        // enrollment wire label (`lumen-{pid}`) Speechmatics substitutes on
        // biometrically matched words — through its alias index, so one wire
        // label can never collapse multiple voices into a single row. It also
        // clears the active-partial marker: the in-flight utterance just
        // closed into a committed segment.
        let (row, is_new_speaker) = buf.push_final_segment_with_turn_evidence(
            start_ms,
            end_ms,
            text.clone(),
            Some(lang.clone()),
            confidence,
            speaker_label.as_deref(),
            lexical_evidence,
            turn_evidence.as_ref(),
        );
        // Cross-session recognition: when Speechmatics echoes an enrollment
        // wire label on the word stream, apply the enrolled name. The engine
        // still refuses a second cluster claiming the same profile.
        let mut speaker_meta_changed = is_new_speaker;
        // A wire-label recognition here can REASSIGN this label's already-committed
        // rows to the enrolled speaker (a merge/heal), distinct from `is_new_speaker`
        // (a brand-new cluster on this final, nothing to heal).
        let healed =
            try_apply_wire_label_name_in_epoch(db, buf, speaker_label.as_deref(), vendor_epoch);
        if healed {
            speaker_meta_changed = true;
        }
        if speaker_meta_changed {
            let _ = emit_ordered_lossless(
                app,
                Some(buf.as_ref()),
                "speaker-updated",
                meeting_id.to_string(),
            );
            // `speaker-updated` is suppressed while live; a recognition merge must
            // also fire `speaker-heal` so the mislabeled prior rows heal live and
            // not only after stop (LUM-0091/0101, iter62).
            if healed {
                let _ = emit_ordered_lossless(
                    app,
                    Some(buf.as_ref()),
                    "speaker-heal",
                    meeting_id.to_string(),
                );
            }
        }
        let owner_id = row.speaker_id.clone();
        let owner_provenance = Some(super::live_common::bounded_owner_provenance(
            owner_id.as_deref(),
            row.speaker_update_reason.as_deref(),
        ));
        let assignment_reason = row
            .turn_key
            .as_deref()
            .and_then(|key| buf.turn_assignment_reason_for_key(key))
            .map(str::to_string);
        let provider_turn_token = vendor_epoch
            .and_then(|epoch| buf.provider_turn_evidence_token(epoch, speaker_label.as_deref()));
        let _ = emit_ordered_lossless(
            app,
            Some(buf.as_ref()),
            "transcript-segment",
            TranscriptSegmentEvent {
                id: row.id,
                meeting_id: meeting_id.to_string(),
                start_ms,
                end_ms,
                text,
                language: lang,
                speaker_id: row.speaker_id,
                turn_key: row.turn_key,
                presentation: row.presentation,
                owner_id,
                owner_provenance,
                assignment_reason,
                provider_turn_token,
                local_candidate_id,
                local_candidate_result,
                server_emitted_at_ms: wall_clock_ms(),
            },
        );
        return;
    }

    // Use the streaming insert variants so we don't run the O(N)
    // `refresh_meeting_search_row` per segment. The stop-finalize thread
    // rebuilds the FTS row exactly once after `finish_meeting`, which is
    // when search becomes useful for this meeting anyway.
    match db.insert_transcript_segment_streaming_no_sync(
        meeting_id,
        start_ms,
        end_ms,
        &text,
        Some(&lang),
        None,
    ) {
        Ok(mut row) => {
            if let Some(label) = speaker_label {
                if let Ok((speaker, is_new)) =
                    db.upsert_speaker_by_label_streaming(meeting_id, &label)
                {
                    let _ = db.assign_speaker_to_segment(&row.id, &speaker.id, "speechmatics_live");
                    row.speaker_id = Some(speaker.id);
                    // Only fan a `speaker-updated` UI event when a brand-new
                    // speaker row was created. The per-segment speaker
                    // assignment itself rides on the `transcript-segment`
                    // event below (its `speaker_id` is populated), so the
                    // frontend doesn't need a separate kick to refresh.
                    // Emitting on every existing-speaker hit was forcing
                    // `useSpeakers` to re-fetch ~once per Speechmatics
                    // `max_delay` (~0.7 s), which on Windows WebView2
                    // re-rasterised the glass-wrapped transcript section
                    // and the user saw it as a periodic gray blink.
                    if is_new {
                        let _ = emit_ordered_lossless(
                            app,
                            None,
                            "speaker-updated",
                            meeting_id.to_string(),
                        );
                    }
                }
            }
            let _ = emit_ordered_lossless(
                app,
                None,
                "transcript-segment",
                TranscriptSegmentEvent {
                    id: row.id,
                    meeting_id: meeting_id.to_string(),
                    start_ms,
                    end_ms,
                    text,
                    language: lang,
                    speaker_id: row.speaker_id,
                    turn_key: None,
                    presentation: None,
                    owner_id: None,
                    owner_provenance: None,
                    assignment_reason: None,
                    provider_turn_token: None,
                    local_candidate_id: None,
                    local_candidate_result: None,
                    server_emitted_at_ms: wall_clock_ms(),
                },
            );
        }
        Err(e) => log::warn!(
            "[lumen] insert_transcript_segment: {}",
            crate::observability::redact::redact_pii(&e.to_string())
        ),
    }
}

fn diarization_label_from_partial(v: &Value) -> Option<String> {
    // Use the **last** word's diarization tag — on speaker turn boundaries
    // Speechmatics often keeps the outgoing speaker on early words in the
    // partial while the newest words already carry the incoming label.
    v["results"]
        .as_array()?
        .iter()
        .filter(|w| w.get("type").and_then(|t| t.as_str()) == Some("word"))
        .filter_map(|w| w["alternatives"][0]["speaker"].as_str())
        .rfind(|s| !s.is_empty())
        .map(str::to_string)
}

fn diarization_label_from_final(v: &Value) -> Option<String> {
    dominant_diarization_label(v).or_else(|| diarization_label_from_partial(v))
}

/// True when the final carries at least one `type == "word"` result. A final
/// with only punctuation results has no speech and no diarization label.
fn final_has_word_results(v: &Value) -> bool {
    v["results"].as_array().is_some_and(|r| {
        r.iter()
            .any(|w| w.get("type").and_then(|t| t.as_str()) == Some("word"))
    })
}

fn dominant_diarization_label(v: &Value) -> Option<String> {
    let words: Vec<WordSpeakerSpan> = v["results"]
        .as_array()?
        .iter()
        .filter(|w| w.get("type").and_then(|t| t.as_str()) == Some("word"))
        .filter_map(word_speaker_span)
        .collect();

    dominant_label_from_word_spans(&words)
}

#[derive(Debug, Clone)]
struct WordSpeakerSpan {
    label: String,
    start_s: Option<f64>,
    end_s: Option<f64>,
}

/// A contiguous run of Speechmatics words belonging to one diarization label.
/// Punctuation has no diarization label of its own, so it is attached to the
/// preceding word run. These spans are used only when a provider message
/// really crosses a speaker boundary; otherwise the vendor's transcript text
/// remains the canonical rendering.
#[derive(Debug, Clone)]
struct SpeakerTextSpan {
    speaker_label: Option<String>,
    start_ms: i64,
    end_ms: i64,
    text: String,
    language: String,
    word_count: usize,
    confidence_sum: f64,
    confidence_count: usize,
    lexical_evidence: Vec<crate::db::TranscriptLexicalEvidenceJson>,
}

impl SpeakerTextSpan {
    fn confidence(&self) -> Option<f64> {
        super::live_common::mean_provider_confidence(self.confidence_sum, self.confidence_count)
    }
}

fn append_speechmatics_token(text: &mut String, token: &str, is_punctuation: bool) {
    let token = token.trim();
    if token.is_empty() {
        return;
    }
    if !text.is_empty() && !is_punctuation {
        text.push(' ');
    }
    text.push_str(token);
}

/// Preserve every word and the provider's speaker boundaries. Missing labels
/// form neutral spans; neither adjacent speech nor a pause identifies them.
/// Punctuation stays with its preceding word, or prefixes the first word when
/// it arrives before any speech.
fn contiguous_speaker_text_spans(v: &Value) -> Vec<SpeakerTextSpan> {
    let Some(results) = v["results"].as_array() else {
        return Vec::new();
    };
    let fallback_start_ms = (v["metadata"]["start_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let fallback_end_ms = (v["metadata"]["end_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let mut spans: Vec<SpeakerTextSpan> = Vec::new();

    for result in results {
        let result_type = result["type"].as_str().unwrap_or("");
        let Some(alt) = result["alternatives"].as_array().and_then(|a| a.first()) else {
            continue;
        };
        let content = alt["content"].as_str().unwrap_or("");
        let start_ms = (pick_word_time_s(result, alt, &["time", "start_time", "start"])
            .unwrap_or(fallback_start_ms as f64 / 1000.0)
            * 1000.0) as i64;
        let end_ms = (pick_word_time_s(result, alt, &["end_time", "end"])
            .unwrap_or(start_ms as f64 / 1000.0)
            * 1000.0) as i64;

        let is_word = result_type == "word";
        if (!is_word && result_type != "punctuation") || content.trim().is_empty() {
            continue;
        }
        let label = is_word
            .then(|| alt["speaker"].as_str())
            .flatten()
            .map(str::trim)
            .filter(|label| !label.is_empty());
        let needs_new_span = spans.last().is_none_or(|span| {
            is_word && span.word_count > 0 && span.speaker_label.as_deref() != label
        });
        if needs_new_span {
            spans.push(SpeakerTextSpan {
                speaker_label: label.map(str::to_string),
                start_ms,
                end_ms: end_ms.max(start_ms),
                text: String::new(),
                language: alt["language"].as_str().unwrap_or("en").to_string(),
                word_count: 0,
                confidence_sum: 0.0,
                confidence_count: 0,
                lexical_evidence: Vec::new(),
            });
        }
        let current = spans.last_mut().expect("nonempty token opens a span");
        if is_word && current.word_count == 0 {
            current.speaker_label = label.map(str::to_string);
            current.language = alt["language"].as_str().unwrap_or("en").to_string();
            // Leading punctuation has no acoustic interval of its own.
            current.start_ms = start_ms;
            current.end_ms = end_ms.max(start_ms);
        }
        append_speechmatics_token(&mut current.text, content, !is_word);
        current.end_ms = current.end_ms.max(end_ms).max(start_ms);
        if is_word {
            current.word_count += 1;
            let confidence = super::live_common::provider_confidence(alt["confidence"].as_f64());
            current
                .lexical_evidence
                .push(crate::db::TranscriptLexicalEvidenceJson {
                    text: content.to_string(),
                    start_ms,
                    end_ms: end_ms.max(start_ms),
                    score: confidence,
                });
            if let Some(confidence) = confidence {
                current.confidence_sum += confidence;
                current.confidence_count += 1;
            }
        }
    }

    spans.retain(|span| !span.text.trim().is_empty());
    for span in &mut spans {
        if span.end_ms < span.start_ms {
            span.end_ms = span.start_ms;
        }
        if span.start_ms == 0 && span.end_ms == 0 {
            span.start_ms = fallback_start_ms;
            span.end_ms = fallback_end_ms.max(fallback_start_ms);
        }
    }
    spans
}

// LUM-0133 negative result, kept as a warning rather than code.
//
// Sub-splitting a single-vendor-label final by LOCAL acoustic owner per word —
// the symmetric equivalent of what the ElevenLabs adapter does — was implemented
// behind a bounded guard (2..=4 spans, every span carrying words) and measured on
// the registered three-reader fixture. It made the product WORSE, so it was
// reverted:
//
//   terminal WER/CER 0.0253/0.0114 -> 0.0823/0.0712
//   persisted words  158 -> 148 (text silently lost)
//   speakers         4 -> 5, with real turns fragmented mid-sentence
//
// Two mechanisms. Words whose lookup returns `None` have no span to append to
// and vanish, because the span builder only appends to `spans.last_mut()`. And
// the acoustic timeline's ~1.2 s resolution floor means a mid-utterance lookup is
// simply not trustworthy enough to cut a turn on. Any future attempt must first
// prove, on a model-free harness, that it preserves the word count exactly and
// does not fragment single-speaker finals.

fn mean_word_confidence(v: &Value) -> Option<f64> {
    let mut sum = 0.0;
    let mut count = 0usize;
    for result in v["results"].as_array().into_iter().flatten() {
        if result["type"].as_str() != Some("word") {
            continue;
        }
        let confidence = result["alternatives"]
            .as_array()
            .and_then(|alternatives| alternatives.first())
            .and_then(|alternative| {
                super::live_common::provider_confidence(alternative["confidence"].as_f64())
            });
        if let Some(confidence) = confidence {
            sum += confidence;
            count += 1;
        }
    }
    super::live_common::mean_provider_confidence(sum, count)
}

fn lexical_evidence_from_results(v: &Value) -> Vec<crate::db::TranscriptLexicalEvidenceJson> {
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|result| result["type"].as_str() == Some("word"))
        .filter_map(|result| {
            let alternative = result["alternatives"].as_array()?.first()?;
            let raw = alternative["content"].as_str()?;
            // LUM-0131: defensive parity with the other live adapters.
            if super::live_common::is_provider_control_token(raw) {
                return None;
            }
            let text = raw.to_string();
            let start_ms = (pick_word_time_s(
                result,
                alternative,
                &["time", "start_time", "start"],
            )? * 1_000.0) as i64;
            let end_ms =
                (pick_word_time_s(result, alternative, &["end_time", "end"])? * 1_000.0) as i64;
            Some(crate::db::TranscriptLexicalEvidenceJson {
                text,
                start_ms,
                end_ms: end_ms.max(start_ms),
                score: super::live_common::provider_confidence(alternative["confidence"].as_f64()),
            })
        })
        .collect()
}

fn word_speaker_span(w: &Value) -> Option<WordSpeakerSpan> {
    let alt0 = w.get("alternatives")?.as_array()?.first()?;
    let label = alt0.get("speaker")?.as_str()?.trim();
    if label.is_empty() {
        return None;
    }
    let start_s = pick_word_time_s(w, alt0, &["time", "start_time", "start"]);
    let end_s = pick_word_time_s(w, alt0, &["end_time", "end"]);
    Some(WordSpeakerSpan {
        label: label.to_string(),
        start_s,
        end_s,
    })
}

fn pick_word_time_s(word: &Value, alt: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| word.get(*k).and_then(Value::as_f64))
        .or_else(|| {
            keys.iter()
                .find_map(|k| alt.get(*k).and_then(Value::as_f64))
        })
        .filter(|v| v.is_finite())
}

fn dominant_label_from_word_spans(words: &[WordSpeakerSpan]) -> Option<String> {
    use std::collections::HashMap;

    let mut order: Vec<String> = Vec::new();
    let mut scores: HashMap<String, f64> = HashMap::new();
    let mut last_label: Option<&str> = None;
    let mut last_end_s: Option<f64> = None;

    for word in words {
        if !scores.contains_key(&word.label) {
            order.push(word.label.clone());
        }

        let mut weight = match (word.start_s, word.end_s) {
            (Some(start), Some(end)) if end > start => (end - start).clamp(0.01, 3.0),
            _ => 1.0,
        };

        // When timings are absent on the first word of a new label run, borrow
        // the gap from the previous word end if it is sensible. Otherwise fall
        // back to a single-word vote.
        if weight == 1.0 {
            if let (Some(prev_end), Some(end)) = (last_end_s, word.end_s) {
                if end > prev_end {
                    weight = (end - prev_end).clamp(0.01, 3.0);
                }
            }
        }

        *scores.entry(word.label.clone()).or_insert(0.0) += weight;
        last_label = Some(word.label.as_str());
        last_end_s = word.end_s.or(word.start_s).or(last_end_s);
    }

    if scores.is_empty() {
        return None;
    }

    let last_label = last_label?;
    let (winner, _) = order
        .iter()
        .filter_map(|label| scores.get(label).map(|score| (label.as_str(), *score)))
        .max_by(|(label_a, score_a), (label_b, score_b)| {
            score_a
                .partial_cmp(score_b)
                .unwrap_or(std::cmp::Ordering::Equal)
                // Stable tie-breaker: prefer the later speaker at a genuine
                // handoff, but only when the whole segment is otherwise tied.
                .then_with(|| {
                    if *label_a == last_label && *label_b != last_label {
                        std::cmp::Ordering::Greater
                    } else if *label_b == last_label && *label_a != last_label {
                        std::cmp::Ordering::Less
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
        })?;

    Some(winner.to_string())
}

/// Map a partial's diarization label to a live-buffer speaker UUID, creating
/// the cluster if needed and applying wire-label enrollment naming. Marks the
/// cluster as the active talker so the speaker row shows it immediately,
/// before its first final commits.
#[cfg(test)]
fn resolve_live_partial_speaker_id(
    db: &DbHandle,
    buf: &LiveTranscriptBuffer,
    raw_label: &str,
) -> (Option<String>, bool) {
    resolve_live_partial_speaker_id_in_epoch(db, buf, raw_label, None)
}

fn resolve_live_partial_speaker_id_in_epoch(
    db: &DbHandle,
    buf: &LiveTranscriptBuffer,
    raw_label: &str,
    vendor_epoch: Option<&VendorEpoch>,
) -> (Option<String>, bool) {
    // In local-first mode the provider is transcription-only authority. A
    // partial arrives before acoustic attribution and must not materialize a
    // parallel S1/S2 cluster: doing so leaves unused phantom rows in storage
    // and can briefly inflate the live speaker count. The final/embedding path
    // will attach the caption to the local A{n} cluster once evidence exists.
    if buf.local_first() {
        return (None, false);
    }
    let Some(identity_label) =
        LiveTranscriptBuffer::vendor_identity_label(vendor_epoch, Some(raw_label))
    else {
        return (None, false);
    };
    let Some(resolved) = buf.observe_partial_label(&identity_label) else {
        return (None, false);
    };
    let mut meta_changed = resolved.created;
    if try_apply_wire_label_name_in_epoch(db, buf, Some(raw_label), vendor_epoch) {
        meta_changed = true;
    }
    // Re-resolve after recognition: a collision merge may have folded this
    // cluster into the canonical one, and per-line corrections re-point the
    // alias — either way the alias index is authoritative.
    let speaker_id = buf
        .speaker_id_by_label(&identity_label)
        .or(Some(resolved.cluster_id));
    (speaker_id, meta_changed)
}

/// Apply an enrollment wire label to the live cluster when recognition gates pass.
#[cfg(test)]
fn try_apply_wire_label_name_on_final(
    db: &DbHandle,
    buf: &LiveTranscriptBuffer,
    raw_speaker_label: Option<&str>,
) -> bool {
    try_apply_wire_label_name_in_epoch(db, buf, raw_speaker_label, None)
}

fn try_apply_wire_label_name_in_epoch(
    db: &DbHandle,
    buf: &LiveTranscriptBuffer,
    raw_speaker_label: Option<&str>,
    vendor_epoch: Option<&VendorEpoch>,
) -> bool {
    let Some(raw) = raw_speaker_label else {
        return false;
    };
    let Some(profile_id) = parse_enrollment_wire_label(raw) else {
        return false;
    };
    let Some(identity_label) = LiveTranscriptBuffer::vendor_identity_label(vendor_epoch, Some(raw))
    else {
        return false;
    };
    let raw = identity_label.as_str();
    // Steady-state fast paths — partials arrive several times per second and
    // must not pay 2-3 DB queries once the outcome is already decided: the
    // cluster is already linked to this profile with no contender (the
    // recognition would no-op; a contending cluster must still fall through
    // so the collision merge can fold the duplicate), or the label resolves
    // to a user-touched cluster (manual is terminal — the engine would
    // refuse anyway).
    if buf.voice_profile_id_for_label(raw).as_deref() == Some(profile_id)
        && !buf.voice_profile_linked_to_other_cluster(raw, profile_id)
    {
        return false;
    }
    if buf.label_resolves_to_manual(raw) {
        return false;
    }
    let Ok(Some(name)) = db.voice_profile_display_name(profile_id) else {
        return false;
    };
    if !wire_label_recognition_allowed(db, profile_id, &[]) {
        return false;
    }
    buf.apply_voice_profile_recognition_for_label(
        raw,
        profile_id,
        &name,
        RecognitionSource::WireEcho,
    )
}

fn emit_partial<R: tauri::Runtime>(
    v: &Value,
    meeting_id: &str,
    db: &DbHandle,
    app: &tauri::AppHandle<R>,
    live_buffer: Option<&Arc<LiveTranscriptBuffer>>,
    vendor_epoch: Option<&VendorEpoch>,
) {
    let meta = &v["metadata"];
    let mut start_ms = (meta["start_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let mut end_ms = (meta["end_time"].as_f64().unwrap_or(0.0) * 1000.0) as i64;
    let mut text = meta["transcript"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return;
    }

    let first_word = v["results"]
        .as_array()
        .and_then(|r| r.iter().find(|w| w["type"] == "word"));
    let mut lang = first_word
        .and_then(|w| w["alternatives"][0]["language"].as_str())
        .unwrap_or("en")
        .to_string();
    let mut partial_label = diarization_label_from_partial(v);

    // A partial can contain the old speaker's tail plus the new speaker's
    // in-flight words. Displaying the full provider hypothesis under the last
    // word's label makes captions appear to jump between people. Once there is
    // a real handoff, render only the incoming contiguous span; its preceding
    // counterpart remains on the already-stable live/final row.
    let split_spans = contiguous_speaker_text_spans(v);
    let latest_label = split_spans
        .iter()
        .rev()
        .find_map(|span| span.speaker_label.as_deref());
    let incoming_start = latest_label.and_then(|latest| {
        split_spans
            .iter()
            .rposition(|span| {
                span.speaker_label
                    .as_deref()
                    .is_some_and(|label| label != latest)
            })
            .map(|index| index + 1)
    });
    let incoming = &split_spans[incoming_start.unwrap_or(0)..];
    if let Some(first) = incoming.first() {
        if incoming_start.is_some() {
            start_ms = first.start_ms;
            end_ms = incoming.last().expect("nonempty incoming spans").end_ms;
            text = incoming
                .iter()
                .map(|span| span.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            lang = first.language.clone();
        }
        // A missing label cannot establish a handoff or inherit a neighbour's
        // provider token. Keep those words visible with neutral attribution.
        partial_label = if incoming
            .iter()
            .all(|span| span.speaker_label.as_deref() == latest_label)
        {
            latest_label.map(str::to_string)
        } else {
            None
        };
    }
    partial_label = LiveTranscriptBuffer::validated_provider_label_for_vendor(
        "speechmatics",
        partial_label.as_deref(),
    )
    .map(str::to_string);
    if let (Some(buf), Some(epoch)) = (live_buffer, vendor_epoch) {
        start_ms = buf.normalize_provider_ms(epoch, start_ms);
        end_ms = buf.normalize_provider_ms(epoch, end_ms);
    }
    let mut speaker_meta_changed = false;
    let speaker_id = match (partial_label.as_deref(), live_buffer) {
        (Some(label), Some(buf)) => {
            let (sid, changed) =
                resolve_live_partial_speaker_id_in_epoch(db, buf, label, vendor_epoch);
            speaker_meta_changed = changed;
            sid
        }
        _ => None,
    };
    if speaker_meta_changed {
        let _ = emit_ordered_lossless(
            app,
            live_buffer.map(Arc::as_ref),
            "speaker-updated",
            meeting_id.to_string(),
        );
    }
    let local_evidence = live_buffer.map(|buf| buf.local_range_evidence(start_ms, end_ms));
    let local_candidate_id = live_buffer.and_then(|buffer| {
        buffer.local_candidate_evidence_token(
            local_evidence
                .as_ref()
                .and_then(|evidence| evidence.candidate_id()),
        )
    });
    let local_candidate_result = local_evidence
        .as_ref()
        .map(|evidence| evidence.candidate_result().to_string());
    let binding = match (live_buffer, vendor_epoch, local_evidence) {
        (Some(buf), Some(epoch), Some(evidence)) => Some(buf.observe_partial_turn(
            epoch,
            start_ms,
            end_ms,
            partial_label.as_deref(),
            evidence,
        )),
        _ => None,
    };
    let owner_id = speaker_id.clone();
    let owner_provenance = Some(super::live_common::bounded_owner_provenance(
        owner_id.as_deref(),
        None,
    ));
    let provider_turn_token = match (live_buffer, vendor_epoch) {
        (Some(buffer), Some(epoch)) => {
            buffer.provider_turn_evidence_token(epoch, partial_label.as_deref())
        }
        _ => None,
    };
    let turn_key = binding
        .as_ref()
        .and_then(|binding| binding.turn_key.clone());
    let assignment_reason = binding
        .as_ref()
        .map(|binding| binding.assignment_reason.as_str().to_string());
    let payload = TranscriptPartialEvent {
        meeting_id: meeting_id.to_string(),
        start_ms,
        end_ms,
        text,
        language: lang,
        speaker_id,
        turn_key: turn_key.clone(),
        owner_id,
        owner_provenance,
        assignment_reason,
        provider_turn_token,
        local_candidate_id,
        local_candidate_result,
        server_emitted_at_ms: wall_clock_ms(),
    };
    let _ = emit_ordered_partial(
        app,
        live_buffer.map(Arc::as_ref),
        "transcript-partial",
        turn_key.as_deref(),
        payload,
    );
}

/// Convert resampled-to-16 kHz f32 PCM to little-endian i16 bytes for the wire.
fn pcm_to_bytes(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|&s| {
            let i = (s * 32767.0).clamp(-32768.0, 32767.0) as i16;
            i.to_le_bytes()
        })
        .collect()
}

/// Encode a mixer frame to 16 kHz little-endian PCM bytes for Speechmatics.
///
/// The mixer stores at 48 kHz for playback quality
/// ([`crate::audio::mixer::MIXED_RATE`]); we downsample on the way out so
/// Speechmatics still receives its expected 16 kHz wire format. The branch
/// keeps the no-resample fast path available in case the mixer rate ever
/// matches Speechmatics' wire rate again.
fn encode_frame_bytes(samples: &[i16], native_rate: u32) -> Vec<u8> {
    if native_rate == 16_000 {
        return pcm_i16_to_bytes(samples);
    }
    pcm_to_bytes(&crate::audio::resample_to_16k(samples, native_rate))
}

fn pcm_i16_to_bytes(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize as TestAtomicUsize, Ordering as TestOrdering};
    use std::sync::Mutex as TestMutex;
    use tauri::Listener;

    #[expect(
        clippy::result_large_err,
        reason = "tokio-tungstenite's header callback owns the fixed handshake response type"
    )]
    async fn run_reconnect_speechmatics_server(
        listener: tokio::net::TcpListener,
        seen_tokens: Arc<TestMutex<Vec<String>>>,
        third_connected: tokio::sync::oneshot::Sender<()>,
    ) {
        let mut third_connected = Some(third_connected);
        for leg in 0..3 {
            let (stream, _) = listener.accept().await.expect("accept mock Speechmatics");
            let seen = Arc::clone(&seen_tokens);
            let mut socket = tokio_tungstenite::accept_hdr_async(
                stream,
                move |request: &tokio_tungstenite::tungstenite::handshake::server::Request,
                      response: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    let token = request
                        .headers()
                        .get(AUTHORIZATION)
                        .and_then(|header| header.to_str().ok())
                        .unwrap_or_default()
                        .trim_start_matches("Bearer ")
                        .to_string();
                    seen.lock().unwrap().push(token);
                    Ok(response)
                },
            )
            .await
            .expect("upgrade mock Speechmatics");

            let start = socket.next().await.expect("StartRecognition frame");
            assert!(
                matches!(start, Ok(Message::Text(ref text)) if text.contains("StartRecognition"))
            );
            socket
                .send(Message::Text(
                    json!({ "message": "RecognitionStarted" }).to_string(),
                ))
                .await
                .expect("RecognitionStarted");

            if leg < 2 {
                drop(socket);
                continue;
            }

            if let Some(signal) = third_connected.take() {
                let _ = signal.send(());
            }
            while let Some(message) = socket.next().await {
                match message {
                    Ok(Message::Text(text)) if text.contains("EndOfStream") => {
                        socket
                            .send(Message::Text(
                                json!({ "message": "EndOfTranscript" }).to_string(),
                            ))
                            .await
                            .expect("EndOfTranscript");
                        break;
                    }
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
        }
    }

    /// LUM-0338: refuse the first connection with Speechmatics' own
    /// `quota_exceeded` error, accept the second and close it cleanly after
    /// `RecognitionStarted`, then tell how long after that close the third came.
    async fn run_capacity_then_clean_close_server(
        listener: tokio::net::TcpListener,
        reopened: tokio::sync::oneshot::Sender<Duration>,
    ) {
        let mut closed_at: Option<std::time::Instant> = None;
        let mut reopened = Some(reopened);
        for leg in 0..3 {
            let (stream, _) = listener.accept().await.expect("accept mock Speechmatics");
            if leg == 2 {
                if let (Some(signal), Some(at)) = (reopened.take(), closed_at) {
                    let _ = signal.send(at.elapsed());
                }
            }
            let mut socket = tokio_tungstenite::accept_async(stream)
                .await
                .expect("upgrade mock Speechmatics");
            let start = socket.next().await.expect("StartRecognition frame");
            assert!(
                matches!(start, Ok(Message::Text(ref text)) if text.contains("StartRecognition"))
            );
            if leg == 0 {
                socket
                    .send(Message::Text(
                        json!({
                            "message": "Error",
                            "type": "quota_exceeded",
                            "reason": "Maximum number of concurrent connections allowed for the contract has been reached"
                        })
                        .to_string(),
                    ))
                    .await
                    .expect("quota_exceeded");
                drop(socket);
                continue;
            }
            socket
                .send(Message::Text(
                    json!({ "message": "RecognitionStarted" }).to_string(),
                ))
                .await
                .expect("RecognitionStarted");
            if leg == 1 {
                socket.close(None).await.expect("close cleanly");
                closed_at = Some(std::time::Instant::now());
                while let Some(Ok(_)) = socket.next().await {}
                continue;
            }
            while let Some(message) = socket.next().await {
                match message {
                    Ok(Message::Text(text)) if text.contains("EndOfStream") => {
                        let _ = socket
                            .send(Message::Text(
                                json!({ "message": "EndOfTranscript" }).to_string(),
                            ))
                            .await;
                        break;
                    }
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
        }
    }

    /// LUM-0338: after a capacity refusal, a connection that ends cleanly is
    /// followed by the ordinary wait. The loop used to remember the refusal and
    /// wait the capacity time again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_clean_close_after_a_capacity_refusal_waits_the_ordinary_time() {
        let vendor_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let vendor_url = format!(
            "ws://127.0.0.1:{}",
            vendor_listener.local_addr().unwrap().port()
        );
        let (reopened_tx, reopened_rx) = tokio::sync::oneshot::channel();
        let vendor = tokio::spawn(run_capacity_then_clean_close_server(
            vendor_listener,
            reopened_tx,
        ));

        let ring = Arc::new(AudioRingBuffer::new());
        let app = tauri::test::mock_app();
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("synthetic-meeting").unwrap();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let stop = tokio::spawn(async move {
            let waited = reopened_rx.await.ok();
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = stop_tx.send(());
            waited
        });
        let result = tokio::time::timeout(
            Duration::from_secs(60),
            stream_with_reconnect(
                "synthetic-key".into(),
                Some(vendor_url),
                crate::cloud::types::LiveCredentialRenewal::Reusable,
                app.handle().clone(),
                "synthetic-meeting".into(),
                ring,
                16_000,
                Some("en".into()),
                "eu1".into(),
                "enhanced".into(),
                0.7,
                "fixed".into(),
                0.82,
                8,
                default_uplink(),
                db,
                None,
                stop_rx,
            ),
        )
        .await
        .expect("Speechmatics reconnect timed out");
        let waited = stop.await.unwrap();
        vendor.abort();

        assert!(result.is_ok(), "stream failed: {result:?}");
        let waited = waited.expect("the third connection was never opened");
        let capacity_wait =
            Duration::from_millis(crate::transcription::live_common::CAPACITY_MIN_BACKOFF_MS);
        assert!(
            waited < capacity_wait / 2,
            "the connection after a clean close was opened {waited:?} later; that is the capacity wait ({capacity_wait:?}), remembered from an earlier refusal"
        );
    }

    /// LUM-0338: a key Speechmatics refuses ends the stream at once. Its
    /// `not_authorised` reason, word for word from its reference, holds none of
    /// the words the app reads as a bad key, so the type has to reach the text:
    /// without it the app retried a refused key about forty times. Refused once
    /// during the handshake and once after `RecognitionStarted`; neither may be
    /// followed by a second connection.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_key_speechmatics_refuses_ends_the_stream_at_once() {
        for after_start in [false, true] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let vendor_url = format!("ws://127.0.0.1:{}", listener.local_addr().unwrap().port());
            let connections = Arc::new(TestAtomicUsize::new(0));
            let counted = Arc::clone(&connections);
            let vendor = tokio::spawn(async move {
                loop {
                    let (stream, _) = listener.accept().await.expect("accept mock Speechmatics");
                    counted.fetch_add(1, TestOrdering::SeqCst);
                    let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
                        continue;
                    };
                    let _ = socket.next().await;
                    if after_start {
                        let _ = socket
                            .send(Message::Text(
                                json!({ "message": "RecognitionStarted" }).to_string(),
                            ))
                            .await;
                    }
                    let _ = socket
                        .send(Message::Text(
                            json!({
                                "message": "Error",
                                "type": "not_authorised",
                                "reason": "User was not recognised, or the API key provided is not valid."
                            })
                            .to_string(),
                        ))
                        .await;
                    drop(socket);
                }
            });

            let ring = Arc::new(AudioRingBuffer::new());
            let app = tauri::test::mock_app();
            let db = Arc::new(DbHandle::open_in_memory().unwrap());
            db.insert_meeting("synthetic-meeting").unwrap();
            let (_stop_tx, stop_rx) = std::sync::mpsc::channel();
            let result = tokio::time::timeout(
                Duration::from_secs(20),
                stream_with_reconnect(
                    "synthetic-key".into(),
                    Some(vendor_url),
                    crate::cloud::types::LiveCredentialRenewal::Reusable,
                    app.handle().clone(),
                    "synthetic-meeting".into(),
                    ring,
                    16_000,
                    Some("en".into()),
                    "eu1".into(),
                    "enhanced".into(),
                    0.7,
                    "fixed".into(),
                    0.82,
                    8,
                    default_uplink(),
                    db,
                    None,
                    stop_rx,
                ),
            )
            .await
            .expect("a refused key must end the stream, not keep it retrying");
            // Time for a second connection to arrive, were one coming.
            tokio::time::sleep(Duration::from_millis(1_500)).await;
            vendor.abort();

            let err = result.expect_err("a refused key ends the stream with an error");
            assert!(err.contains("not_authorised"), "{after_start}: {err}");
            assert_eq!(
                connections.load(TestOrdering::SeqCst),
                1,
                "{after_start}: a refused key was tried again"
            );
        }
    }

    fn run_reconnect_token_api(
        listener: std::net::TcpListener,
        hits: Arc<TestAtomicUsize>,
        wss_url: String,
    ) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            for ordinal in 1..=2 {
                let (mut stream, _) = listener.accept().expect("accept mock API");
                let mut request = [0_u8; 4096];
                let _ = stream.read(&mut request);
                hits.fetch_add(1, TestOrdering::SeqCst);
                let token = format!("fresh-managed-token-{ordinal}");
                let body = json!({
                    "sessionId": "synthetic-meeting",
                    "token": token,
                    "wssUrl": wss_url,
                    "expiresAtMs": 9_999_999_999_999_i64,
                    "region": "eu1",
                    "minutesRemaining": 100,
                    "warn": false,
                    "grant": {
                        "mode": "direct",
                        "vendor": "speechmatics",
                        "token": token,
                        "wssUrl": wss_url,
                        "expiresAtMs": 9_999_999_999_999_i64
                    }
                })
                .to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream
                    .write_all(response.as_bytes())
                    .expect("mock API response");
            }
        })
    }

    #[expect(
        clippy::result_large_err,
        reason = "tokio-tungstenite's header callback owns the fixed handshake response type"
    )]
    async fn run_drop_then_observe_no_reconnect_server(
        listener: tokio::net::TcpListener,
        connections: Arc<TestAtomicUsize>,
    ) {
        let (stream, _) = listener
            .accept()
            .await
            .expect("accept first Speechmatics socket");
        connections.fetch_add(1, TestOrdering::SeqCst);
        let mut socket = tokio_tungstenite::accept_hdr_async(
            stream,
            |_request: &tokio_tungstenite::tungstenite::handshake::server::Request,
             response: tokio_tungstenite::tungstenite::handshake::server::Response| {
                Ok(response)
            },
        )
        .await
        .expect("upgrade first Speechmatics socket");
        let start = socket.next().await.expect("StartRecognition frame");
        assert!(matches!(
            start,
            Ok(Message::Text(ref text)) if text.contains("StartRecognition")
        ));
        socket
            .send(Message::Text(
                json!({ "message": "RecognitionStarted" }).to_string(),
            ))
            .await
            .expect("RecognitionStarted");
        drop(socket);

        if tokio::time::timeout(Duration::from_secs(1), listener.accept())
            .await
            .is_ok()
        {
            connections.fetch_add(1, TestOrdering::SeqCst);
        }
    }

    fn run_stalled_token_api(
        listener: std::net::TcpListener,
        hits: Arc<TestAtomicUsize>,
        accepted: tokio::sync::oneshot::Sender<()>,
        disconnected: tokio::sync::oneshot::Sender<bool>,
    ) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept stalled mock API");
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .expect("set stalled API read timeout");
            let mut request = [0_u8; 4096];
            let _ = stream.read(&mut request);
            hits.fetch_add(1, TestOrdering::SeqCst);
            accepted.send(()).expect("announce stalled request");

            let mut closed = false;
            loop {
                match stream.read(&mut request) {
                    Ok(0) => {
                        closed = true;
                        break;
                    }
                    Ok(_) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                    {
                        break;
                    }
                    Err(_) => {
                        closed = true;
                        break;
                    }
                }
            }
            disconnected.send(closed).expect("report request ownership");
        })
    }

    fn direct_speechmatics_grant(token: &str) -> crate::cloud::types::SessionTokenResponse {
        let wss_url = "wss://eu.rt.speechmatics.com/v2".to_string();
        crate::cloud::types::SessionTokenResponse {
            session_id: "synthetic-session".into(),
            token: token.into(),
            wss_url: wss_url.clone(),
            expires_at_ms: 60_000,
            region: "eu1".into(),
            minutes_remaining: 100,
            warn: false,
            grant: Some(crate::cloud::types::LiveGrant::Direct {
                vendor: "speechmatics".into(),
                token: token.into(),
                wss_url,
                expires_at_ms: 60_000,
            }),
        }
    }

    #[test]
    fn managed_speechmatics_reconnect_after_grant_expiry_remints_before_handshake() {
        let renewal = crate::cloud::types::LiveCredentialRenewal::Managed {
            meeting_id: "synthetic-meeting".into(),
        };
        let calls = Cell::new(0_u32);
        let mint = |meeting_id: &str| {
            assert_eq!(meeting_id, "synthetic-meeting");
            let next = calls.get() + 1;
            calls.set(next);
            Ok(direct_speechmatics_grant(&format!("fresh-token-{next}")))
        };

        let first = fresh_speechmatics_reconnect_credential(&renewal, &mint)
            .expect("first reconnect remint")
            .expect("managed credential");
        let second = fresh_speechmatics_reconnect_credential(&renewal, &mint)
            .expect("second reconnect remint")
            .expect("managed credential");

        assert_eq!(first.token, "fresh-token-1");
        assert_eq!(second.token, "fresh-token-2");
        assert_eq!(calls.get(), 2, "every reconnect must mint exactly once");
    }

    #[tokio::test]
    async fn repeated_managed_remint_failures_exhaust_the_shared_budget_without_extra_call() {
        let renewal = crate::cloud::types::LiveCredentialRenewal::Managed {
            meeting_id: "synthetic-meeting".into(),
        };
        let calls = Arc::new(TestAtomicUsize::new(0));
        let calls_for_mint = Arc::clone(&calls);
        let (_stop_tx, mut stop_signal) = tokio::sync::watch::channel(false);
        let mut budget = ReconnectBudget::new(RECONNECT_MAX_CONSECUTIVE);

        let result = refresh_managed_speechmatics_credential(
            &renewal,
            &mut budget,
            &mut stop_signal,
            move |_| {
                let calls = Arc::clone(&calls_for_mint);
                async move {
                    calls.fetch_add(1, TestOrdering::SeqCst);
                    Err("synthetic remint failure".to_string())
                }
            },
            |_| Duration::ZERO,
        )
        .await;

        assert!(
            result.as_ref().is_err_and(|error| error.contains(&format!(
                "exhausted after {RECONNECT_MAX_CONSECUTIVE} consecutive"
            ))),
            "managed remint failures must exhaust the bounded budget"
        );
        assert!(budget.exhausted());
        assert_eq!(
            calls.load(TestOrdering::SeqCst),
            RECONNECT_MAX_CONSECUTIVE as usize,
            "the last failed mint is terminal; there must be no request after it"
        );
    }

    #[tokio::test]
    async fn stop_cancels_an_in_flight_managed_remint_promptly() {
        let renewal = crate::cloud::types::LiveCredentialRenewal::Managed {
            meeting_id: "synthetic-meeting".into(),
        };
        let (stop_tx, mut stop_signal) = tokio::sync::watch::channel(false);
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let started_tx = Arc::new(TestMutex::new(Some(started_tx)));
        let mut budget = ReconnectBudget::new(RECONNECT_MAX_CONSECUTIVE);

        let refresh = refresh_managed_speechmatics_credential(
            &renewal,
            &mut budget,
            &mut stop_signal,
            move |_| {
                let started_tx = Arc::clone(&started_tx);
                async move {
                    if let Some(started) = started_tx.lock().unwrap().take() {
                        let _ = started.send(());
                    }
                    std::future::pending::<
                        Result<crate::cloud::types::SessionTokenResponse, String>,
                    >()
                    .await
                }
            },
            |_| Duration::ZERO,
        );
        tokio::pin!(refresh);

        tokio::select! {
            _ = &mut refresh => panic!("pending remint returned before stop"),
            started = started_rx => started.expect("remint started"),
        }
        stop_tx.send(true).unwrap();
        let result = tokio::time::timeout(Duration::from_millis(250), refresh)
            .await
            .expect("stop must cancel the remint future promptly")
            .expect("stop is not an error");
        assert!(matches!(result, ManagedCredentialRefresh::Stopped));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[expect(
        clippy::await_holding_lock,
        reason = "the loopback regression serializes process-global debug auth and environment state"
    )]
    #[cfg(debug_assertions)]
    async fn every_managed_socket_reconnect_uses_a_new_speechmatics_credential() {
        let env_guard = crate::sync_util::test_env_lock();
        let _session = crate::sync::supabase_auth::test_session_guard();
        crate::sync::supabase_auth::test_reset_session_and_disk();
        let data_dir = std::env::temp_dir().join(format!(
            "lumen-speechmatics-remint-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&data_dir).unwrap();

        let vendor_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let vendor_url = format!(
            "ws://127.0.0.1:{}",
            vendor_listener.local_addr().unwrap().port()
        );
        let seen_tokens = Arc::new(TestMutex::new(Vec::new()));
        let (third_connected_tx, third_connected_rx) = tokio::sync::oneshot::channel();
        let vendor = tokio::spawn(run_reconnect_speechmatics_server(
            vendor_listener,
            Arc::clone(&seen_tokens),
            third_connected_tx,
        ));

        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_url = format!(
            "http://127.0.0.1:{}",
            api_listener.local_addr().unwrap().port()
        );
        let api_hits = Arc::new(TestAtomicUsize::new(0));
        let api = run_reconnect_token_api(api_listener, Arc::clone(&api_hits), vendor_url.clone());

        // Restored when `_env` drops; see `TestEnvVars`.
        let _env = crate::sync_util::TestEnvVars::set_with_guard(
            &[
                ("LUMEN_TEST_REPLAY", "1".to_string()),
                ("LUMEN_TEST_DATA_DIR", data_dir.display().to_string()),
                ("LUMEN_TEST_API_TOKEN", "synthetic-bearer".to_string()),
                ("LUMEN_TEST_API_USER_ID", "synthetic-user".to_string()),
                ("LUMEN_TEST_API_URL", api_url),
            ],
            env_guard,
        );
        assert!(crate::sync::supabase_auth::seed_debug_api_session_from_env());

        let ring = Arc::new(AudioRingBuffer::new());
        let app = tauri::test::mock_app();
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("synthetic-meeting").unwrap();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let stop = tokio::spawn(async move {
            third_connected_rx.await.expect("third handshake");
            stop_tx.send(()).expect("stop signal");
        });
        let result = tokio::time::timeout(
            Duration::from_secs(15),
            stream_with_reconnect(
                "expired-managed-token".into(),
                Some(vendor_url),
                crate::cloud::types::LiveCredentialRenewal::Managed {
                    meeting_id: "synthetic-meeting".into(),
                },
                app.handle().clone(),
                "synthetic-meeting".into(),
                ring,
                16_000,
                Some("en".into()),
                "eu1".into(),
                "enhanced".into(),
                0.7,
                "fixed".into(),
                0.82,
                8,
                default_uplink(),
                db,
                None,
                stop_rx,
            ),
        )
        .await
        .expect("Speechmatics reconnect timed out");

        stop.await.unwrap();
        vendor.await.unwrap();
        api.join().unwrap();
        crate::sync::supabase_auth::test_reset_session_and_disk();
        std::fs::remove_dir_all(&data_dir).ok();

        assert!(result.is_ok(), "stream failed: {result:?}");
        assert_eq!(
            *seen_tokens.lock().unwrap(),
            vec![
                "expired-managed-token".to_string(),
                "fresh-managed-token-1".to_string(),
                "fresh-managed-token-2".to_string(),
            ]
        );
        assert_eq!(api_hits.load(TestOrdering::SeqCst), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[expect(
        clippy::await_holding_lock,
        reason = "the loopback regression serializes process-global debug auth and environment state"
    )]
    #[cfg(debug_assertions)]
    async fn stop_during_stalled_managed_remint_cancels_http_and_opens_no_next_socket() {
        let env_guard = crate::sync_util::test_env_lock();
        let _session = crate::sync::supabase_auth::test_session_guard();
        crate::sync::supabase_auth::test_reset_session_and_disk();
        let data_dir = std::env::temp_dir().join(format!(
            "lumen-speechmatics-stalled-remint-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&data_dir).unwrap();

        let vendor_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let vendor_url = format!(
            "ws://127.0.0.1:{}",
            vendor_listener.local_addr().unwrap().port()
        );
        let vendor_connections = Arc::new(TestAtomicUsize::new(0));
        let vendor = tokio::spawn(run_drop_then_observe_no_reconnect_server(
            vendor_listener,
            Arc::clone(&vendor_connections),
        ));

        let api_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api_url = format!(
            "http://127.0.0.1:{}",
            api_listener.local_addr().unwrap().port()
        );
        let api_hits = Arc::new(TestAtomicUsize::new(0));
        let (accepted_tx, accepted_rx) = tokio::sync::oneshot::channel();
        let (disconnected_tx, disconnected_rx) = tokio::sync::oneshot::channel();
        let api = run_stalled_token_api(
            api_listener,
            Arc::clone(&api_hits),
            accepted_tx,
            disconnected_tx,
        );

        // Restored when `_env` drops; see `TestEnvVars`.
        let _env = crate::sync_util::TestEnvVars::set_with_guard(
            &[
                ("LUMEN_TEST_REPLAY", "1".to_string()),
                ("LUMEN_TEST_DATA_DIR", data_dir.display().to_string()),
                ("LUMEN_TEST_API_TOKEN", "synthetic-bearer".to_string()),
                ("LUMEN_TEST_API_USER_ID", "synthetic-user".to_string()),
                ("LUMEN_TEST_API_URL", api_url),
            ],
            env_guard,
        );
        assert!(crate::sync::supabase_auth::seed_debug_api_session_from_env());

        let ring = Arc::new(AudioRingBuffer::new());
        let app = tauri::test::mock_app();
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("synthetic-meeting").unwrap();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let stop = tokio::spawn(async move {
            accepted_rx.await.expect("stalled remint accepted");
            let sent_at = std::time::Instant::now();
            stop_tx.send(()).expect("stop signal");
            sent_at
        });
        let result = tokio::time::timeout(
            Duration::from_secs(15),
            stream_with_reconnect(
                "expired-managed-token".into(),
                Some(vendor_url),
                crate::cloud::types::LiveCredentialRenewal::Managed {
                    meeting_id: "synthetic-meeting".into(),
                },
                app.handle().clone(),
                "synthetic-meeting".into(),
                ring,
                16_000,
                Some("en".into()),
                "eu1".into(),
                "enhanced".into(),
                0.7,
                "fixed".into(),
                0.82,
                8,
                default_uplink(),
                db,
                None,
                stop_rx,
            ),
        )
        .await
        .expect("Speechmatics stop timed out");
        let stream_returned_at = std::time::Instant::now();
        let stop_sent_at = stop.await.unwrap();

        let request_closed = tokio::time::timeout(Duration::from_millis(500), disconnected_rx)
            .await
            .expect("cancelled remint must close its HTTP request promptly")
            .expect("stalled API disconnect report");
        vendor.await.unwrap();
        api.join().unwrap();
        crate::sync::supabase_auth::test_reset_session_and_disk();
        std::fs::remove_dir_all(&data_dir).ok();

        assert!(result.is_ok(), "stream failed: {result:?}");
        assert!(
            stream_returned_at.duration_since(stop_sent_at) < Duration::from_millis(500),
            "stream did not return promptly after stop"
        );
        assert!(
            request_closed,
            "stopped async remint left its HTTP request running"
        );
        assert_eq!(api_hits.load(TestOrdering::SeqCst), 1);
        assert_eq!(vendor_connections.load(TestOrdering::SeqCst), 1);
    }

    #[test]
    fn direct_speechmatics_key_stays_reusable_across_reconnects() {
        let calls = Cell::new(0_u32);
        let fresh = fresh_speechmatics_reconnect_credential(
            &crate::cloud::types::LiveCredentialRenewal::Reusable,
            &|_| {
                calls.set(calls.get() + 1);
                Ok(direct_speechmatics_grant("must-not-be-used"))
            },
        )
        .expect("BYO reconnect remains reusable");

        assert!(fresh.is_none());
        assert_eq!(calls.get(), 0, "BYO reconnect must not contact Lumen API");
    }

    #[test]
    fn only_managed_speechmatics_endpoint_selects_reconnect_reminting() {
        assert!(matches!(
            speechmatics_credential_renewal(
                Some("wss://eu.rt.speechmatics.com/v2"),
                "synthetic-meeting"
            ),
            crate::cloud::types::LiveCredentialRenewal::Managed { meeting_id }
                if meeting_id == "synthetic-meeting"
        ));
        assert!(matches!(
            speechmatics_credential_renewal(None, "synthetic-meeting"),
            crate::cloud::types::LiveCredentialRenewal::Reusable
        ));
        assert!(matches!(
            speechmatics_credential_renewal(Some("ws://127.0.0.1:9000/v2"), "synthetic-meeting"),
            crate::cloud::types::LiveCredentialRenewal::Reusable
        ));
    }

    #[test]
    fn local_first_speechmatics_handshake_omits_voice_enrollments_and_get_speakers() {
        let stored = vec![Enrollment {
            label: "lumen-durable-profile-id".into(),
            identifiers: vec!["stored-biometric-identifier".into()],
        }];
        let config = build_speechmatics_diarization_config(false, 0.55, 8, &stored);
        let serialized = config.to_string();

        assert!((config["speaker_sensitivity"].as_f64().unwrap() - 0.55).abs() < 0.000_001);
        assert_eq!(config["prefer_current_speaker"], true);
        assert_eq!(config["max_speakers"], 8);
        assert!(config.get("get_speakers").is_none());
        assert!(config.get("speakers").is_none());
        assert!(!serialized.contains("durable-profile-id"));
        assert!(!serialized.contains("stored-biometric-identifier"));
    }

    #[test]
    fn local_first_policy_never_invokes_the_enrollment_database_loader() {
        let calls = Cell::new(0_u32);
        let enrollments = load_speechmatics_enrollments_for_policy(false, || {
            calls.set(calls.get() + 1);
            Ok(vec![Enrollment {
                label: "must-not-load-durable-profile".into(),
                identifiers: vec!["must-not-load-biometric".into()],
            }])
        })
        .expect("local-first enrollment policy");

        assert!(enrollments.is_empty());
        assert_eq!(
            calls.get(),
            0,
            "local-first must perform zero enrollment DB reads"
        );
    }

    #[test]
    fn consented_enrollment_load_failure_log_is_fixed_and_value_free() {
        let captured = std::cell::RefCell::new(Vec::new());
        let enrollments = load_speechmatics_enrollments_or_empty(
            true,
            || {
                Err(
                    "raw-biometric-identifier durable-profile-id Private Display Name \
                     provider-S7 lumen-wire-label"
                        .to_string(),
                )
            },
            |warning| captured.borrow_mut().push(warning.to_string()),
        );
        assert!(enrollments.is_empty());
        let warning = captured.borrow().join("\n");
        assert!(warning.contains("consented enrollment load"));
        assert!(warning.contains("database operation rejected"));
        for secret in [
            "raw-biometric-identifier",
            "durable-profile-id",
            "Private Display Name",
            "provider-S7",
            "lumen-wire-label",
        ] {
            assert!(
                !warning.contains(secret),
                "enrollment-load warning leaked {secret}: {warning}"
            );
        }

        let source = include_str!("speechmatics.rs");
        let dynamic_error_fragment = concat!("vendor voice hints:", " {error}");
        assert!(
            !source.contains(dynamic_error_fragment),
            "consented enrollment load restored dynamic error interpolation"
        );
    }

    #[test]
    fn failed_identity_persistence_reports_no_linkable_identity_values() {
        let captured = std::cell::RefCell::new(Vec::new());
        let persisted = persist_speechmatics_identity_value(
            "strengthen enrollment",
            || {
                Err::<(), _>(
                    "raw-biometric-identifier durable-profile-id Private Display Name \
                     provider-S7 lumen-wire-label",
                )
            },
            |warning| captured.borrow_mut().push(warning.to_string()),
        );

        assert!(!persisted);
        let warning = captured.borrow().join("\n");
        assert!(warning.contains("strengthen enrollment"));
        assert!(warning.contains("database operation rejected"));
        for secret in [
            "raw-biometric-identifier",
            "durable-profile-id",
            "Private Display Name",
            "provider-S7",
            "lumen-wire-label",
        ] {
            assert!(
                !warning.contains(secret),
                "identity persistence warning leaked {secret}: {warning}"
            );
        }
    }

    #[test]
    fn speechmatics_identity_logs_never_format_linkable_fields() {
        let source = include_str!("speechmatics.rs");
        for raw_log_fragment in [
            concat!("ident", " '{}'"),
            concat!("label", " '{}'"),
            concat!("wire", " '{}'"),
            concat!("for profile", " {}"),
            concat!("for speaker", " {}"),
        ] {
            assert!(
                !source.contains(raw_log_fragment),
                "Speechmatics source restored a linkable identity log fragment"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stalled_real_socket_is_bounded_and_records_drained_audio_loss() {
        let (websocket, vendor) = super::super::socket_test_support::stalling_websocket().await;
        let (ws_tx, _) = websocket.split();
        let rate = 16_000_u32;
        let ring = Arc::new(AudioRingBuffer::new());
        super::super::configure_ring_hard_limit(&ring, rate);
        ring.push(&super::super::socket_test_support::adverse_pcm(30, rate));
        assert_eq!(ring.len(), rate as usize * 10);
        let producer = super::super::socket_test_support::saturate_ring(Arc::clone(&ring), rate);

        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "speechmatics-stall-regression".into(),
        ));
        let (_stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let result = tokio::time::timeout(
            UPLINK_WRITE_TIMEOUT + Duration::from_secs(12),
            send_audio_loop(
                ws_tx,
                Arc::clone(&ring),
                rate,
                default_uplink(),
                Some(Arc::clone(&buffer)),
                stop_rx,
                new_pending_audio(),
            ),
        )
        .await
        .expect("Speechmatics sender exceeded its write bound");
        producer.abort();
        vendor.abort();

        assert!(result.is_err(), "the stalling peer must fail the sender");
        assert!(ring.len() <= rate as usize * 10);
        let evidence = buffer.stream_evidence_snapshot();
        assert!(evidence.dropped_audio_ms > 0, "{evidence:?}");
        assert!(
            evidence
                .degradation_signals
                .iter()
                .any(|signal| signal.starts_with("speechmatics_uplink_")),
            "{evidence:?}"
        );
    }

    #[test]
    fn batch_regions_map_only_to_current_realtime_hosts() {
        assert_eq!(
            realtime_ws_host_for_batch_region("eu2"),
            "eu.rt.speechmatics.com"
        );
        assert_eq!(
            realtime_ws_host_for_batch_region("au1"),
            "global.rt.speechmatics.com"
        );
        for region in ["eu1", "eu2", "us1", "us2", "uk", "au1", "unknown"] {
            assert!(matches!(
                realtime_ws_host_for_batch_region(region),
                "global.rt.speechmatics.com" | "eu.rt.speechmatics.com" | "us.rt.speechmatics.com"
            ));
        }
    }

    #[test]
    fn reconnect_backoff_is_bounded_exponential() {
        assert_eq!(reconnect_backoff_ms(1), 500);
        assert_eq!(reconnect_backoff_ms(2), 1_000);
        assert_eq!(reconnect_backoff_ms(3), 2_000);
        assert_eq!(reconnect_backoff_ms(4), 4_000);
        assert_eq!(reconnect_backoff_ms(5), 8_000);
        assert_eq!(reconnect_backoff_ms(8), 8_000);
    }

    #[test]
    fn startup_audio_is_protected_until_the_first_frame_is_sent() {
        assert!(
            !super::should_apply_uplink_backlog_limits(false),
            "handshake audio must not be trimmed before the first wire frame"
        );
        assert!(
            super::should_apply_uplink_backlog_limits(true),
            "the configured steady-state latency cap resumes after startup"
        );
    }

    fn default_uplink() -> LiveTranscriptUplinkSettings {
        LiveTranscriptUplinkSettings::from_settings(&crate::ipc::settings::Settings::default())
    }

    #[test]
    fn reconnect_partials_and_delayed_prints_keep_their_socket_identity() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let buffer = LiveTranscriptBuffer::new("synthetic-speechmatics-epochs".into());
        let old_epoch = buffer.begin_vendor_epoch("speechmatics");
        let old_id = resolve_live_partial_speaker_id_in_epoch(&db, &buffer, "S1", Some(&old_epoch))
            .0
            .unwrap();
        let profile = db
            .upsert_voice_profile_by_name("Synthetic confirmed voice")
            .unwrap();
        assert!(buffer
            .apply_speaker_name_if_in_buffer(&old_id, "Synthetic confirmed voice")
            .is_some());
        assert!(buffer.apply_voice_profile_link_in_buffer(&old_id, &profile));

        let new_epoch = buffer.begin_vendor_epoch("speechmatics");
        let new_id = resolve_live_partial_speaker_id_in_epoch(&db, &buffer, "S1", Some(&new_epoch))
            .0
            .unwrap();
        assert_ne!(old_id, new_id);
        for (epoch, print) in [
            (&new_epoch, "new-socket-print"),
            (&old_epoch, "old-socket-print"),
        ] {
            apply_speakers_result_to_live_buffer_in_epoch(
                &serde_json::json!({"speakers": [{"label": "S1", "speaker_identifiers": [print]}]}),
                buffer.meeting_id(),
                &db,
                &buffer,
                Some(epoch),
            );
        }
        assert_eq!(
            buffer.pending_identifiers_for_speaker(&old_id),
            vec!["old-socket-print"]
        );
        assert_eq!(
            buffer.pending_identifiers_for_speaker(&new_id),
            vec!["new-socket-print"]
        );
        let new_alias =
            LiveTranscriptBuffer::vendor_identity_label(Some(&new_epoch), Some("S1")).unwrap();
        assert!(buffer.voice_profile_id_for_label(&new_alias).is_none());
        let enrolled = db
            .get_voice_profiles_with_speechmatics_identifiers()
            .unwrap();
        let (_, _, identifiers) = enrolled.iter().find(|(id, _, _)| id == &profile).unwrap();
        assert!(identifiers.contains(&"old-socket-print".to_string()));
        assert!(!identifiers.contains(&"new-socket-print".to_string()));
    }

    #[test]
    fn scoped_wire_echo_keeps_the_same_profile_after_reconnect() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let profile = db
            .upsert_voice_profile_by_name("Synthetic enrolled voice")
            .unwrap();
        mark_profile_manually_confirmed(&db, &profile);
        seed_profile_prints(&db, &profile, gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY);
        let buffer = LiveTranscriptBuffer::new("synthetic-wire-epochs".into());
        let wire = enrollment_wire_label(&profile);
        let first_epoch = buffer.begin_vendor_epoch("speechmatics");
        let first =
            resolve_live_partial_speaker_id_in_epoch(&db, &buffer, &wire, Some(&first_epoch))
                .0
                .unwrap();
        let second_epoch = buffer.begin_vendor_epoch("speechmatics");
        let second =
            resolve_live_partial_speaker_id_in_epoch(&db, &buffer, &wire, Some(&second_epoch))
                .0
                .unwrap();
        assert_eq!(
            first, second,
            "verified biometric recognition may join epoch-local aliases"
        );
        let alias =
            LiveTranscriptBuffer::vendor_identity_label(Some(&second_epoch), Some(&wire)).unwrap();
        assert_eq!(buffer.voice_profile_id_for_label(&alias), Some(profile));
    }

    #[test]
    fn persisted_print_callback_follows_an_epoch_alias_after_a_cluster_merge() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let meeting = "synthetic-merged-alias";
        db.insert_meeting(meeting).unwrap();
        let buffer = LiveTranscriptBuffer::new(meeting.into());
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let alias = LiveTranscriptBuffer::vendor_identity_label(Some(&epoch), Some("S1")).unwrap();
        let survivor = db.insert_speaker(meeting, "S4").unwrap();
        db.with_test_conn(|conn| {
            conn.execute(
                "UPDATE speaker SET aliases = ?1 WHERE id = ?2",
                rusqlite::params![serde_json::to_string(&vec![alias]).unwrap(), survivor.id],
            )
            .unwrap();
        });
        persist_speakers_result_db_in_epoch(
            &serde_json::json!({"speakers": [{"label": "S1", "speaker_identifiers": ["merged-epoch-print"]}]}),
            meeting,
            &db,
            Some(&epoch),
        );
        assert_eq!(
            db.get_pending_speechmatics_identifiers_for_speaker(&survivor.id)
                .unwrap(),
            vec!["merged-epoch-print"]
        );
    }

    #[test]
    fn persisted_print_callbacks_resolve_only_their_recorded_epoch() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let meeting = "synthetic-persisted-epochs";
        db.insert_meeting(meeting).unwrap();
        let buffer = LiveTranscriptBuffer::new(meeting.into());
        let mut speaker_ids = Vec::new();
        let mut epochs = Vec::new();
        for _ in 0..2 {
            let epoch = buffer.begin_vendor_epoch("speechmatics");
            let alias =
                LiveTranscriptBuffer::vendor_identity_label(Some(&epoch), Some("S1")).unwrap();
            speaker_ids.push(db.insert_speaker(meeting, &alias).unwrap().id);
            epochs.push(epoch);
        }
        let raw_legacy = db.insert_speaker(meeting, "S1").unwrap();
        for (index, epoch) in epochs.iter().enumerate() {
            persist_speakers_result_db_in_epoch(
                &serde_json::json!({"speakers": [{"label": "S1", "speaker_identifiers": [format!("socket-print-{index}")]}]}),
                meeting,
                &db,
                Some(epoch),
            );
        }
        for (index, id) in speaker_ids.iter().enumerate() {
            assert_eq!(
                db.get_pending_speechmatics_identifiers_for_speaker(id)
                    .unwrap(),
                vec![format!("socket-print-{index}")]
            );
        }
        assert!(db
            .get_pending_speechmatics_identifiers_for_speaker(&raw_legacy.id)
            .unwrap()
            .is_empty());
    }

    fn mark_profile_manually_confirmed(db: &DbHandle, profile_id: &str) {
        let meeting_id = format!("m-confirm-{profile_id}");
        db.insert_meeting(&meeting_id).unwrap();
        let spk = db.insert_speaker(&meeting_id, "S1").unwrap();
        db.link_speaker_to_voice_profile(&spk.id, profile_id)
            .unwrap();
        db.set_speaker_match_source(&spk.id, "manual").unwrap();
    }

    fn seed_profile_prints(db: &DbHandle, profile_id: &str, count: usize) {
        for i in 0..count {
            db.insert_voice_profile_identifier(
                profile_id,
                "speechmatics",
                &format!("enrolled-{profile_id}-{i}"),
            )
            .unwrap();
        }
    }

    fn make_streamer(caption_mode: &str, transcript_mode: &str) -> SpeechmaticsStreamer {
        SpeechmaticsStreamer::new(
            "k".into(),
            None,
            "eu1".into(),
            caption_mode.into(),
            0.7,
            transcript_mode.into(),
            0.82,
            12,
            default_uplink(),
        )
    }

    #[test]
    fn streamer_routes_live_caption_mode_to_operating_point() {
        // operating_point still derives from the legacy live_caption_mode field
        // (unknown values fall back to "enhanced"). The transcript-mode preset
        // is independent and controls max_delay / max_delay_mode instead.
        assert_eq!(
            make_streamer("standard", "speed").operating_point,
            "standard"
        );
        assert_eq!(
            make_streamer("STANDARD", "speed").operating_point,
            "standard"
        );
        assert_eq!(
            make_streamer("  Standard  ", "speed").operating_point,
            "standard"
        );
        assert_eq!(
            make_streamer("enhanced", "speed").operating_point,
            "enhanced"
        );
        assert_eq!(
            make_streamer("Enhanced", "speed").operating_point,
            "enhanced"
        );
        assert_eq!(
            make_streamer("balanced", "speed").operating_point,
            "enhanced"
        );
        assert_eq!(make_streamer("", "speed").operating_point, "enhanced");
    }

    #[test]
    fn enrolled_voice_library_does_not_reduce_generic_diarization_cap() {
        // Regression for the live 20-speaker replay: sixteen historical voice
        // profiles used to subtract from this value and force the vendor down
        // to its two-speaker floor.
        assert_eq!(generic_diarization_speaker_cap(20), 20);
        assert_eq!(generic_diarization_speaker_cap(1), 2);
        assert_eq!(generic_diarization_speaker_cap(99), 20);
    }

    #[test]
    fn start_recognition_uses_current_model_field_for_dashboard_mode() {
        let payload = start_recognition_message(
            "en",
            "standard",
            json!({ "get_speakers": true }),
            1.5,
            "fixed",
            None,
        );
        let config = &payload["transcription_config"];
        assert!(
            config.get("additional_vocab").is_none(),
            "a user with no vocabulary must send exactly the request they sent before"
        );

        // ...and when there is one, it reaches the request the vendor actually
        // reads, which is the whole point of the feature (LUM-0251).
        let with_vocab = start_recognition_message(
            "en",
            "standard",
            json!({ "get_speakers": true }),
            1.5,
            "fixed",
            crate::vocabulary::speechmatics_additional_vocab(&[
                crate::vocabulary::VocabularyTerm {
                    term: "Northwind".to_string(),
                    sounds_like: vec!["north wind".to_string()],
                },
            ])
            .payload,
        );
        let vocab = &with_vocab["transcription_config"]["additional_vocab"];
        assert_eq!(vocab[0]["content"], "Northwind");
        assert_eq!(vocab[0]["sounds_like"][0], "north wind");
        assert_eq!(config["model"], "standard");
        assert!(config.get("operating_point").is_none());
        assert_eq!(config["max_delay"], 1.5);
        assert_eq!(config["speaker_diarization_config"]["get_speakers"], true);
    }

    #[test]
    fn streamer_transcript_mode_drives_max_delay_and_max_delay_mode() {
        // Speed preset = current behaviour (0.7s fixed). Nothing regresses for
        // users who don't change the setting.
        let s = make_streamer("enhanced", "speed");
        assert!((s.max_delay - 0.7).abs() < f64::EPSILON);
        assert_eq!(s.max_delay_mode, "fixed");
        // Unknown / empty value also resolves to the speed preset.
        let s = make_streamer("enhanced", "");
        assert!((s.max_delay - 0.7).abs() < f64::EPSILON);
        assert_eq!(s.max_delay_mode, "fixed");
        // Balanced increases the budget without going flexible.
        let s = make_streamer("enhanced", "balanced");
        assert!((s.max_delay - 1.5).abs() < f64::EPSILON);
        assert_eq!(s.max_delay_mode, "fixed");
        // Accuracy lets Speechmatics stretch on ambiguous speech.
        let s = make_streamer("enhanced", "accuracy");
        assert!((s.max_delay - 3.0).abs() < f64::EPSILON);
        assert_eq!(s.max_delay_mode, "flexible");
    }

    #[test]
    fn persist_speakers_result_stashes_identifiers_for_anonymous_speakers() {
        // Regression: previously this function bailed before stashing identifiers
        // whenever the diarized speaker was still anonymous (no `name`,
        // no `voice_profile_id`). That meant naming "Speaker 1" → "Alice" *after*
        // the session finished produced a `voice_profile` with no Speechmatics
        // enrollment — and therefore no auto-recognition of Alice on subsequent
        // sessions. The new behaviour: always stash the identifiers on the
        // speaker row so `speaker_rename` can drain them later.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-anon").unwrap();
        let spk = db.insert_speaker_streaming("m-anon", "S1").unwrap();

        let payload = serde_json::json!({
            "speakers": [
                {
                    "label": "S1",
                    "speaker_identifiers": ["voice-print-1", "voice-print-2"],
                }
            ]
        });
        persist_speakers_result_db(&payload, "m-anon", &db);

        let stash = db
            .get_pending_speechmatics_identifiers_for_speaker(&spk.id)
            .unwrap();
        assert_eq!(stash, vec!["voice-print-1", "voice-print-2"]);

        // No voice_profile_identifier rows were created because the speaker is
        // still anonymous — those will be created later by speaker_rename.
        // We can't easily count rows here without a helper, but we *can* confirm
        // the speaker row's voice_profile_id is still NULL.
        let speaker = db
            .get_speaker_by_label("m-anon", "S1")
            .unwrap()
            .expect("speaker exists");
        assert!(
            speaker.voice_profile_id.is_none(),
            "anonymous speaker must not be auto-linked just because identifiers arrived"
        );
    }

    #[test]
    fn local_first_ignores_unmapped_speakers_result_labels() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-local-only").unwrap();
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-local-only".into()));
        buffer.set_local_first(true);
        let payload = serde_json::json!({
            "speakers": [{
                "label": "S2",
                "speaker_identifiers": ["provider-print-without-a-time-span"]
            }]
        });

        persist_speakers_result(
            &payload,
            "m-local-only",
            &db,
            Some(&buffer),
            None::<&tauri::AppHandle<tauri::test::MockRuntime>>,
            None,
        );

        assert!(
            buffer.snapshot_speakers().is_empty(),
            "local-first must not materialize a provider-only phantom cluster"
        );
        assert!(db.get_speakers("m-local-only").unwrap().is_empty());
    }

    #[test]
    fn local_first_partial_does_not_create_provider_speaker() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-local-partial").unwrap();
        let buffer = LiveTranscriptBuffer::new("m-local-partial".into());
        buffer.set_local_first(true);

        let (speaker_id, changed) = resolve_live_partial_speaker_id(&db, &buffer, "S2");

        assert_eq!(speaker_id, None);
        assert!(!changed);
        assert!(buffer.snapshot_speakers().is_empty());
        assert!(db.get_speakers("m-local-partial").unwrap().is_empty());
    }

    #[test]
    fn persist_speakers_result_db_refuses_cross_cluster_profile_link() {
        // S1 is claimed by Alice via voice_library, S2 has Alice's display name
        // (so the persist path tries to link it). The guard must refuse.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-cross").unwrap();
        let s1 = db.insert_speaker_streaming("m-cross", "S1").unwrap();
        let s2 = db.insert_speaker_streaming("m-cross", "S2").unwrap();
        let vp = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.insert_voice_profile_identifier(&vp, "speechmatics", "alice-enrolled")
            .unwrap();
        db.link_speaker_to_voice_profile(&s1.id, &vp).unwrap();
        db.set_speaker_match_source(&s1.id, "voice_library")
            .unwrap();
        db.update_speaker_name(&s1.id, "Alice").unwrap();
        db.update_speaker_name(&s2.id, "Alice").unwrap();

        let payload = serde_json::json!({
            "speakers": [{
                "label": "S2",
                "speaker_identifiers": ["alice-enrolled", "s2-new-print"]
            }]
        });
        persist_speakers_result_db(&payload, "m-cross", &db);

        let s2_row = db.get_speaker(&s2.id).unwrap().expect("S2 row");
        assert!(
            s2_row.voice_profile_id.is_none(),
            "second diarization cluster must not auto-link to a profile already claimed by S1"
        );
    }

    #[test]
    fn persist_speakers_result_db_refuses_link_when_other_cluster_is_manual() {
        // Three-voices-labelled-X regression for the disk path: S1 was named
        // manually (match_source = "manual" or unchanged after rename, NOT
        // voice_library). The DB guard must still block S2 from claiming the
        // same profile via SpeakersResult — the previous filter on
        // match_source = "voice_library" let manual + auto collide.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-manual-blocks-disk").unwrap();
        let s1 = db
            .insert_speaker_streaming("m-manual-blocks-disk", "S1")
            .unwrap();
        let s2 = db
            .insert_speaker_streaming("m-manual-blocks-disk", "S2")
            .unwrap();
        let vp = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.insert_voice_profile_identifier(&vp, "speechmatics", "alice-enrolled")
            .unwrap();
        // S1 was manually renamed → linked but match_source stays "manual".
        db.link_speaker_to_voice_profile(&s1.id, &vp).unwrap();
        db.update_speaker_name(&s1.id, "Alice").unwrap();
        db.set_speaker_match_source(&s1.id, "manual").unwrap();
        // S2 has a name set (e.g. user typed "Alice" again, or persist found
        // it via the live buffer path) but no link yet.
        db.update_speaker_name(&s2.id, "Alice").unwrap();

        let payload = serde_json::json!({
            "speakers": [{
                "label": "S2",
                "speaker_identifiers": ["alice-enrolled", "s2-new-print"]
            }]
        });
        persist_speakers_result_db(&payload, "m-manual-blocks-disk", &db);

        let s2_row = db.get_speaker(&s2.id).unwrap().expect("S2 row");
        assert!(
            s2_row.voice_profile_id.is_none(),
            "guard must block linking S2 to Alice even when S1's match_source is 'manual'"
        );
    }

    #[test]
    fn persist_speakers_result_db_consolidates_returning_speaker_with_confident_print_evidence() {
        // Same physical voice, two diarization clusters: S1 already holds
        // the "Alice" profile with a real enrollment. S2 is a later cluster
        // for the same returning speaker — named "Alice" but never durably
        // linked, the exact "named on screen, never linked" row shape this
        // ticket describes. Its incoming SpeakersResult prints confidently
        // match S1's enrollment, so the guard must consolidate S2 into S1
        // rather than flatly refuse.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-consolidate").unwrap();
        let s1 = db.insert_speaker_streaming("m-consolidate", "S1").unwrap();
        let s2 = db.insert_speaker_streaming("m-consolidate", "S2").unwrap();
        let vp = db.upsert_voice_profile_by_name("Alice").unwrap();
        for print in ["alice-1", "alice-2", "alice-3"] {
            db.insert_voice_profile_identifier(&vp, "speechmatics", print)
                .unwrap();
        }
        db.link_speaker_to_voice_profile(&s1.id, &vp).unwrap();

        // S2 is auto-named (not a manual rename) but never durably linked.
        let mut s2_snapshot = s2.clone();
        s2_snapshot.name = Some("Alice".to_string());
        s2_snapshot.match_source = "unknown".to_string();
        db.upsert_speaker_row_for_enrollment(&s2_snapshot, &[])
            .unwrap();

        let seg = db
            .insert_transcript_segment("m-consolidate", 2_000, 2_500, "it's me again", None, None)
            .unwrap();
        db.assign_speaker_for_range_restricted(
            "m-consolidate",
            seg.start_ms,
            seg.end_ms,
            Some(&s2.id),
            "test_setup",
            crate::db::RangeOwnerRestriction::AnyOwner,
        )
        .unwrap();

        let payload = serde_json::json!({
            "speakers": [{
                "label": "S2",
                "speaker_identifiers": ["alice-1", "alice-2", "alice-3"]
            }]
        });
        let changed = persist_speakers_result_db(&payload, "m-consolidate", &db);
        assert!(
            changed,
            "consolidation must report a change so the UI refreshes"
        );

        assert!(
            db.get_speaker(&s2.id).unwrap().is_none(),
            "the duplicate cluster must be folded away, not left refused"
        );
        let segs = db.get_transcript_segments("m-consolidate").unwrap();
        let seg_after = segs
            .iter()
            .find(|row| row.id == seg.id)
            .expect("segment still present");
        assert_eq!(
            seg_after.speaker_id.as_deref(),
            Some(s1.id.as_str()),
            "consolidation must reassign the duplicate's rows onto the surviving identity \
             so the transcript paragraph merges under one speaker"
        );
    }

    #[test]
    fn persist_speakers_result_db_refuses_and_clears_borrowed_name_when_prints_disagree() {
        // Same shape as the confident-match case, but S2's incoming
        // SpeakersResult prints share nothing with the profile S1 already
        // holds — the evidence cannot confidently say these are the same
        // voice. The link must stay refused, AND the name S2 was about to
        // borrow must not stay on screen: that is precisely the "two
        // distinct voices share a display name" outcome GUARD 1 exists to
        // prevent.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-refuse-clear").unwrap();
        let s1 = db.insert_speaker_streaming("m-refuse-clear", "S1").unwrap();
        let s2 = db.insert_speaker_streaming("m-refuse-clear", "S2").unwrap();
        let vp = db.upsert_voice_profile_by_name("Alice").unwrap();
        for print in ["alice-1", "alice-2", "alice-3"] {
            db.insert_voice_profile_identifier(&vp, "speechmatics", print)
                .unwrap();
        }
        db.link_speaker_to_voice_profile(&s1.id, &vp).unwrap();

        let mut s2_snapshot = s2.clone();
        s2_snapshot.name = Some("Alice".to_string());
        s2_snapshot.match_source = "unknown".to_string();
        db.upsert_speaker_row_for_enrollment(&s2_snapshot, &[])
            .unwrap();

        let payload = serde_json::json!({
            "speakers": [{
                "label": "S2",
                "speaker_identifiers": ["unrelated-1", "unrelated-2"]
            }]
        });
        persist_speakers_result_db(&payload, "m-refuse-clear", &db);

        let s2_row = db.get_speaker(&s2.id).unwrap().expect("S2 row survives");
        assert!(
            s2_row.voice_profile_id.is_none(),
            "cross-cluster guard must still refuse the link"
        );
        assert!(
            s2_row.name.is_none(),
            "a refused link must not leave the claimed profile's name on screen"
        );
        assert_eq!(
            s2_row.match_source, "unknown",
            "match_source resets alongside the cleared name"
        );
    }

    #[test]
    fn persist_speakers_result_db_leaves_a_manually_named_candidate_untouched() {
        // S2's name is the user's own assertion (`update_speaker_name`,
        // match_source = "manual") — even with SpeakersResult prints that
        // would otherwise confidently match S1's profile, a manual identity
        // is never folded away or silently un-named. The user's own merge
        // action is the supported path for "these are actually the same
        // person".
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-manual-untouched").unwrap();
        let s1 = db
            .insert_speaker_streaming("m-manual-untouched", "S1")
            .unwrap();
        let s2 = db
            .insert_speaker_streaming("m-manual-untouched", "S2")
            .unwrap();
        let vp = db.upsert_voice_profile_by_name("Alice").unwrap();
        for print in ["alice-1", "alice-2", "alice-3"] {
            db.insert_voice_profile_identifier(&vp, "speechmatics", print)
                .unwrap();
        }
        db.link_speaker_to_voice_profile(&s1.id, &vp).unwrap();
        db.update_speaker_name(&s2.id, "Alice").unwrap();

        let payload = serde_json::json!({
            "speakers": [{
                "label": "S2",
                "speaker_identifiers": ["alice-1", "alice-2", "alice-3"]
            }]
        });
        persist_speakers_result_db(&payload, "m-manual-untouched", &db);

        let s2_row = db.get_speaker(&s2.id).unwrap().expect("S2 row survives");
        assert!(
            s2_row.voice_profile_id.is_none(),
            "guard must still refuse the automatic link"
        );
        assert_eq!(
            s2_row.name.as_deref(),
            Some("Alice"),
            "a name the user typed is never auto-cleared, even when unlinked"
        );
        assert_eq!(s2_row.match_source, "manual");
    }

    #[test]
    fn persist_speakers_result_creates_identifiers_for_named_speakers() {
        // Once the user names the speaker (or pre-links a profile), the fast path
        // kicks in: the function both stashes the identifiers *and* writes them
        // into `voice_profile_identifier`. This guarantees first-session
        // enrollments work for speakers named *during* a recording too.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-named").unwrap();
        let spk = db.insert_speaker_streaming("m-named", "S1").unwrap();
        db.update_speaker_name(&spk.id, "Alice").unwrap();

        let payload = serde_json::json!({
            "speakers": [
                {
                    "label": "S1",
                    "speaker_identifiers": ["voice-print-1"],
                }
            ]
        });
        persist_speakers_result_db(&payload, "m-named", &db);

        // Stash was drained by the fast-path branch.
        let stash = db
            .get_pending_speechmatics_identifiers_for_speaker(&spk.id)
            .unwrap();
        assert!(
            stash.is_empty(),
            "stash should be drained after the fast-path emits voice_profile_identifier rows"
        );

        // Speaker is now linked to a voice_profile.
        let speaker = db
            .get_speaker_by_label("m-named", "S1")
            .unwrap()
            .expect("speaker exists");
        assert!(
            speaker.voice_profile_id.is_some(),
            "named speaker must be linked to a voice_profile by the fast-path"
        );
    }

    #[test]
    fn post_stop_rename_drains_stashed_identifiers_into_voice_library() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-full-cycle").unwrap();
        let spk = db.insert_speaker_streaming("m-full-cycle", "S1").unwrap();
        persist_speakers_result_db(
            &serde_json::json!({
                "speakers": [{ "label": "S1", "speaker_identifiers": ["voice-print-xyz"] }]
            }),
            "m-full-cycle",
            &db,
        );
        db.update_speaker_name(&spk.id, "Alice").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.link_speaker_to_voice_profile(&spk.id, &profile_id)
            .unwrap();
        for identifier in db
            .take_pending_speechmatics_identifiers_for_speaker(&spk.id)
            .unwrap()
        {
            db.insert_voice_profile_identifier(&profile_id, "speechmatics", &identifier)
                .unwrap();
        }
        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        assert_eq!(enrollments.len(), 1);
        assert_eq!(enrollments[0].profile_name, "Alice");
        assert_eq!(enrollments[0].identifiers, vec!["voice-print-xyz"]);
    }

    #[test]
    fn named_speaker_speakers_result_writes_voice_profile_identifiers() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-mid-rename").unwrap();
        let spk = db.insert_speaker_streaming("m-mid-rename", "S1").unwrap();
        db.update_speaker_name(&spk.id, "Bob").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Bob").unwrap();
        db.link_speaker_to_voice_profile(&spk.id, &profile_id)
            .unwrap();
        persist_speakers_result_db(
            &serde_json::json!({
                "speakers": [{
                    "label": "S1",
                    "speaker_identifiers": ["bob-print-1", "bob-print-2"]
                }]
            }),
            "m-mid-rename",
            &db,
        );
        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        assert_eq!(enrollments.len(), 1);
        assert_eq!(enrollments[0].profile_name, "Bob");
        let mut ids = enrollments[0].identifiers.clone();
        ids.sort();
        assert_eq!(ids, vec!["bob-print-1", "bob-print-2"]);
        assert!(db
            .get_pending_speechmatics_identifiers_for_speaker(&spk.id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn speakers_result_without_identifiers_skips_enrollment() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-no-ids").unwrap();
        let spk = db.insert_speaker_streaming("m-no-ids", "S1").unwrap();
        db.update_speaker_name(&spk.id, "Alice").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.link_speaker_to_voice_profile(&spk.id, &profile_id)
            .unwrap();
        persist_speakers_result_db(
            &serde_json::json!({
                "speakers": [{ "label": "S1", "speaker_identifiers": [] }]
            }),
            "m-no-ids",
            &db,
        );
        assert!(db
            .get_enrollments_by_vendor("speechmatics")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn live_buffer_only_rename_enrolls_on_later_speakers_result() {
        // Regression: during live capture the speaker row often lives only in RAM.
        // Renaming must link the voice profile in the buffer so a later SpeakersResult
        // can write additional prints — otherwise cross-session recognition has nothing
        // to ship on the next StartRecognition.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-live-only").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        mark_profile_manually_confirmed(&db, &profile_id);
        let buf = LiveTranscriptBuffer::new("m-live-only".into());
        let (row, _) =
            buf.push_final_segment(0, 100, "hi".into(), Some("en".into()), None, Some("S1"));
        let sid = row.speaker_id.clone().expect("speaker id");
        let _ = buf.observe_prints_for_label("S1", &["print-at-rename".into()]);
        buf.apply_speaker_name_if_in_buffer(&sid, "Alice");
        buf.apply_voice_profile_link_in_buffer(&sid, &profile_id);
        for id in buf.pending_identifiers_for_speaker(&sid) {
            db.insert_voice_profile_identifier(&profile_id, "speechmatics", &id)
                .unwrap();
        }
        let _ = buf.take_pending_identifiers_for_speaker(&sid);

        apply_speakers_result_to_live_buffer(
            &serde_json::json!({
                "speakers": [{
                    "label": "S1",
                    "speaker_identifiers": ["print-later"]
                }]
            }),
            "m-live-only",
            &db,
            &buf,
        );

        let enrollments = build_speechmatics_enrollments_for_scope(&db, Some(&profile_id)).unwrap();
        assert_eq!(enrollments.len(), 1);
        assert!(enrollments[0]
            .identifiers
            .contains(&"print-at-rename".to_string()));
        assert!(enrollments[0]
            .identifiers
            .contains(&"print-later".to_string()));
    }

    #[test]
    fn live_rename_then_replay_links_profile_and_enrolls() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-mid-live-rename").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        let spk = db
            .insert_speaker_streaming("m-mid-live-rename", "S1")
            .unwrap();
        db.update_speaker_name(&spk.id, "Alice").unwrap();
        persist_speakers_result_db(
            &serde_json::json!({
                "speakers": [{
                    "label": "S1",
                    "speaker_identifiers": ["alice-print-from-live-session"]
                }]
            }),
            "m-mid-live-rename",
            &db,
        );
        let linked = db
            .get_speaker_by_label("m-mid-live-rename", "S1")
            .unwrap()
            .expect("speaker");
        assert_eq!(
            linked.voice_profile_id.as_deref(),
            Some(profile_id.as_str())
        );
        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        assert_eq!(enrollments.len(), 1);
        assert_eq!(
            enrollments[0].identifiers,
            vec!["alice-print-from-live-session"]
        );
    }

    #[test]
    fn speakers_result_names_one_cluster_not_all_overlapping_s() {
        // SpeakersResult with one item must not rename every S{n} cluster — only
        // the cluster matching this item's label. Uses two-print overlap so the
        // auto-recognition threshold is met for the matched cluster.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-one").unwrap();
        let vp = db.upsert_voice_profile_by_name("X").unwrap();
        for p in ["x-print-1", "x-print-2", "x-print-3"] {
            db.insert_voice_profile_identifier(&vp, "speechmatics", p)
                .unwrap();
        }
        let buffer = LiveTranscriptBuffer::new("m-one".to_string());
        for lab in ["S1", "S2", "S3"] {
            let _ = buffer.push_final_segment(0, 1000, "hi".to_string(), None, None, Some(lab));
        }
        let payload = serde_json::json!({
            "speakers": [{
                "label": "S2",
                "speaker_identifiers": ["x-print-1", "x-print-2", "x-print-3", "s2-new"]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-one", &db, &buffer);
        let sp = buffer.snapshot_speakers();
        let named: Vec<_> = sp
            .iter()
            .filter(|s| s.name.as_deref() == Some("X"))
            .collect();
        assert_eq!(
            named.len(),
            1,
            "SpeakersResult must not rename every overlapping S cluster as X"
        );
        assert_eq!(named[0].label, "S2");
    }

    #[test]
    fn periodic_speakers_results_consolidate_relabelled_cluster() {
        // Vendor label churn across two automatic SpeakersResults: result #1
        // reports the voice under S1, the engine then re-labels the cluster
        // S7, and result #2 reports the cumulative print set under the new
        // label. The consolidation pass must fold S7 back into S1 instead of
        // presenting two speakers for one person.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-poll").unwrap();
        let buffer = LiveTranscriptBuffer::new("m-poll".to_string());
        let (r1, _) = buffer.push_final_segment(0, 100, "hello".into(), None, None, Some("S1"));
        let s1_id = r1.speaker_id.expect("s1 id");

        let poll1 = serde_json::json!({
            "speakers": [{ "label": "S1", "speaker_identifiers": ["p1", "p2"] }]
        });
        apply_speakers_result_to_live_buffer(&poll1, "m-poll", &db, &buffer);

        let _ = buffer.push_final_segment(100, 200, "again".into(), None, None, Some("S7"));
        let poll2 = serde_json::json!({
            "speakers": [{ "label": "S7", "speaker_identifiers": ["p1", "p2", "p3"] }]
        });
        let changed = apply_speakers_result_to_live_buffer(&poll2, "m-poll", &db, &buffer).changed;
        assert!(changed, "consolidation must report a change");

        assert_eq!(
            buffer.snapshot_speakers().len(),
            1,
            "one physical voice must surface as one speaker"
        );
        // Future words under the churned label keep following the merge.
        let (r3, _) = buffer.push_final_segment(200, 300, "more".into(), None, None, Some("S7"));
        assert_eq!(r3.speaker_id.as_deref(), Some(s1_id.as_str()));
    }

    #[test]
    fn single_print_overlap_does_not_auto_recognize() {
        // User-reported regression: one stray Speechmatics print collision was
        // enough to slap a name on a cluster — and on meetings where vendor
        // diarization had already merged several distinct voices into one
        // cluster, that single accidental overlap labelled every voice in the
        // cluster as the same person. Multi-print gating fixes this:
        // single-overlap stays anonymous.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-single").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        db.insert_voice_profile_identifier(&profile_id, "speechmatics", "alice-enrolled")
            .unwrap();
        let buffer = LiveTranscriptBuffer::new("m-single".to_string());
        let _ = buffer.push_final_segment(0, 1000, "hi".to_string(), None, None, Some("S1"));
        let payload = serde_json::json!({
            "speakers": [{
                "label": "S1",
                "speaker_identifiers": ["alice-enrolled", "totally-different-1", "totally-different-2"]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-single", &db, &buffer);
        let sp = buffer.snapshot_speakers();
        let s1 = sp.iter().find(|s| s.label == "S1").expect("S1");
        assert_eq!(
            s1.voice_profile_id, None,
            "single-print overlap must not be enough to auto-attach a voice profile"
        );
        assert_eq!(s1.name, None, "cluster must stay anonymous");
    }

    #[test]
    fn ambiguous_two_profile_collision_stays_anonymous() {
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-ambig").unwrap();
        let alice = db.upsert_voice_profile_by_name("Alice").unwrap();
        let bob = db.upsert_voice_profile_by_name("Bob").unwrap();
        for (pid, prefix) in [(&alice, "a"), (&bob, "b")] {
            for i in 0..3 {
                db.insert_voice_profile_identifier(pid, "speechmatics", &format!("{prefix}-p{i}"))
                    .unwrap();
            }
        }
        let buffer = LiveTranscriptBuffer::new("m-ambig".to_string());
        let _ = buffer.push_final_segment(0, 1000, "hi".into(), None, None, Some("S1"));
        let payload = serde_json::json!({
            "speakers": [{
                "label": "S1",
                "speaker_identifiers": ["a-p0", "a-p1", "b-p0", "session-only"]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-ambig", &db, &buffer);
        let sp = buffer.snapshot_speakers();
        let s1 = sp.iter().find(|s| s.label == "S1").expect("S1");
        assert_eq!(
            s1.voice_profile_id, None,
            "ambiguous overlap between similar enrolled voices must stay anonymous"
        );
    }

    #[test]
    fn early_wire_speakersresult_does_not_steal_native_s1() {
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-wire-s1").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        mark_profile_manually_confirmed(&db, &profile_id);
        seed_profile_prints(&db, &profile_id, gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY);
        let buffer = LiveTranscriptBuffer::new("m-wire-s1".to_string());
        let wire = enrollment_wire_label(&profile_id);
        let payload = serde_json::json!({
            "speakers": [{
                "label": wire,
                "speaker_identifiers": ["early-print-a", "early-print-b"]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-wire-s1", &db, &buffer);
        let _ = buffer.push_final_segment(0, 500, "bob speaks".into(), None, None, Some("S1"));
        let sp = buffer.snapshot_speakers();
        let native_s1 = sp.iter().find(|s| s.label == "S1").expect("native S1");
        assert_eq!(
            native_s1.voice_profile_id, None,
            "native S1 must stay anonymous when wire cluster was pre-allocated"
        );
        assert!(
            sp.iter()
                .any(|s| s.label.starts_with('L') && s.name.as_deref() == Some("Alice")),
            "wire cluster should live under L{{n}} and carry Alice"
        );
    }

    #[test]
    fn wire_label_speakersresult_before_first_word_recognizes_cross_session() {
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-cross-early").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        mark_profile_manually_confirmed(&db, &profile_id);
        seed_profile_prints(&db, &profile_id, gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY);
        let buffer = LiveTranscriptBuffer::new("m-cross-early".to_string());
        let wire = enrollment_wire_label(&profile_id);
        let payload = serde_json::json!({
            "speakers": [{
                "label": wire,
                "speaker_identifiers": ["early-print-a", "early-print-b"]
            }]
        });
        let changed =
            apply_speakers_result_to_live_buffer(&payload, "m-cross-early", &db, &buffer).changed;
        assert!(
            changed,
            "SpeakersResult before first word must still recognize"
        );
        let sp = buffer.snapshot_speakers();
        let alice = sp
            .iter()
            .find(|s| s.voice_profile_id.as_deref() == Some(profile_id.as_str()))
            .expect("Alice linked before any AddTranscript segment");
        assert_eq!(alice.name.as_deref(), Some("Alice"));
    }

    #[test]
    fn wire_label_speakersresult_recognizes_cross_session() {
        // User names a speaker in session 1 → voice profile + identifiers
        // stored. Session 2: Speechmatics biometrically matches that voice
        // and echoes the wire label on SpeakersResult. The per-session
        // identifiers don't overlap (they never do across sessions), but
        // the wire-label echo IS the cross-session recognition signal.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-cross-session").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        mark_profile_manually_confirmed(&db, &profile_id);
        seed_profile_prints(&db, &profile_id, gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY);
        let buffer = LiveTranscriptBuffer::new("m-cross-session".to_string());
        // Word stream tags the matched cluster with the wire label; the
        // engine routes it through a session-local L{n} cluster.
        let wire = enrollment_wire_label(&profile_id);
        let _ = buffer.push_final_segment(0, 1000, "hi".into(), None, None, Some(&wire));
        // SpeakersResult echoes the wire label with fresh per-session prints.
        let payload = serde_json::json!({
            "speakers": [{
                "label": wire,
                "speaker_identifiers": ["new-session-print-a", "new-session-print-b"]
            }]
        });
        let outcome =
            apply_speakers_result_to_live_buffer(&payload, "m-cross-session", &db, &buffer);
        assert!(outcome.changed, "wire-label echo must trigger recognition");
        // The recognition reassigns this label's already-committed rows to the
        // enrolled speaker — a merge — so it MUST flag `healed` so the caller
        // fires `speaker-heal` and the mislabel heals live, not only after stop
        // (LUM-0091/0101 iter62: the Speechmatics path previously missed this).
        assert!(
            outcome.healed,
            "wire-label recognition merge must signal a heal"
        );
        let sp = buffer.snapshot_speakers();
        let alice = sp
            .iter()
            .find(|s| s.voice_profile_id.as_deref() == Some(profile_id.as_str()))
            .expect("cluster linked to Alice");
        assert_eq!(alice.name.as_deref(), Some("Alice"));
        // And the new prints get appended to Alice's enrollment so the next
        // session has even more prints to match against.
        let enrollments = db
            .get_voice_profiles_with_speechmatics_identifiers()
            .unwrap();
        let alice_enr = enrollments
            .iter()
            .find(|(pid, _, _)| pid == &profile_id)
            .expect("Alice enrollment");
        assert!(alice_enr.2.iter().any(|i| i == "new-session-print-a"));
        assert!(alice_enr.2.iter().any(|i| i == "new-session-print-b"));
    }

    #[test]
    fn wire_label_speakersresult_with_single_print_stays_anonymous_for_auto_only() {
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-cross-single").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Bob").unwrap();
        seed_profile_prints(&db, &profile_id, gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY);
        let buffer = LiveTranscriptBuffer::new("m-cross-single".to_string());
        let wire = enrollment_wire_label(&profile_id);
        let _ = buffer.push_final_segment(0, 500, "hello".into(), None, None, Some(&wire));
        let payload = serde_json::json!({
            "speakers": [{
                "label": wire,
                "speaker_identifiers": ["only-one-new-print"]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-cross-single", &db, &buffer);
        let sp = buffer.snapshot_speakers();
        assert!(
            sp.iter()
                .all(|s| s.voice_profile_id.as_deref() != Some(profile_id.as_str())),
            "auto-only profile must not recognise on a single uncorroborated print"
        );
    }

    #[test]
    fn user_confirmed_profile_recognises_with_minimal_enrollment() {
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-min-enroll").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        mark_profile_manually_confirmed(&db, &profile_id);
        db.insert_voice_profile_identifier(&profile_id, "speechmatics", "session1-print-a")
            .unwrap();
        let buffer = LiveTranscriptBuffer::new("m-min-enroll".to_string());
        let wire = enrollment_wire_label(&profile_id);
        let _ = buffer.push_final_segment(0, 500, "hello".into(), None, None, Some(&wire));
        let payload = serde_json::json!({
            "speakers": [{
                "label": wire,
                "speaker_identifiers": ["session2-print-a", "session2-print-b"]
            }]
        });
        let changed =
            apply_speakers_result_to_live_buffer(&payload, "m-min-enroll", &db, &buffer).changed;
        assert!(
            changed,
            "user-confirmed profile with one stored print must recognise cross-session"
        );
        let sp = buffer.snapshot_speakers();
        let alice = sp
            .iter()
            .find(|s| s.voice_profile_id.as_deref() == Some(profile_id.as_str()))
            .expect("Alice linked");
        assert_eq!(alice.name.as_deref(), Some("Alice"));
    }

    #[test]
    fn wire_label_word_stream_auto_names_user_confirmed_profile() {
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-word-stream").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Carol").unwrap();
        mark_profile_manually_confirmed(&db, &profile_id);
        db.insert_voice_profile_identifier(&profile_id, "speechmatics", "prior-print")
            .unwrap();
        let buffer = LiveTranscriptBuffer::new("m-word-stream".to_string());
        let wire = enrollment_wire_label(&profile_id);
        let _ = buffer.push_final_segment(0, 400, "hi".into(), None, None, Some(&wire));
        assert!(
            try_apply_wire_label_name_on_final(&db, &buffer, Some(&wire)),
            "confirmed enrollment should name on first final"
        );
        let sp = buffer.snapshot_speakers();
        let carol = sp.iter().find(|s| s.label == "L1").expect("cluster");
        assert_eq!(carol.name.as_deref(), Some("Carol"));
        assert_eq!(carol.voice_profile_id.as_deref(), Some(profile_id.as_str()));
    }

    #[test]
    fn wire_label_word_stream_names_enrolled_auto_profile() {
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-word-auto").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Carol").unwrap();
        seed_profile_prints(&db, &profile_id, gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY);
        let buffer = LiveTranscriptBuffer::new("m-word-auto".to_string());
        let wire = enrollment_wire_label(&profile_id);
        let _ = buffer.push_final_segment(0, 400, "hi".into(), None, None, Some(&wire));
        assert!(
            try_apply_wire_label_name_on_final(&db, &buffer, Some(&wire)),
            "enrolled profile must name on wire-label word stream"
        );
        let sp = buffer.snapshot_speakers();
        let carol = sp.iter().find(|s| s.label == "L1").expect("cluster");
        assert_eq!(carol.name.as_deref(), Some("Carol"));
    }

    #[test]
    fn build_speechmatics_enrollments_prioritises_user_confirmed_under_cap() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let confirmed = db.upsert_voice_profile_by_name("Alice").unwrap();
        mark_profile_manually_confirmed(&db, &confirmed);
        db.insert_voice_profile_identifier(&confirmed, "speechmatics", "alice-1")
            .unwrap();
        let heavy_auto = db.upsert_voice_profile_by_name("HeavyAuto").unwrap();
        for i in 0..20 {
            db.insert_voice_profile_identifier(
                &heavy_auto,
                "speechmatics",
                &format!("heavy-auto-{i}"),
            )
            .unwrap();
        }
        let enrollments = build_speechmatics_enrollments_for_scope(&db, Some(&confirmed)).unwrap();
        assert!(
            enrollments
                .iter()
                .any(|enrollment| enrollment.identifiers.iter().any(|id| id == "alice-1")),
            "user-confirmed profile must ship even when another profile has more prints"
        );
    }

    #[test]
    fn build_speechmatics_enrollments_fail_closed_without_egress_scope() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let profile = db.upsert_voice_profile_by_name("Synthetic Self").unwrap();
        db.insert_voice_profile_identifier(&profile, "speechmatics", "synthetic-print")
            .unwrap();

        assert!(
            build_speechmatics_enrollments_for_scope(&db, None)
                .unwrap()
                .is_empty(),
            "no explicit egress scope means no vendor biometric payload"
        );
    }

    #[test]
    fn build_speechmatics_enrollments_uses_opaque_wire_labels() {
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        let alice = db.upsert_voice_profile_by_name("Alice").unwrap();
        mark_profile_manually_confirmed(&db, &alice);
        db.insert_voice_profile_identifier(&alice, "speechmatics", "print-a")
            .unwrap();
        let bob = db.upsert_voice_profile_by_name("Bob").unwrap();
        mark_profile_manually_confirmed(&db, &bob);
        db.insert_voice_profile_identifier(&bob, "speechmatics", "print-b")
            .unwrap();
        let enrollments = build_speechmatics_enrollments_for_scope(&db, Some(&alice)).unwrap();
        assert_eq!(enrollments.len(), 1);
        let labels: Vec<&str> = enrollments.iter().map(|e| e.label.as_str()).collect();
        assert!(labels.iter().all(|label| {
            label.starts_with(ENROLLMENT_WIRE_LABEL_PREFIX) && label.is_ascii() && label.len() <= 64
        }));
        assert!(labels.iter().all(|label| {
            !label.contains(&alice) && !label.contains(&bob) && *label != "Alice" && *label != "Bob"
        }));
        let config = build_speechmatics_diarization_config(true, 0.55, 8, &enrollments);
        assert_eq!(config["get_speakers"], true);
        assert_eq!(config["speakers"].as_array().unwrap().len(), 1);
        let serialized = config.to_string();
        assert!(!serialized.contains(&alice));
        assert!(!serialized.contains(&bob));
    }

    #[test]
    fn wire_label_recognition_is_blocked_when_another_cluster_already_claims_profile() {
        // GUARD 1 contract under cross-session matching: if a different
        // cluster in this session already carries Alice's voice_profile_id
        // (manual rename, line correction, or earlier auto-recognition),
        // a wire-label echo on a NEW cluster must NOT also attach Alice.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-cross-guard").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        let buffer = LiveTranscriptBuffer::new("m-cross-guard".to_string());
        // S1 was manually claimed by Alice (e.g. user renamed it earlier).
        let (s1_row, _) = buffer.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let s1_id = s1_row.speaker_id.clone().expect("s1 speaker id");
        buffer.apply_speaker_name_if_in_buffer(&s1_id, "Alice");
        buffer.apply_voice_profile_link_in_buffer(&s1_id, &profile_id);
        // Speechmatics now biometrically (mis-)matches a different cluster
        // (S2) to Alice via a wire-label SpeakersResult.
        let wire = enrollment_wire_label(&profile_id);
        let _ = buffer.push_final_segment(100, 200, "b".into(), None, None, Some(&wire));
        let payload = serde_json::json!({
            "speakers": [{
                "label": wire,
                "speaker_identifiers": ["session-print-x"]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-cross-guard", &db, &buffer);
        let sp = buffer.snapshot_speakers();
        let alice_count = sp
            .iter()
            .filter(|s| s.voice_profile_id.as_deref() == Some(profile_id.as_str()))
            .count();
        assert_eq!(
            alice_count, 1,
            "exactly one cluster may carry Alice's voice profile per session"
        );
    }

    #[test]
    fn wire_label_merge_does_not_resurrect_ghost_on_partials() {
        // Field regression "5 participants → ~20 speakers": once GUARD 1 has
        // merged the wire-label cluster into the canonical row, subsequent
        // partials bearing the same wire label must resolve to the canonical
        // speaker and must NOT recreate an anonymous ghost cluster (which
        // GUARD 0 would then keep permanently unnamed in the strip).
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-no-ghost").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        mark_profile_manually_confirmed(&db, &profile_id);
        db.insert_voice_profile_identifier(&profile_id, "speechmatics", "stored-print")
            .unwrap();

        let buffer = LiveTranscriptBuffer::new("m-no-ghost".to_string());
        // Alice's warm-up words land on a native anonymous cluster S1.
        let (s1_row, _) = buffer.push_final_segment(0, 100, "a".into(), None, None, Some("S1"));
        let s1_id = s1_row.speaker_id.expect("s1 id");

        // Biometric lock: the wire label allocates a fresh L1 cluster and the
        // word-stream recognition names it Alice.
        let wire = enrollment_wire_label(&profile_id);
        let (l1_sid, changed) = resolve_live_partial_speaker_id(&db, &buffer, &wire);
        assert!(
            changed,
            "first wire sighting creates + names the L1 cluster"
        );
        let l1_sid = l1_sid.expect("l1 speaker id");
        assert_ne!(l1_sid, s1_id);

        // User manually renames the warm-up cluster S1 to Alice as well —
        // the same physical person now claims two clusters.
        buffer.apply_speaker_name_if_in_buffer(&s1_id, "Alice");
        assert!(buffer.apply_voice_profile_link_in_buffer(&s1_id, &profile_id));

        // Next wire partial: GUARD 1 merges the duplicate L1 into S1.
        let (sid_after_merge, merged) = resolve_live_partial_speaker_id(&db, &buffer, &wire);
        assert!(merged, "wire collision must merge the duplicate cluster");
        assert_eq!(sid_after_merge.as_deref(), Some(s1_id.as_str()));
        assert_eq!(buffer.snapshot_speakers().len(), 1);

        // Every subsequent wire partial resolves to the canonical speaker
        // without recreating a ghost row or reporting metadata churn.
        for _ in 0..3 {
            let (sid, changed) = resolve_live_partial_speaker_id(&db, &buffer, &wire);
            assert_eq!(sid.as_deref(), Some(s1_id.as_str()));
            assert!(!changed, "steady-state partials must not mutate speakers");
            assert_eq!(
                buffer.snapshot_speakers().len(),
                1,
                "merged cluster must not resurrect as a ghost row"
            );
        }
        // The wire alias now resolves to the canonical cluster, and finals on
        // the wire label land on the canonical speaker.
        assert_eq!(
            buffer.speaker_id_by_label(&wire).as_deref(),
            Some(s1_id.as_str()),
            "wire alias re-pointed to canonical"
        );
        let (final_row, new_speaker) =
            buffer.push_final_segment(200, 300, "b".into(), None, None, Some(&wire));
        assert!(!new_speaker);
        assert_eq!(final_row.speaker_id.as_deref(), Some(s1_id.as_str()));
    }

    #[test]
    fn multi_print_overlap_enables_auto_recognition_on_cluster() {
        // With two or more confirming prints, auto-recognition is allowed —
        // that's a strong-enough match that Speechmatics' biometric matcher
        // would have to be wrong about multiple independent voice-prints for
        // it to be a false positive.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-overlap").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        for p in ["alice-print-1", "alice-print-2", "alice-print-3"] {
            db.insert_voice_profile_identifier(&profile_id, "speechmatics", p)
                .unwrap();
        }
        let buffer = LiveTranscriptBuffer::new("m-overlap".to_string());
        let _ = buffer.push_final_segment(0, 1000, "hi".to_string(), None, None, Some("S1"));
        let payload = serde_json::json!({
            "speakers": [{
                "label": "S1",
                "speaker_identifiers": [
                    "alice-print-1",
                    "alice-print-2",
                    "alice-print-3",
                    "alice-new-print"
                ]
            }]
        });
        let changed =
            apply_speakers_result_to_live_buffer(&payload, "m-overlap", &db, &buffer).changed;
        assert!(changed, "multi-print overlap must allow auto-recognition");
        let sp = buffer.snapshot_speakers();
        let s1 = sp.iter().find(|s| s.label == "S1").expect("S1");
        assert_eq!(s1.voice_profile_id.as_deref(), Some(profile_id.as_str()));
        assert_eq!(s1.name.as_deref(), Some("Alice"));
    }

    #[test]
    fn identifier_overlap_strengthens_enrollment() {
        // Beyond the auto-recognition threshold, the matched profile's
        // enrollment also grows with any new prints from this session so the
        // next session has a higher chance of clearing the threshold.
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-strengthen").unwrap();
        let profile_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        for p in ["alice-existing-1", "alice-existing-2", "alice-existing-3"] {
            db.insert_voice_profile_identifier(&profile_id, "speechmatics", p)
                .unwrap();
        }
        let buffer = LiveTranscriptBuffer::new("m-strengthen".to_string());
        let _ = buffer.push_final_segment(0, 1000, "hello".to_string(), None, None, Some("S1"));
        let payload = serde_json::json!({
            "speakers": [{
                "label": "S1",
                "speaker_identifiers": [
                    "alice-existing-1",
                    "alice-existing-2",
                    "alice-existing-3",
                    "alice-new-id"
                ]
            }]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-strengthen", &db, &buffer);

        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        let alice = enrollments
            .iter()
            .find(|e| e.profile_name == "Alice")
            .expect("Alice enrollment row");
        assert!(
            alice.identifiers.iter().any(|i| i == "alice-new-id"),
            "two-print overlap must strengthen the enrollment with the new print"
        );
        let _ = profile_id;
    }

    #[test]
    fn scenario_full_session_churn_rename_merge_flush() {
        // Phase 5 capstone (brief 0024): a full live session through the real
        // pipeline surface — five voices, vendor label churn, a mid-session
        // rename, a manual merge — then stop-flush and enrollment finalize.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-e2e").unwrap();
        let buffer = LiveTranscriptBuffer::new("m-e2e".into());

        // Five people speak.
        for (i, label) in ["S1", "S2", "S3", "S4", "S5"].iter().enumerate() {
            let t = i as i64 * 1000;
            buffer.push_final_segment(
                t,
                t + 800,
                format!("hello from {label}"),
                None,
                None,
                Some(label),
            );
        }
        // SpeakersResult delivers three prints per voice.
        let payload = serde_json::json!({
            "speakers": [
                { "label": "S1", "speaker_identifiers": ["v1-a", "v1-b", "v1-c"] },
                { "label": "S2", "speaker_identifiers": ["v2-a", "v2-b", "v2-c"] },
                { "label": "S3", "speaker_identifiers": ["v3-a", "v3-b", "v3-c"] },
                { "label": "S4", "speaker_identifiers": ["v4-a", "v4-b", "v4-c"] },
                { "label": "S5", "speaker_identifiers": ["v5-a", "v5-b", "v5-c"] }
            ]
        });
        apply_speakers_result_to_live_buffer(&payload, "m-e2e", &db, &buffer);
        assert_eq!(buffer.snapshot_speakers_for_ui().len(), 5);

        // Vendor recycles voice one under a fresh label (S7) — the next
        // SpeakersResult shows identical prints and consolidation folds the
        // churn cluster back instead of inventing a sixth speaker.
        buffer.push_final_segment(
            6000,
            6800,
            "more from voice one".into(),
            None,
            None,
            Some("S7"),
        );
        let churn = serde_json::json!({
            "speakers": [
                { "label": "S7", "speaker_identifiers": ["v1-a", "v1-b", "v1-c"] }
            ]
        });
        apply_speakers_result_to_live_buffer(&churn, "m-e2e", &db, &buffer);
        assert_eq!(
            buffer.snapshot_speakers_for_ui().len(),
            5,
            "label churn must not inflate the speaker count"
        );

        // User renames voice one mid-session (manual = terminal identity).
        let s1_id = buffer.speaker_id_by_label("S1").expect("S1 cluster");
        assert!(buffer
            .apply_speaker_name_if_in_buffer(&s1_id, "Alice")
            .is_some());

        // User merges S5 into S4 from the Speakers strip.
        let s4 = buffer
            .snapshot_speakers()
            .into_iter()
            .find(|s| s.label == "S4")
            .expect("S4 row");
        buffer.redirect_diarization_label_to_speaker(
            "S5",
            s4.clone(),
            "manual_meeting_speaker_reassign",
        );
        assert_eq!(buffer.snapshot_speakers_for_ui().len(), 4);

        // Stop: flush RAM to SQLite, then promote enrollment material.
        db.flush_live_transcript_buffer("m-e2e", &buffer).unwrap();
        assert!(finalize_speaker_enrollment_after_flush(&db));

        let speakers = db.get_speakers("m-e2e").unwrap();
        assert_eq!(speakers.len(), 4, "5 voices - 1 manual merge = 4 rows");
        let alice = speakers
            .iter()
            .find(|s| s.name.as_deref() == Some("Alice"))
            .expect("Alice persisted");
        // The churned label travelled with the consolidation merge.
        let aliases = db.get_speaker_aliases(&alice.id).unwrap();
        assert!(aliases.contains(&"S1".to_string()));
        assert!(aliases.contains(&"S7".to_string()));
        // Alice's prints (original + churn batch) enrolled for next session.
        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        let alice_enr = enrollments
            .iter()
            .find(|e| e.profile_name == "Alice")
            .expect("Alice enrollment");
        assert!(alice_enr.identifiers.iter().any(|i| i == "v1-a"));
        // Every line is attributed; S5's line now sits on S4's cluster.
        let segs = db.get_transcript_segments("m-e2e").unwrap();
        assert_eq!(segs.len(), 6);
        assert!(segs.iter().all(|t| t.speaker_id.is_some()));
        let s5_line = segs
            .iter()
            .find(|t| t.text == "hello from S5")
            .expect("S5 line");
        assert_eq!(s5_line.speaker_id.as_deref(), Some(s4.id.as_str()));
    }

    #[test]
    fn flush_then_finalize_enrolls_named_cluster_prints() {
        // Brief 0024 phase 3: replaces the raw SpeakersResult replay queue.
        // A cluster named mid-session with stashed prints must end up with
        // `voice_profile_identifier` rows after flush + finalize, so the
        // next session can enroll the voice.
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-flush-enroll").unwrap();
        let buffer = LiveTranscriptBuffer::new("m-flush-enroll".into());
        let (row, _) = buffer.push_final_segment(0, 500, "hello".into(), None, None, Some("S1"));
        let sid = row.speaker_id.expect("speaker id");
        let _ =
            buffer.observe_prints_for_label("S1", &["fin-print-1".into(), "fin-print-2".into()]);
        assert!(buffer
            .apply_speaker_name_if_in_buffer(&sid, "Alice")
            .is_some());

        db.flush_live_transcript_buffer("m-flush-enroll", &buffer)
            .unwrap();
        let changed = finalize_speaker_enrollment_after_flush(&db);
        assert!(changed, "finalize must promote the stashed prints");

        let enrollments = db.get_enrollments_by_vendor("speechmatics").unwrap();
        let alice = enrollments
            .iter()
            .find(|e| e.profile_name == "Alice")
            .expect("Alice enrollment");
        assert!(alice.identifiers.iter().any(|i| i == "fin-print-1"));
        assert!(alice.identifiers.iter().any(|i| i == "fin-print-2"));
    }

    #[test]
    fn diarization_label_from_partial_uses_last_word() {
        let payload = serde_json::json!({
            "results": [
                {"type": "word", "alternatives": [{"speaker": "S1", "content": "hi"}]},
                {"type": "word", "alternatives": [{"speaker": "S2", "content": "there"}]}
            ]
        });
        assert_eq!(
            diarization_label_from_partial(&payload).as_deref(),
            Some("S2")
        );
    }

    #[test]
    fn splits_a_mixed_provider_message_at_the_speaker_handoff() {
        let payload = serde_json::json!({
            "metadata": {"start_time": 6.0, "end_time": 9.0},
            "results": [
                {"type": "word", "start_time": 6.0, "end_time": 6.4, "alternatives": [{"speaker": "S2", "content": "abroad", "language": "en"}]},
                {"type": "punctuation", "alternatives": [{"content": "."}]},
                {"type": "word", "start_time": 6.6, "end_time": 7.0, "alternatives": [{"speaker": "S3", "content": "I've", "language": "en"}]},
                {"type": "word", "start_time": 7.0, "end_time": 7.3, "alternatives": [{"speaker": "S3", "content": "arrived", "language": "en"}]},
                {"type": "punctuation", "alternatives": [{"content": "."}]}
            ]
        });

        let spans = contiguous_speaker_text_spans(&payload);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].speaker_label.as_deref(), Some("S2"));
        assert_eq!(spans[0].text, "abroad.");
        assert_eq!(spans[1].speaker_label.as_deref(), Some("S3"));
        assert_eq!(spans[1].text, "I've arrived.");
        assert_eq!(spans[1].start_ms, 6_600);
    }

    #[test]
    fn incoming_mixed_partial_and_final_share_a_key_while_outgoing_span_stays_distinct() {
        let app = tauri::test::mock_app();
        let partials = Arc::new(TestMutex::new(Vec::<Value>::new()));
        let partial_sink = Arc::clone(&partials);
        app.handle().listen("transcript-partial", move |event| {
            if let Ok(payload) = serde_json::from_str::<Value>(event.payload()) {
                partial_sink.lock().unwrap().push(payload);
            }
        });
        let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
        let buffer = Arc::new(LiveTranscriptBuffer::new("m-mixed-turn-keys".into()));
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let payload = serde_json::json!({
            "metadata": {
                "start_time": 6.0,
                "end_time": 7.3,
                "transcript": "abroad. I've arrived."
            },
            "results": [
                {"type": "word", "start_time": 6.0, "end_time": 6.4, "alternatives": [{"speaker": "S2", "content": "abroad", "language": "en"}]},
                {"type": "punctuation", "alternatives": [{"content": "."}]},
                {"type": "word", "start_time": 6.6, "end_time": 7.0, "alternatives": [{"speaker": "S3", "content": "I've", "language": "en"}]},
                {"type": "word", "start_time": 7.0, "end_time": 7.3, "alternatives": [{"speaker": "S3", "content": "arrived", "language": "en"}]},
                {"type": "punctuation", "alternatives": [{"content": "."}]}
            ]
        });

        emit_partial(
            &payload,
            "m-mixed-turn-keys",
            &db,
            app.handle(),
            Some(&buffer),
            Some(&epoch),
        );
        emit_segment(
            &payload,
            "m-mixed-turn-keys",
            &db,
            app.handle(),
            Some(&buffer),
            Some(&epoch),
        );
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));

        let partials = partials.lock().unwrap();
        assert_eq!(partials.len(), 1, "{partials:?}");
        assert_eq!(partials[0]["text"], "I've arrived.");
        let provider_token = partials[0]["provider_turn_token"]
            .as_str()
            .expect("opaque provider evidence token");
        assert!(provider_token.starts_with("provider-"), "{provider_token}");
        assert_ne!(provider_token, "S3");
        let partial_key = partials[0]["turn_key"]
            .as_str()
            .expect("incoming partial key");
        let rows = buffer.snapshot_segments();
        assert_eq!(rows.len(), 2, "{rows:?}");
        let outgoing = rows
            .iter()
            .find(|row| row.text == "abroad.")
            .expect("outgoing span");
        let incoming = rows
            .iter()
            .find(|row| row.text == "I've arrived.")
            .expect("incoming span");
        assert_eq!(incoming.turn_key.as_deref(), Some(partial_key));
        assert_ne!(outgoing.turn_key, incoming.turn_key);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cross_vendor_acceptance_speechmatics_raw_handoff_is_pure_keyed_and_terminal() {
        let app = tauri::test::mock_app();
        let emitted = Arc::new(TestMutex::new(Vec::<Value>::new()));
        for event_name in ["transcript-partial", "transcript-segment"] {
            let sink = Arc::clone(&emitted);
            app.handle().listen(event_name, move |event| {
                if let Ok(payload) = serde_json::from_str::<Value>(event.payload()) {
                    sink.lock().unwrap().push(payload);
                }
            });
        }
        let db = Arc::new(DbHandle::open_in_memory().expect("in-memory acceptance db"));
        let buffer = Arc::new(LiveTranscriptBuffer::new(
            "cross-vendor-speechmatics".into(),
        ));
        buffer.set_local_first(true);
        buffer.record_local_speaker_segment(0, 3_000, "owner-a".into());
        buffer.record_local_speaker_segment(3_000, 4_200, "owner-b".into());
        buffer.record_local_speaker_segment(4_200, 7_200, "owner-a".into());
        let epoch = buffer.begin_vendor_epoch("speechmatics");

        let word = |content: &str, speaker: &str, start: f64, end: f64| {
            json!({
                "type": "word",
                "start_time": start,
                "end_time": end,
                "alternatives": [{
                    "content": content,
                    "speaker": speaker,
                    "language": "en",
                    "confidence": 0.9
                }]
            })
        };
        let script = vec![
            json!({
                "message": "AddPartialTranscript",
                "metadata": {"start_time": 3.0, "end_time": 4.2, "transcript": "brief reply"},
                "results": [
                    word("brief", "S8", 3.0, 3.5),
                    word("reply", "S8", 3.5, 4.2)
                ]
            }),
            json!({
                "message": "AddTranscript",
                "metadata": {"start_time": 0.0, "end_time": 4.2, "transcript": "opening words brief reply"},
                "results": [
                    word("opening", "S7", 0.0, 1.5),
                    word("words", "S7", 1.5, 3.0),
                    word("brief", "S8", 3.0, 3.5),
                    word("reply", "S8", 3.5, 4.2)
                ]
            }),
            json!({
                "message": "SpeakersResult",
                "speakers": [
                    {"label": "S8", "speaker_identifiers": ["synthetic-print"]},
                    {"label": "../../hostile-raw-owner", "speaker_identifiers": ["hostile-print"]}
                ]
            }),
            json!({
                "message": "AddTranscript",
                "metadata": {"start_time": 4.2, "end_time": 7.2, "transcript": "opening returns"},
                "results": [
                    word("opening", "S7", 4.2, 5.7),
                    word("returns", "S7", 5.7, 7.2)
                ]
            }),
            json!({"message": "EndOfTranscript"}),
        ];
        let (websocket, vendor) =
            super::super::socket_test_support::scripted_provider_websocket(script).await;
        let (_ws_tx, ws_rx) = websocket.split();
        let (_stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
        let outcome = recv_messages_loop(
            ws_rx,
            "cross-vendor-speechmatics".to_string(),
            db,
            app.handle().clone(),
            Some(Arc::clone(&buffer)),
            Some(epoch),
            &mut stop_rx,
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .expect("Speechmatics raw replay");
        let _ = vendor.await;

        assert!(matches!(outcome, StreamExit::Stopped));
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
        super::super::socket_test_support::assert_cross_vendor_aba_rows(
            &buffer.snapshot_segments(),
            &["opening words", "brief reply", "opening returns"],
            ["owner-a", "owner-b", "owner-a"],
        );
        let emitted_guard = emitted.lock().unwrap();
        let partial = emitted_guard
            .iter()
            .find(|payload| payload.get("id").is_none())
            .expect("incoming Speechmatics partial");
        assert_eq!(
            partial["turn_key"].as_str(),
            buffer.snapshot_segments()[1].turn_key.as_deref(),
            "the incoming partial and matching final changed rows"
        );
        assert_eq!(
            buffer.stream_evidence_snapshot().completion_state,
            "complete"
        );
        let serialized = serde_json::to_string(&*emitted_guard).unwrap();
        super::super::socket_test_support::assert_no_raw_provider_label(
            &serialized,
            &[
                "S7",
                "S8",
                "synthetic-print",
                "../../hostile-raw-owner",
                "hostile-print",
            ],
        );
    }

    #[test]
    fn final_confidence_is_meaned_per_emitted_speaker_span() {
        let payload = serde_json::json!({
            "metadata": {"start_time": 0.0, "end_time": 2.0},
            "results": [
                {"type": "word", "start_time": 0.0, "end_time": 0.5, "alternatives": [{"speaker": "S1", "content": "one", "confidence": 0.9}]},
                {"type": "punctuation", "alternatives": [{"content": ".", "confidence": 0.01}]},
                {"type": "word", "start_time": 1.0, "end_time": 1.5, "alternatives": [{"speaker": "S2", "content": "two", "confidence": 0.6}]},
                {"type": "word", "start_time": 1.5, "end_time": 2.0, "alternatives": [{"speaker": "S2", "content": "three", "confidence": 0.8}]}
            ]
        });

        assert!(
            (mean_word_confidence(&payload).expect("final confidence") - 0.766_666_666_666_666_7)
                .abs()
                < 1e-12
        );
        let spans = contiguous_speaker_text_spans(&payload);
        assert_eq!(spans[0].confidence(), Some(0.9));
        assert_eq!(spans[1].confidence(), Some(0.7));

        let unavailable = serde_json::json!({
            "results": [{"type": "word", "alternatives": [{"content": "word"}]}]
        });
        assert_eq!(mean_word_confidence(&unavailable), None);
    }

    #[test]
    fn final_words_become_timestamped_lexical_evidence_without_invented_scores() {
        let payload = serde_json::json!({
            "metadata": {"start_time": 4.0, "end_time": 5.0},
            "results": [
                {"type": "word", "start_time": 4.0, "end_time": 4.4, "alternatives": [{"content": "Alice", "confidence": 0.91}]},
                {"type": "punctuation", "alternatives": [{"content": ","}]},
                {"type": "word", "start_time": 4.5, "end_time": 5.0, "alternatives": [{"content": "ships"}]}
            ]
        });

        assert_eq!(
            lexical_evidence_from_results(&payload),
            vec![
                crate::db::TranscriptLexicalEvidenceJson {
                    text: "Alice".into(),
                    start_ms: 4_000,
                    end_ms: 4_400,
                    score: Some(0.91),
                },
                crate::db::TranscriptLexicalEvidenceJson {
                    text: "ships".into(),
                    start_ms: 4_500,
                    end_ms: 5_000,
                    score: None,
                },
            ]
        );
    }

    #[test]
    fn mixed_speaker_final_keeps_lexical_evidence_with_its_emitted_span() {
        let payload = serde_json::json!({
            "metadata": {"start_time": 0.0, "end_time": 2.0},
            "results": [
                {"type": "word", "start_time": 0.0, "end_time": 0.5, "alternatives": [{"speaker": "S1", "content": "Alice", "confidence": 0.9}]},
                {"type": "word", "start_time": 1.0, "end_time": 1.5, "alternatives": [{"speaker": "S2", "content": "Bob", "confidence": 0.7}]},
                {"type": "word", "start_time": 1.5, "end_time": 2.0, "alternatives": [{"speaker": "S2", "content": "ships", "confidence": 0.8}]}
            ]
        });

        let spans = contiguous_speaker_text_spans(&payload);
        assert_eq!(
            spans
                .iter()
                .map(|span| {
                    span.lexical_evidence
                        .iter()
                        .map(|unit| unit.text.as_str())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>(),
            vec![vec!["Alice"], vec!["Bob", "ships"]]
        );
    }

    #[test]
    fn preserves_the_incoming_speakers_short_opening_before_a_pause() {
        let payload = serde_json::json!({
            "metadata": {"start_time": 6.0, "end_time": 10.0},
            "results": [
                {"type": "word", "start_time": 6.0, "end_time": 6.4, "alternatives": [{"speaker": "S2", "content": "widening", "language": "en"}]},
                {"type": "word", "start_time": 6.4, "end_time": 6.7, "alternatives": [{"speaker": "S3", "content": "tail", "language": "en"}]},
                {"type": "word", "start_time": 8.0, "end_time": 8.3, "alternatives": [{"speaker": "S3", "content": "I've", "language": "en"}]},
                {"type": "word", "start_time": 8.3, "end_time": 8.6, "alternatives": [{"speaker": "S3", "content": "arrived", "language": "en"}]}
            ]
        });

        let spans = contiguous_speaker_text_spans(&payload);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].speaker_label.as_deref(), Some("S2"));
        assert_eq!(spans[0].text, "widening");
        assert_eq!(spans[1].speaker_label.as_deref(), Some("S3"));
        assert_eq!(spans[1].text, "tail I've arrived");
    }

    #[test]
    fn mixed_final_preserves_unlabelled_words_and_lexical_evidence() {
        let app = tauri::test::mock_app();
        let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
        let buffer = Arc::new(LiveTranscriptBuffer::new("unlabelled-boundaries".into()));
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let payload = serde_json::json!({
            "metadata": {"start_time": 0.0, "end_time": 1.6, "transcript": "Opening alpha between beta"},
            "results": [
                {"type":"word", "start_time":0.0, "end_time":0.4, "alternatives":[{"content":"Opening", "confidence":0.9}]},
                {"type":"word", "start_time":0.4, "end_time":0.8, "alternatives":[{"content":"alpha", "speaker":"S1", "confidence":0.8}]},
                {"type":"word", "start_time":0.8, "end_time":1.2, "alternatives":[{"content":"between"}]},
                {"type":"word", "start_time":1.2, "end_time":1.6, "alternatives":[{"content":"beta", "speaker":"S2", "confidence":0.7}]}
            ]
        });
        emit_segment(
            &payload,
            "unlabelled-boundaries",
            &db,
            app.handle(),
            Some(&buffer),
            Some(&epoch),
        );
        let rows = buffer.snapshot_segments();
        assert_eq!(
            rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            ["Opening", "alpha", "between", "beta"]
        );
        let evidence_by_row = buffer.snapshot_lexical_evidence();
        let evidence = rows
            .iter()
            .flat_map(|r| evidence_by_row[&r.id].iter())
            .collect::<Vec<_>>();
        assert_eq!(
            evidence
                .iter()
                .map(|e| (e.text.as_str(), e.start_ms, e.end_ms, e.score))
                .collect::<Vec<_>>(),
            [
                ("Opening", 0, 400, Some(0.9)),
                ("alpha", 400, 800, Some(0.8)),
                ("between", 800, 1200, None),
                ("beta", 1200, 1600, Some(0.7)),
            ]
        );
    }

    #[test]
    fn mixed_final_preserves_leading_and_boundary_punctuation() {
        let payload = serde_json::json!({
            "metadata": {"start_time":0.0, "end_time":1.0},
            "results": [
                {"type":"punctuation", "alternatives":[{"content":"…"}]},
                {"type":"word", "start_time":0.2, "end_time":0.4, "alternatives":[{"content":"alpha", "speaker":"S1"}]},
                {"type":"punctuation", "alternatives":[{"content":"."}]},
                {"type":"word", "start_time":0.5, "end_time":1.0, "alternatives":[{"content":"beta", "speaker":"S2"}]},
                {"type":"punctuation", "alternatives":[{"content":"!"}]}
            ]
        });
        let spans = contiguous_speaker_text_spans(&payload);
        assert_eq!(
            spans.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["… alpha.", "beta!"]
        );
        assert_eq!(
            spans.iter().flat_map(|s| s.lexical_evidence.iter()).count(),
            2
        );
        assert_eq!(
            spans[0].start_ms, 200,
            "untimed punctuation must not pad the acoustic interval"
        );
    }

    #[test]
    fn span_labels_preserve_missing_evidence_and_speaker_order() {
        for labels in [
            vec![None, Some("S1"), Some("S2")],
            vec![Some("S1"), None, Some("S2")],
            vec![Some("S1"), Some("S2"), Some("S1")],
            vec![Some("S1"), None],
            vec![None, None],
        ] {
            let results = labels
                .iter()
                .enumerate()
                .map(|(index, label)| {
                    serde_json::json!({
                        "type":"word", "start_time": index as f64, "end_time": index as f64 + 0.5,
                        "alternatives":[{"content":format!("word{index}"), "speaker":label}]
                    })
                })
                .collect::<Vec<_>>();
            let spans = contiguous_speaker_text_spans(&serde_json::json!({"results":results}));
            let emitted = spans
                .iter()
                .flat_map(|span| {
                    span.lexical_evidence
                        .iter()
                        .map(|word| (word.text.clone(), span.speaker_label.as_deref()))
                })
                .collect::<Vec<_>>();
            let expected = labels
                .iter()
                .enumerate()
                .map(|(i, label)| (format!("word{i}"), *label))
                .collect::<Vec<_>>();
            assert_eq!(emitted, expected);
        }
    }

    #[test]
    fn unlabelled_partial_tail_has_no_borrowed_provider_token() {
        let app = tauri::test::mock_app();
        let partials = Arc::new(TestMutex::new(Vec::<Value>::new()));
        let sink = Arc::clone(&partials);
        app.handle().listen("transcript-partial", move |event| {
            sink.lock()
                .unwrap()
                .push(serde_json::from_str(event.payload()).unwrap());
        });
        let db = Arc::new(DbHandle::open_in_memory().expect("in-memory db"));
        let buffer = Arc::new(LiveTranscriptBuffer::new("unlabelled-partial".into()));
        buffer.set_local_first(true);
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let payload = serde_json::json!({
            "metadata":{"start_time":0.0,"end_time":1.0,"transcript":"alpha tail"},
            "results":[
                {"type":"word","start_time":0.0,"end_time":0.5,"alternatives":[{"content":"alpha","speaker":"S1"}]},
                {"type":"word","start_time":0.5,"end_time":1.0,"alternatives":[{"content":"tail"}]}
            ]
        });
        emit_partial(
            &payload,
            "unlabelled-partial",
            &db,
            app.handle(),
            Some(&buffer),
            Some(&epoch),
        );
        assert!(super::super::live_common::drain_ordered_events(
            &buffer,
            Duration::from_secs(2)
        ));
        let partials = partials.lock().unwrap();
        assert_eq!(partials.len(), 1);
        assert_eq!(
            partials[0]["text"], "alpha tail",
            "a missing label is not evidence to discard uncommitted opening words"
        );
        assert!(partials[0]["provider_turn_token"].is_null());
        assert!(partials[0]["speaker_id"].is_null());
    }

    #[test]
    fn diarization_label_from_final_ignores_trailing_speaker_blip() {
        let payload = serde_json::json!({
            "results": [
                {"type": "word", "start_time": 0.00, "end_time": 0.45, "alternatives": [{"speaker": "S1", "content": "we"}]},
                {"type": "word", "start_time": 0.45, "end_time": 0.90, "alternatives": [{"speaker": "S1", "content": "should"}]},
                {"type": "word", "start_time": 0.90, "end_time": 1.35, "alternatives": [{"speaker": "S1", "content": "ship"}]},
                {"type": "word", "start_time": 1.35, "end_time": 1.80, "alternatives": [{"speaker": "S1", "content": "this"}]},
                {"type": "word", "start_time": 1.80, "end_time": 1.92, "alternatives": [{"speaker": "S2", "content": "yeah"}]}
            ]
        });

        // Partials keep using the newest word so the live UI can react quickly
        // at a speaker handoff.
        assert_eq!(
            diarization_label_from_partial(&payload).as_deref(),
            Some("S2")
        );
        // Finals use the dominant label so one trailing blip does not create a
        // committed garbage speaker row.
        assert_eq!(
            diarization_label_from_final(&payload).as_deref(),
            Some("S1")
        );
    }

    #[test]
    fn diarization_label_from_final_uses_dominant_incoming_speaker() {
        let payload = serde_json::json!({
            "results": [
                {"type": "word", "start_time": 0.00, "end_time": 0.10, "alternatives": [{"speaker": "S1", "content": "okay"}]},
                {"type": "word", "start_time": 0.10, "end_time": 0.55, "alternatives": [{"speaker": "S2", "content": "the"}]},
                {"type": "word", "start_time": 0.55, "end_time": 1.00, "alternatives": [{"speaker": "S2", "content": "answer"}]},
                {"type": "word", "start_time": 1.00, "end_time": 1.45, "alternatives": [{"speaker": "S2", "content": "is"}]},
                {"type": "word", "start_time": 1.45, "end_time": 1.90, "alternatives": [{"speaker": "S2", "content": "yes"}]}
            ]
        });

        assert_eq!(
            diarization_label_from_final(&payload).as_deref(),
            Some("S2")
        );
    }

    #[test]
    fn partial_speaker_switch_resolves_incoming_cluster_immediately() {
        use crate::live_transcript_buffer::LiveTranscriptBuffer;
        let db = Arc::new(DbHandle::open_in_memory().unwrap());
        db.insert_meeting("m-partial-turn").unwrap();
        let alice_id = db.upsert_voice_profile_by_name("Alice").unwrap();
        let buffer = LiveTranscriptBuffer::new("m-partial-turn".to_string());
        let _ = buffer.push_final_segment(0, 1000, "from alice".into(), None, None, Some("S1"));
        assert!(
            buffer.apply_voice_profile_recognition_for_label(
                "S1",
                &alice_id,
                "Alice",
                RecognitionSource::PrintOverlap,
            ),
            "alice linked"
        );
        let alice_row = buffer.speaker_id_by_label("S1").expect("alice row");

        let payload = serde_json::json!({
            "results": [
                {"type": "word", "alternatives": [{"speaker": "S1", "content": "handoff"}]},
                {"type": "word", "alternatives": [{"speaker": "S2", "content": "bob"}]}
            ]
        });
        let label = diarization_label_from_partial(&payload).expect("label");
        assert_eq!(label, "S2");
        let (bob_row, _) = resolve_live_partial_speaker_id(&db, &buffer, &label);
        let bob_row = bob_row.expect("bob row created on partial");
        assert_ne!(
            bob_row, alice_row,
            "incoming speaker must not reuse Alice's row"
        );
    }

    #[test]
    fn classifies_non_retryable_auth_errors() {
        assert!(is_non_retryable_error(
            "Speechmatics connect: HTTP status 401 Unauthorized"
        ));
        assert!(is_non_retryable_error("Speechmatics: forbidden"));
        assert!(is_non_retryable_error("Speechmatics: Not Authorized"));
        assert!(!is_non_retryable_error(
            "Speechmatics handshake timed out after 10s"
        ));
    }

    #[test]
    fn frame_pacing_matches_mixer_tick() {
        assert_eq!(CAPTURE_TICK_MS, crate::audio::mixer::tick_ms_for_tests());
        // Safety wake must be slow enough to be negligible compared to
        // notify-driven activity but tight enough that backlog management
        // (skip-to-live, ring trim) still runs during long silences.
        const {
            assert!(SAFETY_WAKE_MS >= 100 && SAFETY_WAKE_MS <= 1000);
        }
        let uplink = crate::ipc::settings::LiveTranscriptUplinkSettings::from_settings(
            &crate::ipc::settings::Settings::default(),
        );
        // 4.0 since 2026-08-19: the stated default moved to where behaviour
        // already was, because the transport had been raising 2.0 to 4.0.
        assert!((uplink.max_ring_seconds - 4.0).abs() < f64::EPSILON);
        assert!((uplink.skip_after_seconds - 1.0).abs() < f64::EPSILON);
        assert_eq!(uplink.skip_keep_ms, 300);
    }

    #[test]
    fn frame_size_is_in_streaming_stt_sweet_spot() {
        // Industry guidance (Speechmatics quickstart, Deepgram docs) puts the
        // streaming STT audio-frame sweet spot at 20-100 ms. Smaller frames
        // add WebSocket framing + tokio scheduling overhead with no server-side
        // latency win because the ASR backend re-buffers internally before
        // running inference. Larger frames add capture-to-wire alignment
        // latency. This guards future "let's make it more real-time" tweaks
        // from regressing into pure overhead.
        assert!(
            (20..=100).contains(&UPLINK_BATCH_MS),
            "UPLINK_BATCH_MS={UPLINK_BATCH_MS} ms is outside the recommended 20-100 ms range"
        );
    }

    #[test]
    fn backlog_is_hard_bounded_when_explicit_skip_is_disabled() {
        let defaults = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: false,
            max_ring_seconds: 2.0,
            skip_after_seconds: 1.0,
            skip_keep_ms: 300,
        };
        assert!(
            !should_skip_to_live(defaults, 16_000 * 30, 16_000),
            "explicit skip remains a separate user control"
        );
        assert!(
            should_shed_uplink(
                16_000 * 30,
                (uplink_ring_cap_seconds(defaults.max_ring_seconds) * 16_000.0) as usize,
                (uplink_ring_ceiling_seconds(defaults.max_ring_seconds) * 16_000.0) as usize,
                16_000,
                None,
            ),
            "the hard ceiling applies even before a drain-rate sample exists"
        );

        let explicit = LiveTranscriptUplinkSettings {
            skip_to_live_enabled: true,
            ..defaults
        };
        assert!(!should_skip_to_live(explicit, 16_000 / 2, 16_000));
        assert!(should_skip_to_live(explicit, 16_000, 16_000));
    }
}

/// Real-vendor latency probe (LUM-0191 criterion 5). Sibling of the Soniox one;
/// the point is the comparison, since "Soniox feels laggier" is only meaningful
/// against another vendor measured the same way.
#[cfg(test)]
mod latency_probe {
    use std::time::{Duration, Instant};

    use futures_util::{SinkExt, StreamExt};
    use serde_json::{json, Value};
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::Message;

    use super::{realtime_ws_endpoint, start_recognition_message};

    const RATE: u32 = 16_000;
    const PROBE_SECONDS: usize = 30;
    const FRAME_MS: usize = 100;

    fn fixture_pcm() -> Vec<i16> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/audio/librispeech");
        let mut pcm: Vec<i16> = Vec::new();
        for name in ["1089.wav", "1188.wav", "121.wav", "1221.wav"] {
            let mut reader = hound::WavReader::open(root.join(name)).expect("open fixture");
            pcm.extend(reader.samples::<i16>().map(|s| s.expect("pcm")));
        }
        pcm.truncate(PROBE_SECONDS * RATE as usize);
        pcm
    }

    #[tokio::test]
    #[ignore = "real Speechmatics call — set LUMEN_SPEECHMATICS_API_KEY and run with --ignored"]
    async fn speechmatics_first_word_latency() {
        let Ok(api_key) = std::env::var("LUMEN_SPEECHMATICS_API_KEY") else {
            eprintln!("skip: LUMEN_SPEECHMATICS_API_KEY not set");
            return;
        };
        let mut request = realtime_ws_endpoint("eu1")
            .into_client_request()
            .expect("request");
        request.headers_mut().insert(
            "Authorization",
            format!("Bearer {api_key}").parse().expect("auth header"),
        );
        let (socket, _) = tokio_tungstenite::connect_async(request)
            .await
            .expect("connect speechmatics");
        let (mut tx, mut rx) = socket.split();
        // The same shape production sends, at the shipping "speed" preset
        // (0.7 s / fixed). A fabricated config is rejected *after* the auth
        // handshake succeeds, which reads confusingly as an auth problem — the
        // server's own words are the fastest way to see the difference.
        let diarization_cfg = json!({
            "get_speakers": true,
            "speaker_sensitivity": 0.5,
            "prefer_current_speaker": true,
            "max_speakers": 8,
        });
        let start =
            start_recognition_message("en", "enhanced", diarization_cfg, 0.7, "fixed", None);
        tx.send(Message::Text(start.to_string()))
            .await
            .expect("send StartRecognition");

        // Read the handshake reply before streaming: a rejected StartRecognition
        // closes the socket, and "AlreadyClosed" on the first audio frame says
        // nothing about why.
        // Speechmatics sends session-usage info before RecognitionStarted, so
        // read until the session is actually open rather than assuming the first
        // message is the answer.
        loop {
            match tokio::time::timeout(Duration::from_secs(10), rx.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => {
                    // A rejected key is the owner's to fix, and it must not read as a
                    // latency result or as a code defect. Say so plainly and stop.
                    if text.contains("\"Error\"") {
                        eprintln!("skip: Speechmatics refused the session - {text}");
                        return;
                    }
                    println!("[speechmatics handshake] {text}");
                    if text.contains("RecognitionStarted") {
                        break;
                    }
                }
                Ok(Some(Ok(other))) => println!("[speechmatics handshake] non-text: {other:?}"),
                Ok(Some(Err(error))) => {
                    eprintln!("skip: Speechmatics handshake error: {error}");
                    return;
                }
                Ok(None) => {
                    eprintln!("skip: Speechmatics closed before replying to StartRecognition");
                    return;
                }
                Err(_) => {
                    println!("[speechmatics handshake] no RecognitionStarted within 10s");
                    break;
                }
            }
        }

        let pcm = fixture_pcm();
        let frame = FRAME_MS * RATE as usize / 1_000;
        let started = Instant::now();
        let mut first_partial: Option<Duration> = None;
        let mut first_final: Option<Duration> = None;

        for (index, chunk) in pcm.chunks(frame).enumerate() {
            let mut bytes = Vec::with_capacity(chunk.len() * 2);
            for sample in chunk {
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            tx.send(Message::Binary(bytes)).await.expect("send audio");
            let target = Duration::from_millis(((index + 1) * FRAME_MS) as u64);
            if let Some(wait) = target.checked_sub(started.elapsed()) {
                tokio::time::sleep(wait).await;
            }
            while let Ok(Some(Ok(message))) =
                tokio::time::timeout(Duration::from_millis(1), rx.next()).await
            {
                let Message::Text(text) = message else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let kind = value.get("message").and_then(Value::as_str).unwrap_or("");
                let has_words = value
                    .get("results")
                    .and_then(Value::as_array)
                    .is_some_and(|results| !results.is_empty());
                if !has_words {
                    continue;
                }
                let elapsed = started.elapsed();
                if kind == "AddPartialTranscript" {
                    first_partial.get_or_insert(elapsed);
                } else if kind == "AddTranscript" {
                    first_partial.get_or_insert(elapsed);
                    first_final.get_or_insert(elapsed);
                }
            }
        }

        println!(
            "[latency speechmatics] first partial {first_partial:?} | first final {first_final:?}"
        );
        assert!(
            first_partial.is_some(),
            "Speechmatics produced no words for {PROBE_SECONDS}s of speech"
        );
    }
}
