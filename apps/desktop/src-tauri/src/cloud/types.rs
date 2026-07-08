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
    #[serde(default)]
    pub post_meeting_batch_enabled: bool,
}

pub type SignedEntitlement = SignedEnvelope<EntitlementSnapshot>;
pub type SignedConfig = SignedEnvelope<EffectiveManagedConfig>;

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
