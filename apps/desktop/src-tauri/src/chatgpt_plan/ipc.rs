//! Token-free personal ChatGPT account commands. All work runs off the async executor.
use super::auth::{self, ConnectionStatus};
async fn run(
    operation: impl FnOnce() -> Result<ConnectionStatus, auth::Error> + Send + 'static,
) -> Result<ConnectionStatus, String> {
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|_| {
            "CHATGPT_PLAN_AUTH: ChatGPT connection could not be updated. Try again.".to_owned()
        })?
        .map_err(|error| error.to_string())
}
#[tauri::command]
pub async fn get_chatgpt_plan_status() -> Result<ConnectionStatus, String> {
    run(auth::status).await
}
#[tauri::command]
pub async fn start_chatgpt_plan_sign_in(
    account_id: Option<String>,
) -> Result<ConnectionStatus, String> {
    run(move || auth::start(account_id)).await
}
#[tauri::command]
pub async fn cancel_chatgpt_plan_sign_in() -> Result<ConnectionStatus, String> {
    run(auth::cancel).await
}
#[tauri::command]
pub async fn select_chatgpt_plan_account(account_id: String) -> Result<ConnectionStatus, String> {
    run(move || auth::select(&account_id)).await
}
#[tauri::command]
pub async fn disconnect_chatgpt_plan_account(
    account_id: String,
) -> Result<ConnectionStatus, String> {
    run(move || auth::disconnect(&account_id)).await
}
