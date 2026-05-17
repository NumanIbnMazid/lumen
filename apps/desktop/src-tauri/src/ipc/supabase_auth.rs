use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};

use crate::db::DbHandle;
use crate::sync::supabase_auth;

/// Notifies all windows that Supabase sign-in state changed (email, signed_in, etc.).
pub fn emit_supabase_auth_changed(app: &AppHandle) {
    match supabase_auth::auth_status() {
        Ok(status) => {
            let _ = app.emit("supabase-auth-changed", status);
        }
        Err(e) => log::warn!("supabase-auth-changed emit skipped: {e}"),
    }
}

async fn stamp_actor_and_queue_preferences_background(db: Arc<DbHandle>, uid: String) {
    tauri::async_runtime::spawn(async move {
        match tokio::task::spawn_blocking(move || {
            db.stamp_cloud_actor_user_id_if_missing(&uid)
                .map_err(|e| e.to_string())?;
            crate::ipc::settings::queue_user_preferences_for_cloud_sync(&db)
        })
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                log::warn!("stamp local user_id / queue preferences after sign-in: {e}")
            }
            Err(e) => log::warn!("stamp local user_id join after sign-in: {e}"),
        }
        crate::sync::notifier::pulse_local_change();
    });
}

#[tauri::command]
pub fn get_supabase_auth_status() -> Result<supabase_auth::SupabaseAuthStatus, String> {
    supabase_auth::auth_status()
}

/// Error message returned when a second Supabase account tries to sign in on a device that
/// already has queued / replicated rows for a different account. Wiping the queue would
/// silently delete the previous account's unpushed local writes, so we make the user sign
/// out first (and, in a future iteration, run a documented "switch account" reset that
/// scrubs the queue and reassigns rows). See audit F43.
const ACCOUNT_SWITCH_BLOCKED_MSG: &str =
    "This device is already signed in under a different account. Sign out first, then sign in with the new account.";

/// Returns `Ok(())` if the local DB has no `cloud_sync_actor_user_id` yet (fresh install,
/// or first-ever sign-in), or if the existing actor matches `new_user_id`. Otherwise blocks
/// the sign-in with [`ACCOUNT_SWITCH_BLOCKED_MSG`] so we don't re-stamp account A's queue
/// rows with account B's user_id.
fn guard_account_switch(new_user_id: &str) -> Result<(), String> {
    let new_uid = new_user_id.trim();
    if new_uid.is_empty() {
        return Ok(());
    }
    let current = crate::sync::cloud_sync_actor_user_id();
    let current = current.trim();
    if current.is_empty() {
        return Ok(());
    }
    if current == new_uid {
        return Ok(());
    }
    log::warn!(
        "blocked Supabase account switch: device has actor_user_id set to a different account (sign out first)"
    );
    Err(ACCOUNT_SWITCH_BLOCKED_MSG.to_string())
}

#[tauri::command]
pub async fn supabase_sign_in_with_password(
    app: AppHandle,
    db: State<'_, Arc<DbHandle>>,
    email: String,
    password: String,
) -> Result<supabase_auth::SupabaseAuthStatus, String> {
    let status = supabase_auth::sign_in_with_password(email.trim(), password.as_str()).await?;
    if let Some(uid) = status.user_id.clone().filter(|s| !s.is_empty()) {
        if let Err(e) = guard_account_switch(&uid) {
            // Drop the just-acquired Supabase session so a follow-up `auth_status` reflects
            // signed-out; otherwise the in-memory session would survive the rejection and
            // the frontend would see a half-signed-in state.
            let _ = supabase_auth::sign_out();
            emit_supabase_auth_changed(&app);
            return Err(e);
        }
        stamp_actor_and_queue_preferences_background(db.inner().clone(), uid).await;
    }
    emit_supabase_auth_changed(&app);
    Ok(status)
}

#[tauri::command]
pub async fn supabase_sign_in_with_oauth(
    app: AppHandle,
    db: State<'_, Arc<DbHandle>>,
    provider: String,
) -> Result<supabase_auth::SupabaseAuthStatus, String> {
    let status = supabase_auth::sign_in_with_oauth(provider.trim()).await?;
    if let Some(uid) = status.user_id.clone().filter(|s| !s.is_empty()) {
        if let Err(e) = guard_account_switch(&uid) {
            let _ = supabase_auth::sign_out();
            emit_supabase_auth_changed(&app);
            return Err(e);
        }
        stamp_actor_and_queue_preferences_background(db.inner().clone(), uid).await;
    }
    emit_supabase_auth_changed(&app);
    Ok(status)
}

#[tauri::command]
pub fn supabase_sign_out(app: AppHandle) -> Result<(), String> {
    supabase_auth::sign_out()?;
    emit_supabase_auth_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn supabase_request_password_reset(email: String) -> Result<(), String> {
    supabase_auth::request_password_reset(email.trim()).await
}

#[tauri::command]
pub async fn supabase_delete_my_account() -> Result<(), String> {
    supabase_auth::delete_current_user().await?;
    super::account_profile::remove_profile_avatar_files();
    Ok(())
}
