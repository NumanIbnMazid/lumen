//! Mirrors `@lumen/shared-contracts` shapes for serde IPC + offline cache.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedEnvelope<T> {
    pub payload: T,
    pub signature: String,
    pub alg: String,
    pub key_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanFeatureFlags {
    pub ai_assistant: bool,
    pub batch_reprocess: bool,
    pub cloud_sync: bool,
    pub export: bool,
    pub team_admin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntitlementSnapshot {
    pub user_id: String,
    pub plan_slug: String,
    pub plan_revision_id: String,
    pub status: String,
    pub included_minutes: i64,
    pub minutes_used: i64,
    pub minutes_remaining: i64,
    pub ai_credits: i64,
    pub ai_credits_used: i64,
    pub ai_credits_remaining: i64,
    pub concurrency_limit: i64,
    pub features: PlanFeatureFlags,
    /// Admin-granted per-user permission to use bring-your-own-key mode. Default
    /// false → fully managed. Set from the dashboard; rides in the signed
    /// entitlement so it cannot be self-granted.
    #[serde(default)]
    pub byok_enabled: bool,
    pub period_end: i64,
    pub issued_at: i64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedFieldPolicy<T> {
    pub value: T,
    pub locked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed: Option<Vec<T>>,
}

/// Signed Soniox endpoint policy. The direct desktop streamer consumes it; the
/// relay fallback also receives the same policy in its one-shot ticket.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SonioxEndpointing {
    pub enabled: bool,
    pub latency_adjustment_level: i64,
    pub sensitivity: f64,
    pub max_delay_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveManagedConfig {
    pub region: ManagedFieldPolicy<String>,
    pub live_accuracy: ManagedFieldPolicy<String>,
    pub batch_accuracy: ManagedFieldPolicy<String>,
    pub transcript_latency: ManagedFieldPolicy<String>,
    pub recap_model: String,
    pub chat_model: String,
    pub max_speakers: i64,
    pub speaker_threshold: f64,
    /// Local acoustic-engine match cutoff (LUM-0056), distinct from
    /// `speaker_threshold` (a Speechmatics vendor-diarization knob, range
    /// 0.6–0.95). This is the cosine cutoff `SpeakerEngine` folds a turn into an
    /// existing voice at; its useful range is lower (~0.4–0.7 for CAM++). Absent
    /// until the server serves it → engine falls back to the compiled default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acoustic_match_threshold: Option<f64>,
    /// Signed cadence (ms) between local speaker-engine rolling contexts. The
    /// desktop clamps it to the quality-safe 2–8s band before a session starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_context_advance_ms: Option<i64>,
    /// Source of speaker identity (LUM-0073a): `"local"` attributes each vendor
    /// text final to the locally-derived speaker timeline (pyannote-seg +
    /// ResNet34), making identity vendor-independent; anything else (or absent)
    /// keeps the legacy vendor-diarization-label attribution. Server-flippable
    /// per plan after the DER gate passes; defaults to vendor for safety.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_identity_source: Option<String>,
    /// Optional only for backwards compatibility with envelopes issued before
    /// relay endpoint controls existed. `None` is omitted again on
    /// re-serialization so those older signed payloads still verify.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soniox_endpointing: Option<SonioxEndpointing>,
    #[serde(default)]
    pub post_meeting_batch_enabled: bool,
}

pub type SignedEntitlement = SignedEnvelope<EntitlementSnapshot>;
pub type SignedConfig = SignedEnvelope<EffectiveManagedConfig>;

/// How to connect the live session, decided server-side from the routed vendor
/// (LUM-0062). `direct` carries a short-lived vendor token; `relay` carries a
/// single-use ticket for Lumen's own audio relay (the vendor key stays server-side).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum LiveGrant {
    Direct {
        vendor: String,
        token: String,
        #[serde(rename = "wssUrl")]
        wss_url: String,
        #[serde(rename = "expiresAtMs")]
        expires_at_ms: i64,
    },
    Relay {
        vendor: String,
        #[serde(rename = "relayWssUrl")]
        relay_wss_url: String,
        #[serde(rename = "relayTicket")]
        relay_ticket: String,
        #[serde(rename = "expiresAtMs")]
        expires_at_ms: i64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTokenResponse {
    pub session_id: String,
    pub token: String,
    pub wss_url: String,
    pub expires_at_ms: i64,
    pub region: String,
    pub minutes_remaining: i64,
    pub warn: bool,
    /// Source of truth for how to connect. Absent from older API builds → the
    /// flat token/wss_url (Speechmatics direct) is used as fallback.
    #[serde(default)]
    pub grant: Option<LiveGrant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudStatusPayload {
    pub managed_mode: bool,
    pub entitlement: Option<EntitlementSnapshot>,
    pub config: Option<EffectiveManagedConfig>,
    pub snapshot_usable: bool,
    pub api_base: Option<String>,
    /// Landing page account URL for billing / plan changes (optional).
    pub account_portal_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialClaimPayload {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_credits: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

// ---------------------------------------------------------------------------
// LUM-0121 — managed live-credential renewal for mid-session reconnects
// ---------------------------------------------------------------------------

/// Accept a managed direct URL only when it is pinned to the selected vendor.
/// The token is short-lived, but sending it to a redirected host would still
/// disclose a live-session credential.
pub(crate) fn validate_direct_wss_url(vendor: &str, wss_url: &str) -> Result<String, String> {
    let matches = |expected: &str| vendor.trim().eq_ignore_ascii_case(expected);
    let url = wss_url.trim();
    // Test-only loopback allowance for the reconnect injector (LUM-0088/0121):
    // `cfg(test)` code does not exist in shipping builds, so the production pin
    // set is unchanged.
    #[cfg(test)]
    if url.starts_with("ws://127.0.0.1:") {
        return Ok(url.to_string());
    }
    let valid = if matches("soniox") {
        url == "wss://stt-rt.soniox.com/transcribe-websocket"
    } else if matches("elevenlabs") {
        const BASE: &str = "wss://api.elevenlabs.io/v1/speech-to-text/realtime";
        url == BASE
            || url
                .strip_prefix(BASE)
                .is_some_and(|tail| tail.starts_with('?'))
    } else if matches("speechmatics") {
        let Some(rest) = url.strip_prefix("wss://") else {
            return Err("Managed live grant URL must use wss://".to_string());
        };
        let Some((host, path)) = rest.split_once('/') else {
            return Err("Managed Speechmatics grant URL is missing /v2".to_string());
        };
        matches!(
            host,
            "global.rt.speechmatics.com" | "eu.rt.speechmatics.com" | "us.rt.speechmatics.com"
        ) && (path == "v2" || path.starts_with("v2?"))
    } else {
        false
    };
    valid
        .then(|| url.to_string())
        .ok_or_else(|| format!("Managed live grant returned an invalid {vendor} WebSocket URL"))
}

/// How a live streamer refreshes its credential when it reconnects mid-session.
///
/// Managed direct grants are SINGLE-USE (Soniox scoped temporary key,
/// ElevenLabs single-use realtime token): a reconnect that replays the spent
/// credential can never authenticate. BYO master keys are reusable.
#[derive(Debug, Clone)]
pub enum LiveCredentialRenewal {
    /// BYO key — reconnects reuse the existing credential.
    Reusable,
    /// Managed direct grant — re-mint via `/session/token` for this meeting.
    /// The server's `openSession` is an upsert keyed on (user, session), so a
    /// re-grant refreshes the same session row — no double concurrency count.
    Managed { meeting_id: String },
}

pub struct FreshDirectCredential {
    pub token: String,
    pub wss_url: String,
}

/// Obtain a fresh direct credential for a reconnect attempt, or `None` when
/// the session authenticates with a reusable BYO key. The minted grant must be
/// a Direct grant for the SAME vendor with a pinned WSS URL — anything else is
/// an error rather than a silent vendor/mode switch mid-meeting.
pub fn fresh_direct_credential(
    renewal: &LiveCredentialRenewal,
    expected_vendor: &str,
    mint: &dyn Fn(&str) -> Result<SessionTokenResponse, String>,
) -> Result<Option<FreshDirectCredential>, String> {
    let LiveCredentialRenewal::Managed { meeting_id } = renewal else {
        return Ok(None);
    };
    let resp = mint(meeting_id).map_err(|e| format!("managed live re-grant failed: {e}"))?;
    match resp.grant {
        Some(LiveGrant::Direct {
            vendor,
            token,
            wss_url,
            ..
        }) if vendor.trim().eq_ignore_ascii_case(expected_vendor) => {
            let wss_url = validate_direct_wss_url(&vendor, &wss_url)?;
            Ok(Some(FreshDirectCredential { token, wss_url }))
        }
        Some(LiveGrant::Direct { vendor, .. }) => Err(format!(
            "managed live re-grant returned vendor '{vendor}' but this session streams {expected_vendor}"
        )),
        Some(LiveGrant::Relay { .. }) => {
            Err("managed live re-grant switched to relay mode; cannot resume the direct stream"
                .to_string())
        }
        None => Err(
            "managed live re-grant returned no grant (older API); cannot resume the direct stream"
                .to_string(),
        ),
    }
}

#[cfg(test)]
mod renewal_tests {
    use super::*;
    use std::cell::Cell;

    fn token_resp(grant: Option<LiveGrant>) -> SessionTokenResponse {
        SessionTokenResponse {
            session_id: "m1".into(),
            token: "flat".into(),
            wss_url: String::new(),
            expires_at_ms: 0,
            region: "eu1".into(),
            minutes_remaining: 100,
            warn: false,
            grant,
        }
    }

    fn direct(vendor: &str, wss_url: &str) -> Option<LiveGrant> {
        Some(LiveGrant::Direct {
            vendor: vendor.into(),
            token: "fresh-token".into(),
            wss_url: wss_url.into(),
            expires_at_ms: 0,
        })
    }

    #[test]
    fn byo_sessions_never_mint() {
        let calls = Cell::new(0u32);
        let out = fresh_direct_credential(&LiveCredentialRenewal::Reusable, "soniox", &|_| {
            calls.set(calls.get() + 1);
            Ok(token_resp(None))
        })
        .expect("reusable is fine");
        assert!(out.is_none());
        assert_eq!(calls.get(), 0, "BYO must not call /session/token");
    }

    #[test]
    fn managed_reconnect_gets_a_fresh_pinned_credential() {
        let renewal = LiveCredentialRenewal::Managed {
            meeting_id: "m1".into(),
        };
        let fresh = fresh_direct_credential(&renewal, "soniox", &|meeting_id| {
            assert_eq!(meeting_id, "m1");
            Ok(token_resp(direct(
                "soniox",
                "wss://stt-rt.soniox.com/transcribe-websocket",
            )))
        })
        .expect("re-grant ok")
        .expect("credential present");
        assert_eq!(fresh.token, "fresh-token");
        assert_eq!(
            fresh.wss_url,
            "wss://stt-rt.soniox.com/transcribe-websocket"
        );
    }

    #[test]
    fn regrant_rejects_vendor_switch_relay_switch_and_missing_grant() {
        let renewal = LiveCredentialRenewal::Managed {
            meeting_id: "m1".into(),
        };
        let vendor_switch = fresh_direct_credential(&renewal, "soniox", &|_| {
            Ok(token_resp(direct(
                "elevenlabs",
                "wss://api.elevenlabs.io/v1/speech-to-text/realtime",
            )))
        });
        assert!(vendor_switch.is_err());

        let relay_switch = fresh_direct_credential(&renewal, "soniox", &|_| {
            Ok(token_resp(Some(LiveGrant::Relay {
                vendor: "soniox".into(),
                relay_wss_url: "wss://relay.example/live-relay".into(),
                relay_ticket: "t".into(),
                expires_at_ms: 0,
            })))
        });
        assert!(relay_switch.is_err());

        let no_grant = fresh_direct_credential(&renewal, "soniox", &|_| Ok(token_resp(None)));
        assert!(no_grant.is_err());
    }

    #[test]
    fn regrant_revalidates_the_wss_url_pin() {
        let renewal = LiveCredentialRenewal::Managed {
            meeting_id: "m1".into(),
        };
        let redirected = fresh_direct_credential(&renewal, "soniox", &|_| {
            Ok(token_resp(direct(
                "soniox",
                "wss://stt-rt.soniox.com.attacker.example/transcribe-websocket",
            )))
        });
        assert!(
            redirected.is_err(),
            "a redirected URL must never receive the token"
        );
    }

    #[test]
    fn speechmatics_realtime_allowlist_matches_current_production_hosts() {
        for host in ["global.rt", "eu.rt", "us.rt"] {
            let url = format!("wss://{host}.speechmatics.com/v2");
            assert!(
                validate_direct_wss_url("speechmatics", &url).is_ok(),
                "current endpoint must be accepted: {url}"
            );
        }

        for host in ["eu2.rt", "au.rt"] {
            let url = format!("wss://{host}.speechmatics.com/v2");
            assert!(
                validate_direct_wss_url("speechmatics", &url).is_err(),
                "retired endpoint must be rejected: {url}"
            );
        }
    }
}
