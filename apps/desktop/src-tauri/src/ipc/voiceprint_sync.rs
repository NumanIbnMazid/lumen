//! LUM-0079 — voiceprint sync opt-in IPC.
//!
//! The frontend renders `db::VOICEPRINT_CONSENT_TEXT_V1` VERBATIM from
//! `get_voiceprint_sync_state` (the copy is version-pinned; shipping different
//! wording requires a new version id + fresh consent). Enabling records the
//! explicit consent (D1 C3) and marks the account holder's OWN profile (C1);
//! disabling runs the full LUM-0122 withdrawal (consent stamp + local
//! ciphertext clear + durable remote wipe + DEK rotation). Egress additionally
//! remains behind the dark env flag until the escrow/passphrase leg completes.

use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::db::DbHandle;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceprintProfileChoice {
    pub id: String,
    pub name: String,
    pub is_self: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceprintSyncState {
    /// The pinned consent copy — render VERBATIM.
    pub consent_text: String,
    pub consent_version: String,
    pub consented: bool,
    pub granted_at_ms: Option<i64>,
    pub consented_app_version: Option<String>,
    pub self_profile_id: Option<String>,
    /// Named, non-deleted profiles for the "this is my voice" picker.
    pub profiles: Vec<VoiceprintProfileChoice>,
    /// True only when the dark egress flag is also on — the UI shows plainly
    /// whether ciphertext can actually leave this device yet.
    pub egress_armed: bool,
    /// Remote wipes queued but not yet acknowledged by the data plane.
    pub pending_wipes: usize,
}

fn current_user_id() -> String {
    crate::sync::cloud_sync_actor_user_id()
}

fn state_for(db: &DbHandle) -> Result<VoiceprintSyncState, String> {
    let user_id = current_user_id();
    let consent = db
        .active_voiceprint_consent(&user_id)
        .map_err(|e| e.to_string())?;
    let self_profile_id = db
        .app_meta_text(crate::db::APP_META_SELF_VOICE_PROFILE)
        .map_err(|e| e.to_string())?;
    let profiles = db
        .named_voice_profiles_for_picker()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|(id, name)| VoiceprintProfileChoice {
            is_self: Some(id.as_str()) == self_profile_id.as_deref(),
            id,
            name,
        })
        .collect();
    let pending_wipes = db
        .pending_voiceprint_wipes()
        .map_err(|e| e.to_string())?
        .len();
    Ok(VoiceprintSyncState {
        consent_text: crate::db::VOICEPRINT_CONSENT_TEXT_V1.to_string(),
        consent_version: crate::db::VOICEPRINT_CONSENT_VERSION.to_string(),
        consented: consent.is_some(),
        granted_at_ms: consent.as_ref().map(|c| c.granted_at),
        consented_app_version: consent.map(|c| c.app_version),
        self_profile_id,
        profiles,
        egress_armed: crate::crypto::voiceprint_key::voiceprint_sync_enabled(),
        pending_wipes,
    })
}

#[tauri::command]
pub fn get_voiceprint_sync_state(
    db: State<'_, Arc<DbHandle>>,
) -> Result<VoiceprintSyncState, String> {
    state_for(&db)
}

/// Records explicit consent + the self-profile marker. The caller UI must have
/// shown the verbatim copy with an unticked checkbox; this command is the
/// affirmative act's persistence, not its substitute.
#[tauri::command]
pub fn enable_voiceprint_sync(
    self_profile_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<VoiceprintSyncState, String> {
    let user_id = current_user_id();
    db.set_self_voice_profile(&self_profile_id)
        .map_err(|e| match e {
            crate::db::DbError::NotFound => {
                "That voice profile no longer exists — pick another.".to_string()
            }
            other => other.to_string(),
        })?;
    db.record_voiceprint_consent(&user_id, env!("CARGO_PKG_VERSION"))
        .map_err(|e| e.to_string())?;
    state_for(&db)
}

/// Full LUM-0122 withdrawal: as easy as enabling (Art. 7(3)).
#[tauri::command]
pub fn disable_voiceprint_sync(
    db: State<'_, Arc<DbHandle>>,
) -> Result<VoiceprintSyncState, String> {
    let user_id = current_user_id();
    crate::sync::voiceprint_wipe::withdraw_voiceprint_sync(&db, &user_id)?;
    state_for(&db)
}
