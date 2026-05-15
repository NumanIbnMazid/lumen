use std::sync::Arc;

use tauri::State;

use crate::db::DbHandle;
use crate::sync::supabase_auth;

#[tauri::command]
pub fn get_supabase_auth_status() -> Result<supabase_auth::SupabaseAuthStatus, String> {
    supabase_auth::auth_status()
}

#[tauri::command]
pub async fn supabase_sign_in_with_password(
    db: State<'_, Arc<DbHandle>>,
    email: String,
    password: String,
) -> Result<supabase_auth::SupabaseAuthStatus, String> {
    let status = supabase_auth::sign_in_with_password(email.trim(), password.as_str()).await?;
    if let Some(uid) = status.user_id.clone().filter(|s| !s.is_empty()) {
        let db = db.inner().clone();
        match tokio::task::spawn_blocking(move || {
            db.stamp_cloud_actor_user_id_if_missing(&uid)
                .map_err(|e| e.to_string())?;
            crate::ipc::settings::queue_user_preferences_for_cloud_sync(&db)
        })
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                log::warn!("stamp local user_id / queue preferences after password sign-in: {e}")
            }
            Err(e) => log::warn!("stamp local user_id join after password sign-in: {e}"),
        }
        // Kick the sync worker now that we have a bearer; otherwise it would sit on the long
        // idle interval until the user makes a fresh local write.
        crate::sync::notifier::pulse_local_change();
    }
    Ok(status)
}

#[tauri::command]
pub async fn supabase_sign_in_with_oauth(
    db: State<'_, Arc<DbHandle>>,
    provider: String,
) -> Result<supabase_auth::SupabaseAuthStatus, String> {
    let status = supabase_auth::sign_in_with_oauth(provider.trim()).await?;
    if let Some(uid) = status.user_id.clone().filter(|s| !s.is_empty()) {
        let db = db.inner().clone();
        match tokio::task::spawn_blocking(move || {
            db.stamp_cloud_actor_user_id_if_missing(&uid)
                .map_err(|e| e.to_string())?;
            crate::ipc::settings::queue_user_preferences_for_cloud_sync(&db)
        })
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                log::warn!("stamp local user_id / queue preferences after OAuth sign-in: {e}")
            }
            Err(e) => log::warn!("stamp local user_id join after OAuth sign-in: {e}"),
        }
        // Kick the sync worker now that we have a bearer; otherwise it would sit on the long
        // idle interval until the user makes a fresh local write.
        crate::sync::notifier::pulse_local_change();
    }
    Ok(status)
}

#[tauri::command]
pub fn supabase_sign_out() -> Result<(), String> {
    supabase_auth::sign_out()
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
