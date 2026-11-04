//! Native connector commands. Owner identity is captured, never supplied by UI.
use crate::{
    db::DbHandle,
    towline::{self, ActionInput, ConnectionView, Transfer},
};
use std::sync::Arc;
use tauri::State;
use zeroize::Zeroizing;

fn owner() -> String {
    crate::sync::supabase_auth::session_user_id()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "local-device".into())
}

async fn operation<T: Send + 'static>(
    db: Arc<DbHandle>,
    action: impl FnOnce(&DbHandle, &str) -> Result<T, towline::Error> + Send + 'static,
) -> Result<T, String> {
    let expected = owner();
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(not(test))]
        let _lock =
            crate::credential_store::NamespaceLock::for_credential(towline::SERVICE, &expected)
                .map_err(towline::Error::from)
                .map_err(|e| e.to_string())?;
        if owner() != expected {
            return Err(towline::Error::Connection.to_string());
        }
        let result = action(&db, &expected).map_err(|e| e.to_string());
        if owner() != expected {
            return Err(towline::Error::Connection.to_string());
        }
        result
    })
    .await
    .map_err(|_| towline::Error::Storage.to_string())?
}

// Unit-test commands cannot construct an OS adapter, even under default features.
#[cfg(test)]
fn store() -> crate::credential_store::testing::Store {
    crate::credential_store::testing::Store {
        read_error: Some(crate::credential_store::CredentialError::Unavailable),
        write_error: Some(crate::credential_store::CredentialError::Unavailable),
        ..Default::default()
    }
}
#[cfg(not(test))]
fn store() -> crate::credential_store::NativeStore {
    crate::credential_store::NativeStore
}

#[tauri::command]
pub async fn towline_connection(
    db: State<'_, Arc<DbHandle>>,
) -> Result<Option<ConnectionView>, String> {
    operation(db.inner().clone(), |db, owner| {
        towline::connection(db, owner, &store(), &towline::HttpsTransport::new()?)
    })
    .await
}
#[tauri::command]
pub async fn towline_connect(
    origin: String,
    app_origin: String,
    token: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<ConnectionView, String> {
    let secret = Zeroizing::new(token);
    operation(db.inner().clone(), move |db, owner| {
        towline::connect(
            db,
            owner,
            &store(),
            &towline::HttpsTransport::new()?,
            &origin,
            &app_origin,
            &secret,
        )
    })
    .await
}
#[tauri::command]
pub async fn towline_disconnect(db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    operation(db.inner().clone(), |db, owner| {
        towline::disconnect(db, owner, &store())
    })
    .await
}
#[tauri::command]
pub async fn towline_transfers(
    meeting_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<Transfer>, String> {
    operation(db.inner().clone(), move |db, owner| {
        db.towline_transfers(owner, &meeting_id)
    })
    .await
}
#[tauri::command]
pub async fn towline_send_action(
    input: ActionInput,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Transfer, String> {
    operation(db.inner().clone(), move |db, owner| {
        towline::send(db, owner, &store(), &towline::HttpsTransport::new()?, input)
    })
    .await
}
#[tauri::command]
pub async fn towline_retry_transfer(
    key: String,
    expected_origin: String,
    expected_account_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Transfer, String> {
    operation(db.inner().clone(), move |db, owner| {
        towline::retry(
            db,
            owner,
            &store(),
            &towline::HttpsTransport::new()?,
            &key,
            (&expected_origin, &expected_account_id),
            false,
        )
    })
    .await
}
#[tauri::command]
pub async fn towline_refresh_transfer(
    key: String,
    expected_origin: String,
    expected_account_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Transfer, String> {
    operation(db.inner().clone(), move |db, owner| {
        towline::retry(
            db,
            owner,
            &store(),
            &towline::HttpsTransport::new()?,
            &key,
            (&expected_origin, &expected_account_id),
            true,
        )
    })
    .await
}
