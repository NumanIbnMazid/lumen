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

/// Mirrors the signed relay-only Soniox endpoint policy. Even though endpoint
/// control is consumed by the cloud relay rather than the desktop, the desktop
/// must preserve this field when it re-serializes a signed managed-config
/// payload for verification. Omitting it invalidates the complete envelope and
/// silently discards unrelated controls such as the acoustic match threshold.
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
