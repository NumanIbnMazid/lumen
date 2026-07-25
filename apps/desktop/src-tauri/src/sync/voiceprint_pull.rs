//! LUM-0078 Leg B2 — pull-time voiceprint merge, implementing the /cso
//! hardening list verbatim (ticket 2026-07-26 review entry):
//!
//! 1. the merge weight (observation count) is AUTHENTICATED — it arrives
//!    inside the sealed envelope — and is still clamped (defense in depth);
//! 2. the AAD model tag is the LOCAL engine tag, never the remote column;
//! 3. existing local ciphertext is never overwritten by foreign-DEK bytes —
//!    opaque adoption happens only when local has none (new-device case);
//! 4. decrypt/decode failure always keeps local state;
//! 5. a SHA-256 of the last-merged remote ciphertext makes re-pulls
//!    idempotent (counts cannot inflate on sync round trips);
//! 6. the fold is the same `speaker_engine::count_weighted_fold` the
//!    in-session merge uses;
//! 7. decrypt → merge → re-encrypt (fresh nonce) → persist happens per
//!    profile in one transaction on the db side.

use crate::crypto::voiceprint::{
    decode_voiceprint_envelope, encode_voiceprint_envelope, open_voiceprint, seal_voiceprint, Dek,
};
use crate::db::DbHandle;
use crate::speaker_engine::count_weighted_fold;

/// Absolute ceiling on a remote observation count (defense in depth on top of
/// envelope authentication — a compromised sibling device could still seal an
/// absurd count with the real DEK).
const MAX_REMOTE_COUNT: u32 = 10_000;
/// Relative ceiling: a remote count may outweigh established local evidence by
/// at most this factor.
const MAX_REMOTE_COUNT_VS_LOCAL: u32 = 100;

#[derive(Debug, PartialEq)]
pub(crate) enum VoiceprintPullOutcome {
    /// Row carried no ciphertext, sync is disabled, or the blob was already
    /// incorporated (idempotent re-pull).
    Skipped,
    /// Remote centroid folded into local (count-weighted), re-sealed, persisted.
    Merged { merged_count: u32 },
    /// Local had no voiceprint; decoded remote adopted verbatim.
    AdoptedPlain { count: u32 },
    /// Foreign-DEK ciphertext stored opaquely (local had none); no decryption.
    AdoptedOpaque,
    /// Local state kept (tag mismatch, decrypt/decode failure, bad count,
    /// or foreign-DEK bytes with local ciphertext present).
    KeptLocal(&'static str),
}

pub(crate) fn clamp_remote_count(remote: u32, local_count: u32) -> Option<u32> {
    if remote == 0 {
        return None;
    }
    let mut capped = remote.min(MAX_REMOTE_COUNT);
    if local_count > 0 {
        capped = capped.min(local_count.saturating_mul(MAX_REMOTE_COUNT_VS_LOCAL));
    }
    Some(capped)
}

/// Public entry: resolves the dark flag, device DEK, and local model tag, then
/// runs the testable core. Called by the pull tick for each pulled
/// `voice_profile` row that carries ciphertext.
pub(crate) fn apply_pulled_voiceprint(
    db: &DbHandle,
    row: &super::VoiceProfilePushRow,
) -> Result<VoiceprintPullOutcome, String> {
    if !crate::crypto::voiceprint_key::voiceprint_sync_enabled() {
        return Ok(VoiceprintPullOutcome::Skipped);
    }
    let (dek, dek_id) = crate::crypto::voiceprint_key::load_or_create_device_dek()
        .map_err(|e| format!("device dek: {e}"))?;
    apply_pulled_voiceprint_inner(
        db,
        row,
        &dek,
        &dek_id,
        crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
    )
}

/// Testable core — DEK and local model tag injected.
pub(crate) fn apply_pulled_voiceprint_inner(
    db: &DbHandle,
    row: &super::VoiceProfilePushRow,
    dek: &Dek,
    local_dek_id: &str,
    local_model_tag: &str,
) -> Result<VoiceprintPullOutcome, String> {
    let Some(remote_ciphertext) = row.encrypted_acoustic_embedding.as_deref() else {
        return Ok(VoiceprintPullOutcome::Skipped);
    };
    if remote_ciphertext.is_empty() {
        return Ok(VoiceprintPullOutcome::Skipped);
    }
    let Some(remote_dek_id) = row.dek_key_id.as_deref().filter(|d| !d.trim().is_empty()) else {
        return Ok(VoiceprintPullOutcome::KeptLocal(
            "ciphertext without dek id",
        ));
    };

    let local = db
        .voice_profile_acoustic_state(&row.id)
        .map_err(|e| format!("local acoustic state: {e}"))?;
    let Some(local) = local else {
        // Row-level pull apply runs before this; a missing local row means the
        // profile was tombstoned locally — never resurrect biometrics.
        return Ok(VoiceprintPullOutcome::KeptLocal("no local profile row"));
    };

    let remote_sha = sha256_hex(remote_ciphertext);
    if local.merged_ciphertext_sha256.as_deref() == Some(remote_sha.as_str()) {
        return Ok(VoiceprintPullOutcome::Skipped);
    }

    // Hardening 3: foreign-DEK bytes are adopted opaquely ONLY into an empty
    // slot — never over existing ciphertext, never decrypted.
    if remote_dek_id != local_dek_id {
        if local.ciphertext.is_some() {
            return Ok(VoiceprintPullOutcome::KeptLocal(
                "foreign dek over existing ciphertext",
            ));
        }
        db.adopt_opaque_voiceprint_ciphertext(
            &row.id,
            remote_ciphertext,
            remote_dek_id,
            row.acoustic_embedding_model.as_deref(),
            &remote_sha,
        )
        .map_err(|e| format!("opaque adopt: {e}"))?;
        return Ok(VoiceprintPullOutcome::AdoptedOpaque);
    }

    // Hardening 2: cheap cross-generation refusal on the REMOTE claim, then
    // the AAD uses the LOCAL tag — a lying remote column cannot steer it.
    if let Some(remote_tag) = row.acoustic_embedding_model.as_deref() {
        if remote_tag != local_model_tag {
            return Ok(VoiceprintPullOutcome::KeptLocal("model tag mismatch"));
        }
    }
    let Ok(payload) = open_voiceprint(dek, &row.id, local_model_tag, remote_ciphertext) else {
        return Ok(VoiceprintPullOutcome::KeptLocal("aead open failed"));
    };
    let Ok((remote_count, remote_embedding)) = decode_voiceprint_envelope(&payload) else {
        return Ok(VoiceprintPullOutcome::KeptLocal("malformed envelope"));
    };
    if remote_embedding.is_empty() {
        return Ok(VoiceprintPullOutcome::KeptLocal("empty embedding"));
    }
    let Some(remote_count) = clamp_remote_count(remote_count, local.count) else {
        return Ok(VoiceprintPullOutcome::KeptLocal("zero count"));
    };

    match local.embedding {
        None => {
            // New device / no local evidence: adopt the decoded voiceprint and
            // keep the remote ciphertext as-is (same DEK sealed it).
            db.persist_merged_voiceprint(
                &row.id,
                &remote_embedding,
                remote_count,
                remote_ciphertext,
                local_dek_id,
                local_model_tag,
                &remote_sha,
            )
            .map_err(|e| format!("adopt persist: {e}"))?;
            Ok(VoiceprintPullOutcome::AdoptedPlain {
                count: remote_count,
            })
        }
        Some(mut local_embedding) => {
            if local_embedding.len() != remote_embedding.len() {
                return Ok(VoiceprintPullOutcome::KeptLocal("dimension mismatch"));
            }
            let merged_count = count_weighted_fold(
                &mut local_embedding,
                local.count,
                &remote_embedding,
                remote_count,
            );
            // Hardening 7: re-seal (fresh nonce inside `seal_voiceprint`) and
            // persist plaintext + count + ciphertext + idempotency hash in one
            // transaction on the db side.
            let envelope = encode_voiceprint_envelope(merged_count, &local_embedding);
            let sealed = seal_voiceprint(dek, &row.id, local_model_tag, &envelope)
                .map_err(|e| format!("re-seal: {e}"))?;
            db.persist_merged_voiceprint(
                &row.id,
                &local_embedding,
                merged_count,
                &sealed,
                local_dek_id,
                local_model_tag,
                &remote_sha,
            )
            .map_err(|e| format!("merge persist: {e}"))?;
            Ok(VoiceprintPullOutcome::Merged { merged_count })
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::VoiceProfilePushRow;

    const TAG: &str = "resnet34-lm";

    fn row(id: &str, ciphertext: Option<Vec<u8>>, dek_id: &str, tag: &str) -> VoiceProfilePushRow {
        VoiceProfilePushRow {
            id: id.into(),
            name: "Me".into(),
            created_at: 1,
            user_id: Some("u1".into()),
            updated_at: Some(2),
            deleted_at: None,
            row_version: 1,
            encrypted_acoustic_embedding: ciphertext,
            dek_key_id: Some(dek_id.into()),
            acoustic_embedding_model: Some(tag.into()),
        }
    }

    fn seed_db_with_profile(embedding: Option<(&[f32], u32)>) -> (DbHandle, Dek, String) {
        let db = DbHandle::open_in_memory().unwrap();
        {
            let conn = db.test_conn();
            conn.execute(
                "INSERT INTO voice_profile (id, name, created_at) VALUES ('vp1', 'Me', 1)",
                [],
            )
            .unwrap();
            if let Some((emb, count)) = embedding {
                let blob: Vec<u8> = emb.iter().flat_map(|v| v.to_le_bytes()).collect();
                conn.execute(
                    "UPDATE voice_profile SET acoustic_embedding = ?1, \
                     acoustic_embedding_model = ?2, acoustic_embedding_count = ?3 \
                     WHERE id = 'vp1'",
                    rusqlite::params![blob, TAG, count],
                )
                .unwrap();
            }
        }
        (db, Dek::generate(), "dek-local".to_string())
    }

    fn sealed(dek: &Dek, count: u32, embedding: &[f32]) -> Vec<u8> {
        seal_voiceprint(
            dek,
            "vp1",
            TAG,
            &encode_voiceprint_envelope(count, embedding),
        )
        .unwrap()
    }

    #[test]
    fn two_device_round_trip_merges_count_weighted_not_lww() {
        // Local: [1,0] with 3 observations. Remote: [0,1] with 1 observation.
        // LWW would replace; count-weighted keeps a 3:1 blend.
        let (db, dek, dek_id) = seed_db_with_profile(Some((&[1.0, 0.0], 3)));
        let remote = sealed(&dek, 1, &[0.0, 1.0]);
        let out = apply_pulled_voiceprint_inner(
            &db,
            &row("vp1", Some(remote), &dek_id, TAG),
            &dek,
            &dek_id,
            TAG,
        )
        .unwrap();
        assert_eq!(out, VoiceprintPullOutcome::Merged { merged_count: 4 });

        let state = db.voice_profile_acoustic_state("vp1").unwrap().unwrap();
        let merged = state.embedding.unwrap();
        assert_eq!(state.count, 4);
        // 3:1 blend then L2: direction dominated by local.
        assert!(merged[0] > merged[1] && merged[1] > 0.0);
        // Round-trip: the persisted ciphertext decrypts back to the merged state.
        let opened = open_voiceprint(&dek, "vp1", TAG, &state.ciphertext.unwrap()).unwrap();
        let (count, embedding) = decode_voiceprint_envelope(&opened).unwrap();
        assert_eq!(count, 4);
        assert_eq!(embedding, merged);
    }

    #[test]
    fn repull_of_the_same_blob_is_idempotent() {
        let (db, dek, dek_id) = seed_db_with_profile(Some((&[1.0, 0.0], 3)));
        let remote = sealed(&dek, 1, &[0.0, 1.0]);
        let r = row("vp1", Some(remote), &dek_id, TAG);
        assert_eq!(
            apply_pulled_voiceprint_inner(&db, &r, &dek, &dek_id, TAG).unwrap(),
            VoiceprintPullOutcome::Merged { merged_count: 4 }
        );
        // Same blob again: counts must NOT inflate on a sync round trip.
        assert_eq!(
            apply_pulled_voiceprint_inner(&db, &r, &dek, &dek_id, TAG).unwrap(),
            VoiceprintPullOutcome::Skipped
        );
        assert_eq!(
            db.voice_profile_acoustic_state("vp1")
                .unwrap()
                .unwrap()
                .count,
            4
        );
    }

    #[test]
    fn inflated_count_is_clamped() {
        let (db, dek, dek_id) = seed_db_with_profile(Some((&[1.0, 0.0], 3)));
        let remote = sealed(&dek, u32::MAX, &[0.0, 1.0]);
        let out = apply_pulled_voiceprint_inner(
            &db,
            &row("vp1", Some(remote), &dek_id, TAG),
            &dek,
            &dek_id,
            TAG,
        )
        .unwrap();
        // Relative cap: 3 * 100 = 300 → merged = 303, not u32::MAX.
        assert_eq!(out, VoiceprintPullOutcome::Merged { merged_count: 303 });
    }

    #[test]
    fn cross_generation_tag_is_refused() {
        let (db, dek, dek_id) = seed_db_with_profile(Some((&[1.0, 0.0], 3)));
        let remote = sealed(&dek, 1, &[0.0, 1.0]);
        let out = apply_pulled_voiceprint_inner(
            &db,
            &row("vp1", Some(remote), &dek_id, "campp-v1"),
            &dek,
            &dek_id,
            TAG,
        )
        .unwrap();
        assert_eq!(out, VoiceprintPullOutcome::KeptLocal("model tag mismatch"));
        assert_eq!(
            db.voice_profile_acoustic_state("vp1")
                .unwrap()
                .unwrap()
                .count,
            3
        );
    }

    #[test]
    fn foreign_dek_never_overwrites_existing_ciphertext_but_fills_an_empty_slot() {
        // Existing ciphertext → foreign bytes rejected.
        let (db, dek, dek_id) = seed_db_with_profile(Some((&[1.0, 0.0], 3)));
        db.save_voice_profile_encrypted_embedding("vp1", &sealed(&dek, 3, &[1.0, 0.0]), &dek_id)
            .unwrap();
        let out = apply_pulled_voiceprint_inner(
            &db,
            &row("vp1", Some(vec![0xAA; 64]), "dek-other-device", TAG),
            &dek,
            &dek_id,
            TAG,
        )
        .unwrap();
        assert_eq!(
            out,
            VoiceprintPullOutcome::KeptLocal("foreign dek over existing ciphertext")
        );

        // Empty slot (new device pre-escrow) → adopted opaquely, plaintext untouched.
        let (db2, dek2, dek2_id) = seed_db_with_profile(None);
        let out = apply_pulled_voiceprint_inner(
            &db2,
            &row("vp1", Some(vec![0xAB; 64]), "dek-other-device", TAG),
            &dek2,
            &dek2_id,
            TAG,
        )
        .unwrap();
        assert_eq!(out, VoiceprintPullOutcome::AdoptedOpaque);
        let state = db2.voice_profile_acoustic_state("vp1").unwrap().unwrap();
        assert!(
            state.embedding.is_none(),
            "opaque adoption never yields plaintext"
        );
        assert_eq!(state.ciphertext.as_deref(), Some(&[0xAB; 64][..]));
    }

    #[test]
    fn tampered_or_wrong_key_ciphertext_keeps_local() {
        let (db, dek, dek_id) = seed_db_with_profile(Some((&[1.0, 0.0], 3)));
        let mut tampered = sealed(&dek, 1, &[0.0, 1.0]);
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        let out = apply_pulled_voiceprint_inner(
            &db,
            &row("vp1", Some(tampered), &dek_id, TAG),
            &dek,
            &dek_id,
            TAG,
        )
        .unwrap();
        assert_eq!(out, VoiceprintPullOutcome::KeptLocal("aead open failed"));
        // Sealed by a different DEK claiming OUR dek id: open fails, local kept.
        let other = Dek::generate();
        let foreign = seal_voiceprint(
            &other,
            "vp1",
            TAG,
            &encode_voiceprint_envelope(9, &[0.0, 1.0]),
        )
        .unwrap();
        let out = apply_pulled_voiceprint_inner(
            &db,
            &row("vp1", Some(foreign), &dek_id, TAG),
            &dek,
            &dek_id,
            TAG,
        )
        .unwrap();
        assert_eq!(out, VoiceprintPullOutcome::KeptLocal("aead open failed"));
    }

    #[test]
    fn new_device_adopts_decoded_voiceprint() {
        let (db, dek, dek_id) = seed_db_with_profile(None);
        let remote = sealed(&dek, 5, &[0.6, 0.8]);
        let out = apply_pulled_voiceprint_inner(
            &db,
            &row("vp1", Some(remote), &dek_id, TAG),
            &dek,
            &dek_id,
            TAG,
        )
        .unwrap();
        assert_eq!(out, VoiceprintPullOutcome::AdoptedPlain { count: 5 });
        let state = db.voice_profile_acoustic_state("vp1").unwrap().unwrap();
        assert_eq!(state.count, 5);
        assert_eq!(state.embedding.unwrap(), vec![0.6, 0.8]);
    }
}
