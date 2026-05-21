//! gzip helpers for transcript documents (brief 0015 §5.4 / §16.2).

use std::io::{Read, Write};

use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use sha2::{Digest, Sha256};

/// JSON bytes → gzip level 6 (brief 0015 §5.4).
pub fn gzip_json_bytes(json: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::new(6));
    enc.write_all(json)?;
    enc.finish()
}

pub fn gunzip_json_bytes(compressed: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut dec = GzDecoder::new(compressed);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)?;
    Ok(out)
}

/// True when two gzip blobs decode to the same JSON value (ignores gzip framing differences).
pub fn transcript_blobs_semantically_equal(a: &[u8], b: &[u8]) -> bool {
    if a == b {
        return true;
    }
    let Ok(json_a) = gunzip_json_bytes(a) else {
        return false;
    };
    let Ok(json_b) = gunzip_json_bytes(b) else {
        return false;
    };
    let Ok(val_a) = serde_json::from_slice::<serde_json::Value>(&json_a) else {
        return false;
    };
    let Ok(val_b) = serde_json::from_slice::<serde_json::Value>(&json_b) else {
        return false;
    };
    val_a == val_b
}

/// Stable SHA-256 hex fingerprint of the decoded transcript JSON (for resolution ledger).
pub fn transcript_content_fingerprint(blob: &[u8]) -> Option<String> {
    let json = gunzip_json_bytes(blob).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&json).ok()?;
    let canonical = serde_json::to_string(&value).ok()?;
    let hash = Sha256::digest(canonical.as_bytes());
    Some(hash.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gzip_round_trip_preserves_bytes() {
        let json = br#"{"schema":1,"segments":[]}"#;
        let gz = gzip_json_bytes(json).unwrap();
        let back = gunzip_json_bytes(&gz).unwrap();
        assert_eq!(back.as_slice(), json);
    }

    #[test]
    fn semantic_equal_across_reencoded_gzip() {
        let json = br#"{"schema":1,"segments":[{"id":"s1","text":"hi"}]}"#;
        let gz_a = gzip_json_bytes(json).unwrap();
        let json_again = gunzip_json_bytes(&gz_a).unwrap();
        let gz_b = gzip_json_bytes(&json_again).unwrap();
        assert!(transcript_blobs_semantically_equal(&gz_a, &gz_b));
    }

    #[test]
    fn semantic_unequal_when_json_differs() {
        let a = gzip_json_bytes(br#"{"schema":1,"segments":[]}"#).unwrap();
        let b = gzip_json_bytes(br#"{"schema":1,"segments":[{"id":"x"}]}"#).unwrap();
        assert!(!transcript_blobs_semantically_equal(&a, &b));
    }

    #[test]
    fn fingerprint_stable_for_semantically_identical_blobs() {
        let json = br#"{"schema":1,"segments":[]}"#;
        let gz_a = gzip_json_bytes(json).unwrap();
        let gz_b = gzip_json_bytes(json).unwrap();
        assert_eq!(
            transcript_content_fingerprint(&gz_a),
            transcript_content_fingerprint(&gz_b)
        );
    }
}
