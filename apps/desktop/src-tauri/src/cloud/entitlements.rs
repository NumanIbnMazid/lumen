//! Verify and persist signed entitlement/config snapshots from `apps/api`.

use std::fs;
use std::path::PathBuf;

use base64::Engine as _;
use ring::signature::{UnparsedPublicKey, ED25519};
use serde_json::Value;

use super::types::{EffectiveManagedConfig, EntitlementSnapshot, SignedConfig, SignedEntitlement};

const CACHE_FILE: &str = "cloud_platform_cache.json";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheFile {
    entitlement: Option<SignedEntitlement>,
    config: Option<SignedConfig>,
}

pub fn cache_path() -> PathBuf {
    crate::runtime_paths::lumen_data_dir().join(CACHE_FILE)
}

fn sort_value(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = serde_json::Map::new();
            for k in keys {
                out.insert(k.clone(), sort_value(&map[k]));
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(sort_value).collect()),
        other => other.clone(),
    }
}

pub fn canonicalize_json(value: &Value) -> String {
    serde_json::to_string(&sort_value(value)).unwrap_or_default()
}

fn ed25519_public_key_from_pem(pem: &str) -> Result<Vec<u8>, String> {
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(body.replace('\n', ""))
        .map_err(|e| format!("pem decode: {e}"))?;
    if der.len() < 32 {
        return Err("invalid ed25519 spki".into());
    }
    Ok(der[der.len() - 32..].to_vec())
}

pub fn public_key_pem_from_env() -> Option<String> {
    if let Some(pem) = option_env!("LUMEN_ENTITLEMENT_PUBLIC_KEY") {
        let trimmed = pem.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.replace("\\n", "\n"));
        }
    }
    std::env::var("LUMEN_ENTITLEMENT_PUBLIC_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.replace("\\n", "\n"))
}

pub fn verify_signed_payload(payload: &Value, signature_b64: &str, pem: &str) -> bool {
    let pk_bytes = match ed25519_public_key_from_pem(pem) {
        Ok(b) => b,
        Err(e) => {
            log::warn!("[cloud] public key parse failed: {e}");
            return false;
        }
    };
    let sig = match base64::engine::general_purpose::STANDARD.decode(signature_b64) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let msg = canonicalize_json(payload).into_bytes();
    let pk = UnparsedPublicKey::new(&ED25519, &pk_bytes);
    pk.verify(&msg, &sig).is_ok()
}

pub fn verify_signed_envelope_from_wire(wire: &Value, label: &str) -> Result<(), String> {
    let payload = wire
        .get("payload")
        .ok_or_else(|| format!("{label}: missing payload"))?;
    let signature = wire
        .get("signature")
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("{label}: missing signature"))?;
    let alg = wire.get("alg").and_then(|v| v.as_str()).unwrap_or("");
    if alg != "ed25519" {
        return Err(format!("{label}: unsupported signature alg"));
    }
    let pem = public_key_pem_from_env()
        .ok_or_else(|| format!("{label}: LUMEN_ENTITLEMENT_PUBLIC_KEY not set"))?;
    if !verify_signed_payload(payload, signature, &pem) {
        return Err(format!("{label} signature invalid"));
    }
    Ok(())
}

pub fn verify_entitlement(signed: &SignedEntitlement) -> bool {
    let pem = public_key_pem_from_env();
    let Some(pem) = pem else {
        log::warn!("[cloud] LUMEN_ENTITLEMENT_PUBLIC_KEY not set — refusing cached entitlement");
        return false;
    };
    if signed.alg != "ed25519" {
        return false;
    }
    let payload = serde_json::to_value(&signed.payload).unwrap_or(Value::Null);
    verify_signed_payload(&payload, &signed.signature, &pem)
}

pub fn verify_config(signed: &SignedConfig) -> bool {
    let pem = public_key_pem_from_env();
    let Some(pem) = pem else {
        return false;
    };
    if signed.alg != "ed25519" {
        return false;
    }
    let payload = serde_json::to_value(&signed.payload).unwrap_or(Value::Null);
    verify_signed_payload(&payload, &signed.signature, &pem)
}

pub fn is_snapshot_usable(entitlement: &EntitlementSnapshot, now_ms: i64) -> bool {
    entitlement.expires_at > now_ms
        && entitlement.minutes_remaining > 0
        && (entitlement.status == "active" || entitlement.status == "trialing")
}

fn load_cache() -> CacheFile {
    let path = cache_path();
    if !path.is_file() {
        return CacheFile {
            entitlement: None,
            config: None,
        };
    }
    let raw = fs::read_to_string(&path).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or(CacheFile {
        entitlement: None,
        config: None,
    })
}

fn save_cache(cache: &CacheFile) -> Result<(), String> {
    let path = cache_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(cache).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(())
}

/// Signed entitlement payload without requiring remaining minutes / billable status.
pub fn cached_entitlement_payload() -> Option<EntitlementSnapshot> {
    let cache = load_cache();
    let signed = cache.entitlement?;
    if !verify_entitlement(&signed) {
        return None;
    }
    Some(signed.payload)
}

pub fn trusted_config() -> Option<EffectiveManagedConfig> {
    let cache = load_cache();
    let Some(signed) = cache.config else {
        return None;
    };
    if !verify_config(&signed) {
        return None;
    }
    Some(signed.payload)
}

pub fn store_entitlement(signed: SignedEntitlement) -> Result<(), String> {
    if !verify_entitlement(&signed) {
        return Err("entitlement signature invalid".into());
    }
    let mut cache = load_cache();
    cache.entitlement = Some(signed);
    save_cache(&cache)
}

pub fn store_config(signed: SignedConfig) -> Result<(), String> {
    if !verify_config(&signed) {
        return Err("config signature invalid".into());
    }
    let mut cache = load_cache();
    cache.config = Some(signed);
    save_cache(&cache)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalize_sorts_object_keys() {
        let v = serde_json::json!({ "b": 1, "a": 2 });
        assert_eq!(canonicalize_json(&v), r#"{"a":2,"b":1}"#);
    }

    #[test]
    fn managed_config_round_trip_preserves_relay_endpoint_policy_for_signature_verification() {
        // This field is relay-owned, but it is part of the signed envelope.
        // Losing it in the desktop mirror changes canonical JSON and makes the
        // entire config look tampered with, including acoustic controls.
        let raw = serde_json::json!({
            "region": { "value": "eu", "locked": true },
            "liveAccuracy": { "value": "standard", "locked": true },
            "batchAccuracy": { "value": "enhanced", "locked": true },
            "transcriptLatency": { "value": "speed", "locked": true },
            "recapModel": "gpt-5-nano",
            "chatModel": "gpt-5-nano",
            "maxSpeakers": 20,
            "speakerThreshold": 0.82,
            "acousticMatchThreshold": 0.55,
            "localContextAdvanceMs": 4000,
            "speakerIdentitySource": "local",
            "sonioxEndpointing": {
                "enabled": false,
                "latencyAdjustmentLevel": 2,
                "sensitivity": 0.3,
                "maxDelayMs": 1500
            },
            "postMeetingBatchEnabled": false
        });
        let parsed: EffectiveManagedConfig = serde_json::from_value(raw.clone()).expect("decode");
        assert_eq!(
            parsed.soniox_endpointing.as_ref().map(|p| p.max_delay_ms),
            Some(1500)
        );
        assert_eq!(serde_json::to_value(parsed).expect("encode"), raw);
    }

    #[test]
    fn config_payload_omits_absent_allowed_fields_on_reserialize() {
        let raw = r#"{
          "region": { "value": "eu1", "locked": true },
          "liveAccuracy": { "value": "standard", "locked": true },
          "batchAccuracy": {
            "value": "standard",
            "locked": false,
            "allowed": ["standard", "enhanced"]
          },
          "transcriptLatency": { "value": "speed", "locked": true },
          "recapModel": "gpt-5-nano",
          "chatModel": "gemini-2.5-flash-lite",
          "maxSpeakers": 12,
          "speakerThreshold": 0.82,
          "postMeetingBatchEnabled": false
        }"#;
        let payload: EffectiveManagedConfig = serde_json::from_str(raw).expect("deserialize");
        let value = serde_json::to_value(&payload).expect("to_value");
        assert!(value["region"].get("allowed").is_none());
        assert!(value["liveAccuracy"].get("allowed").is_none());
        assert!(value["transcriptLatency"].get("allowed").is_none());
        assert_eq!(
            value["batchAccuracy"]["allowed"],
            serde_json::json!(["standard", "enhanced"])
        );
    }

    #[test]
    fn sample_entitlement_deserialises() {
        let raw = r#"{
          "userId": "u1",
          "planSlug": "starter",
          "planRevisionId": "rev-1",
          "status": "active",
          "includedMinutes": 480,
          "minutesUsed": 0,
          "minutesRemaining": 480,
          "aiCredits": 100,
          "aiCreditsUsed": 0,
          "aiCreditsRemaining": 100,
          "concurrencyLimit": 1,
          "features": {
            "aiAssistant": true,
            "batchReprocess": true,
            "cloudSync": true,
            "export": true,
            "teamAdmin": false
          },
          "periodEnd": 2000,
          "issuedAt": 1000,
          "expiresAt": 3000
        }"#;
        let snap: EntitlementSnapshot = serde_json::from_str(raw).expect("deserialize");
        assert_eq!(snap.plan_slug, "starter");
        assert!(is_snapshot_usable(&snap, 1500));
        assert!(!is_snapshot_usable(&snap, 4000));
    }
}
