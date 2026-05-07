use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::Emitter;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_llm_provider")]
    pub llm_provider: String,
    pub anthropic_api_key: Option<String>,
    pub hf_token: Option<String>,
    #[serde(default = "default_ollama_model")]
    pub ollama_model: String,
    /// ISO 639-1 code (e.g. "en", "bn") or "auto" for Whisper auto-detect.
    #[serde(default = "default_transcription_language")]
    pub transcription_language: String,
    /// Short Whisper model name: "tiny" | "base" | "small" | "medium" | "large-v3".
    #[serde(default = "default_whisper_model")]
    pub whisper_model: String,
    /// False until the user has completed the setup wizard (at minimum,
    /// downloaded one Whisper model). Gates access to recording.
    #[serde(default)]
    pub first_run_complete: bool,
    /// Active transcription backend: "whisper" (default) | "voxtral".
    #[serde(default = "default_transcription_backend")]
    pub transcription_backend: String,
    /// Mistral AI API key — required when `transcription_backend` is "voxtral".
    pub mistral_api_key: Option<String>,
    /// Speechmatics API key — required when `transcription_backend` is "speechmatics".
    pub speechmatics_api_key: Option<String>,
    /// Microphone input device name. None = system default.
    pub mic_device: Option<String>,
    /// Capture system audio (meeting participants, video audio, etc.) using the
    /// platform-native loopback API. No extra software required.
    #[serde(default)]
    pub capture_system_audio: bool,
    /// UI theme. "system" (default) follows the OS preference.
    /// Valid values: "system" | "midnight" | "eclipse" | "daybreak".
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Minimum cosine similarity to auto-match a diarized speaker against a
    /// known voice profile. Lower = more aggressive matching.
    #[serde(default = "default_speaker_match_threshold")]
    pub speaker_match_threshold: f32,
}

fn default_llm_provider() -> String {
    "claude".to_string()
}
fn default_ollama_model() -> String {
    "llama3.2".to_string()
}
fn default_transcription_language() -> String {
    "auto".to_string()
}
fn default_transcription_backend() -> String {
    "whisper".to_string()
}
fn default_whisper_model() -> String {
    "small".to_string()
}
fn default_theme() -> String {
    "system".to_string()
}
fn default_speaker_match_threshold() -> f32 {
    0.82
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            llm_provider: default_llm_provider(),
            anthropic_api_key: None,
            hf_token: None,
            ollama_model: default_ollama_model(),
            transcription_language: default_transcription_language(),
            whisper_model: default_whisper_model(),
            first_run_complete: false,
            transcription_backend: default_transcription_backend(),
            mistral_api_key: None,
            speechmatics_api_key: None,
            mic_device: None,
            capture_system_audio: false,
            theme: default_theme(),
            speaker_match_threshold: default_speaker_match_threshold(),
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
pub fn save_settings(app_handle: tauri::AppHandle, settings: Settings) -> Result<(), String> {
    let path = settings_path();
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    let _ = app_handle.emit("settings-changed", settings);
    Ok(())
}
