//! Personal text generation. Vendor credentials and requests stay in the native process.

use std::io::Read;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{json, Value};

use crate::ipc::settings::Settings;
use crate::meeting_abort::POST_PROCESSING_ABORTED_MSG;

pub(crate) const MAX_INPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Summary,
    Chat,
}

impl Purpose {
    fn max_tokens(self) -> u32 {
        match self {
            Self::Summary => 16_384,
            Self::Chat => 2_048,
        }
    }

    fn timeout(self) -> Duration {
        Duration::from_secs(match self {
            Self::Summary => 300,
            Self::Chat => 60,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Provider {
    AssemblyAi,
    OpenAi,
    Anthropic,
    ClaudeCode,
    ChatgptPlan,
}

impl Provider {
    fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "assemblyai" => Ok(Self::AssemblyAi),
            "openai" => Ok(Self::OpenAi),
            "anthropic" => Ok(Self::Anthropic),
            "claude-code" => Ok(Self::ClaudeCode),
            "chatgpt-plan" => Ok(Self::ChatgptPlan),
            _ => {
                Err("Choose a supported personal AI provider in Settings → AI & summaries.".into())
            }
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::AssemblyAi => "AssemblyAI",
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::ClaudeCode => "Claude Code",
            Self::ChatgptPlan => "ChatGPT plan",
        }
    }
}

pub(crate) struct Completion {
    pub(crate) content: String,
    pub(crate) finish_reason: Option<String>,
}

fn model(settings: &Settings, purpose: Purpose) -> &str {
    match Provider::parse(&settings.personal_ai_provider) {
        Ok(Provider::OpenAi) => settings.openai_model.trim(),
        Ok(Provider::Anthropic) => settings.anthropic_model.trim(),
        Ok(Provider::ClaudeCode) => settings.claude_code_model.trim(),
        Ok(Provider::ChatgptPlan) => settings.chatgpt_plan_model.trim(),
        _ => match purpose {
            Purpose::Summary => settings.assembly_ai_llm_gateway_model.trim(),
            Purpose::Chat => settings.chat_model.trim(),
        },
    }
}

pub(crate) fn chat_model_identity(settings: &Settings) -> Option<String> {
    Provider::parse(&settings.personal_ai_provider).ok()?;
    let selected = model(settings, Purpose::Chat);
    (!selected.is_empty()).then(|| selected.into())
}

pub(crate) fn summary_identity(settings: &Settings) -> (String, Option<String>) {
    let provider = match Provider::parse(&settings.personal_ai_provider) {
        Ok(Provider::AssemblyAi) => "assemblyai_llm_gateway",
        Ok(Provider::OpenAi) => "openai",
        Ok(Provider::Anthropic) => "anthropic",
        Ok(Provider::ClaudeCode) => "claude_code",
        Ok(Provider::ChatgptPlan) => "chatgpt_plan",
        Err(_) => "unknown",
    };
    let model = model(settings, Purpose::Summary);
    (provider.into(), (!model.is_empty()).then(|| model.into()))
}

fn key(settings: &Settings, provider: Provider) -> Result<&str, String> {
    let key = match provider {
        Provider::AssemblyAi => settings.assembly_ai_api_key.as_deref(),
        Provider::OpenAi => settings.openai_api_key.as_deref(),
        Provider::Anthropic => settings.anthropic_api_key.as_deref(),
        Provider::ClaudeCode | Provider::ChatgptPlan => None,
    };
    key.map(str::trim)
        .filter(|key| !key.is_empty())
        .ok_or_else(|| {
            format!(
                "Add your {} API key in Settings → AI & summaries → Personal AI.",
                provider.name()
            )
        })
}

/// Validate configuration without inference, token discovery, or network access.
pub(crate) fn validate_configuration(settings: &Settings, purpose: Purpose) -> Result<(), String> {
    let provider = Provider::parse(&settings.personal_ai_provider)?;
    if provider == Provider::ClaudeCode {
        if !settings.claude_code_enabled {
            return Err("Enable sending meeting text to Claude Code in Settings → AI & summaries → Personal AI first.".into());
        }
        if settings.claude_code_path.trim().is_empty() {
            return Err(
                "Set the Claude Code executable in Settings → AI & summaries → Personal AI.".into(),
            );
        }
    } else {
        if provider != Provider::ChatgptPlan {
            key(settings, provider)?;
        }
        let model = model(settings, purpose);
        if !crate::ai_models::valid_model_id(model) {
            return Err(format!(
                "Enter a valid {} model ID in Settings → AI & summaries → Personal AI.",
                provider.name()
            ));
        }
    }
    let selected = model(settings, purpose);
    if provider == Provider::ClaudeCode
        && !selected.is_empty()
        && !crate::ai_models::valid_model_id(selected)
    {
        return Err("Enter a valid Claude Code model ID.".into());
    }
    crate::ai_models::validate_effort(
        if provider == Provider::ChatgptPlan {
            "openai"
        } else {
            settings.personal_ai_provider.trim()
        },
        selected,
        effort(settings),
    )?;
    Ok(())
}

pub(crate) fn effort(settings: &Settings) -> &str {
    match settings.personal_ai_provider.as_str() {
        "openai" if settings.openai_effort.trim().is_empty() => {
            crate::assemblyai_gateway_recap::default_reasoning_effort(&settings.openai_model)
                .unwrap_or("")
        }
        "openai" => settings.openai_effort.trim(),
        "anthropic" => settings.anthropic_effort.trim(),
        "claude-code" => settings.claude_code_effort.trim(),
        "chatgpt-plan" => settings.chatgpt_plan_effort.trim(),
        _ => "",
    }
}

fn is_reasoning_model(settings: &Settings, purpose: Purpose) -> bool {
    crate::ai_models::suggestions().iter().any(|choice| {
        choice.provider == settings.personal_ai_provider
            && choice.id == model(settings, purpose)
            && !choice.efforts.is_empty()
    })
}

fn reasoning_output_limit(settings: &Settings, purpose: Purpose) -> u32 {
    if is_reasoning_model(settings, purpose) {
        if matches!(effort(settings), "high" | "xhigh" | "max" | "" | "default") {
            32_768
        } else {
            16_384
        }
    } else {
        purpose.max_tokens()
    }
}

fn validate_messages(messages: &[(&str, &str)]) -> Result<(), String> {
    if messages.is_empty()
        || messages
            .iter()
            .any(|(role, _)| !matches!(*role, "system" | "user" | "assistant"))
    {
        return Err("The AI request has an unsupported message format.".into());
    }
    let bytes = messages
        .iter()
        .try_fold(0usize, |total, (_, text)| total.checked_add(text.len()));
    if bytes.is_none_or(|bytes| bytes > MAX_INPUT_BYTES) {
        return Err(
            "The AI request is too large. Use a shorter transcript or conversation.".into(),
        );
    }
    Ok(())
}

pub(crate) fn complete(
    settings: &Settings,
    messages: &[(&str, &str)],
    purpose: Purpose,
    should_abort: &mut impl FnMut() -> bool,
) -> Result<Completion, String> {
    // Callers route managed requests before arriving here. Keep this boundary
    // fail-closed too, so a new caller cannot accidentally bypass managed auth.
    if crate::cloud::api_client::cloud_platform_configured()
        || crate::cloud::api_client::managed_release_build()
    {
        return Err(crate::cloud::api_client::managed_sign_in_required_message());
    }
    validate_configuration(settings, purpose)?;
    validate_messages(messages)?;
    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }
    let provider = Provider::parse(&settings.personal_ai_provider)?;
    if provider == Provider::ChatgptPlan {
        return crate::chatgpt_plan::complete(
            messages,
            model(settings, purpose),
            effort(settings),
            settings.expected_chatgpt_account_id.as_deref(),
            Duration::from_secs(300),
            should_abort,
        );
    }
    if provider == Provider::ClaudeCode {
        return crate::assistant_cli::complete(
            settings,
            messages,
            Duration::from_secs(300),
            should_abort,
        );
    }
    let request = api_request(settings, messages, purpose, provider)?;
    let timeout = if is_reasoning_model(settings, purpose) {
        Duration::from_secs(300)
    } else {
        purpose.timeout()
    };
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not initialize the personal AI connection.".to_string())?;
    let mut response = client
        .post(request.url)
        .headers(request.headers)
        .json(&request.body)
        .send()
        .map_err(|_| {
            format!(
                "{} could not be reached. Check your connection and try again.",
                provider.name()
            )
        })?;
    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }
    if !response.status().is_success() {
        // Error bodies may echo prompts, keys, or account details. Never surface them.
        return Err(http_error(provider, response.status().as_u16()));
    }
    let bytes = read_bounded(&mut response, MAX_RESPONSE_BYTES, should_abort)?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| format!("{} returned an unreadable response.", provider.name()))?;
    parse_completion(provider, &value)
}

struct ApiRequest {
    url: &'static str,
    headers: HeaderMap,
    body: Value,
}

fn api_request(
    settings: &Settings,
    messages: &[(&str, &str)],
    purpose: Purpose,
    provider: Provider,
) -> Result<ApiRequest, String> {
    let key = key(settings, provider)?;
    let mut headers = HeaderMap::new();
    let auth = if provider == Provider::AssemblyAi {
        key.to_string()
    } else {
        format!("Bearer {key}")
    };
    let mut auth = HeaderValue::from_str(&auth).map_err(|_| {
        "The API key contains invalid characters. Re-enter it in Settings → AI & summaries."
            .to_string()
    })?;
    auth.set_sensitive(true);
    headers.insert(AUTHORIZATION, auth);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let model = model(settings, purpose);
    let (url, body) = match provider {
        Provider::AssemblyAi => {
            let url = if settings
                .assembly_ai_llm_gateway_region
                .trim()
                .eq_ignore_ascii_case("eu")
            {
                "https://llm-gateway.eu.assemblyai.com/v1/chat/completions"
            } else {
                "https://llm-gateway.assemblyai.com/v1/chat/completions"
            };
            (url, gateway_request(model, messages, purpose))
        }
        Provider::OpenAi => {
            let mut body = json!({
                "model": model,
                "messages": messages.iter().map(|(role, content)| json!({"role": role, "content": content})).collect::<Vec<_>>(),
                "max_completion_tokens": reasoning_output_limit(settings, purpose),
                "store": false,
            });
            if purpose == Purpose::Summary {
                body["response_format"] = json!({"type": "json_object"});
            }
            if !matches!(effort(settings), "" | "default") {
                body["reasoning_effort"] = json!(effort(settings));
            }
            ("https://api.openai.com/v1/chat/completions", body)
        }
        Provider::Anthropic => {
            // The established version preserves the text-only Messages contract.
            headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
            if !settings.anthropic_workspace_id.trim().is_empty() {
                headers.insert(
                    "anthropic-workspace-id",
                    HeaderValue::from_str(settings.anthropic_workspace_id.trim())
                        .map_err(|_| "The Anthropic workspace ID is invalid.".to_string())?,
                );
            }
            let system = messages
                .iter()
                .filter(|(role, _)| *role == "system")
                .map(|(_, content)| *content)
                .collect::<Vec<_>>()
                .join("\n\n");
            (
                "https://api.anthropic.com/v1/messages",
                json!({
                    "model": model,
                    "system": system,
                    "messages": messages.iter().filter(|(role, _)| *role != "system")
                        .map(|(role, content)| json!({"role": role, "content": content})).collect::<Vec<_>>(),
                    "max_tokens": reasoning_output_limit(settings, purpose),
                }),
            )
        }
        Provider::ClaudeCode | Provider::ChatgptPlan => {
            return Err("This connection uses its own authentication transport.".into())
        }
    };
    let mut body = body;
    if provider == Provider::Anthropic && !matches!(effort(settings), "" | "default") {
        body["output_config"] = json!({"effort": effort(settings)});
    }
    Ok(ApiRequest { url, headers, body })
}

pub(crate) fn gateway_request(model: &str, messages: &[(&str, &str)], purpose: Purpose) -> Value {
    let mut body = json!({
        "model": model,
        "messages": messages.iter().map(|(role, content)| json!({"role": role, "content": content})).collect::<Vec<_>>(),
        "temperature": if purpose == Purpose::Summary { 0.25 } else { 0.3 },
        "max_tokens": purpose.max_tokens(),
    });
    if purpose == Purpose::Summary {
        body["response_format"] = json!({"type": "json_object"});
    }
    if let Some(effort) = crate::assemblyai_gateway_recap::default_reasoning_effort(model) {
        body["reasoning_effort"] = json!(effort);
    }
    body
}

fn http_error(provider: Provider, status: u16) -> String {
    let action = match status {
        401 | 403 => {
            "Check the API key, workspace and model access in Settings → AI & summaries → Personal AI."
        }
        429 => "Your provider's usage limit was reached. Check its billing or try again later.",
        400 | 404 => "Check the selected model ID and your provider's supported capabilities.",
        _ => "Try again later or select another provider explicitly in Settings → AI & summaries.",
    };
    format!(
        "{} request failed (HTTP {status}). {action}",
        provider.name()
    )
}

fn read_bounded(
    reader: &mut impl Read,
    limit: usize,
    should_abort: &mut impl FnMut() -> bool,
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        if should_abort() {
            return Err(POST_PROCESSING_ABORTED_MSG.into());
        }
        let count = reader
            .read(&mut chunk)
            .map_err(|_| "The AI response could not be read.".to_string())?;
        if count == 0 {
            break;
        }
        if bytes.len().saturating_add(count) > limit {
            return Err("The AI response exceeded the size limit.".into());
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    Ok(bytes)
}

fn parse_completion(provider: Provider, value: &Value) -> Result<Completion, String> {
    let invalid = || {
        format!(
            "{} returned an unsupported or empty text response.",
            provider.name()
        )
    };
    if value.get("error").is_some_and(|v| !v.is_null()) {
        return Err(invalid());
    }
    let (content, reason) = if provider == Provider::Anthropic {
        let blocks = value["content"].as_array().ok_or_else(invalid)?;
        if blocks.iter().any(|block| {
            !matches!(
                block["type"].as_str(),
                Some("text" | "thinking" | "redacted_thinking")
            )
        }) {
            return Err(invalid());
        }
        let content = blocks
            .iter()
            .filter(|block| block["type"] == "text")
            .map(|block| block["text"].as_str().ok_or_else(invalid))
            .collect::<Result<Vec<_>, _>>()?
            .join("\n");
        let reason = match value["stop_reason"].as_str() {
            Some("end_turn" | "stop_sequence") => Some("stop".into()),
            Some("max_tokens") => Some("length".into()),
            _ => return Err(invalid()),
        };
        (content, reason)
    } else {
        let choice = value["choices"]
            .as_array()
            .and_then(|v| v.first())
            .ok_or_else(invalid)?;
        let message = &choice["message"];
        if ["tool_calls", "function_call", "refusal"]
            .iter()
            .any(|field| {
                message
                    .get(*field)
                    .is_some_and(|v| !v.is_null() && v.as_array().is_none_or(|v| !v.is_empty()))
            })
        {
            return Err(invalid());
        }
        let reason = match choice["finish_reason"].as_str() {
            Some("stop") => Some("stop".into()),
            Some("length") => Some("length".into()),
            None => None,
            _ => return Err(invalid()),
        };
        (
            message["content"].as_str().ok_or_else(invalid)?.to_string(),
            reason,
        )
    };
    if content.trim().is_empty() {
        return Err(invalid());
    }
    Ok(Completion {
        content: content.trim().to_string(),
        finish_reason: reason,
    })
}

/// User-initiated catalog lookup only. Never performs inference or returns credentials.
pub(crate) fn list_models(
    settings: &Settings,
    selected_provider: &str,
) -> Result<Vec<crate::ai_models::ModelChoice>, String> {
    let provider = Provider::parse(selected_provider)?;
    let endpoint = match provider {
        Provider::OpenAi => "https://api.openai.com/v1/models",
        Provider::Anthropic => "https://api.anthropic.com/v1/models",
        _ => return Err("This connection has no supported live model listing. Use suggested models or enter a model ID.".into()),
    };
    let mut selected = settings.clone();
    selected.personal_ai_provider = selected_provider.into();
    let mut headers = api_request(&selected, &[], Purpose::Chat, provider)?.headers;
    if provider == Provider::Anthropic {
        headers.insert("anthropic-version", HeaderValue::from_static("2026-10-21"));
    }
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not initialize model discovery.".to_string())?;
    let mut models = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..10 {
        let mut request = client.get(endpoint).headers(headers.clone());
        if provider == Provider::Anthropic {
            request = request.query(&[("limit", "100")]);
            if let Some(ref cursor) = cursor {
                request = request.query(&[("after_id", cursor)]);
            }
        }
        let mut response = request
            .send()
            .map_err(|_| "Could not reach the model catalog. Check your connection.".to_string())?;
        if !response.status().is_success() {
            return Err(http_error(provider, response.status().as_u16()));
        }
        let bytes = read_bounded(&mut response, 512 * 1024, &mut || false)?;
        let page: Value = serde_json::from_slice(&bytes)
            .map_err(|_| "The provider returned an unreadable model catalog.".to_string())?;
        models.extend(parse_model_page(&page, selected_provider)?);
        if models.len() > 2000 {
            return Err("The provider model catalog exceeded the limit.".into());
        }
        if provider != Provider::Anthropic || page["has_more"] == false {
            models.sort_by(|a, b| a.id.cmp(&b.id));
            models.dedup_by(|a, b| a.id == b.id);
            return Ok(models);
        }
        let next = page["last_id"]
            .as_str()
            .filter(|id| crate::ai_models::valid_model_id(id))
            .ok_or_else(|| "The provider returned an invalid model catalog cursor.".to_string())?;
        if cursor.as_deref() == Some(next) {
            return Err("Model catalog pagination did not advance.".into());
        }
        cursor = Some(next.into());
    }
    Err("The model catalog has too many pages. Use a model ID instead.".into())
}

fn parse_model_page(
    page: &Value,
    provider: &str,
) -> Result<Vec<crate::ai_models::ModelChoice>, String> {
    let entries = page["data"]
        .as_array()
        .ok_or_else(|| "The provider returned an unsupported model catalog.".to_string())?;
    let suggestions = crate::ai_models::suggestions();
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let id = entry["id"]
                .as_str()
                .filter(|id| crate::ai_models::valid_model_id(id))?;
            let label = entry["display_name"]
                .as_str()
                .filter(|s| s.len() <= 200 && !s.chars().any(char::is_control))
                .unwrap_or(id);
            let efforts = suggestions
                .iter()
                .find(|choice| choice.provider == provider && choice.id == id)
                .map(|choice| choice.efforts.clone())
                .unwrap_or_default();
            Some(crate::ai_models::ModelChoice {
                provider: provider.into(),
                id: id.into(),
                label: label.into(),
                efforts,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatgpt_plan_configuration_is_separate_from_api_keys() {
        let mut settings = Settings {
            personal_ai_provider: "chatgpt-plan".into(),
            chatgpt_plan_model: "gpt-6-astra".into(),
            chatgpt_plan_effort: "max".into(),
            ..Settings::default()
        };
        assert!(validate_configuration(&settings, Purpose::Chat).is_ok());
        assert_eq!(
            summary_identity(&settings),
            ("chatgpt_plan".into(), Some("gpt-6-astra".into()))
        );
        assert!(api_request(&settings, &[], Purpose::Chat, Provider::ChatgptPlan).is_err());
        settings.chatgpt_plan_effort = "ultra".into();
        assert!(validate_configuration(&settings, Purpose::Chat).is_err());
        settings.chatgpt_plan_effort = "default".into();
        settings.chatgpt_plan_model.clear();
        assert!(validate_configuration(&settings, Purpose::Summary).is_err());
    }

    #[test]
    fn old_serialized_openai_settings_preserve_low_but_explicit_default_omits_it() {
        for model in ["gpt-5", "gpt-5-mini", "gpt-5-nano", "gpt-5-mini-2025-08-07"] {
            let mut legacy = serde_json::to_value(Settings::default()).unwrap();
            legacy.as_object_mut().unwrap().remove("openaiEffort");
            legacy["personalAiProvider"] = json!("openai");
            legacy["openaiApiKey"] = json!("synthetic");
            legacy["openaiModel"] = json!(model);
            let mut settings: Settings = serde_json::from_value(legacy).unwrap();
            assert!(settings.openai_effort.is_empty());
            assert!(validate_configuration(&settings, Purpose::Chat).is_ok());
            let request = api_request(&settings, &[], Purpose::Chat, Provider::OpenAi).unwrap();
            assert_eq!(request.body["reasoning_effort"], "low");
            assert_eq!(request.body["max_completion_tokens"], 2048);
            settings.openai_effort = "low".into();
            assert!(validate_configuration(&settings, Purpose::Chat).is_ok());
            settings.openai_effort = "default".into();
            assert!(api_request(&settings, &[], Purpose::Chat, Provider::OpenAi)
                .unwrap()
                .body
                .get("reasoning_effort")
                .is_none());
        }
    }

    #[test]
    fn thinking_blocks_are_not_answers_and_tools_still_fail_closed() {
        let value = json!({"content":[{"type":"thinking","thinking":"not user output"}, {"type":"redacted_thinking","data":"private"}, {"type":"text","text":"answer"}], "stop_reason":"end_turn"});
        assert_eq!(
            parse_completion(Provider::Anthropic, &value)
                .unwrap()
                .content,
            "answer"
        );
        assert!(parse_completion(Provider::Anthropic, &json!({"content":[{"type":"thinking","thinking":"only reasoning"}],"stop_reason":"end_turn"})).is_err());
        assert!(parse_completion(
            Provider::Anthropic,
            &json!({"content":[{"type":"tool_use","name":"read"}],"stop_reason":"end_turn"})
        )
        .is_err());
    }

    #[test]
    fn explicit_effort_uses_each_providers_wire_contract() {
        let mut settings = Settings {
            personal_ai_provider: "openai".into(),
            openai_api_key: Some("synthetic".into()),
            openai_model: "gpt-6-astra".into(),
            openai_effort: "max".into(),
            anthropic_api_key: Some("synthetic".into()),
            anthropic_model: "claude-opus-5-5".into(),
            anthropic_effort: "max".into(),
            ..Default::default()
        };
        assert!(validate_configuration(&settings, Purpose::Chat).is_ok());
        let request = api_request(
            &settings,
            &[("user", "synthetic question")],
            Purpose::Chat,
            Provider::OpenAi,
        )
        .unwrap();
        assert_eq!(request.body["reasoning_effort"], "max");
        assert_eq!(request.body["store"], false);
        assert_eq!(request.body["max_completion_tokens"], 32_768);
        assert!(request.body.get("temperature").is_none());
        settings.openai_effort = "ultra".into();
        assert!(validate_configuration(&settings, Purpose::Chat).is_err());
        settings.personal_ai_provider = "anthropic".into();
        let request = api_request(
            &settings,
            &[("user", "synthetic question")],
            Purpose::Chat,
            Provider::Anthropic,
        )
        .unwrap();
        assert_eq!(request.body["output_config"]["effort"], "max");
        assert!(request.body.get("reasoning_effort").is_none());
        settings.anthropic_effort = "default".into();
        assert!(
            api_request(&settings, &[], Purpose::Chat, Provider::Anthropic)
                .unwrap()
                .body
                .get("output_config")
                .is_none()
        );
    }

    #[test]
    fn catalog_only_returns_safe_choices_and_unknown_efforts_stay_unknown() {
        let choices = parse_model_page(
            &json!({"data":[
            {"id":"gpt-6-astra", "secret":"never return"},
            {"id":"future-model", "capabilities":null},
            {"id":"invalid\nmodel"}]}),
            "openai",
        )
        .unwrap();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].efforts.last().unwrap(), "max");
        assert!(choices[1].efforts.is_empty());
        assert!(!serde_json::to_string(&choices)
            .unwrap()
            .contains("never return"));
        assert!(parse_model_page(&json!({"error":"private response"}), "openai").is_err());
        assert!(parse_model_page(&json!({"data":[]}), "anthropic")
            .unwrap()
            .is_empty());
    }

    fn settings() -> Settings {
        Settings {
            assembly_ai_api_key: Some("synthetic-assembly-key".into()),
            openai_api_key: Some("synthetic-openai-key".into()),
            openai_model: "configured-model".into(),
            anthropic_api_key: Some("synthetic-anthropic-key".into()),
            anthropic_model: "configured-model".into(),
            ..Settings::default()
        }
    }

    #[test]
    fn chat_identity_matches_selected_transport_and_leaves_cli_default_unknown() {
        let mut selected = settings();
        selected.chat_model = "gateway-model".into();
        selected.openai_model = "openai-model".into();
        selected.anthropic_model = "anthropic-model".into();
        for (provider, expected) in [
            ("assemblyai", Some("gateway-model")),
            ("openai", Some("openai-model")),
            ("anthropic", Some("anthropic-model")),
            ("claude-code", None),
        ] {
            selected.personal_ai_provider = provider.into();
            assert_eq!(chat_model_identity(&selected).as_deref(), expected);
        }
    }

    #[test]
    fn providers_use_only_their_own_key_and_fixed_endpoint() {
        let settings = settings();
        for (provider, host, secret) in [
            (
                Provider::AssemblyAi,
                "https://llm-gateway.assemblyai.com/v1/chat/completions",
                "synthetic-assembly-key",
            ),
            (
                Provider::OpenAi,
                "https://api.openai.com/v1/chat/completions",
                "Bearer synthetic-openai-key",
            ),
            (
                Provider::Anthropic,
                "https://api.anthropic.com/v1/messages",
                "Bearer synthetic-anthropic-key",
            ),
        ] {
            let mut settings = settings.clone();
            settings.personal_ai_provider = match provider {
                Provider::OpenAi => "openai",
                Provider::Anthropic => "anthropic",
                _ => "assemblyai",
            }
            .into();
            let request = api_request(
                &settings,
                &[("system", "policy"), ("user", "synthetic source")],
                Purpose::Summary,
                provider,
            )
            .unwrap();
            assert_eq!(request.url, host);
            assert_eq!(request.headers[AUTHORIZATION], secret);
            assert!(request.headers[AUTHORIZATION].is_sensitive());
            assert!(request.body.get("tools").is_none());
            assert!(!request.body.to_string().contains("synthetic-openai-key"));
            if provider == Provider::Anthropic {
                assert_eq!(request.body["system"], "policy");
                assert_eq!(request.body["messages"].as_array().unwrap().len(), 1);
            }
        }
    }

    #[test]
    fn selected_provider_missing_credentials_never_falls_back() {
        let mut settings = settings();
        settings.personal_ai_provider = "openai".into();
        settings.openai_api_key = None;
        assert!(validate_configuration(&settings, Purpose::Chat)
            .unwrap_err()
            .contains("OpenAI API key"));
        settings.personal_ai_provider = "future-vendor".into();
        assert!(validate_configuration(&settings, Purpose::Chat).is_err());
        settings.personal_ai_provider = "claude-code".into();
        assert!(validate_configuration(&settings, Purpose::Chat)
            .unwrap_err()
            .contains("Enable sending"));
    }

    #[test]
    fn personal_keys_work_without_assemblyai_and_metadata_names_the_selected_vendor() {
        let mut settings = settings();
        settings.assembly_ai_api_key = None;
        for provider in ["openai", "anthropic"] {
            settings.personal_ai_provider = provider.into();
            assert!(validate_configuration(&settings, Purpose::Summary).is_ok());
            assert!(validate_configuration(&settings, Purpose::Chat).is_ok());
            assert_eq!(
                summary_identity(&settings),
                (provider.into(), Some("configured-model".into()))
            );
        }
    }

    #[test]
    fn gateway_preserves_reasoning_and_response_contracts() {
        let summary = gateway_request("gpt-5-nano", &[("user", "source")], Purpose::Summary);
        assert_eq!(summary["reasoning_effort"], "low");
        assert_eq!(summary["max_tokens"], 16_384);
        assert_eq!(summary["response_format"]["type"], "json_object");
        let chat = gateway_request("gpt-5-nano", &[], Purpose::Chat);
        assert_eq!(chat["reasoning_effort"], "low");
        assert_eq!(chat["max_tokens"], 2_048);
        assert!(chat.get("response_format").is_none());
        assert!(gateway_request("another-model", &[], Purpose::Chat)
            .get("reasoning_effort")
            .is_none());
    }

    #[test]
    fn provider_stop_reasons_remain_visible_to_grounding_guards() {
        let openai =
            json!({"choices":[{"message":{"content":"partial"},"finish_reason":"length"}]});
        assert_eq!(
            parse_completion(Provider::OpenAi, &openai)
                .unwrap()
                .finish_reason
                .as_deref(),
            Some("length")
        );
        let anthropic = json!({"content":[{"type":"text","text":"one"},{"type":"text","text":"two"}],"stop_reason":"end_turn"});
        assert_eq!(
            parse_completion(Provider::Anthropic, &anthropic)
                .unwrap()
                .content,
            "one\ntwo"
        );
        let truncated =
            json!({"content":[{"type":"text","text":"partial"}],"stop_reason":"max_tokens"});
        assert_eq!(
            parse_completion(Provider::Anthropic, &truncated)
                .unwrap()
                .finish_reason
                .as_deref(),
            Some("length")
        );
    }

    #[test]
    fn tool_calls_errors_and_empty_text_are_not_completion_results() {
        for value in [
            json!({"choices":[{"message":{"content":"text","tool_calls":[{}]},"finish_reason":"stop"}]}),
            json!({"choices":[{"message":{"content":"text"},"finish_reason":"tool_calls"}]}),
            json!({"choices":[{"message":{"content":" "},"finish_reason":"stop"}]}),
            json!({"error":{"message":"sensitive error body"}}),
        ] {
            let error = parse_completion(Provider::OpenAi, &value).err().unwrap();
            assert!(!error.contains("sensitive"));
        }
        assert!(parse_completion(
            Provider::Anthropic,
            &json!({"content":[{"type":"tool_use"}],"stop_reason":"end_turn"})
        )
        .is_err());
    }

    #[test]
    fn reads_are_bounded_and_cancellable_and_errors_are_redacted() {
        assert!(read_bounded(&mut &b"12345"[..], 4, &mut || false).is_err());
        assert_eq!(
            read_bounded(&mut &b"1234"[..], 4, &mut || false).unwrap(),
            b"1234"
        );
        assert_eq!(
            read_bounded(&mut &b"1234"[..], 4, &mut || true).unwrap_err(),
            POST_PROCESSING_ABORTED_MSG
        );
        assert!(http_error(Provider::OpenAi, 401).contains("Check the API key"));
        assert!(validate_messages(&[("tool", "result")]).is_err());
        assert!(validate_messages(&[("user", &"x".repeat(MAX_INPUT_BYTES + 1))]).is_err());
    }
}
