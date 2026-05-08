use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::Emitter;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCustomTemplateSection {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCustomTemplate {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_template_icon")]
    pub icon: String,
    #[serde(default = "default_template_created_by")]
    pub created_by: String,
    #[serde(default)]
    pub session_context: String,
    #[serde(default)]
    pub sections: Vec<SummaryCustomTemplateSection>,
    #[serde(default)]
    pub instructions: String,
}

fn default_template_icon() -> String {
    "document-text".to_string()
}
fn default_template_created_by() -> String {
    "you".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Monotonic optimistic-concurrency revision for config writes.
    #[serde(default)]
    pub config_revision: i64,
    #[serde(default = "default_llm_provider")]
    pub llm_provider: String,
    pub anthropic_api_key: Option<String>,
    /// OpenAI (ChatGPT) API key — used when `llm_provider` is `openai`.
    #[serde(default)]
    pub openai_api_key: Option<String>,
    /// Google AI (Gemini) API key — used when `llm_provider` is `gemini`.
    #[serde(default)]
    pub google_api_key: Option<String>,
    /// Groq API key — used when `llm_provider` is `groq`.
    #[serde(default)]
    pub groq_api_key: Option<String>,
    /// OpenRouter API key — used when `llm_provider` is `openrouter`.
    #[serde(default)]
    pub openrouter_api_key: Option<String>,
    pub hf_token: Option<String>,
    #[serde(default = "default_ollama_model")]
    pub ollama_model: String,
    /// Ollama HTTP base URL (e.g. http://127.0.0.1:11434).
    #[serde(default = "default_ollama_host")]
    pub ollama_host: String,
    /// OpenRouter model/router id (e.g. `openrouter/free`, `openrouter/auto`).
    #[serde(default = "default_openrouter_model")]
    pub openrouter_model: String,
    /// Built-in template id for auto summary after a meeting (see sidecar VALID_TEMPLATES).
    #[serde(default = "default_summary_template")]
    pub summary_template: String,
    /// User-defined recap templates (`custom:<id>` selections store `id` here).
    #[serde(default)]
    pub summary_custom_templates: Vec<SummaryCustomTemplate>,
    /// Target language for summary prose (ISO 639-1, e.g. en, es).
    #[serde(default = "default_summary_output_language")]
    pub summary_output_language: String,
    /// concise | standard | detailed
    #[serde(default = "default_summary_detail_level")]
    pub summary_detail_level: String,
    /// Appended to the LLM prompt for all summaries.
    #[serde(default)]
    pub summary_extra_instructions: String,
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
    /// Mistral AI API key — transcription when backend is `"voxtral"`, summaries when `llm_provider` is `"mistral"`.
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
fn default_ollama_host() -> String {
    "http://127.0.0.1:11434".to_string()
}
fn default_openrouter_model() -> String {
    "openrouter/free".to_string()
}
fn default_summary_template() -> String {
    "meeting".to_string()
}
fn default_summary_output_language() -> String {
    "en".to_string()
}
fn default_summary_detail_level() -> String {
    "standard".to_string()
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
            config_revision: 0,
            llm_provider: default_llm_provider(),
            anthropic_api_key: None,
            openai_api_key: None,
            google_api_key: None,
            groq_api_key: None,
            openrouter_api_key: None,
            hf_token: None,
            ollama_model: default_ollama_model(),
            ollama_host: default_ollama_host(),
            openrouter_model: default_openrouter_model(),
            summary_template: default_summary_template(),
            summary_custom_templates: Vec::new(),
            summary_output_language: default_summary_output_language(),
            summary_detail_level: default_summary_detail_level(),
            summary_extra_instructions: String::new(),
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
pub fn save_settings(app_handle: tauri::AppHandle, mut settings: Settings) -> Result<Settings, String> {
    let path = settings_path();
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let current = if path.exists() {
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .unwrap_or_default()
    } else {
        Settings::default()
    };
    if settings.config_revision < current.config_revision {
        return Err(
            "stale settings revision: reload settings before saving and retry".to_string(),
        );
    }
    settings.config_revision = current.config_revision + 1;
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    let _ = app_handle.emit("settings-changed", settings.clone());
    Ok(settings)
}
