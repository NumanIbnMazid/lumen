//! LUM-0122 — consent withdrawal orchestration + the durable remote wipe.
//!
//! The pinned consent copy promises "turn this off and **delete the cloud
//! copy** at any time"; D1 §4 maps withdrawal to Art. 17 erasure of the remote
//! ciphertext and the key escrow. Withdrawal therefore does four things, in
//! this order, and must work OFFLINE:
//!
//! 1. stamp the consent record withdrawn (egress scope collapses immediately —
//!    the next push tick carries no ciphertext);
//! 2. clear every LOCAL ciphertext + merge hash (nothing sealed remains at
//!    rest, nothing for a future push to resurrect);
//! 3. enqueue a durable wipe intent — the push tick retries the remote wipe
//!    every tick until the data plane acknowledges it;
//! 4. destroy the device DEK, so a later re-grant seals under a FRESH key and
//!    the old escrow/ciphertext are permanently unusable even if a copy
//!    survived somewhere.
//!
//! Plaintext embeddings are untouched: they are device-local recognition
//! state that never synced, and D1 scopes withdrawal to the cloud copy.

use crate::db::DbHandle;

#[derive(Debug, Clone, PartialEq)]
pub struct WithdrawalSummary {
    /// Consent records stamped withdrawn (0 = none was active).
    pub consents_withdrawn: usize,
    /// Local rows whose ciphertext/merge-hash was cleared.
    pub local_ciphertexts_cleared: usize,
    /// Outbox id of the queued remote wipe.
    pub wipe_outbox_id: String,
}

/// Withdraws voiceprint-sync consent for `user_id` on this device. Offline-safe:
/// the remote erasure is queued durably and retried by the push tick.
pub fn withdraw_voiceprint_sync(db: &DbHandle, user_id: &str) -> Result<WithdrawalSummary, String> {
    let consents_withdrawn = db
        .withdraw_voiceprint_consent(user_id)
        .map_err(|e| format!("withdraw consent: {e}"))?;
    let local_ciphertexts_cleared = db
        .clear_local_voiceprint_ciphertext()
        .map_err(|e| format!("clear local ciphertext: {e}"))?;
    let wipe_outbox_id = db
        .enqueue_voiceprint_wipe(user_id)
        .map_err(|e| format!("enqueue wipe: {e}"))?;
    db.delete_app_meta(crate::db::APP_META_VOICEPRINT_ESCROW_SET_AT)
        .map_err(|e| format!("clear escrow marker: {e}"))?;
    crate::crypto::voiceprint_key::rotate_device_dek().map_err(|e| format!("rotate dek: {e}"))?;
    Ok(WithdrawalSummary {
        consents_withdrawn,
        local_ciphertexts_cleared,
        wipe_outbox_id,
    })
}

/// Push-tick hook: executes every pending wipe against the data plane, marking
/// each complete only after the remote acknowledges. Failures leave the intent
/// pending — the next tick retries (durability across offline withdrawal).
pub async fn process_pending_wipes(
    db: &std::sync::Arc<DbHandle>,
    remote_conn: &libsql::Connection,
) -> Result<usize, String> {
    let pending = {
        let db_read = db.clone();
        tokio::task::spawn_blocking(move || db_read.pending_voiceprint_wipes())
            .await
            .map_err(|e| format!("wipe list join: {e}"))?
            .map_err(|e| format!("wipe list: {e}"))?
    };
    let mut completed = 0usize;
    for (wipe_id, user_id) in pending {
        match super::turso::wipe_voiceprint_remote(remote_conn, &user_id).await {
            Ok(()) => {
                let db_done = db.clone();
                let id = wipe_id.clone();
                tokio::task::spawn_blocking(move || db_done.complete_voiceprint_wipe(&id))
                    .await
                    .map_err(|e| format!("wipe complete join: {e}"))?
                    .map_err(|e| format!("wipe complete: {e}"))?;
                completed += 1;
                log::info!("[voiceprint] remote wipe acknowledged for consent withdrawal");
            }
            Err(e) => {
                log::warn!("[voiceprint] remote wipe pending retry: {e}");
            }
        }
    }
    Ok(completed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_with_sealed_profile() -> DbHandle {
        let db = DbHandle::open_in_memory().unwrap();
        {
            let conn = db.test_conn();
            conn.execute(
                "INSERT INTO voice_profile (id, name, created_at, user_id) \
                 VALUES ('vp1', 'Me', 1, 'u1')",
                [],
            )
            .unwrap();
        }
        db.save_voice_profile_encrypted_embedding("vp1", &[1, 2, 3], "dek-old")
            .unwrap();
        db
    }

    #[test]
    fn withdrawal_stops_egress_clears_local_and_queues_a_durable_wipe() {
        let db = db_with_sealed_profile();
        db.record_voiceprint_consent("u1", "0.9.0").unwrap();
        db.set_self_voice_profile("vp1").unwrap();
        assert_eq!(
            db.voiceprint_push_scope("u1").unwrap().as_deref(),
            Some("vp1")
        );

        // The orchestrator's db legs (DEK rotation is filesystem/keychain and
        // covered separately in voiceprint_key tests).
        let withdrawn = db.withdraw_voiceprint_consent("u1").unwrap();
        let cleared = db.clear_local_voiceprint_ciphertext().unwrap();
        let wipe_id = db.enqueue_voiceprint_wipe("u1").unwrap();

        assert_eq!(withdrawn, 1);
        assert_eq!(cleared, 1);
        // Egress collapsed immediately.
        assert_eq!(db.voiceprint_push_scope("u1").unwrap(), None);
        // Local ciphertext gone; plaintext row intact.
        let state = db.voice_profile_acoustic_state("vp1").unwrap().unwrap();
        assert!(state.ciphertext.is_none());
        assert!(state.merged_ciphertext_sha256.is_none());
        // The wipe intent is pending and survives (durable until acknowledged).
        let pending = db.pending_voiceprint_wipes().unwrap();
        assert_eq!(pending, vec![(wipe_id.clone(), "u1".to_string())]);

        // Acknowledge → no longer pending; audit row retained.
        db.complete_voiceprint_wipe(&wipe_id).unwrap();
        assert!(db.pending_voiceprint_wipes().unwrap().is_empty());
        let rows: i64 = db
            .test_conn()
            .query_row("SELECT COUNT(*) FROM voiceprint_wipe_outbox", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn regrant_after_withdrawal_is_a_fresh_consent_and_fresh_scope() {
        let db = db_with_sealed_profile();
        db.record_voiceprint_consent("u1", "0.9.0").unwrap();
        db.set_self_voice_profile("vp1").unwrap();
        db.withdraw_voiceprint_consent("u1").unwrap();
        db.clear_local_voiceprint_ciphertext().unwrap();
        db.enqueue_voiceprint_wipe("u1").unwrap();

        // Re-grant: scope returns (self marker persists), but there is no
        // ciphertext until a NEW DEK seals one — the push has nothing stale.
        db.record_voiceprint_consent("u1", "0.9.1").unwrap();
        assert_eq!(
            db.voiceprint_push_scope("u1").unwrap().as_deref(),
            Some("vp1")
        );
        let row = db
            .voice_profile_row_for_cloud_push("vp1", Some("vp1"))
            .unwrap()
            .unwrap();
        assert!(row.encrypted_acoustic_embedding.is_none());
        assert!(row.dek_key_id.is_none());
    }
}
