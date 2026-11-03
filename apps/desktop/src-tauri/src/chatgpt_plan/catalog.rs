//! Account model choices, distinct from the API-key and Codex bundled catalogs.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::Value;

use crate::ai_models::ModelChoice;

use super::responses::{bounded_body, client, require_success, run_cancellable, transport_error};

const MODELS_URL: &str = "https://api.openai.com/v1/models";
const MAX_CATALOG_BYTES: usize = 512 * 1024;
const MAX_MODELS: usize = 1000;
const CATALOG_ERROR: &str = "CHATGPT_PLAN_CATALOG: ChatGPT returned an invalid model list. Refresh the connection's models before sending a request.";

/// Exact documented Responses capabilities only. An unknown account model is
/// usable with provider defaults; a Codex effort is never inferred here.
pub(super) fn documented_efforts(model: &str) -> Vec<String> {
    crate::ai_models::suggestions()
        .into_iter()
        .find(|choice| choice.provider == "openai" && choice.id == model)
        .map(|choice| choice.efforts)
        .unwrap_or_default()
}

pub(crate) fn list_models(
    access_token: &str,
    should_abort: &mut impl FnMut() -> bool,
) -> Result<Vec<ModelChoice>, String> {
    let timeout = Duration::from_secs(30);
    run_cancellable(timeout, should_abort, async {
        let mut response = client(timeout)?
            .get(MODELS_URL)
            .bearer_auth(access_token)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(transport_error)?;
        require_success(&mut response).await?;
        let body = bounded_body(&mut response, MAX_CATALOG_BYTES).await?;
        parse_catalog(&body)
    })
}

fn parse_catalog(bytes: &[u8]) -> Result<Vec<ModelChoice>, String> {
    if bytes.len() > MAX_CATALOG_BYTES {
        return Err(CATALOG_ERROR.into());
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|_| CATALOG_ERROR)?;
    let models = value
        .get("models")
        .and_then(Value::as_array)
        .ok_or(CATALOG_ERROR)?;
    if models.len() > MAX_MODELS {
        return Err(CATALOG_ERROR.into());
    }
    let mut seen = HashSet::new();
    let mut choices = Vec::new();
    for model in models {
        let visibility = model
            .get("visibility")
            .and_then(Value::as_str)
            .ok_or(CATALOG_ERROR)?;
        if visibility != "list" {
            continue;
        }
        let id = model
            .get("slug")
            .and_then(Value::as_str)
            .ok_or(CATALOG_ERROR)?;
        let label = model
            .get("display_name")
            .and_then(Value::as_str)
            .ok_or(CATALOG_ERROR)?;
        if !crate::ai_models::valid_model_id(id) || !seen.insert(id) || !valid_label(label) {
            return Err(CATALOG_ERROR.into());
        }
        choices.push(ModelChoice {
            provider: "chatgpt-plan".into(),
            id: id.into(),
            label: label.into(),
            efforts: documented_efforts(id),
        });
    }
    Ok(choices)
}

fn valid_label(label: &str) -> bool {
    !label.is_empty() && label.len() <= 256 && label.trim() == label
        && !label.chars().any(|c| c.is_control() || matches!(c,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn listed(id: &str, label: &str) -> Value {
        json!({"visibility":"list","slug":id,"display_name":label})
    }
    fn parse(models: Value) -> Result<Vec<ModelChoice>, String> {
        parse_catalog(&serde_json::to_vec(&json!({"models":models})).unwrap())
    }

    #[test]
    fn preserves_account_order_and_omits_hidden_and_unrecognized_fields() {
        let result = parse(json!([
            listed("future-model", "Future model"),
            {"visibility":"hidden","slug":"hidden"},
            listed("gpt-6-astra", "GPT-6 Astra"),
        ]))
        .unwrap();
        assert_eq!(
            result.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["future-model", "gpt-6-astra"]
        );
        assert!(result[0].efforts.is_empty());
        assert!(result[1].efforts.iter().any(|e| e == "max"));
        assert!(!result[1].efforts.iter().any(|e| e == "ultra"));
        assert_eq!(result[0].provider, "chatgpt-plan");
        assert_eq!(
            serde_json::to_value(&result[0])
                .unwrap()
                .as_object()
                .unwrap()
                .len(),
            4
        );
    }

    #[test]
    fn rejects_wrong_shape_duplicates_and_unsafe_labels_or_ids() {
        assert!(parse_catalog(br#"{"data":[{"id":"model"}]}"#).is_err());
        assert!(parse(json!([listed("same", "One"), listed("same", "Two")])).is_err());
        for label in ["", " leading", "trailing ", "one\ntwo", "fake\u{202e}label"] {
            assert!(parse(json!([listed("model", label)])).is_err());
        }
        assert!(parse(json!([listed("bad/id\nsecret", "Model")])).is_err());
        assert!(parse(json!([{"slug":"model","display_name":"Model"}])).is_err());
        assert!(parse(json!([listed("model", &"x".repeat(257))])).is_err());
        assert!(parse(json!([listed(&"x".repeat(201), "Model")])).is_err());
        assert!(parse_catalog(&vec![b' '; MAX_CATALOG_BYTES + 1]).is_err());
        assert!(parse(Value::Array(vec![
            json!({"visibility":"hidden"});
            MAX_MODELS + 1
        ]))
        .is_err());
    }

    #[test]
    fn empty_account_catalog_is_not_replaced_with_suggestions() {
        assert!(parse(json!([])).unwrap().is_empty());
        assert!(parse(json!([{"visibility":"hidden"}])).unwrap().is_empty());
        assert!(documented_efforts("claude-opus-5-5").is_empty());
    }
}
