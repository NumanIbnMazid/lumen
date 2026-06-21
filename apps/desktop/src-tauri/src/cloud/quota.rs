//! Client-side plan/quota preflight using the signed entitlement cache.

use super::entitlements::cached_entitlement_payload;
use super::types::EntitlementSnapshot;

pub fn parse_quota_blocked(err: &str) -> Option<String> {
    let start = err.find("quota_blocked:")?;
    let json = err[start..].trim_start_matches("quota_blocked:").trim();
    let start = json.find('{')?;
    let value: serde_json::Value = serde_json::from_str(json.get(start..)?).ok()?;
    value
        .get("reason")
        .and_then(|r| r.as_str())
        .map(|s| s.to_string())
}

pub fn quota_blocked_err(reason: &str) -> String {
    format!(r#"quota_blocked: {{"error":"blocked","reason":"{reason}"}}"#)
}

pub fn is_quota_blocked_err(err: &str) -> bool {
    err.contains("quota_blocked")
}

fn verified_cached_entitlement() -> Option<EntitlementSnapshot> {
    cached_entitlement_payload()
}

fn billable_status(status: &str) -> bool {
    status == "active" || status == "trialing"
}

/// Why live captions cannot start (managed mode). `None` = allowed to try minting.
pub fn live_block_reason(now_ms: i64) -> Option<String> {
    if !super::api_client::is_managed_mode() {
        return None;
    }
    let Some(ent) = verified_cached_entitlement() else {
        return Some("subscription_inactive".into());
    };
    if now_ms > ent.expires_at {
        return Some("snapshot_expired".into());
    }
    if !billable_status(&ent.status) {
        return Some("subscription_inactive".into());
    }
    if ent.minutes_remaining <= 0 {
        return Some("minutes_exhausted".into());
    }
    None
}

/// Why batch STT cannot run (managed mode).
///
/// `reprocess` is true for explicit "re-transcribe at high accuracy" (Pro+).
/// First-time post-meeting batch when no live transcript exists only needs minutes.
pub fn batch_block_reason(now_ms: i64, reprocess: bool) -> Option<String> {
    if !super::api_client::is_managed_mode() {
        return None;
    }
    if let Some(reason) = live_block_reason(now_ms) {
        return Some(reason);
    }
    if !reprocess {
        return None;
    }
    let Some(ent) = verified_cached_entitlement() else {
        return Some("subscription_inactive".into());
    };
    if !ent.features.batch_reprocess {
        return Some("feature_not_in_plan".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quota_blocked_reason() {
        let err = r#"quota_blocked: {"error":"blocked","reason":"subscription_inactive"}"#;
        assert_eq!(
            parse_quota_blocked(err).as_deref(),
            Some("subscription_inactive")
        );
    }

    #[test]
    fn live_block_when_not_managed() {
        assert!(live_block_reason(0).is_none());
    }

    #[test]
    fn initial_batch_does_not_require_reprocess_feature() {
        // Without cached entitlement, live/subscription checks may block — but
        // the batchReprocess feature gate is skipped when reprocess=false.
        assert_ne!(
            batch_block_reason(0, false).as_deref(),
            Some("feature_not_in_plan")
        );
    }
}
