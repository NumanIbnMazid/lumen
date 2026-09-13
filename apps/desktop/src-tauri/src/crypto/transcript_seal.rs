//! Sealed transcript bodies for cloud sync (LUM-0269, closing LUM-0160's gap).
//!
//! LUM-0160 found that `transcript_document.content` reached the sync service as
//! plain gzip and contained the meeting text and third-party names. The
//! containment disabled body sync entirely. That kept the service blind, and it
//! also meant a reinstall restored a meeting list with no meetings in it — every
//! transcript, every derived speaker row, and every voice-library session count
//! is materialised from a document that was never uploaded.
//!
//! This module is the missing half: a versioned envelope the service cannot
//! open, so the body can travel again.
//!
//! ```text
//! LTS1 ‖ nonce(12) ‖ ciphertext ‖ tag(16)
//! ```
//!
//! The AEAD is the same ring AES-256-GCM used by [`super::voiceprint`] — the
//! primitives are shared rather than reimplemented, because a second hand-rolled
//! crypto path is a second place to get it wrong.
//!
//! **What the AAD pins.** A body is bound to its envelope version *and* its
//! meeting id, both length-prefixed. So a sealed body cannot be lifted onto a
//! different meeting, and a future `LTS2` ciphertext cannot be replayed as an
//! `LTS1` one. The domain label additionally separates these ciphertexts from
//! voiceprint envelopes and from escrow blobs, which share the DEK type but must
//! never be interchangeable.
//!
//! **Where sealing happens.** At the wire boundary only. The local database
//! keeps storing gzip, so every existing reader of `content` is untouched; push
//! seals on the way out and pull opens on the way in. Sealing the local column
//! instead would have rewritten every transcript read path in the app for no
//! additional protection against the service.

use super::voiceprint::{open as aead_open, seal as aead_seal, Dek, VoiceprintCryptoError};

/// Envelope magic. Bump the trailing digit — and the AAD label — for any change
/// to the framing or the primitive.
pub const SEALED_MAGIC: &[u8; 4] = b"LTS1";

/// Domain separation for the transcript-body AAD.
const TRANSCRIPT_AAD_LABEL: &[u8] = b"lumen-transcript-document-v1";

/// gzip's two-byte header, which is what an unsealed legacy body starts with.
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TranscriptSealError {
    #[error("transcript seal failed")]
    Seal,
    #[error("transcript open failed (wrong key, tampered ciphertext, or wrong meeting)")]
    Open,
    #[error("not a sealed transcript envelope")]
    NotSealed,
}

impl From<VoiceprintCryptoError> for TranscriptSealError {
    fn from(e: VoiceprintCryptoError) -> Self {
        match e {
            VoiceprintCryptoError::Seal | VoiceprintCryptoError::Kdf => Self::Seal,
            _ => Self::Open,
        }
    }
}

/// `label ‖ len(meeting_id) ‖ meeting_id`, length-prefixed so the boundary is
/// unambiguous whatever the id text is.
fn aad_for(meeting_id: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(TRANSCRIPT_AAD_LABEL.len() + meeting_id.len() + 8);
    v.extend_from_slice(&(TRANSCRIPT_AAD_LABEL.len() as u32).to_le_bytes());
    v.extend_from_slice(TRANSCRIPT_AAD_LABEL);
    v.extend_from_slice(&(meeting_id.len() as u32).to_le_bytes());
    v.extend_from_slice(meeting_id.as_bytes());
    v
}

/// True when `bytes` carries this module's envelope. Cheap prefix check used by
/// pull to tell a sealed body from a legacy one before spending a decrypt.
#[must_use]
pub fn is_sealed(bytes: &[u8]) -> bool {
    bytes.len() > SEALED_MAGIC.len() && bytes.starts_with(SEALED_MAGIC)
}

/// True when `bytes` is a pre-LUM-0160 unsealed gzip body.
///
/// Only meaningful for rows that came off the wire: locally every body is gzip,
/// and that is correct.
#[must_use]
pub fn is_legacy_unsealed(bytes: &[u8]) -> bool {
    bytes.len() > 2 && bytes[..2] == GZIP_MAGIC
}

/// Seals one gzip transcript body for `meeting_id`.
pub fn seal_transcript_body(
    dek: &Dek,
    meeting_id: &str,
    body: &[u8],
) -> Result<Vec<u8>, TranscriptSealError> {
    let cipher = dek.cipher()?;
    let sealed = aead_seal(&cipher, &aad_for(meeting_id), body)?;
    let mut out = Vec::with_capacity(SEALED_MAGIC.len() + sealed.len());
    out.extend_from_slice(SEALED_MAGIC);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Opens a sealed body back to its gzip bytes.
///
/// Fails closed on every mismatch: wrong key, tampered ciphertext, a body lifted
/// from another meeting, or bytes that are not an envelope at all. The caller
/// keeps local state on any error — a transcript is never replaced by a
/// placeholder for an unreadable remote row.
pub fn open_transcript_body(
    dek: &Dek,
    meeting_id: &str,
    sealed: &[u8],
) -> Result<Vec<u8>, TranscriptSealError> {
    if !is_sealed(sealed) {
        return Err(TranscriptSealError::NotSealed);
    }
    let cipher = dek.cipher()?;
    let body = aead_open(&cipher, &aad_for(meeting_id), &sealed[SEALED_MAGIC.len()..])?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body() -> Vec<u8> {
        crate::db::document_codec::gzip_json_bytes(
            br#"{"schema":1,"segments":[{"id":"s1","text":"the canary phrase"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn round_trips_for_the_same_meeting() {
        let dek = Dek::generate();
        let sealed = seal_transcript_body(&dek, "m-1", &body()).unwrap();
        assert_eq!(open_transcript_body(&dek, "m-1", &sealed).unwrap(), body());
    }

    #[test]
    fn sealed_bytes_carry_no_plaintext_and_no_gzip_magic() {
        // This is LUM-0160's acceptance criterion in miniature: what lands in
        // the remote column must not be recoverable without the client key.
        let dek = Dek::generate();
        let sealed = seal_transcript_body(&dek, "m-1", &body()).unwrap();
        assert!(!is_legacy_unsealed(&sealed));
        let haystack = sealed.as_slice();
        assert!(
            haystack
                .windows(GZIP_MAGIC.len())
                .all(|w| w != GZIP_MAGIC || haystack.starts_with(SEALED_MAGIC)),
            "gzip header must not appear at the head of the payload"
        );
        assert!(
            !haystack.windows(b"canary".len()).any(|w| w == b"canary"),
            "canary text must not survive in the sealed bytes"
        );
    }

    #[test]
    fn a_body_cannot_be_lifted_onto_another_meeting() {
        let dek = Dek::generate();
        let sealed = seal_transcript_body(&dek, "m-1", &body()).unwrap();
        assert_eq!(
            open_transcript_body(&dek, "m-2", &sealed),
            Err(TranscriptSealError::Open)
        );
    }

    #[test]
    fn a_foreign_key_cannot_open_it() {
        let sealed = seal_transcript_body(&Dek::generate(), "m-1", &body()).unwrap();
        assert_eq!(
            open_transcript_body(&Dek::generate(), "m-1", &sealed),
            Err(TranscriptSealError::Open)
        );
    }

    #[test]
    fn tampering_with_one_byte_fails_closed() {
        let dek = Dek::generate();
        let mut sealed = seal_transcript_body(&dek, "m-1", &body()).unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0x01;
        assert_eq!(
            open_transcript_body(&dek, "m-1", &sealed),
            Err(TranscriptSealError::Open)
        );
    }

    #[test]
    fn a_legacy_gzip_body_is_recognised_and_refused_by_open() {
        let dek = Dek::generate();
        let legacy = body();
        assert!(is_legacy_unsealed(&legacy));
        assert!(!is_sealed(&legacy));
        assert_eq!(
            open_transcript_body(&dek, "m-1", &legacy),
            Err(TranscriptSealError::NotSealed)
        );
    }

    #[test]
    fn empty_and_truncated_inputs_do_not_panic() {
        let dek = Dek::generate();
        for bad in [
            b"".to_vec(),
            SEALED_MAGIC.to_vec(),
            [SEALED_MAGIC.to_vec(), vec![0u8; 4]].concat(),
        ] {
            assert!(open_transcript_body(&dek, "m-1", &bad).is_err());
        }
        assert!(!is_legacy_unsealed(b""));
        assert!(!is_sealed(SEALED_MAGIC));
    }

    #[test]
    fn two_seals_of_the_same_body_differ() {
        // Fresh nonce per message: identical transcripts must not produce
        // identical remote bytes, or the service learns which meetings match.
        let dek = Dek::generate();
        let a = seal_transcript_body(&dek, "m-1", &body()).unwrap();
        let b = seal_transcript_body(&dek, "m-1", &body()).unwrap();
        assert_ne!(a, b);
        assert_eq!(open_transcript_body(&dek, "m-1", &a).unwrap(), body());
        assert_eq!(open_transcript_body(&dek, "m-1", &b).unwrap(), body());
    }

    #[test]
    fn a_multilingual_body_round_trips_exactly() {
        // Lumen is multilingual-first; a byte-boundary bug here would corrupt
        // transcripts in exactly the languages least likely to be tested.
        let raw = r#"{"schema":1,"segments":[{"id":"s1","text":"আমি বাংলায় কথা বলি · 你好世界 · مرحبا · 🎙️"}]}"#;
        let gz = crate::db::document_codec::gzip_json_bytes(raw.as_bytes()).unwrap();
        let dek = Dek::generate();
        let sealed = seal_transcript_body(&dek, "m-1", &gz).unwrap();
        let opened = open_transcript_body(&dek, "m-1", &sealed).unwrap();
        let json = crate::db::document_codec::gunzip_json_bytes(&opened).unwrap();
        assert_eq!(String::from_utf8(json).unwrap(), raw);
    }
}
