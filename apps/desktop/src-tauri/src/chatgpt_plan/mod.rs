//! Personal ChatGPT plan transport; never a managed Lumen or API-key fallback.
pub(crate) mod auth;
mod auth_http;
mod auth_store;
mod catalog;
pub(crate) mod ipc;
mod responses;

use std::time::Duration;

pub(crate) fn complete(
    messages: &[(&str, &str)],
    model: &str,
    effort: &str,
    expected_account_id: Option<&str>,
    timeout: Duration,
    should_abort: &mut impl FnMut() -> bool,
) -> Result<crate::text_provider::Completion, String> {
    let lease = auth::access_token(should_abort).map_err(|error| error.to_string())?;
    require_expected_account(expected_account_id, &lease.account_id)?;
    let mut cancelled = || should_abort() || !auth::is_current(&lease);
    let models = catalog::list_models(&lease.token, &mut cancelled)?;
    let selected = models
        .iter()
        .find(|choice| choice.id == model)
        .ok_or_else(|| {
            "CHATGPT_PLAN_MODEL: Choose a model listed for the active ChatGPT account.".to_string()
        })?;
    if !matches!(effort, "" | "default") && !selected.efforts.iter().any(|choice| choice == effort)
    {
        return Err("CHATGPT_PLAN_MODEL: Choose Provider default or a supported effort for this ChatGPT model.".into());
    }
    responses::complete(
        &lease.token,
        messages,
        model,
        (!matches!(effort, "" | "default")).then_some(effort),
        timeout,
        &mut cancelled,
    )
}

#[tauri::command]
pub(crate) async fn list_chatgpt_plan_models(
    expected_account_id: String,
) -> Result<Vec<crate::ai_models::ModelChoice>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let lease = auth::access_token(&mut || false).map_err(|error| error.to_string())?;
        require_expected_account(Some(&expected_account_id), &lease.account_id)?;
        catalog::list_models(&lease.token, &mut || !auth::is_current(&lease))
    })
    .await
    .map_err(|_| "CHATGPT_PLAN_CATALOG: Model discovery could not finish.".to_string())?
}

fn require_expected_account(expected: Option<&str>, actual: &str) -> Result<(), String> {
    if expected.is_some_and(|expected| expected != actual) {
        return Err("CHATGPT_PLAN_ACCOUNT: The active ChatGPT account changed. Review the connection and start a new chat.".into());
    }
    Ok(())
}

#[cfg(test)]
mod account_tests {
    use super::*;
    #[test]
    fn stale_displayed_account_cannot_send_or_publish_a_catalog_for_another_account() {
        assert!(require_expected_account(Some("account-a"), "account-b").is_err());
        assert!(require_expected_account(Some(""), "account-b").is_err());
        assert!(require_expected_account(Some("account-a"), "account-a").is_ok());
        assert!(require_expected_account(None, "account-a").is_ok());
    }
}
