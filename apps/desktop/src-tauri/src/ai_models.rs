//! Dated suggestions are capabilities, not proof of account access.
//! Sources and review date: docs/guides/12-PERSONAL-AI.md.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct ModelChoice {
    pub provider: String,
    pub id: String,
    pub label: String,
    pub efforts: Vec<String>,
}

pub(crate) fn suggestions() -> Vec<ModelChoice> {
    serde_json::from_str(include_str!("../../src/lib/personal-ai-models.json")).unwrap_or_default()
}

pub(crate) fn valid_model_id(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b':'))
}

pub(crate) fn validate_effort(provider: &str, model: &str, effort: &str) -> Result<(), String> {
    if effort.is_empty() || effort == "default" {
        return Ok(());
    }
    if provider == "openai"
        && effort == "low"
        && crate::assemblyai_gateway_recap::default_reasoning_effort(model) == Some("low")
    {
        return Ok(());
    }
    if suggestions().iter().any(|choice| {
        choice.provider == provider
            && choice.id == model
            && choice.efforts.iter().any(|supported| supported == effort)
    }) {
        return Ok(());
    }
    Err("This model/connection does not have verified support for that reasoning effort. Choose Provider default or a supported suggested model. API Max is not Codex Ultra.".into())
}

#[tauri::command]
pub(crate) async fn list_personal_ai_models(
    provider: String,
    api_key: String,
    workspace: String,
) -> Result<Vec<ModelChoice>, String> {
    if crate::cloud::api_client::cloud_platform_configured()
        || crate::cloud::api_client::managed_release_build()
    {
        return Err("Personal model discovery is unavailable in managed mode.".into());
    }
    let settings = crate::ipc::settings::Settings {
        personal_ai_provider: provider.clone(),
        openai_api_key: (provider == "openai").then_some(api_key.clone()),
        anthropic_api_key: (provider == "anthropic").then_some(api_key),
        anthropic_workspace_id: workspace,
        ..Default::default()
    };
    tauri::async_runtime::spawn_blocking(move || {
        crate::text_provider::list_models(&settings, &provider)
    })
    .await
    .map_err(|_| "Model discovery could not finish.".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effort_is_exact_and_unknown_models_default_only() {
        assert!(validate_effort("openai", "gpt-6-astra", "max").is_ok());
        assert!(validate_effort("openai", "gpt-6-astra", "ultra").is_err());
        assert!(validate_effort("openai", "gpt-6-astra", "none").is_err());
        assert!(validate_effort("anthropic", "claude-opus-5-5", "max").is_ok());
        assert!(validate_effort("openai", "future-model", "max").is_err());
        assert!(validate_effort("openai", "future-model", "default").is_ok());
        assert!(validate_effort("anthropic", "gpt-6-astra", "max").is_err());
        assert!(!valid_model_id("--dangerous"));
        assert!(!valid_model_id("model\nargument"));
    }
}
