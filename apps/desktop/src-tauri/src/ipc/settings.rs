use std::{
    collections::HashMap,
    path::PathBuf,
};

use serde::{Deserialize, Serialize};
use tauri::Emitter;
use uuid::Uuid;

/// Ephemeral / legacy template ids that should never be listed as user templates (`sys-*` in TS).
const SUMMARY_TEMPLATE_SYS_PREFIX: &str = "sys-";
/// Stored tweaks to built-in recap templates (`default-edit:<id>` in TS). Empty shells confuse the UI.
const DEFAULT_EDIT_TEMPLATE_PREFIX: &str = "default-edit:";
/// One-time recap template storage migrations: bump when reshaping persisted `summaryCustomTemplates`.
const SUMMARY_TEMPLATE_STORE_VERSION: i64 = 2;

fn is_hollow_default_edit_shell(id: &str, t: &SummaryCustomTemplate) -> bool {
    if !id.starts_with(DEFAULT_EDIT_TEMPLATE_PREFIX) {
        return false;
    }
    if !t.name.trim().is_empty() {
        return false;
    }
    if t.sections.iter().any(|s| !s.title.trim().is_empty()) {
        return false;
    }
    if !t.session_context.trim().is_empty() || !t.instructions.trim().is_empty() {
        return false;
    }
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCustomTemplateSection {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub details: String,
    /// Optional bucket shown in template UI and echoed into LLM instructions (e.g. "Overview").
    #[serde(default)]
    pub group: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

fn template_completeness_score(t: &SummaryCustomTemplate) -> u32 {
    let mut score: u32 = 0;
    score = score.saturating_add((t.name.trim().len() as u32).saturating_mul(8));
    score = score.saturating_add((t.session_context.trim().len() as u32).saturating_mul(2));
    score = score.saturating_add((t.instructions.trim().len() as u32).saturating_mul(2));
    for sec in &t.sections {
        score = score.saturating_add((sec.title.trim().len() as u32).saturating_mul(10));
        score = score.saturating_add(sec.details.trim().len() as u32);
    }
    if !t.icon.trim().is_empty() {
        score = score.saturating_add(4);
    }
    score
}

/// Drop ephemeral `sys-*` rows, fix blank ids, collapse duplicate ids (keep richest copy).
pub fn sanitize_summary_custom_templates(templates: Vec<SummaryCustomTemplate>) -> Vec<SummaryCustomTemplate> {
    let mut by_id: HashMap<String, SummaryCustomTemplate> = HashMap::new();
    for mut t in templates {
        let trimmed = t.id.trim().to_string();
        let id = if trimmed.is_empty() {
            Uuid::new_v4().to_string()
        } else {
            trimmed
        };
        if id.starts_with(SUMMARY_TEMPLATE_SYS_PREFIX) {
            continue;
        }
        t.id.clone_from(&id);

        if is_hollow_default_edit_shell(&id, &t) {
            continue;
        }

        let name_trim = t.name.trim().to_string();
        if name_trim.is_empty() {
            let short: String = id.chars().take(8).collect();
            t.name = format!("Untitled ({short})");
        } else {
            t.name = name_trim;
        }

        let mut normalized_sections = Vec::with_capacity(t.sections.len());
        for (i, mut sec) in t.sections.into_iter().enumerate() {
            sec.title = sec.title.trim().to_string();
            sec.details = sec.details.trim().to_string();
            sec.group = sec.group.trim().to_string();
            let sid = sec.id.trim().to_string();
            sec.id = if sid.is_empty() {
                format!("{}-s{}", id, i + 1)
            } else {
                sid
            };
            normalized_sections.push(sec);
        }
        t.sections = normalized_sections;

        match by_id.remove(&t.id) {
            None => {
                by_id.insert(t.id.clone(), t);
            }
            Some(existing) => {
                let keep = if template_completeness_score(&t) > template_completeness_score(&existing) {
                    t
                } else {
                    existing
                };
                by_id.insert(keep.id.clone(), keep);
            }
        }
    }

    let mut out: Vec<SummaryCustomTemplate> = by_id.into_values().collect();
    out.sort_by(|a, b| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()));
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Monotonic optimistic-concurrency revision for config writes.
    #[serde(default)]
    pub config_revision: i64,
    /// `claude` | `openai` | `groq` | `openrouter` | `gemini` | `mistral` | `ollama` | `deepgram` (audio summarization).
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
    /// Schema / migration generation for recap template persistence (`None` = legacy, migrate on read).
    #[serde(default)]
    pub summary_template_store_version: Option<i64>,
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
    /// Active transcription backend: "whisper" (default) | "voxtral" | "speechmatics" | "deepgram".
    /// `speechmatics` | `assemblyai` — live captions require Speechmatics; AssemblyAI applies to post-session batch transcription.
    #[serde(default = "default_transcription_backend")]
    pub transcription_backend: String,
    /// AssemblyAI API key — batch transcription when `transcription_backend` is `assemblyai`, and recap when using LLM Gateway.
    #[serde(default)]
    pub assembly_ai_api_key: Option<String>,
    /// Pre-recorded transcript routing: model ids in priority order (AssemblyAI `speech_models`). See docs for current slugs.
    #[serde(default = "default_assembly_ai_speech_models")]
    pub assembly_ai_speech_models: Vec<String>,
    /// Recap backend: `sidecar_llm` (desktop sidecar `/summarize`) | `assemblyai_llm_gateway` (AssemblyAI unified LLM API).
    #[serde(default = "default_recap_summarizer")]
    pub recap_summarizer: String,
    /// Fast model preset for recap via AssemblyAI LLM Gateway (see AssemblyAI docs for model slug).
    #[serde(default = "default_assembly_ai_llm_gateway_model")]
    pub assembly_ai_llm_gateway_model: String,
    /// `us` or `eu` — LLM Gateway host region per AssemblyAI docs.
    #[serde(default = "default_assembly_ai_llm_gateway_region")]
    pub assembly_ai_llm_gateway_region: String,
    /// Mistral AI API key — transcription when backend is `"voxtral"`, summaries when `llm_provider` is `"mistral"`.
    pub mistral_api_key: Option<String>,
    /// Speechmatics API key — required when `transcription_backend` is "speechmatics".
    pub speechmatics_api_key: Option<String>,
    /// Regional Speechmatics hostname slug (e.g. `eu2`, `eu1`, `us1`). Batch (`*.asr.*`) and realtime
    /// (`*.rt.*`) services must match the region where the API key was issued — otherwise HTTP 401.
    #[serde(default = "default_speechmatics_region")]
    pub speechmatics_region: String,
    /// Deepgram API key — required when `transcription_backend` is `"deepgram"` or `llm_provider` is `"deepgram"`.
    #[serde(default)]
    pub deepgram_api_key: Option<String>,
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
    /// Absolute path for encrypted recordings (`<dir>/<meeting_id>/…wav.enc`). Empty uses `~/.lumen/recordings`.
    #[serde(default)]
    pub recordings_directory: String,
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
    "speechmatics".to_string()
}

fn default_recap_summarizer() -> String {
    "assemblyai_llm_gateway".to_string()
}

fn default_assembly_ai_speech_models() -> Vec<String> {
    vec!["universal-2".to_string()]
}

fn sanitize_assembly_ai_speech_models(v: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = v
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    out.truncate(12);
    if out.is_empty() {
        default_assembly_ai_speech_models()
    } else {
        out
    }
}

fn default_assembly_ai_llm_gateway_model() -> String {
    "gemini-2.5-flash-lite".to_string()
}

fn default_assembly_ai_llm_gateway_region() -> String {
    "us".to_string()
}
fn default_speechmatics_region() -> String {
    "eu2".to_string()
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
            summary_template_store_version: Some(SUMMARY_TEMPLATE_STORE_VERSION),
            summary_output_language: default_summary_output_language(),
            summary_detail_level: default_summary_detail_level(),
            summary_extra_instructions: String::new(),
            transcription_language: default_transcription_language(),
            whisper_model: default_whisper_model(),
            first_run_complete: false,
            transcription_backend: default_transcription_backend(),
            assembly_ai_api_key: None,
            assembly_ai_speech_models: default_assembly_ai_speech_models(),
            recap_summarizer: default_recap_summarizer(),
            assembly_ai_llm_gateway_model: default_assembly_ai_llm_gateway_model(),
            assembly_ai_llm_gateway_region: default_assembly_ai_llm_gateway_region(),
            mistral_api_key: None,
            speechmatics_api_key: None,
            speechmatics_region: default_speechmatics_region(),
            deepgram_api_key: None,
            mic_device: None,
            capture_system_audio: false,
            theme: default_theme(),
            speaker_match_threshold: default_speaker_match_threshold(),
            recordings_directory: String::new(),
        }
    }
}

/// Default base directory when [`Settings::recordings_directory`] is empty (`~/.lumen/recordings`).
pub fn default_recordings_directory_base() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".lumen")
        .join("recordings")
}

/// Expands `~/…` and resolves empty string to [`default_recordings_directory_base`].
pub fn expand_recordings_dir(raw: &str) -> PathBuf {
    let t = raw.trim();
    if t.is_empty() {
        return default_recordings_directory_base();
    }
    if let Some(rest) = t.strip_prefix("~/") {
        return dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(rest);
    }
    if t == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    }
    PathBuf::from(t)
}

/// Active recordings root from saved Settings (persists across restarts).
pub fn resolved_recordings_directory() -> PathBuf {
    expand_recordings_dir(&get_settings().recordings_directory)
}

fn settings_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".lumen").join("config.json")
}

/// `SPEECHMATICS_BATCH_BASE_URL` wins when set. Otherwise
/// `https://{region}.asr.api.speechmatics.com/v2` from saved Settings.
/// Speechmatics API keys are region-scoped; wrong host → HTTP 401 from nginx.
pub fn speechmatics_batch_rest_base_url() -> String {
    if let Ok(env) = std::env::var("SPEECHMATICS_BATCH_BASE_URL") {
        let t = env.trim().trim_end_matches('/');
        if !t.is_empty() {
            return t.to_string();
        }
    }
    let s = get_settings();
    let r = s.speechmatics_region.trim().to_ascii_lowercase();
    let r = if r.is_empty() {
        default_speechmatics_region()
    } else {
        r
    };
    format!("https://{}.asr.api.speechmatics.com/v2", r)
}

#[tauri::command]
pub fn get_settings() -> Settings {
    let path = settings_path();
    if !path.exists() {
        return Settings::default();
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Settings::default();
    };
    let Ok(mut s): Result<Settings, _> = serde_json::from_str(&raw) else {
        return Settings::default();
    };

    let mut migrated = false;
    let tb = s.transcription_backend.trim();
    let tb_lower = tb.to_ascii_lowercase();
    if matches!(
        tb_lower.as_str(),
        "revai" | "whisper" | "voxtral" | "deepgram"
    ) {
        s.transcription_backend = default_transcription_backend();
        migrated = true;
    } else if !tb_lower.is_empty() && tb_lower != "speechmatics" && tb_lower != "assemblyai" {
        s.transcription_backend = default_transcription_backend();
        migrated = true;
    }
    let rs = s.recap_summarizer.trim().to_ascii_lowercase();
    if rs.is_empty()
        || (rs != "sidecar_llm" && rs != "assemblyai_llm_gateway")
    {
        s.recap_summarizer = default_recap_summarizer();
        migrated = true;
    }
    let store_ver = s.summary_template_store_version.unwrap_or(0);
    if store_ver < SUMMARY_TEMPLATE_STORE_VERSION {
        s.summary_custom_templates
            .retain(|t| t.id.trim().starts_with(DEFAULT_EDIT_TEMPLATE_PREFIX));
        s.summary_template_store_version = Some(SUMMARY_TEMPLATE_STORE_VERSION);
        migrated = true;
        let st = s.summary_template.trim();
        if st.starts_with("custom:") {
            s.summary_template = default_summary_template();
        }
    }

    let orig = s.summary_custom_templates.clone();
    let sanitized = sanitize_summary_custom_templates(std::mem::take(&mut s.summary_custom_templates));
    let templates_changed = sanitized != orig;
    s.summary_custom_templates = sanitized;
    let asm_before = s.assembly_ai_speech_models.clone();
    s.assembly_ai_speech_models =
        sanitize_assembly_ai_speech_models(std::mem::take(&mut s.assembly_ai_speech_models));
    let asm_changed = asm_before != s.assembly_ai_speech_models;
    let template_before = s.summary_template.clone();
    s.summary_template = crate::db::sanitize_recap_template_id(&s.summary_template);
    let healed = migrated || templates_changed || s.summary_template != template_before || asm_changed;
    if healed {
        s.config_revision = s.config_revision.saturating_add(1);
        if let Ok(json) = serde_json::to_string_pretty(&s) {
            let _ = std::fs::write(&path, json);
        }
    }
    s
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
    if settings.summary_template_store_version.is_none() {
        settings.summary_template_store_version = current
            .summary_template_store_version
            .or(Some(SUMMARY_TEMPLATE_STORE_VERSION));
    }
    settings.summary_custom_templates =
        sanitize_summary_custom_templates(settings.summary_custom_templates);
    settings.summary_template = crate::db::sanitize_recap_template_id(&settings.summary_template);
    let tb = settings.transcription_backend.trim().to_ascii_lowercase();
    if tb.is_empty() || (tb != "speechmatics" && tb != "assemblyai") {
        settings.transcription_backend = default_transcription_backend();
    } else {
        settings.transcription_backend = tb;
    }
    let rs = settings.recap_summarizer.trim().to_ascii_lowercase();
    if rs.is_empty() || (rs != "sidecar_llm" && rs != "assemblyai_llm_gateway") {
        settings.recap_summarizer = default_recap_summarizer();
    } else {
        settings.recap_summarizer = rs;
    }
    let rg = settings
        .assembly_ai_llm_gateway_region
        .trim()
        .to_ascii_lowercase();
    settings.assembly_ai_llm_gateway_region = if rg == "eu" {
        "eu".into()
    } else {
        "us".into()
    };
    if settings.assembly_ai_llm_gateway_model.trim().is_empty() {
        settings.assembly_ai_llm_gateway_model = default_assembly_ai_llm_gateway_model();
    }
    settings.assembly_ai_speech_models =
        sanitize_assembly_ai_speech_models(std::mem::take(&mut settings.assembly_ai_speech_models));
    settings.recordings_directory = settings.recordings_directory.trim().to_string();
    settings.config_revision = current.config_revision + 1;
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    let _ = app_handle.emit("settings-changed", settings.clone());
    Ok(settings)
}
