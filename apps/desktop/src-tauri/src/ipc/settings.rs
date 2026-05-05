use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_llm_provider")]
    pub llm_provider: String,
    pub anthropic_api_key: Option<String>,
    pub hf_token: Option<String>,
    #[serde(default = "default_ollama_model")]
    pub ollama_model: String,
}

fn default_llm_provider() -> String {
    "claude".to_string()
}
fn default_ollama_model() -> String {
    "llama3.2".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            llm_provider: default_llm_provider(),
            anthropic_api_key: None,
            hf_token: None,
            ollama_model: default_ollama_model(),
        }
    }
}

fn settings_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".lumen").join("config.json")
}

#[tauri::command]
pub fn get_settings() -> Settings {
    let path = settings_path();
    if !path.exists() {
        return Settings::default();
    }
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn save_settings(settings: Settings) -> Result<(), String> {
    let path = settings_path();
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())
}
