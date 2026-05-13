use std::{collections::HashMap, path::PathBuf};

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
pub fn sanitize_summary_custom_templates(
    templates: Vec<SummaryCustomTemplate>,
) -> Vec<SummaryCustomTemplate> {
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
                let keep =
                    if template_completeness_score(&t) > template_completeness_score(&existing) {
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
    /// Hugging Face token for pyannote models (`POST /diarize` on the bundled sidecar). Not used for recap.
    pub hf_token: Option<String>,
    /// Built-in template id for auto summary after a meeting.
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
    /// ISO 639-1 code (e.g. "en", "bn") or "auto" for language handling.
    #[serde(default = "default_transcription_language")]
    pub transcription_language: String,
    /// False until the user has completed the setup wizard. Gates access to recording.
    #[serde(default)]
    pub first_run_complete: bool,
    /// Post-session batch transcription engine. Only `speechmatics` is supported.
    #[serde(default = "default_transcription_backend")]
    pub transcription_backend: String,
    /// AssemblyAI API key — recap via AssemblyAI LLM Gateway.
    #[serde(default)]
    pub assembly_ai_api_key: Option<String>,
    /// Fast model preset for recap via AssemblyAI LLM Gateway (see AssemblyAI docs for model slug).
    #[serde(default = "default_assembly_ai_llm_gateway_model")]
    pub assembly_ai_llm_gateway_model: String,
    /// `us` or `eu` — LLM Gateway host region per AssemblyAI docs.
    #[serde(default = "default_assembly_ai_llm_gateway_region")]
    pub assembly_ai_llm_gateway_region: String,
    /// Speechmatics API key — live captions and batch transcription.
    pub speechmatics_api_key: Option<String>,
    /// Regional Speechmatics hostname slug (e.g. `eu2`, `eu1`, `us1`). Batch (`*.asr.*`) and realtime
    /// (`*.rt.*`) services must match the region where the API key was issued — otherwise HTTP 401.
    #[serde(default = "default_speechmatics_region")]
    pub speechmatics_region: String,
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
    /// Optional display profile for the signed-in cloud account (stored locally in config.json).
    #[serde(default)]
    pub cloud_account_profile: CloudAccountProfile,
}

/// Optional profile fields shown in Account; stored locally (not the Supabase Auth user table).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudAccountProfile {
    #[serde(default)]
    pub display_name: String,
    /// ISO `YYYY-MM-DD` when set.
    #[serde(default)]
    pub date_of_birth: String,
    #[serde(default)]
    pub profession: String,
    #[serde(default)]
    pub organization: String,
    #[serde(default)]
    pub job_title: String,
    /// File name under `~/.lumen` from [`crate::ipc::account_profile::import_profile_avatar`].
    #[serde(default)]
    pub avatar_file_name: Option<String>,
}

impl Default for CloudAccountProfile {
    fn default() -> Self {
        Self {
            display_name: String::new(),
            date_of_birth: String::new(),
            profession: String::new(),
            organization: String::new(),
            job_title: String::new(),
            avatar_file_name: None,
        }
    }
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

fn default_assembly_ai_llm_gateway_model() -> String {
    "gpt-5-nano".to_string()
}

fn default_assembly_ai_llm_gateway_region() -> String {
    "us".to_string()
}
fn default_speechmatics_region() -> String {
    "eu1".to_string()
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
            hf_token: None,
            summary_template: default_summary_template(),
            summary_custom_templates: Vec::new(),
            summary_template_store_version: Some(SUMMARY_TEMPLATE_STORE_VERSION),
            summary_output_language: default_summary_output_language(),
            summary_detail_level: default_summary_detail_level(),
            summary_extra_instructions: String::new(),
            transcription_language: default_transcription_language(),
            first_run_complete: false,
            transcription_backend: default_transcription_backend(),
            assembly_ai_api_key: None,
            assembly_ai_llm_gateway_model: default_assembly_ai_llm_gateway_model(),
            assembly_ai_llm_gateway_region: default_assembly_ai_llm_gateway_region(),
            speechmatics_api_key: None,
            speechmatics_region: default_speechmatics_region(),
            mic_device: None,
            capture_system_audio: false,
            theme: default_theme(),
            speaker_match_threshold: default_speaker_match_threshold(),
            recordings_directory: String::new(),
            cloud_account_profile: CloudAccountProfile::default(),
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
    let tb_lower = s.transcription_backend.trim().to_ascii_lowercase();
    if tb_lower != "speechmatics" {
        s.transcription_backend = default_transcription_backend();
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
    let sanitized =
        sanitize_summary_custom_templates(std::mem::take(&mut s.summary_custom_templates));
    let templates_changed = sanitized != orig;
    s.summary_custom_templates = sanitized;
    let template_before = s.summary_template.clone();
    s.summary_template = crate::db::sanitize_recap_template_id(&s.summary_template);
    let healed = migrated || templates_changed || s.summary_template != template_before;
    if healed {
        s.config_revision = s.config_revision.saturating_add(1);
        if let Ok(json) = serde_json::to_string_pretty(&s) {
            let _ = std::fs::write(&path, json);
        }
    }
    s
}

#[tauri::command]
pub fn save_settings(
    app_handle: tauri::AppHandle,
    mut settings: Settings,
) -> Result<Settings, String> {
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
        return Err("stale settings revision: reload settings before saving and retry".to_string());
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
    settings.transcription_backend = if tb == "speechmatics" {
        "speechmatics".into()
    } else {
        default_transcription_backend()
    };
    let rg = settings
        .assembly_ai_llm_gateway_region
        .trim()
        .to_ascii_lowercase();
    settings.assembly_ai_llm_gateway_region = if rg == "eu" { "eu".into() } else { "us".into() };
    if settings.assembly_ai_llm_gateway_model.trim().is_empty() {
        settings.assembly_ai_llm_gateway_model = default_assembly_ai_llm_gateway_model();
    }
    settings.recordings_directory = settings.recordings_directory.trim().to_string();
    settings.config_revision = current.config_revision + 1;
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    let _ = app_handle.emit("settings-changed", settings.clone());
    Ok(settings)
}

#[cfg(test)]
mod sanitize_summary_templates_tests {
    use super::*;

    fn section(title: &str) -> SummaryCustomTemplateSection {
        SummaryCustomTemplateSection {
            id: "sec".into(),
            title: title.into(),
            details: "".into(),
            group: "".into(),
        }
    }

    fn template(
        id: &str,
        name: &str,
        sections: Vec<SummaryCustomTemplateSection>,
    ) -> SummaryCustomTemplate {
        SummaryCustomTemplate {
            id: id.into(),
            name: name.into(),
            icon: "document-text".into(),
            created_by: "you".into(),
            session_context: "ctx".into(),
            sections,
            instructions: "do".into(),
        }
    }

    #[test]
    fn drops_sys_prefixed_templates() {
        let out = sanitize_summary_custom_templates(vec![template(
            "sys-hidden",
            "x",
            vec![section("T")],
        )]);
        assert!(out.is_empty());
    }

    #[test]
    fn assigns_generated_id_when_blank() {
        let out = sanitize_summary_custom_templates(vec![SummaryCustomTemplate {
            id: "   ".into(),
            name: "Named".into(),
            icon: "document-text".into(),
            created_by: "you".into(),
            session_context: "c".into(),
            sections: vec![section("T")],
            instructions: "i".into(),
        }]);
        assert_eq!(out.len(), 1);
        assert!(!out[0].id.trim().is_empty());
    }

    #[test]
    fn keeps_richer_duplicate_by_score() {
        let sparse = template("same-id", "Name", vec![]);
        let rich = template(
            "same-id",
            "Name",
            vec![SummaryCustomTemplateSection {
                id: "s1".into(),
                title: "Long title here".into(),
                details: "many details".into(),
                group: "G".into(),
            }],
        );
        let out = sanitize_summary_custom_templates(vec![sparse, rich]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].sections.len(), 1);
        assert_eq!(out[0].sections[0].title, "Long title here");
    }
}
