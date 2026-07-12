//! Optional compression for large UTF-8 payloads stored in SQLite `TEXT` columns.
//!
//! Turso / libSQL and Supabase do not define a special column type for compressed prose; SQLite
//! stores large strings on overflow pages whether the payload is prose or base64. For repetitive
//! transcript and recap bodies, **zlib + base64** in a `TEXT` column reduces on-disk size and
//! bytes pushed over libSQL when the win is meaningful.
//!
//! Wire format: ASCII prefix `LZ1:` + standard base64 (zlib-compressed UTF-8 bytes). Short
//! strings and anything that does not shrink enough are stored verbatim.

use std::io::{Read, Write};

use base64::Engine;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};

/// Prefix for Lumen zlib v1 payloads. Plain rows never use this exact prefix as valid LZ1
/// payloads fail base64/zlib unless intentionally crafted.
pub const PREFIX: &str = "LZ1:";

const MIN_RAW_BYTES: usize = 1024;
/// Require compressed+base64 form to be noticeably smaller than raw UTF-8 (base64 overhead).
const MIN_RATIO: f64 = 0.88;

fn zlib_compress(raw: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(6));
    enc.write_all(raw)?;
    enc.finish()
}

fn zlib_decompress(buf: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut dec = ZlibDecoder::new(buf);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)?;
    Ok(out)
}

/// Store `s` compressed when it is long enough and compression beats raw size materially.
#[must_use]
pub fn encode_for_sqlite_if_beneficial(s: &str) -> String {
    if s.starts_with(PREFIX) {
        return s.to_owned();
    }
    let raw = s.as_bytes();
    if raw.len() < MIN_RAW_BYTES {
        return s.to_owned();
    }
    let Ok(compressed) = zlib_compress(raw) else {
        return s.to_owned();
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(compressed);
    let candidate = format!("{PREFIX}{b64}");
    let ratio = candidate.len() as f64 / raw.len().max(1) as f64;
    if ratio < MIN_RATIO {
        candidate
    } else {
        s.to_owned()
    }
}

/// Inverse of [`encode_for_sqlite_if_beneficial`]; leaves non-prefixed strings unchanged.
#[must_use]
pub fn decode_from_sqlite(s: &str) -> String {
    let Some(b64) = s.strip_prefix(PREFIX) else {
        return s.to_owned();
    };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else {
        return s.to_owned();
    };
    let Ok(out) = zlib_decompress(&bytes) else {
        return s.to_owned();
    };
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_string_round_trips_unencoded() {
        let s = "hello";
        let enc = encode_for_sqlite_if_beneficial(s);
        assert_eq!(enc, s);
        assert_eq!(decode_from_sqlite(&enc), s);
    }

    #[test]
    fn repetitive_long_text_uses_prefix_and_round_trips() {
        let unit = "lumen transcript segment ";
        let s: String = unit.repeat(80);
        assert!(s.len() >= MIN_RAW_BYTES);
        let enc = encode_for_sqlite_if_beneficial(&s);
        assert!(enc.starts_with(PREFIX), "enc={enc:?}");
        assert!(enc.len() < s.len());
        assert_eq!(decode_from_sqlite(&enc), s);
    }

    #[test]
    fn corrupt_payload_falls_back_to_original_string() {
        let bad = format!("{PREFIX}!!!not-base64!!!");
        assert_eq!(decode_from_sqlite(&bad), bad);
    }

    #[test]
    fn multibyte_utf8_round_trips_exactly() {
        // Lumen is multilingual-first; a compression bug on multi-byte scripts
        // would silently corrupt Bengali/Chinese/Arabic/emoji transcripts.
        let unit = "আমি বাংলায় কথা বলি · 你好世界 · مرحبا بالعالم · café · 🎙️🌍 ";
        let s: String = unit.repeat(40);
        assert!(s.len() >= MIN_RAW_BYTES);
        let enc = encode_for_sqlite_if_beneficial(&s);
        assert!(enc.starts_with(PREFIX), "expected compression, enc={enc:?}");
        let decoded = decode_from_sqlite(&enc);
        assert_eq!(decoded, s);
        // char-for-char, not just byte-equal — no boundary mangling.
        assert_eq!(decoded.chars().count(), s.chars().count());
    }

    #[test]
    fn user_text_literally_starting_with_prefix_round_trips() {
        // A real transcript can begin with "LZ1:". encode leaves it as-is (prefix
        // guard) and decode must return it unchanged, not misread it as compressed.
        let s = format!("{PREFIX}this is what the user actually said, at length, repeated. ")
            + &"more words ".repeat(60);
        let enc = encode_for_sqlite_if_beneficial(&s);
        assert_eq!(enc, s); // not re-compressed
        assert_eq!(decode_from_sqlite(&enc), s); // and round-trips back
    }
}
