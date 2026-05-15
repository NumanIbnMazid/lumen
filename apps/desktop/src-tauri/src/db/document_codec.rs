//! gzip helpers for transcript documents (brief 0015 §5.4 / §16.2).

use std::io::{Read, Write};

use flate2::{read::GzDecoder, write::GzEncoder, Compression};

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
}
