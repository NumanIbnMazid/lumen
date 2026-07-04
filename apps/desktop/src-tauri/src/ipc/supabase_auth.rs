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

async fn after_cloud_sign_in(db: Arc<DbHandle>, uid: String) {
    tauri::async_runtime::spawn(async move {
        match tokio::task::spawn_blocking(move || {
            db.stamp_cloud_actor_user_id_if_missing(&uid)
                .map_err(|e| e.to_string())?;
            crate::ipc::settings::hydrate_cloud_identity_from_user_prefs(&db, &uid)?;
            crate::ipc::settings::queue_user_preferences_for_cloud_sync(&db)
        })
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                log::warn!("post sign-in cloud setup: {e}")
            }
            Err(e) => log::warn!("post sign-in cloud setup join: {e}"),
        }
        crate::sync::notifier::pulse_local_change();
    });
}

#[tauri::command]
pub fn get_supabase_auth_status() -> Result<supabase_auth::SupabaseAuthStatus, String> {
    supabase_auth::auth_status()
}

/// Blocks signing in as a different user without signing out first.
const ACCOUNT_SWITCH_BLOCKED_MSG: &str =
    "You're still signed in under another account. Sign out first, then sign in with the account you want.";

fn guard_account_switch(prior_user_id: Option<&str>, new_user_id: &str) -> Result<(), String> {
    let new_uid = new_user_id.trim();
    if new_uid.is_empty() {
        return Ok(());
    }
    let Some(prior) = prior_user_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    if prior == new_uid {
        return Ok(());
    }
    log::warn!(
        "blocked Supabase account switch: prior_user_id={prior} new_user_id={new_uid} (sign out first)"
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
    let prior_user_id = supabase_auth::session_user_id();
    let status = supabase_auth::sign_in_with_password(email.trim(), password.as_str()).await?;
    if let Some(uid) = status.user_id.clone().filter(|s| !s.is_empty()) {
        if let Err(e) = guard_account_switch(prior_user_id.as_deref(), &uid) {
            let _ = supabase_auth::sign_out();
            let _ = crate::ipc::settings::clear_cloud_identity_from_config();
            emit_supabase_auth_changed(&app);
            return Err(e);
        }
        after_cloud_sign_in(db.inner().clone(), uid).await;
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
    let prior_user_id = supabase_auth::session_user_id();
    let status = supabase_auth::sign_in_with_oauth(provider.trim()).await?;
    if let Some(uid) = status.user_id.clone().filter(|s| !s.is_empty()) {
        if let Err(e) = guard_account_switch(prior_user_id.as_deref(), &uid) {
            let _ = supabase_auth::sign_out();
            let _ = crate::ipc::settings::clear_cloud_identity_from_config();
            emit_supabase_auth_changed(&app);
            return Err(e);
        }
        after_cloud_sign_in(db.inner().clone(), uid).await;
    }
    emit_supabase_auth_changed(&app);
    Ok(status)
}

#[tauri::command]
pub fn supabase_sign_out(app: AppHandle, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    supabase_auth::sign_out()?;
    if let Err(e) = crate::ipc::settings::clear_cloud_identity_from_config() {
        log::warn!("clear cloud profile on sign-out: {e}");
    }
    let _ = db;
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
    let _ = crate::ipc::settings::clear_cloud_identity_from_config();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::guard_account_switch;

    #[test]
    fn guard_allows_first_sign_in_and_same_account() {
        assert!(guard_account_switch(None, "user-a").is_ok());
        assert!(guard_account_switch(Some("user-a"), "user-a").is_ok());
    }

    #[test]
    fn guard_blocks_switch_without_sign_out() {
        assert!(guard_account_switch(Some("user-a"), "user-b").is_err());
    }
}
