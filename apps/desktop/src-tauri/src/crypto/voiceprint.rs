//! Voiceprint cross-device sync crypto (LUM-0073b, Track B).
//!
//! Design & threat model come from the /cso investigation
//! (`docs/project/redesign/speaker-identity-v2-design-2026-07-11.md`, D1–D5).
//! An acoustic voiceprint is GDPR Art. 9 special-category data, so it leaves the
//! device ONLY as ciphertext:
//!
//!   * one random 256-bit **DEK** encrypts every voiceprint blob;
//!   * the DEK is wrapped for **escrow** by `KEK = Argon2id(recovery_passphrase,
//!     salt)`; the server stores only the opaque escrow blob + ciphertext, never
//!     a decryption-capable key. Lose the recovery passphrase → re-enroll (D5).
//!
//! AEAD is ring AES-256-GCM (the same primitive as the file path) with a fresh
//! `OsRng` nonce per message and **AAD binding**, so a ciphertext cannot be
//! lifted onto another profile or model generation, and a wrapped DEK cannot be
//! replayed as a voiceprint ciphertext (domain-separated AAD).
//!
//! This module is the crypto CORE only: pure in-memory transforms with no DB,
//! sync, or keychain wiring. Those land in later slices on top of these
//! primitives, which are exhaustively unit-tested here.

use argon2::Argon2;
use rand::rngs::OsRng;
use rand::RngCore;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use thiserror::Error;
use zeroize::{Zeroize, ZeroizeOnDrop};

const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16; // AES-256-GCM tag
const SALT_LEN: usize = 16;

/// Domain-separation label mixed into the escrow AAD so a wrapped DEK can never
/// be opened as (or swapped with) a voiceprint ciphertext, and vice-versa.
#[allow(dead_code)] // escrow path — consumed by LUM-0079 (opt-in / new-device onboarding)
const ESCROW_AAD: &[u8] = b"lumen-voiceprint-dek-escrow-v1";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum VoiceprintCryptoError {
    #[error("aead seal failed")]
    Seal,
    #[error("aead open failed (wrong key, tampered ciphertext, or AAD mismatch)")]
    Open,
    #[error("ciphertext too short")]
    Truncated,
    #[error("key derivation failed")]
    Kdf,
    #[error("malformed escrow blob")]
    Escrow,
    #[error("malformed voiceprint envelope")]
    Malformed,
}

/// A 256-bit symmetric key (DEK or a passphrase-derived KEK). Wiped from memory
/// on drop so biometric key material does not linger.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Dek([u8; KEY_LEN]);

impl Dek {
    /// A fresh random DEK, minted once at opt-in (LUM-0079).
    #[allow(dead_code)]
    pub fn generate() -> Self {
        let mut k = [0u8; KEY_LEN];
        OsRng.fill_bytes(&mut k);
        Dek(k)
    }

    /// Adopt raw key bytes (e.g. unwrapped from the OS keychain on this device).
    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Dek(bytes)
    }

    /// Raw key bytes, for persisting the DEK to the OS keychain / 0600 fallback
    /// file (LUM-0076 C2). Crate-internal — never log, print, or transmit these.
    pub(crate) fn expose_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    pub(crate) fn cipher(&self) -> Result<LessSafeKey, VoiceprintCryptoError> {
        UnboundKey::new(&AES_256_GCM, &self.0)
            .map(LessSafeKey::new)
            .map_err(|_| VoiceprintCryptoError::Kdf)
    }
}

/// Length-prefixed `profile_id ‖ model_tag`, bound as AAD so a ciphertext is
/// cryptographically pinned to ONE profile and model generation. Length prefixes
/// (not a delimiter) make the boundary unambiguous regardless of the id/tag text.
fn aad_for(profile_id: &str, model_tag: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(profile_id.len() + model_tag.len() + 8);
    v.extend_from_slice(&(profile_id.len() as u32).to_le_bytes());
    v.extend_from_slice(profile_id.as_bytes());
    v.extend_from_slice(&(model_tag.len() as u32).to_le_bytes());
    v.extend_from_slice(model_tag.as_bytes());
    v
}

/// `[nonce(12) ‖ ciphertext ‖ tag(16)]`.
pub(crate) fn seal(
    key: &LessSafeKey,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, VoiceprintCryptoError> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut buf = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(aad), &mut buf)
        .map_err(|_| VoiceprintCryptoError::Seal)?;
    let mut out = Vec::with_capacity(NONCE_LEN + buf.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&buf);
    Ok(out)
}

pub(crate) fn open(
    key: &LessSafeKey,
    aad: &[u8],
    sealed: &[u8],
) -> Result<Vec<u8>, VoiceprintCryptoError> {
    if sealed.len() < NONCE_LEN + TAG_LEN {
        return Err(VoiceprintCryptoError::Truncated);
    }
    let (nb, ct) = sealed.split_at(NONCE_LEN);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(nb);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut buf = ct.to_vec();
    let plaintext = key
        .open_in_place(nonce, Aad::from(aad), &mut buf)
        .map_err(|_| VoiceprintCryptoError::Open)?;
    Ok(plaintext.to_vec())
}

/// Encrypt a plaintext voiceprint, binding it to its profile + model generation.
/// Output is the wire blob to persist in `encrypted_acoustic_embedding`.
pub fn seal_voiceprint(
    dek: &Dek,
    profile_id: &str,
    model_tag: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>, VoiceprintCryptoError> {
    seal(&dek.cipher()?, &aad_for(profile_id, model_tag), plaintext)
}

/// Decrypt a voiceprint. Fails if the DEK is wrong, the blob was tampered, or it
/// was minted for a different profile/model (AAD mismatch) — the tag guard.
#[allow(dead_code)] // decrypt side — consumed by the sync pull merge (LUM-0078)
pub fn open_voiceprint(
    dek: &Dek,
    profile_id: &str,
    model_tag: &str,
    sealed: &[u8],
) -> Result<Vec<u8>, VoiceprintCryptoError> {
    open(&dek.cipher()?, &aad_for(profile_id, model_tag), sealed)
}

/// Server-escrowed blob: `[salt(16) ‖ wrapped-DEK]` where the wrap is
/// `[nonce ‖ ct ‖ tag]` of the 32 DEK bytes under the Argon2id KEK. Opaque to
/// the server — it holds no key able to open it.
pub struct EscrowBlob(Vec<u8>);

#[allow(dead_code)] // escrow blob I/O — consumed by LUM-0077 (server escrow) + LUM-0079
impl EscrowBlob {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        EscrowBlob(bytes)
    }
}

/// KEK = Argon2id(passphrase, salt). Fixed default cost params (argon2 0.5:
/// Argon2id v19, 19 MiB / t=2 / p=1) — implicit on both sides, so changing them
/// would strand existing escrows; a params change must bump the escrow version.
fn derive_kek(passphrase: &str, salt: &[u8]) -> Result<Dek, VoiceprintCryptoError> {
    let mut kek = [0u8; KEY_LEN];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), salt, &mut kek)
        .map_err(|_| VoiceprintCryptoError::Kdf)?;
    Ok(Dek(kek))
}

/// Wrap the DEK under a recovery-passphrase-derived KEK for server escrow.
/// A fresh random salt is generated per call and prepended to the blob.
#[allow(dead_code)] // escrow wrap — consumed by opt-in (LUM-0079)
pub fn escrow_dek(dek: &Dek, passphrase: &str) -> Result<EscrowBlob, VoiceprintCryptoError> {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    let kek = derive_kek(passphrase, &salt)?;
    let wrapped = seal(&kek.cipher()?, ESCROW_AAD, &dek.0)?;
    let mut out = Vec::with_capacity(SALT_LEN + wrapped.len());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&wrapped);
    Ok(EscrowBlob(out))
}

/// Recover the DEK on a new device from the escrow blob + recovery passphrase.
/// A wrong passphrase fails the GCM tag (`Open`) rather than returning a wrong key.
#[allow(dead_code)] // escrow unwrap — consumed by new-device onboarding (LUM-0079)
pub fn recover_dek(escrow: &EscrowBlob, passphrase: &str) -> Result<Dek, VoiceprintCryptoError> {
    if escrow.0.len() < SALT_LEN + NONCE_LEN + TAG_LEN {
        return Err(VoiceprintCryptoError::Escrow);
    }
    let (salt, wrapped) = escrow.0.split_at(SALT_LEN);
    let kek = derive_kek(passphrase, salt)?;
    let mut dek_bytes = open(&kek.cipher()?, ESCROW_AAD, wrapped)?;
    if dek_bytes.len() != KEY_LEN {
        dek_bytes.zeroize();
        return Err(VoiceprintCryptoError::Escrow);
    }
    let mut k = [0u8; KEY_LEN];
    k.copy_from_slice(&dek_bytes);
    dek_bytes.zeroize();
    Ok(Dek(k))
}

/// Envelope version for [`seal_voiceprint_envelope`] payloads.
const VOICEPRINT_ENVELOPE_V1: u8 = 1;

/// Serializes `count` + centroid into the plaintext the AEAD seals (LUM-0078,
/// /cso condition: the count-weighted merge weight must be AUTHENTICATED, so
/// it lives INSIDE the sealed payload — no plaintext biometric metadata column
/// exists remotely, and an attacker cannot pair a valid old ciphertext with an
/// inflated count to dominate a merge).
pub fn encode_voiceprint_envelope(count: u32, embedding: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 4 + embedding.len() * 4);
    out.push(VOICEPRINT_ENVELOPE_V1);
    out.extend_from_slice(&count.to_le_bytes());
    for value in embedding {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

/// Inverse of [`encode_voiceprint_envelope`]. Rejects unknown versions and
/// ragged payloads.
pub fn decode_voiceprint_envelope(
    payload: &[u8],
) -> Result<(u32, Vec<f32>), VoiceprintCryptoError> {
    if payload.len() < 5 || payload[0] != VOICEPRINT_ENVELOPE_V1 {
        return Err(VoiceprintCryptoError::Malformed);
    }
    let body = &payload[5..];
    if !body.len().is_multiple_of(4) {
        return Err(VoiceprintCryptoError::Malformed);
    }
    let count = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]);
    let embedding = body
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect();
    Ok((count, embedding))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = "wespeaker-resnet34-lm-v1";
    // A 1024-byte plaintext ≈ the real 256-d f32 embedding blob.
    fn sample_voiceprint() -> Vec<u8> {
        (0..1024u32).map(|i| (i * 7 % 256) as u8).collect()
    }

    #[test]
    fn voiceprint_round_trips() {
        let dek = Dek::generate();
        let pt = sample_voiceprint();
        let sealed = seal_voiceprint(&dek, "profile-a", MODEL, &pt).unwrap();
        assert_ne!(sealed, pt, "ciphertext must not equal plaintext");
        assert!(sealed.len() > pt.len(), "nonce + tag overhead present");
        let opened = open_voiceprint(&dek, "profile-a", MODEL, &sealed).unwrap();
        assert_eq!(opened, pt, "byte-for-byte round trip");
    }

    #[test]
    fn nonce_is_fresh_per_seal() {
        let dek = Dek::generate();
        let pt = sample_voiceprint();
        let a = seal_voiceprint(&dek, "p", MODEL, &pt).unwrap();
        let b = seal_voiceprint(&dek, "p", MODEL, &pt).unwrap();
        assert_ne!(a, b, "same plaintext must not produce identical ciphertext");
    }

    #[test]
    fn wrong_dek_cannot_open() {
        let dek = Dek::generate();
        let other = Dek::generate();
        let sealed = seal_voiceprint(&dek, "p", MODEL, &sample_voiceprint()).unwrap();
        assert_eq!(
            open_voiceprint(&other, "p", MODEL, &sealed),
            Err(VoiceprintCryptoError::Open)
        );
    }

    #[test]
    fn wrong_profile_id_is_rejected() {
        // The AAD tag guard: a ciphertext cannot be lifted onto another profile.
        let dek = Dek::generate();
        let sealed = seal_voiceprint(&dek, "profile-a", MODEL, &sample_voiceprint()).unwrap();
        assert_eq!(
            open_voiceprint(&dek, "profile-b", MODEL, &sealed),
            Err(VoiceprintCryptoError::Open)
        );
    }

    #[test]
    fn wrong_model_tag_is_rejected() {
        // Never match across embedder generations (CAM++ vs ResNet34): the tag
        // is bound into the AAD, so a cross-generation open fails.
        let dek = Dek::generate();
        let sealed = seal_voiceprint(&dek, "p", MODEL, &sample_voiceprint()).unwrap();
        assert_eq!(
            open_voiceprint(&dek, "p", "campplus-zh-en-v1", &sealed),
            Err(VoiceprintCryptoError::Open)
        );
    }

    #[test]
    fn tampered_ciphertext_is_rejected() {
        let dek = Dek::generate();
        let mut sealed = seal_voiceprint(&dek, "p", MODEL, &sample_voiceprint()).unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0x01; // flip a bit in the tag
        assert_eq!(
            open_voiceprint(&dek, "p", MODEL, &sealed),
            Err(VoiceprintCryptoError::Open)
        );
    }

    #[test]
    fn truncated_blob_is_rejected() {
        let dek = Dek::generate();
        assert_eq!(
            open_voiceprint(&dek, "p", MODEL, &[0u8; 4]),
            Err(VoiceprintCryptoError::Truncated)
        );
    }

    #[test]
    fn escrow_recovers_the_same_key() {
        // Prove functional key equality WITHOUT exposing key bytes: seal with the
        // original DEK, recover the DEK from escrow on a "new device", and open.
        let dek = Dek::generate();
        let sealed = seal_voiceprint(&dek, "p", MODEL, &sample_voiceprint()).unwrap();

        let escrow = escrow_dek(&dek, "correct horse battery staple").unwrap();
        let recovered = recover_dek(&escrow, "correct horse battery staple").unwrap();

        let opened = open_voiceprint(&recovered, "p", MODEL, &sealed).unwrap();
        assert_eq!(opened, sample_voiceprint(), "recovered DEK opens the blob");
    }

    #[test]
    fn escrow_salt_is_fresh_per_call() {
        let dek = Dek::generate();
        let a = escrow_dek(&dek, "pw").unwrap();
        let b = escrow_dek(&dek, "pw").unwrap();
        assert_ne!(
            a.as_bytes(),
            b.as_bytes(),
            "salt + nonce randomize the blob"
        );
    }

    #[test]
    fn wrong_passphrase_cannot_recover() {
        let dek = Dek::generate();
        let escrow = escrow_dek(&dek, "the-right-one").unwrap();
        assert_eq!(
            recover_dek(&escrow, "a-wrong-one").err(),
            Some(VoiceprintCryptoError::Open),
            "wrong passphrase fails the tag, never yields a wrong key"
        );
    }

    #[test]
    fn malformed_escrow_is_rejected() {
        assert_eq!(
            recover_dek(&EscrowBlob::from_bytes(vec![0u8; 8]), "pw").err(),
            Some(VoiceprintCryptoError::Escrow)
        );
    }

    #[test]
    fn escrow_survives_serialization_round_trip() {
        // The blob is what the server stores; it must recover after a bytes trip.
        let dek = Dek::generate();
        let escrow = escrow_dek(&dek, "pw").unwrap();
        let wire = escrow.as_bytes().to_vec();
        let recovered = recover_dek(&EscrowBlob::from_bytes(wire), "pw").unwrap();
        let sealed = seal_voiceprint(&dek, "p", MODEL, &sample_voiceprint()).unwrap();
        assert_eq!(
            open_voiceprint(&recovered, "p", MODEL, &sealed).unwrap(),
            sample_voiceprint()
        );
    }
}

#[cfg(test)]
mod envelope_tests {
    use super::*;

    #[test]
    fn envelope_roundtrips_count_and_embedding() {
        let embedding = vec![0.25_f32, -1.5, 3.0];
        let payload = encode_voiceprint_envelope(42, &embedding);
        let (count, decoded) = decode_voiceprint_envelope(&payload).unwrap();
        assert_eq!(count, 42);
        assert_eq!(decoded, embedding);
    }

    #[test]
    fn envelope_rejects_unknown_version_and_ragged_payloads() {
        let mut payload = encode_voiceprint_envelope(1, &[1.0]);
        payload[0] = 9;
        assert_eq!(
            decode_voiceprint_envelope(&payload),
            Err(VoiceprintCryptoError::Malformed)
        );
        assert_eq!(
            decode_voiceprint_envelope(&[1, 0, 0]),
            Err(VoiceprintCryptoError::Malformed)
        );
        let mut ragged = encode_voiceprint_envelope(1, &[1.0]);
        ragged.push(0xFF);
        assert_eq!(
            decode_voiceprint_envelope(&ragged),
            Err(VoiceprintCryptoError::Malformed)
        );
    }

    #[test]
    fn sealed_envelope_roundtrips_through_the_aead() {
        let dek = Dek::generate();
        let payload = encode_voiceprint_envelope(7, &[0.5, 0.5]);
        let sealed = seal_voiceprint(&dek, "profile-1", "resnet34-lm", &payload).unwrap();
        let opened = open_voiceprint(&dek, "profile-1", "resnet34-lm", &sealed).unwrap();
        let (count, embedding) = decode_voiceprint_envelope(&opened).unwrap();
        assert_eq!((count, embedding), (7, vec![0.5, 0.5]));
    }
}
