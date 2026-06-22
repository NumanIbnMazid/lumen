//! Client-side plan/quota preflight using the signed entitlement cache.

use std::sync::atomic::{AtomicI64, Ordering};

use super::entitlements::cached_entitlement_payload;
use super::types::EntitlementSnapshot;

/// No active managed live session (`begin_live_session` not called).
const LIVE_SESSION_BUDGET_NONE: i64 = -1;

static LIVE_SESSION_BUDGET_SECONDS: AtomicI64 = AtomicI64::new(LIVE_SESSION_BUDGET_NONE);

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

fn seconds_to_minutes(seconds: i64) -> i64 {
    if seconds <= 0 {
        return 0;
    }
    (seconds + 59) / 60
}

/// Record the minute budget for the current managed live session (at transcription start).
pub fn begin_live_session(now_ms: i64) {
    if !super::api_client::is_managed_mode() {
        LIVE_SESSION_BUDGET_SECONDS.store(LIVE_SESSION_BUDGET_NONE, Ordering::Relaxed);
        return;
    }
    let budget = verified_cached_entitlement()
        .filter(|ent| {
            now_ms <= ent.expires_at && billable_status(&ent.status) && ent.minutes_remaining > 0
        })
        .map(|ent| ent.minutes_remaining * 60)
        .unwrap_or(0);
    LIVE_SESSION_BUDGET_SECONDS.store(budget, Ordering::Relaxed);
}

pub fn end_live_session() {
    LIVE_SESSION_BUDGET_SECONDS.store(LIVE_SESSION_BUDGET_NONE, Ordering::Relaxed);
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

/// Whether an active live session has exhausted its minute budget.
pub fn live_quota_exhausted(billable_seconds: i64) -> bool {
    let budget = LIVE_SESSION_BUDGET_SECONDS.load(Ordering::Relaxed);
    if budget < 0 {
        return false;
    }
    billable_seconds >= budget
}

/// Continue-check aligned with `@lumen/billing-core` `canContinueLiveSession`.
pub fn live_continue_blocked(now_ms: i64, billable_seconds: i64) -> Option<String> {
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
    let consumed = seconds_to_minutes(billable_seconds);
    if ent.minutes_remaining - consumed <= 0 {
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

    #[test]
    fn live_quota_exhausted_at_budget() {
        LIVE_SESSION_BUDGET_SECONDS.store(540, Ordering::Relaxed);
        assert!(live_quota_exhausted(540));
        assert!(!live_quota_exhausted(539));
        end_live_session();
    }

    #[test]
    fn seconds_to_minutes_rounds_up() {
        assert_eq!(seconds_to_minutes(0), 0);
        assert_eq!(seconds_to_minutes(1), 1);
        assert_eq!(seconds_to_minutes(60), 1);
        assert_eq!(seconds_to_minutes(61), 2);
    }
}
