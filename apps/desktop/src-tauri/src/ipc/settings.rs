use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

use serde::{Deserialize, Serialize};
use tauri::Emitter;
use uuid::Uuid;

/// Local-only `user_preferences.user_id` when cloud sign-in is not active.
pub const LOCAL_PREFS_USER_ID: &str = "__local__";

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

        if id.starts_with(DEFAULT_EDIT_TEMPLATE_PREFIX) && is_hollow_default_edit_shell(&id, &t) {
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
    out.sort_by_key(|a| a.id.to_ascii_lowercase());
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Monotonic optimistic-concurrency revision for config writes.
    #[serde(default)]
    pub config_revision: i64,
    /// Legacy Hugging Face token slot from the days of a bundled pyannote
    /// diarization sidecar. The sidecar is gone; this field is kept only so
    /// existing `config.json` files on disk continue to deserialise. It is
    /// not read anywhere else in the codebase. Safe to drop on the next
    /// major-version config migration.
    #[serde(default)]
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
    /// Local AI selection and credentials never enter SyncedSettingsPayload.
    #[serde(default = "default_personal_ai_provider")]
    pub personal_ai_provider: String,
    #[serde(default)]
    pub openai_api_key: Option<String>,
    #[serde(default)]
    pub openai_model: String,
    #[serde(default)]
    pub openai_effort: String,
    #[serde(default)]
    pub chatgpt_plan_model: String,
    #[serde(default)]
    pub chatgpt_plan_effort: String,
    /// Bound by the chat IPC to the account shown when the user sends. Never persisted.
    #[serde(skip)]
    pub expected_chatgpt_account_id: Option<String>,
    #[serde(default)]
    pub anthropic_api_key: Option<String>,
    #[serde(default)]
    pub anthropic_model: String,
    #[serde(default)]
    pub anthropic_effort: String,
    #[serde(default)]
    pub anthropic_workspace_id: String,
    /// User-selected unmodified Claude Code executable. Never a shell command.
    #[serde(default = "default_claude_code_path")]
    pub claude_code_path: String,
    #[serde(default)]
    pub claude_code_enabled: bool,
    #[serde(default)]
    pub claude_code_model: String,
    #[serde(default)]
    pub claude_code_effort: String,
    /// Speechmatics API key — live captions and batch transcription.
    pub speechmatics_api_key: Option<String>,
    /// Speechmatics portal/batch region. Realtime routing maps these values to
    /// the separate current global/EU/US realtime endpoint set.
    #[serde(default = "default_speechmatics_region")]
    pub speechmatics_region: String,
    /// Live streaming STT backend for **live captions**: `speechmatics` (default)
    /// or `soniox`. Distinct from `transcription_backend` (post-session batch).
    /// The BYO-key local path dispatches on this; the managed-cloud path still
    /// uses Speechmatics tokens issued server-side (LUM-0061 A2).
    #[serde(default = "default_live_transcription_backend")]
    pub live_transcription_backend: String,
    /// Soniox API key — live captions when `live_transcription_backend = soniox`.
    /// A secret: kept local (never in the cloud-synced payload), like the
    /// Speechmatics key.
    #[serde(default)]
    pub soniox_api_key: Option<String>,
    /// ElevenLabs API key — live captions when `live_transcription_backend =
    /// elevenlabs`. Secret; kept local, never cloud-synced.
    #[serde(default)]
    pub elevenlabs_api_key: Option<String>,
    /// Live caption mode → Speechmatics `operating_point`.
    ///
    /// - `enhanced` (default): Lumen's long-standing value and what the post-meeting batch job
    ///   also uses. Produces stable, well-segmented partials that read smoothly as they grow.
    /// - `standard`: lower-cost model with faster *final* output per Speechmatics' docs. In
    ///   real-world live testing on this codebase `standard` partials retracted wording more
    ///   often than `enhanced`, which reads as *more* perceived lag even though finals
    ///   technically arrive earlier — so the dropdown ships, but `enhanced` stays the default.
    #[serde(default = "default_live_caption_mode")]
    pub live_caption_mode: String,
    /// Batch transcription mode → Speechmatics `operating_point` for post-meeting refinement.
    ///
    /// - `enhanced` (default): higher-quality transcription, better speaker diarization,
    ///   more accurate wording. Recommended for the durable transcript.
    /// - `standard`: faster batch processing with slightly lower quality. Useful when
    ///   speed matters more than perfect accuracy.
    #[serde(default = "default_batch_transcription_mode")]
    pub batch_transcription_mode: String,
    /// Whether Lumen should automatically run post-meeting batch STT after stop
    /// when no live transcript exists. Default off to avoid surprise vendor cost.
    /// Explicit user-triggered re-transcription is controlled separately.
    #[serde(default)]
    pub post_meeting_batch_enabled: bool,
    /// Speechmatics realtime `max_delay` seconds — `0.7` (low latency) or `2.0` (smoother).
    ///
    /// Driven by [`Self::live_transcript_mode`] at the IPC boundary; the field
    /// is kept on disk for backwards-compat with older `config.json` files but
    /// the runtime value comes from the mode preset.
    #[serde(default = "default_live_transcript_max_delay")]
    pub live_transcript_max_delay: f64,
    /// Live transcription quality/accuracy preset:
    ///   - `speed` (default): low-latency captions, max_delay 0.7 s, fixed mode.
    ///     Identical to the prior hard-coded behaviour so nothing regresses.
    ///   - `balanced`: max_delay 1.5 s, fixed mode — captures a bit more
    ///     context for wording at the cost of a small latency bump.
    ///   - `accuracy`: max_delay 3.0 s with `max_delay_mode = flexible`,
    ///     letting Speechmatics stretch on ambiguous speech for the best
    ///     transcription accuracy.
    ///
    /// See `live_transcript_mode_to_streamer_params` for the exact mapping.
    #[serde(default = "default_live_transcript_mode")]
    pub live_transcript_mode: String,
    /// When uplink audio backlog grows, jump to near-live instead of transcribing stale audio.
    #[serde(default = "default_live_transcript_skip_to_live_enabled")]
    pub live_transcript_skip_to_live_enabled: bool,
    /// Hard cap on queued uplink audio (seconds). Oldest samples drop first.
    #[serde(default = "default_live_transcript_uplink_max_seconds")]
    pub live_transcript_uplink_max_seconds: f64,
    /// Start skip-to-live when backlog exceeds this many seconds.
    #[serde(default = "default_live_transcript_skip_to_live_after_seconds")]
    pub live_transcript_skip_to_live_after_seconds: f64,
    /// Trailing audio to retain after skip-to-live (milliseconds).
    #[serde(default = "default_live_transcript_skip_to_live_keep_ms")]
    pub live_transcript_skip_to_live_keep_ms: u32,
    /// Microphone input device name. None = system default.
    pub mic_device: Option<String>,
    /// Capture system audio (meeting participants, video audio, etc.) using the
    /// platform-native loopback API. No extra software required.
    #[serde(default)]
    pub capture_system_audio: bool,
    /// Opt-in privacy behaviour for meeting apps: when system audio capture is
    /// enabled, start Lumen's local mic muted, so muting in Google Meet / Zoom
    /// does not still record a private aside through Lumen.
    ///
    /// **Off by default.** It was on, and the cost of that outweighed what it
    /// bought: a recording that silently starts muted looks like a recording
    /// that is not working, and the words lost while somebody notices are gone
    /// for good. Starting unmuted is the behaviour a person expects from
    /// pressing record, and muting is one click away at any time — whereas
    /// speech that was never captured cannot be recovered. Anyone who wants the
    /// old behaviour turns this on and it is remembered.
    #[serde(default = "default_meeting_mute_privacy_enabled")]
    pub meeting_mute_privacy_enabled: bool,
    /// UI theme. "system" (default) follows the OS preference.
    /// Valid values: "system" | "midnight" | "eclipse" | "daybreak" | "aurora".
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Liquid-glass material intensity (LUM-0034 configurable appearance).
    /// "off" (opaque, accessibility) | "subtle" | "standard" (default) | "prominent".
    #[serde(default = "default_glass_level")]
    pub glass_level: String,
    /// Panel transparency 0-100 (0 = solid, 100 = clearest). Default 50 keeps
    /// today's exact look; drives a CSS alpha multiplier on glass fills.
    #[serde(default = "default_panel_transparency")]
    pub panel_transparency: u32,
    /// Accent palette preset. "iris" (default, indigo→violet→fuchsia) |
    /// "horizon" | "ember" | "meadow" | "mono".
    #[serde(default = "default_accent")]
    pub accent: String,
    /// Minimum cosine similarity to auto-match a diarized speaker against a
    /// known voice profile. Lower = more aggressive matching.
    #[serde(default = "default_speaker_match_threshold")]
    pub speaker_match_threshold: f32,
    /// Upper bound on distinct (non-enrolled) speakers Speechmatics may
    /// detect per session (`speaker_diarization_config.max_speakers`).
    /// Caps diarization over-detection: with 5 people in a meeting the
    /// engine can't fan out to 9+ generic clusters. Enrolled voice-library
    /// speakers don't count against this cap (vendor semantics).
    #[serde(default = "default_max_speakers")]
    pub max_speakers: u32,
    /// Absolute path for encrypted recordings (`<dir>/<meeting_id>/…wav.enc`). Empty uses `~/.lumen/recordings`.
    #[serde(default)]
    pub recordings_directory: String,
    /// Optional display profile for the signed-in cloud account (stored locally in config.json).
    #[serde(default)]
    pub cloud_account_profile: CloudAccountProfile,
    /// When true, background push/pull ticks are skipped (metered / manual pause).
    #[serde(default)]
    pub cloud_sync_paused: bool,
    /// Model slug sent to the AssemblyAI LLM Gateway for AI Assistant chat.
    /// Defaults to `gemini-2.5-flash-lite` (fast, low-cost, 1M context).
    #[serde(default = "default_chat_model")]
    pub chat_model: String,
}

/// Optional profile fields shown in Account; stored locally (not the Supabase Auth user table).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[derive(Default)]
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

/// Subset of [`Settings`] replicated to Turso as `user_preferences` (no API keys, no local paths).
/// Custom recap template *definitions* live in `summary_custom_template`; the active template
/// id (`summaryTemplate`) and recap defaults are part of this JSON blob.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSettingsPayload {
    #[serde(default = "default_summary_template")]
    pub summary_template: String,
    #[serde(default = "default_summary_output_language")]
    pub summary_output_language: String,
    #[serde(default = "default_summary_detail_level")]
    pub summary_detail_level: String,
    #[serde(default)]
    pub summary_extra_instructions: String,
    #[serde(default = "default_transcription_language")]
    pub transcription_language: String,
    #[serde(default)]
    pub first_run_complete: bool,
    #[serde(default = "default_transcription_backend")]
    pub transcription_backend: String,
    #[serde(default = "default_assembly_ai_llm_gateway_model")]
    pub assembly_ai_llm_gateway_model: String,
    #[serde(default = "default_assembly_ai_llm_gateway_region")]
    pub assembly_ai_llm_gateway_region: String,
    #[serde(default = "default_speechmatics_region")]
    pub speechmatics_region: String,
    #[serde(default = "default_live_caption_mode")]
    pub live_caption_mode: String,
    #[serde(default = "default_batch_transcription_mode")]
    pub batch_transcription_mode: String,
    #[serde(default = "default_live_transcript_mode")]
    pub live_transcript_mode: String,
    #[serde(default = "default_live_transcript_max_delay")]
    pub live_transcript_max_delay: f64,
    #[serde(default = "default_live_transcript_skip_to_live_enabled")]
    pub live_transcript_skip_to_live_enabled: bool,
    #[serde(default = "default_live_transcript_uplink_max_seconds")]
    pub live_transcript_uplink_max_seconds: f64,
    #[serde(default = "default_live_transcript_skip_to_live_after_seconds")]
    pub live_transcript_skip_to_live_after_seconds: f64,
    #[serde(default = "default_live_transcript_skip_to_live_keep_ms")]
    pub live_transcript_skip_to_live_keep_ms: u32,
    pub mic_device: Option<String>,
    #[serde(default)]
    pub capture_system_audio: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_glass_level")]
    pub glass_level: String,
    #[serde(default = "default_panel_transparency")]
    pub panel_transparency: u32,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_speaker_match_threshold")]
    pub speaker_match_threshold: f32,
    #[serde(default = "default_max_speakers")]
    pub max_speakers: u32,
    #[serde(default)]
    pub cloud_account_profile: CloudAccountProfile,
    /// Model slug for session AI Assistant chat (AssemblyAI LLM Gateway).
    #[serde(default = "default_chat_model")]
    pub chat_model: String,
}

impl SyncedSettingsPayload {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            summary_template: crate::db::sanitize_recap_template_id(&s.summary_template),
            summary_output_language: s.summary_output_language.clone(),
            summary_detail_level: s.summary_detail_level.clone(),
            summary_extra_instructions: s.summary_extra_instructions.clone(),
            transcription_language: s.transcription_language.clone(),
            first_run_complete: s.first_run_complete,
            transcription_backend: s.transcription_backend.clone(),
            assembly_ai_llm_gateway_model: s.assembly_ai_llm_gateway_model.clone(),
            assembly_ai_llm_gateway_region: s.assembly_ai_llm_gateway_region.clone(),
            speechmatics_region: normalize_speechmatics_region(&s.speechmatics_region),
            live_caption_mode: s.live_caption_mode.clone(),
            batch_transcription_mode: s.batch_transcription_mode.clone(),
            live_transcript_mode: s.live_transcript_mode.clone(),
            live_transcript_max_delay: s.live_transcript_max_delay,
            live_transcript_skip_to_live_enabled: s.live_transcript_skip_to_live_enabled,
            live_transcript_uplink_max_seconds: s.live_transcript_uplink_max_seconds,
            live_transcript_skip_to_live_after_seconds: s
                .live_transcript_skip_to_live_after_seconds,
            live_transcript_skip_to_live_keep_ms: s.live_transcript_skip_to_live_keep_ms,
            mic_device: s.mic_device.clone(),
            capture_system_audio: s.capture_system_audio,
            theme: s.theme.clone(),
            glass_level: s.glass_level.clone(),
            panel_transparency: s.panel_transparency,
            accent: s.accent.clone(),
            speaker_match_threshold: s.speaker_match_threshold,
            max_speakers: s.max_speakers,
            cloud_account_profile: s.cloud_account_profile.clone(),
            chat_model: s.chat_model.clone(),
        }
    }

    pub fn merge_into(&self, target: &mut Settings) {
        target.summary_template = crate::db::sanitize_recap_template_id(&self.summary_template);
        target.summary_output_language = self.summary_output_language.clone();
        target.summary_detail_level = self.summary_detail_level.clone();
        target.summary_extra_instructions = self.summary_extra_instructions.clone();
        target.transcription_language = self.transcription_language.clone();
        target.first_run_complete = self.first_run_complete;
        target.transcription_backend = self.transcription_backend.clone();
        target.assembly_ai_llm_gateway_model = self.assembly_ai_llm_gateway_model.clone();
        target.assembly_ai_llm_gateway_region = self.assembly_ai_llm_gateway_region.clone();
        target.speechmatics_region = normalize_speechmatics_region(&self.speechmatics_region);
        target.live_caption_mode = normalize_live_caption_mode(&self.live_caption_mode);
        target.batch_transcription_mode =
            normalize_batch_transcription_mode(&self.batch_transcription_mode);
        target.live_transcript_mode = normalize_live_transcript_mode(&self.live_transcript_mode);
        target.live_transcript_max_delay =
            normalize_live_transcript_max_delay(self.live_transcript_max_delay);
        target.live_transcript_skip_to_live_enabled = self.live_transcript_skip_to_live_enabled;
        target.live_transcript_uplink_max_seconds =
            normalize_live_transcript_uplink_max_seconds(self.live_transcript_uplink_max_seconds);
        target.live_transcript_skip_to_live_after_seconds =
            normalize_live_transcript_skip_to_live_after_seconds(
                self.live_transcript_skip_to_live_after_seconds,
            );
        target.live_transcript_skip_to_live_keep_ms =
            normalize_live_transcript_skip_to_live_keep_ms(
                self.live_transcript_skip_to_live_keep_ms,
            );
        target.mic_device = self.mic_device.clone();
        target.capture_system_audio = self.capture_system_audio;
        target.theme = self.theme.clone();
        target.glass_level = normalize_glass_level(&self.glass_level);
        target.panel_transparency = normalize_panel_transparency(self.panel_transparency);
        target.accent = normalize_accent(&self.accent);
        target.speaker_match_threshold = self.speaker_match_threshold;
        target.max_speakers = normalize_max_speakers(self.max_speakers);
        target.cloud_account_profile = self.cloud_account_profile.clone();
        target.chat_model = if self.chat_model.trim().is_empty() {
            default_chat_model()
        } else {
            self.chat_model.clone()
        };
    }
}

/// Clamp the diarization speaker cap to Speechmatics-sane bounds. 2 is the
/// vendor floor for speaker diarization; 20 covers any realistic meeting
/// while still bounding cluster fan-out.
pub fn normalize_max_speakers(v: u32) -> u32 {
    v.clamp(2, 20)
}

/// Voice-slider range 0.6–0.95 (Settings UI "Speaker match strictness").
pub fn normalize_speaker_match_threshold(v: f32) -> f32 {
    if !v.is_finite() {
        return default_speaker_match_threshold();
    }
    v.clamp(0.6, 0.95)
}

fn normalize_settings_for_sync(s: &mut Settings) {
    s.speaker_match_threshold = normalize_speaker_match_threshold(s.speaker_match_threshold);
    s.max_speakers = normalize_max_speakers(s.max_speakers);
    s.summary_template = crate::db::sanitize_recap_template_id(&s.summary_template);
    if s.chat_model.trim().is_empty() {
        s.chat_model = default_chat_model();
    }
}

/// Keys every Turso `user_preferences.payload_json` must carry for a complete sync snapshot.
const SYNCED_PAYLOAD_REQUIRED_KEYS: &[&str] = &[
    "speakerMatchThreshold",
    "maxSpeakers",
    "summaryTemplate",
    "chatModel",
];

/// True when a stored preferences blob predates required synced fields and must
/// be rebuilt before the next cloud push.
pub(crate) fn synced_user_preferences_payload_stale(payload_json: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(payload_json) else {
        return true;
    };
    let Some(obj) = v.as_object() else {
        return true;
    };
    SYNCED_PAYLOAD_REQUIRED_KEYS
        .iter()
        .any(|k| !obj.contains_key(*k))
}

/// Validates a `live_caption_mode` string against the two values Speechmatics' realtime
/// API accepts as `operating_point`. Unknown / blank values fall back to the default
/// so we never send something the server will reject with HTTP 400 on `StartRecognition`.
pub fn normalize_live_caption_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "standard" => "standard".to_string(),
        "enhanced" => "enhanced".to_string(),
        _ => default_live_caption_mode(),
    }
}

/// Validates a `batch_transcription_mode` string against the two values Speechmatics'
/// batch API accepts as `operating_point`. Unknown / blank values fall back to `enhanced`.
pub fn normalize_batch_transcription_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "standard" => "standard".to_string(),
        "enhanced" => "enhanced".to_string(),
        _ => default_batch_transcription_mode(),
    }
}

static SETTINGS_SYNC_APP: OnceLock<Mutex<Option<tauri::AppHandle>>> = OnceLock::new();

/// Called once from `main` so remote preference pulls can refresh the React shell.
pub fn register_settings_sync_emitter(app: tauri::AppHandle) {
    let cell = SETTINGS_SYNC_APP.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = cell.lock() {
        *g = Some(app);
    }
}

fn emit_settings_sync_event(settings: &Settings) {
    let cell = SETTINGS_SYNC_APP.get_or_init(|| Mutex::new(None));
    if let Ok(g) = cell.lock() {
        if let Some(app) = g.as_ref() {
            let _ = app.emit("settings-changed", settings.clone());
        }
    }
}

fn prefs_user_id() -> String {
    let uid = crate::sync::cloud_sync_actor_user_id();
    let trimmed = uid.trim();
    if trimmed.is_empty() {
        LOCAL_PREFS_USER_ID.to_string()
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn merge_settings_from_db(db: &crate::db::DbHandle, mut s: Settings) -> Settings {
    let uid = prefs_user_id();
    let _ = db.migrate_summary_templates_from_settings_if_empty(&s);
    if uid != LOCAL_PREFS_USER_ID {
        let _ = db.migrate_local_summary_templates_to_user(&uid);
    }
    let _ = db.migrate_default_edit_overrides_to_bare_ids();
    let _ = db.purge_non_personal_summary_templates_once();
    let enqueue_seed = uid != LOCAL_PREFS_USER_ID;
    let _ = db.seed_default_recap_templates_for_user(&uid, enqueue_seed);
    let db_authoritative = db.summary_templates_db_authority().unwrap_or(false);
    if let Ok(templates) = db.list_summary_custom_templates(Some(uid.as_str())) {
        if db_authoritative || !templates.is_empty() {
            s.summary_custom_templates = templates;
        }
    }
    if let Ok(Some(prefs)) = db.load_summary_template_prefs(Some(uid.as_str())) {
        s.summary_template = crate::db::sanitize_recap_template_id(&prefs.active_template_id);
        s.summary_template_store_version = prefs.store_version;
    }
    s
}

/// Writes the current settings snapshot into local `user_preferences` and queues Turso push when signed in.
pub fn persist_user_preferences_snapshot(db: &crate::db::DbHandle) -> Result<(), String> {
    let mut settings = merge_settings_from_db(db, load_settings_from_disk());
    normalize_settings_for_sync(&mut settings);
    let payload = SyncedSettingsPayload::from_settings(&settings);
    let json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    let now = crate::db::now_ms();
    let uid = prefs_user_id();
    let enqueue_cloud = uid != LOCAL_PREFS_USER_ID;
    if enqueue_cloud {
        if let Ok(Some(row)) = db.user_preferences_row_for_cloud_push(&uid) {
            if synced_user_preferences_payload_stale(&row.payload_json) {
                log::info!("user_preferences: backfilling synced settings payload for cloud push");
            }
        }
    }
    db.upsert_user_preferences_snapshot(&uid, &json, now, enqueue_cloud)
        .map_err(|e| e.to_string())
}

/// Writes the current `config.json` into local `user_preferences` and queues Turso push when signed in.
pub fn queue_user_preferences_for_cloud_sync(db: &crate::db::DbHandle) -> Result<(), String> {
    persist_user_preferences_snapshot(db)
}

/// Clears the signed-in account's display profile from local config (sign-out / rejected switch).
pub fn clear_cloud_identity_from_config() -> Result<(), String> {
    let path = settings_path();
    let mut current = load_settings_from_disk();
    current.cloud_account_profile = CloudAccountProfile::default();
    current.config_revision = current.config_revision.saturating_add(1);
    let json = serde_json::to_string_pretty(&current).map_err(|e| e.to_string())?;
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    write_settings_file(&path, &json)?;
    emit_settings_sync_event(&current);
    Ok(())
}

/// Loads this account's cached `user_preferences` snapshot into config (profile, theme, etc.).
pub fn hydrate_cloud_identity_from_user_prefs(
    db: &crate::db::DbHandle,
    user_id: &str,
) -> Result<(), String> {
    let uid = user_id.trim();
    if uid.is_empty() {
        return clear_cloud_identity_from_config();
    }
    let Some(row) = db
        .user_preferences_row_for_cloud_push(uid)
        .map_err(|e| e.to_string())?
    else {
        return clear_cloud_identity_from_config();
    };
    apply_remote_user_preferences_pulled_row(db, &row)
}

/// After a Turso pull: merge remote JSON into `~/.lumen/config.json` (secrets unchanged)
/// and mirror recap template prefs into SQLite so `get_settings` stays consistent.
pub fn apply_remote_user_preferences_pulled_row(
    db: &crate::db::DbHandle,
    row: &crate::sync::UserPreferencesPushRow,
) -> Result<(), String> {
    if row.deleted_at.is_some() {
        return Ok(());
    }
    let patch: SyncedSettingsPayload = serde_json::from_str(&row.payload_json)
        .map_err(|e| format!("remote user_preferences JSON: {e}"))?;
    let path = settings_path();
    let mut current = if path.exists() {
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Settings>(&raw).ok())
            .unwrap_or_default()
    } else {
        Settings::default()
    };
    patch.merge_into(&mut current);
    current.config_revision = current.config_revision.saturating_add(1);
    let json = serde_json::to_string_pretty(&current).map_err(|e| e.to_string())?;
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    write_settings_file(&path, &json)?;
    let uid = row.user_id.trim();
    if !uid.is_empty() && uid != LOCAL_PREFS_USER_ID {
        db.upsert_summary_template_prefs(
            Some(uid),
            &crate::db::SummaryTemplatePrefs {
                active_template_id: current.summary_template.clone(),
                store_version: current.summary_template_store_version,
            },
            crate::db::now_ms(),
        )
        .map_err(|e| e.to_string())?;
    }
    emit_settings_sync_event(&current);
    Ok(())
}

fn default_summary_template() -> String {
    "smart_recap".to_string()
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
fn default_personal_ai_provider() -> String {
    "assemblyai".into()
}
fn default_claude_code_path() -> String {
    "claude".into()
}

fn default_transcription_backend() -> String {
    "speechmatics".to_string()
}
fn default_live_transcription_backend() -> String {
    "speechmatics".to_string()
}
/// Live STT backends whose real-time streamer is implemented. Anything else
/// falls back to the default so a stale/unknown value can't wedge live captions.
const SUPPORTED_LIVE_BACKENDS: [&str; 3] = ["speechmatics", "soniox", "elevenlabs"];

/// Normalize the live backend to a supported, lowercased id; unknown/stale
/// values fall back to the default so live captions never wedge on a bad config.
fn normalize_live_transcription_backend(raw: &str) -> String {
    let lb = raw.trim().to_ascii_lowercase();
    if SUPPORTED_LIVE_BACKENDS.contains(&lb.as_str()) {
        lb
    } else {
        default_live_transcription_backend()
    }
}

fn default_assembly_ai_llm_gateway_model() -> String {
    "gpt-5-nano".to_string()
}

fn default_chat_model() -> String {
    "gemini-2.5-flash-lite".to_string()
}

fn default_assembly_ai_llm_gateway_region() -> String {
    "us".to_string()
}
fn default_speechmatics_region() -> String {
    "eu1".to_string()
}

/// Keep the persisted Speechmatics portal region inside the current Batch SaaS
/// region set. Older releases exposed `uk`, which is not a current production
/// batch region; heal it (and malformed host-like values) to EU1. Realtime
/// routing must map this slug through its own endpoint table.
pub(crate) fn normalize_speechmatics_region(raw: &str) -> String {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "eu1" | "eu2" | "us1" | "us2" | "au1" => normalized,
        "uk" => "eu1".to_string(),
        _ => default_speechmatics_region(),
    }
}
fn default_live_caption_mode() -> String {
    "enhanced".to_string()
}

fn default_batch_transcription_mode() -> String {
    "enhanced".to_string()
}

fn default_live_transcript_max_delay() -> f64 {
    0.7
}

fn default_live_transcript_skip_to_live_enabled() -> bool {
    false
}

/// Four seconds, matching what a session has actually run at.
///
/// This said `2.0` until 2026-08-19 while the transport clamped anything below
/// four up to four, so the stated default was fiction: no session ever ran at
/// two. Now that a reader may genuinely choose a smaller ring
/// (`uplink_ring_cap_seconds`), leaving this at two would have quietly halved
/// everybody's buffer as a side effect of making the setting work. The number
/// moves to where behaviour already was, so nobody's meeting changes unless
/// they ask for it.
fn default_live_transcript_uplink_max_seconds() -> f64 {
    4.0
}

fn default_live_transcript_skip_to_live_after_seconds() -> f64 {
    1.0
}

fn default_live_transcript_skip_to_live_keep_ms() -> u32 {
    300
}

/// Normalizes Speechmatics `max_delay` to the two values we expose in Settings.
pub fn normalize_live_transcript_max_delay(raw: f64) -> f64 {
    if (raw - 2.0).abs() < f64::EPSILON || raw >= 1.5 {
        2.0
    } else {
        0.7
    }
}

fn default_live_transcript_mode() -> String {
    // `speed` (0.7 s fixed) is the out-of-box preset (LUM-0244): it restores
    // the hard-coded handshake the setting replaced, and it is what the
    // field's own doc comment has always stated. The previous compiled
    // default, `accuracy`, silently moved every install that never opened
    // Settings from 0.7 s to ~3–4 s of vendor hold-back per final — the
    // owner's "live transcription feels slow" report. `accuracy` and
    // `balanced` remain selectable for users who trade latency for quality.
    "speed".to_string()
}

/// Validates a `live_transcript_mode` string. Unknown / blank values fall back
/// to [`default_live_transcript_mode`] (`speed`).
pub fn normalize_live_transcript_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "speed" => "speed".to_string(),
        "balanced" => "balanced".to_string(),
        "accuracy" => "accuracy".to_string(),
        _ => default_live_transcript_mode(),
    }
}

/// (`max_delay` seconds, `max_delay_mode`) tuple shipped to Speechmatics for a
/// given transcript-mode preset. Centralised so the streamer, IPC validators,
/// and tests can't drift from each other.
pub fn live_transcript_mode_to_streamer_params(mode: &str) -> (f64, &'static str) {
    match mode.trim().to_ascii_lowercase().as_str() {
        "balanced" => (1.5, "fixed"),
        "accuracy" => (3.0, "flexible"),
        // "speed" is the default and the long-standing hard-coded behaviour.
        _ => (0.7, "fixed"),
    }
}

pub fn normalize_live_transcript_uplink_max_seconds(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return default_live_transcript_uplink_max_seconds();
    }
    raw.clamp(0.5, 10.0)
}

pub fn normalize_live_transcript_skip_to_live_after_seconds(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return default_live_transcript_skip_to_live_after_seconds();
    }
    raw.clamp(0.2, 5.0)
}

pub fn normalize_live_transcript_skip_to_live_keep_ms(raw: u32) -> u32 {
    raw.clamp(100, 2000)
}

/// Resolved uplink tuning passed to the Speechmatics send loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveTranscriptUplinkSettings {
    pub skip_to_live_enabled: bool,
    pub max_ring_seconds: f64,
    pub skip_after_seconds: f64,
    pub skip_keep_ms: u32,
}

impl LiveTranscriptUplinkSettings {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            skip_to_live_enabled: s.live_transcript_skip_to_live_enabled,
            max_ring_seconds: normalize_live_transcript_uplink_max_seconds(
                s.live_transcript_uplink_max_seconds,
            ),
            skip_after_seconds: normalize_live_transcript_skip_to_live_after_seconds(
                s.live_transcript_skip_to_live_after_seconds,
            ),
            skip_keep_ms: normalize_live_transcript_skip_to_live_keep_ms(
                s.live_transcript_skip_to_live_keep_ms,
            ),
        }
    }
}

fn default_theme() -> String {
    "system".to_string()
}
fn default_glass_level() -> String {
    "standard".to_string()
}
fn default_panel_transparency() -> u32 {
    50
}
fn default_accent() -> String {
    "iris".to_string()
}

/// Clamp glass level to the known set; unknown values fall back to standard.
pub fn normalize_glass_level(raw: &str) -> String {
    match raw.trim() {
        "off" | "subtle" | "standard" | "prominent" => raw.trim().to_string(),
        _ => default_glass_level(),
    }
}

/// Panel transparency is a 0-100 slider; clamp out-of-range persisted values.
pub fn normalize_panel_transparency(v: u32) -> u32 {
    v.min(100)
}

/// Clamp accent preset to the known set; unknown values fall back to iris.
pub fn normalize_accent(raw: &str) -> String {
    match raw.trim() {
        "iris" | "horizon" | "ember" | "meadow" | "mono" => raw.trim().to_string(),
        _ => default_accent(),
    }
}
fn default_speaker_match_threshold() -> f32 {
    0.82
}
fn default_max_speakers() -> u32 {
    // This is a ceiling, not a target: it lets a large meeting retain every
    // participant without asking diarization to manufacture twenty speakers.
    // The UI still suppresses weak one-window hypotheses.
    20
}
fn default_meeting_mute_privacy_enabled() -> bool {
    false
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
            personal_ai_provider: default_personal_ai_provider(),
            openai_api_key: None,
            openai_model: String::new(),
            openai_effort: String::new(),
            chatgpt_plan_model: String::new(),
            chatgpt_plan_effort: String::new(),
            expected_chatgpt_account_id: None,
            anthropic_api_key: None,
            anthropic_model: String::new(),
            anthropic_effort: String::new(),
            anthropic_workspace_id: String::new(),
            claude_code_path: default_claude_code_path(),
            claude_code_enabled: false,
            claude_code_model: String::new(),
            claude_code_effort: String::new(),
            speechmatics_api_key: None,
            speechmatics_region: default_speechmatics_region(),
            live_transcription_backend: default_live_transcription_backend(),
            soniox_api_key: None,
            elevenlabs_api_key: None,
            live_caption_mode: default_live_caption_mode(),
            batch_transcription_mode: default_batch_transcription_mode(),
            post_meeting_batch_enabled: false,
            live_transcript_max_delay: default_live_transcript_max_delay(),
            live_transcript_mode: default_live_transcript_mode(),
            live_transcript_skip_to_live_enabled: default_live_transcript_skip_to_live_enabled(),
            live_transcript_uplink_max_seconds: default_live_transcript_uplink_max_seconds(),
            live_transcript_skip_to_live_after_seconds:
                default_live_transcript_skip_to_live_after_seconds(),
            live_transcript_skip_to_live_keep_ms: default_live_transcript_skip_to_live_keep_ms(),
            mic_device: None,
            capture_system_audio: false,
            meeting_mute_privacy_enabled: default_meeting_mute_privacy_enabled(),
            theme: default_theme(),
            glass_level: default_glass_level(),
            panel_transparency: default_panel_transparency(),
            accent: default_accent(),
            speaker_match_threshold: default_speaker_match_threshold(),
            max_speakers: default_max_speakers(),
            recordings_directory: String::new(),
            cloud_account_profile: CloudAccountProfile::default(),
            cloud_sync_paused: false,
            chat_model: default_chat_model(),
        }
    }
}

/// Default base directory when [`Settings::recordings_directory`] is empty (`~/.lumen/recordings`).
pub fn default_recordings_directory_base() -> PathBuf {
    crate::runtime_paths::lumen_data_dir().join("recordings")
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
    expand_recordings_dir(&load_settings_from_disk().recordings_directory)
}

fn settings_path() -> PathBuf {
    crate::runtime_paths::lumen_data_dir().join("config.json")
}

/// Write `config.json` and leave it readable only by its owner (LUM-0166).
///
/// `std::fs::write` creates at the process umask — 0644 on a default macOS or
/// Linux account. This file carries `hf_token`, `assembly_ai_api_key`,
/// `openai_api_key`, `anthropic_api_key`,
/// `speechmatics_api_key`, `soniox_api_key` and `elevenlabs_api_key` as
/// plaintext `Option<String>`, so at 0644 every other local account can read
/// whichever of them the user has set.
///
/// Older installs may have `~/.lumen/config.json` at `-rw-r--r--` while
/// `lumen.db` beside it is `-rw-------`, because the DB sweep covers only the DB
/// and its backups. The exposure becomes active the moment a key is saved.
///
/// **Every writer of this file must route through here.** There are four, and an
/// earlier draft of this comment claimed there was one:
/// `clear_cloud_identity_from_config`, `apply_remote_user_preferences_pulled_row`,
/// `load_settings_from_disk`'s heal path, and `save_settings_inner`. Tightening
/// only the last of those would leave a sign-out or a Turso pull silently
/// re-widening the file.
///
/// The tighten runs on every write rather than on create, so an install that
/// already has a 0644 file is repaired the next time settings are written — the
/// same repair-on-use shape the DB sweep uses. `restrict_file_permissions`
/// skips the `chmod` when the mode is already 0600, so this is not churn.
fn write_settings_file(path: &std::path::Path, json: &str) -> Result<(), String> {
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    crate::db::restrict_file_permissions(path);
    Ok(())
}

#[cfg(test)]
mod settings_file_mode_tests {
    use super::*;

    /// Deliberately NOT `settings_path()`. That resolves to the per-process
    /// LUM-0162 scratch root, which every test in this binary shares — creating
    /// a `config.json` there would make unrelated tests that call
    /// `load_settings_from_disk()` read a file where they currently get
    /// `Settings::default()`. A unique path keeps this test from perturbing the
    /// suite it runs beside.
    fn scratch_config_path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "lumen_settings_mode_{}_{}.json",
            std::process::id(),
            uuid::Uuid::new_v4()
        ))
    }

    #[cfg(unix)]
    #[test]
    fn config_json_is_written_owner_only_even_over_a_world_readable_file() {
        // LUM-0166. `std::fs::write` creates at the process umask (0644 on a
        // default account) and does NOT narrow an existing file's mode, so both
        // halves matter: a fresh install must not be created 0644, and an
        // existing 0644 install must be repaired rather than left alone.
        use std::os::unix::fs::PermissionsExt;

        let path = scratch_config_path();

        // Arrange a legacy install shape: config already exists at 0644 while
        // the adjacent database is restricted.
        // Seeded without `std::fs::write` on purpose: the sibling test below
        // scans this very source for direct writes, and a fixture line would
        // register as an offender.
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&path).expect("seed");
            f.write_all(b"{}").expect("seed body");
        }
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("seed mode");
        assert_eq!(
            std::fs::metadata(&path)
                .expect("seed meta")
                .permissions()
                .mode()
                & 0o777,
            0o644,
            "fixture must start world-readable or it proves nothing"
        );

        let json = r#"{"assemblyAiApiKey":"secret-value-that-must-not-be-world-readable"}"#;
        write_settings_file(&path, json).expect("write settings");

        // Observe, then clean up, THEN assert. Asserting first orphans the
        // fixture in the temp dir on every red run — which this test's own
        // red-proof run duly did.
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        let written_back = std::fs::read_to_string(&path).expect("read back");
        let _ = std::fs::remove_file(&path);

        assert_eq!(
            mode, 0o600,
            "config.json carries vendor API keys in plaintext; it was left {mode:04o}, readable \
             by every other local account"
        );
        // The tighten must not disturb what was written.
        assert_eq!(written_back, json);
    }

    /// The mode test above only proves the helper works. This proves the helper
    /// is the *only* way `config.json` gets written — which is the part that
    /// silently regresses, because adding a fifth writer is a one-line change
    /// that compiles and passes every other test.
    ///
    /// A source-level assertion is used because Rust cannot express "this
    /// module may not call `std::fs::write` on this path" in the type system,
    /// and the alternative — driving all four writers — needs a Tauri
    /// `AppHandle` and a `DbHandle` for two of them and would write to the
    /// shared scratch `config.json` for the others. Its known limit: it matches
    /// on the `&path` / `path` argument shape, so a writer that binds the path
    /// to a differently-named variable would slip past.
    #[test]
    fn every_config_json_writer_routes_through_write_settings_file() {
        let source = include_str!("settings.rs");
        // Assembled at runtime so this scanner's own source does not contain
        // the literal it scans for — an earlier draft matched itself.
        let needle = format!("std::fs::{}(", "write");
        let offenders: Vec<&str> = source
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("//"))
            .filter(|line| line.contains(&needle))
            .collect();
        assert!(
            offenders.len() == 1 && offenders[0].starts_with(&needle),
            "config.json must only ever be written through write_settings_file, which chmods it \
             0600 afterwards; the only direct write may be the one inside that helper, but found \
             {}: {offenders:#?}",
            offenders.len()
        );
    }
}

/// `SPEECHMATICS_BATCH_BASE_URL` wins when set. Otherwise
/// `https://{region}.asr.api.speechmatics.com/v2` from saved Settings.
/// Speechmatics API keys are region-scoped; wrong host → HTTP 401 from nginx.
#[allow(dead_code)]
pub fn speechmatics_batch_rest_base_url() -> String {
    if let Ok(env) = std::env::var("SPEECHMATICS_BATCH_BASE_URL") {
        let t = env.trim().trim_end_matches('/');
        if !t.is_empty() {
            return t.to_string();
        }
    }
    let s = load_settings_from_disk();
    let r = s.speechmatics_region.trim().to_ascii_lowercase();
    let r = if r.is_empty() {
        default_speechmatics_region()
    } else {
        r
    };
    format!("https://{}.asr.api.speechmatics.com/v2", r)
}

pub fn get_settings_with_db(db: &crate::db::DbHandle) -> Settings {
    merge_settings_from_db(db, load_settings_from_disk())
}

/// Fast boot path: disk-only settings for first paint (no SQLite template merge).
#[tauri::command]
pub fn get_settings_boot() -> Settings {
    load_settings_from_disk()
}

#[tauri::command]
pub fn get_settings(db: tauri::State<'_, std::sync::Arc<crate::db::DbHandle>>) -> Settings {
    get_settings_with_db(db.inner())
}

pub(crate) fn load_settings_from_disk() -> Settings {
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
    let lcm_before = s.live_caption_mode.clone();
    s.live_caption_mode = normalize_live_caption_mode(&s.live_caption_mode);
    if s.live_caption_mode != lcm_before {
        migrated = true;
    }
    let delay_before = s.live_transcript_max_delay;
    s.live_transcript_max_delay = normalize_live_transcript_max_delay(s.live_transcript_max_delay);
    if (s.live_transcript_max_delay - delay_before).abs() > f64::EPSILON {
        migrated = true;
    }
    let uplink_before = s.live_transcript_uplink_max_seconds;
    s.live_transcript_uplink_max_seconds =
        normalize_live_transcript_uplink_max_seconds(s.live_transcript_uplink_max_seconds);
    if (s.live_transcript_uplink_max_seconds - uplink_before).abs() > f64::EPSILON {
        migrated = true;
    }
    let skip_after_before = s.live_transcript_skip_to_live_after_seconds;
    s.live_transcript_skip_to_live_after_seconds =
        normalize_live_transcript_skip_to_live_after_seconds(
            s.live_transcript_skip_to_live_after_seconds,
        );
    if (s.live_transcript_skip_to_live_after_seconds - skip_after_before).abs() > f64::EPSILON {
        migrated = true;
    }
    let keep_before = s.live_transcript_skip_to_live_keep_ms;
    s.live_transcript_skip_to_live_keep_ms =
        normalize_live_transcript_skip_to_live_keep_ms(s.live_transcript_skip_to_live_keep_ms);
    if s.live_transcript_skip_to_live_keep_ms != keep_before {
        migrated = true;
    }
    let mode_before = s.live_transcript_mode.clone();
    s.live_transcript_mode = normalize_live_transcript_mode(&s.live_transcript_mode);
    if s.live_transcript_mode != mode_before {
        migrated = true;
    }
    let threshold_before = s.speaker_match_threshold;
    s.speaker_match_threshold = normalize_speaker_match_threshold(s.speaker_match_threshold);
    if (s.speaker_match_threshold - threshold_before).abs() > f32::EPSILON {
        migrated = true;
    }
    let max_speakers_before = s.max_speakers;
    s.max_speakers = normalize_max_speakers(s.max_speakers);
    if s.max_speakers != max_speakers_before {
        migrated = true;
    }
    let speechmatics_region_before = s.speechmatics_region.clone();
    s.speechmatics_region = normalize_speechmatics_region(&s.speechmatics_region);
    if s.speechmatics_region != speechmatics_region_before {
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
            let _ = write_settings_file(&path, &json);
        }
    }
    s
}

/// Persists settings to disk and queues `user_preferences` for cloud push when signed in.
pub fn save_settings_inner(
    app_handle: &tauri::AppHandle,
    db: &Arc<crate::db::DbHandle>,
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
    settings.live_transcription_backend =
        normalize_live_transcription_backend(&settings.live_transcription_backend);
    settings.personal_ai_provider = settings.personal_ai_provider.trim().to_ascii_lowercase();
    settings.openai_model = settings.openai_model.trim().to_string();
    settings.chatgpt_plan_model = settings.chatgpt_plan_model.trim().to_string();
    settings.chatgpt_plan_effort = settings.chatgpt_plan_effort.trim().to_string();
    settings.anthropic_model = settings.anthropic_model.trim().to_string();
    settings.anthropic_workspace_id = settings.anthropic_workspace_id.trim().to_string();
    settings.claude_code_path = settings.claude_code_path.trim().to_string();
    settings.claude_code_model = settings.claude_code_model.trim().to_string();
    settings.openai_effort = settings.openai_effort.trim().to_string();
    settings.anthropic_effort = settings.anthropic_effort.trim().to_string();
    settings.claude_code_effort = settings.claude_code_effort.trim().to_string();
    settings.speechmatics_region = normalize_speechmatics_region(&settings.speechmatics_region);
    let rg = settings
        .assembly_ai_llm_gateway_region
        .trim()
        .to_ascii_lowercase();
    settings.assembly_ai_llm_gateway_region = if rg == "eu" { "eu".into() } else { "us".into() };
    if settings.assembly_ai_llm_gateway_model.trim().is_empty() {
        settings.assembly_ai_llm_gateway_model = default_assembly_ai_llm_gateway_model();
    }
    if settings.chat_model.trim().is_empty() {
        settings.chat_model = default_chat_model();
    }
    settings.live_caption_mode = normalize_live_caption_mode(&settings.live_caption_mode);
    settings.live_transcript_max_delay =
        normalize_live_transcript_max_delay(settings.live_transcript_max_delay);
    settings.live_transcript_uplink_max_seconds =
        normalize_live_transcript_uplink_max_seconds(settings.live_transcript_uplink_max_seconds);
    settings.live_transcript_skip_to_live_after_seconds =
        normalize_live_transcript_skip_to_live_after_seconds(
            settings.live_transcript_skip_to_live_after_seconds,
        );
    settings.live_transcript_skip_to_live_keep_ms = normalize_live_transcript_skip_to_live_keep_ms(
        settings.live_transcript_skip_to_live_keep_ms,
    );
    settings.live_transcript_mode = normalize_live_transcript_mode(&settings.live_transcript_mode);
    settings.glass_level = normalize_glass_level(&settings.glass_level);
    settings.panel_transparency = normalize_panel_transparency(settings.panel_transparency);
    settings.accent = normalize_accent(&settings.accent);
    normalize_settings_for_sync(&mut settings);
    settings.recordings_directory = settings.recordings_directory.trim().to_string();
    settings.config_revision = current.config_revision + 1;
    let mut disk_settings = settings.clone();
    disk_settings.summary_custom_templates = Vec::new();
    disk_settings.summary_template_store_version = None;
    let json = serde_json::to_string_pretty(&disk_settings).map_err(|e| e.to_string())?;
    write_settings_file(&path, &json)?;
    let prefs_uid = prefs_user_id();
    let enqueue_cloud = prefs_uid != LOCAL_PREFS_USER_ID;
    let now = crate::db::now_ms();
    db.replace_summary_custom_templates(
        Some(prefs_uid.as_str()),
        &settings.summary_custom_templates,
        now,
    )
    .map_err(|e| e.to_string())?;
    db.upsert_summary_template_prefs(
        Some(prefs_uid.as_str()),
        &crate::db::SummaryTemplatePrefs {
            active_template_id: settings.summary_template.clone(),
            store_version: settings.summary_template_store_version,
        },
        now,
    )
    .map_err(|e| e.to_string())?;
    let payload = SyncedSettingsPayload::from_settings(&settings);
    let pref_json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    db.upsert_user_preferences_snapshot(&prefs_uid, &pref_json, now, enqueue_cloud)
        .map_err(|e| e.to_string())?;
    let _ = app_handle.emit("settings-changed", settings.clone());
    Ok(settings)
}

#[tauri::command]
pub fn save_settings(
    app_handle: tauri::AppHandle,
    db: tauri::State<'_, Arc<crate::db::DbHandle>>,
    settings: Settings,
) -> Result<Settings, String> {
    save_settings_inner(&app_handle, db.inner(), settings)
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
    fn keeps_builtin_catalog_ids_for_per_user_storage() {
        let out = sanitize_summary_custom_templates(vec![template(
            "meeting",
            "General Meeting",
            vec![section("Executive Summary")],
        )]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "meeting");
    }

    #[test]
    fn keeps_default_edit_overrides() {
        let out = sanitize_summary_custom_templates(vec![template(
            "default-edit:meeting",
            "My meeting variant",
            vec![section("Executive Summary")],
        )]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "default-edit:meeting");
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

#[cfg(test)]
mod live_caption_mode_tests {
    use super::*;

    #[test]
    fn default_is_enhanced_for_live_captions() {
        assert_eq!(default_live_caption_mode(), "enhanced");
        assert_eq!(Settings::default().live_caption_mode, "enhanced");
    }

    #[test]
    fn live_backend_defaults_to_speechmatics() {
        assert_eq!(default_live_transcription_backend(), "speechmatics");
        assert_eq!(
            Settings::default().live_transcription_backend,
            "speechmatics"
        );
    }

    #[test]
    fn live_backend_normalizes_supported_and_falls_back() {
        assert_eq!(normalize_live_transcription_backend("soniox"), "soniox");
        assert_eq!(
            normalize_live_transcription_backend("  Speechmatics "),
            "speechmatics"
        );
        assert_eq!(normalize_live_transcription_backend("SONIOX"), "soniox");
        // Unknown / stale / empty → default (never wedges live captions).
        assert_eq!(
            normalize_live_transcription_backend("deepgram"),
            "speechmatics"
        );
        assert_eq!(normalize_live_transcription_backend(""), "speechmatics");
    }

    #[test]
    fn speechmatics_region_normalizes_legacy_realtime_choices() {
        assert_eq!(normalize_speechmatics_region("eu1"), "eu1");
        assert_eq!(normalize_speechmatics_region("US1"), "us1");
        assert_eq!(normalize_speechmatics_region(" eu2 "), "eu2");
        assert_eq!(normalize_speechmatics_region("us2"), "us2");
        assert_eq!(normalize_speechmatics_region("uk"), "eu1");
        assert_eq!(normalize_speechmatics_region("au1"), "au1");
        assert_eq!(normalize_speechmatics_region("eu2.rt"), "eu1");
        assert_eq!(
            normalize_speechmatics_region("au.rt.speechmatics.com"),
            "eu1"
        );
        assert_eq!(normalize_speechmatics_region(""), "eu1");
        assert_eq!(normalize_speechmatics_region("ap-southeast"), "eu1");
    }

    #[test]
    fn synced_speechmatics_region_heals_before_persist_or_merge() {
        let legacy = Settings {
            speechmatics_region: "uk".into(),
            ..Settings::default()
        };
        let payload = SyncedSettingsPayload::from_settings(&legacy);
        assert_eq!(payload.speechmatics_region, "eu1");

        let mut target = Settings::default();
        let stale_payload = SyncedSettingsPayload {
            speechmatics_region: "au.rt.speechmatics.com".into(),
            ..SyncedSettingsPayload::from_settings(&Settings::default())
        };
        stale_payload.merge_into(&mut target);
        assert_eq!(target.speechmatics_region, "eu1");
    }

    #[test]
    fn default_live_transcript_max_delay_is_low_latency() {
        assert!((default_live_transcript_max_delay() - 0.7).abs() < f64::EPSILON);
        assert!((Settings::default().live_transcript_max_delay - 0.7).abs() < f64::EPSILON);
    }

    #[test]
    fn normalize_live_transcript_max_delay_accepts_two_values() {
        assert!((normalize_live_transcript_max_delay(0.7) - 0.7).abs() < f64::EPSILON);
        assert!((normalize_live_transcript_max_delay(2.0) - 2.0).abs() < f64::EPSILON);
        assert!((normalize_live_transcript_max_delay(1.8) - 2.0).abs() < f64::EPSILON);
        assert!((normalize_live_transcript_max_delay(0.5) - 0.7).abs() < f64::EPSILON);
    }

    #[test]
    fn normalises_known_values() {
        assert_eq!(normalize_live_caption_mode("standard"), "standard");
        assert_eq!(normalize_live_caption_mode("enhanced"), "enhanced");
    }

    #[test]
    fn normalises_case_insensitively() {
        assert_eq!(normalize_live_caption_mode("STANDARD"), "standard");
        assert_eq!(normalize_live_caption_mode("Enhanced"), "enhanced");
        assert_eq!(normalize_live_caption_mode("  standard  "), "standard");
    }

    #[test]
    fn unknown_values_fall_back_to_default() {
        assert_eq!(normalize_live_caption_mode(""), "enhanced");
        assert_eq!(normalize_live_caption_mode("  "), "enhanced");
        assert_eq!(normalize_live_caption_mode("balanced"), "enhanced");
        assert_eq!(normalize_live_caption_mode("fast"), "enhanced");
    }

    #[test]
    fn live_transcript_mode_default_is_speed() {
        // LUM-0244: the out-of-box preset is `speed` (0.7 s fixed), restoring
        // the hard-coded handshake the setting replaced; `accuracy` stays
        // selectable, not compiled-in for every install.
        assert_eq!(default_live_transcript_mode(), "speed");
        assert_eq!(Settings::default().live_transcript_mode, "speed");
    }

    #[test]
    fn live_transcript_mode_normalises_known_values() {
        assert_eq!(normalize_live_transcript_mode("speed"), "speed");
        assert_eq!(normalize_live_transcript_mode("BALANCED"), "balanced");
        assert_eq!(normalize_live_transcript_mode("  Accuracy  "), "accuracy");
        assert_eq!(normalize_live_transcript_mode("nonsense"), "speed");
        assert_eq!(normalize_live_transcript_mode(""), "speed");
    }

    #[test]
    fn live_transcript_mode_to_streamer_params_matches_speed_default() {
        // Speed preset reproduces the prior hard-coded handshake (0.7s fixed).
        // Don't change this without an explicit user-facing perf decision —
        // it's the "don't lose current speed" contract from the new setting.
        assert_eq!(
            live_transcript_mode_to_streamer_params("speed"),
            (0.7, "fixed")
        );
        assert_eq!(live_transcript_mode_to_streamer_params(""), (0.7, "fixed"));
        assert_eq!(
            live_transcript_mode_to_streamer_params("balanced"),
            (1.5, "fixed")
        );
        assert_eq!(
            live_transcript_mode_to_streamer_params("accuracy"),
            (3.0, "flexible")
        );
    }

    #[test]
    fn merge_into_normalises_payload_value() {
        let mut local = Settings::default();
        let remote = Settings {
            live_caption_mode: "ULTRA-FAST".into(),
            ..Settings::default()
        };
        let p = SyncedSettingsPayload::from_settings(&remote);
        p.merge_into(&mut local);
        assert_eq!(local.live_caption_mode, "enhanced");
    }
}

#[cfg(test)]
mod synced_settings_payload_tests {
    use super::*;

    #[test]
    fn merge_preserves_secrets_and_recordings_directory() {
        let mut local = Settings {
            speechmatics_api_key: Some("secret-key".into()),
            assembly_ai_api_key: Some("aai-secret".into()),
            personal_ai_provider: "anthropic".into(),
            openai_api_key: Some("synthetic-openai-secret".into()),
            anthropic_api_key: Some("synthetic-anthropic-secret".into()),
            anthropic_model: "local-model".into(),
            claude_code_enabled: true,
            claude_code_path: "/local/claude".into(),
            hf_token: Some("hf-secret".into()),
            recordings_directory: "/only/local".into(),
            theme: "midnight".into(),
            ..Settings::default()
        };

        let remote_like = Settings {
            theme: "daybreak".into(),
            live_transcript_mode: "balanced".into(),
            live_transcript_skip_to_live_enabled: true,
            speaker_match_threshold: 0.5,
            ..Settings::default()
        };

        let p = SyncedSettingsPayload::from_settings(&remote_like);
        p.merge_into(&mut local);

        assert_eq!(local.theme, "daybreak");
        assert_eq!(local.live_transcript_mode, "balanced");
        assert!(local.live_transcript_skip_to_live_enabled);
        assert!((local.speaker_match_threshold - 0.5).abs() < 0.001);
        assert_eq!(local.speechmatics_api_key.as_deref(), Some("secret-key"));
        assert_eq!(local.assembly_ai_api_key.as_deref(), Some("aai-secret"));
        assert_eq!(local.personal_ai_provider, "anthropic");
        assert_eq!(
            local.openai_api_key.as_deref(),
            Some("synthetic-openai-secret")
        );
        assert_eq!(
            local.anthropic_api_key.as_deref(),
            Some("synthetic-anthropic-secret")
        );
        assert_eq!(local.anthropic_model, "local-model");
        assert!(local.claude_code_enabled);
        assert_eq!(local.claude_code_path, "/local/claude");
        assert_eq!(local.hf_token.as_deref(), Some("hf-secret"));
        assert_eq!(local.recordings_directory, "/only/local");
    }

    #[test]
    fn personal_ai_settings_are_local_only_and_old_configs_still_load() {
        let settings = Settings {
            openai_api_key: Some("synthetic-openai-secret".into()),
            anthropic_api_key: Some("synthetic-anthropic-secret".into()),
            ..Settings::default()
        };
        let fields = [
            "personalAiProvider",
            "openaiApiKey",
            "openaiModel",
            "anthropicApiKey",
            "anthropicModel",
            "anthropicWorkspaceId",
            "claudeCodePath",
            "claudeCodeEnabled",
            "claudeCodeModel",
            "claudeCodeEffort",
            "openaiEffort",
            "chatgptPlanModel",
            "chatgptPlanEffort",
            "anthropicEffort",
        ];
        let synced = serde_json::to_value(SyncedSettingsPayload::from_settings(&settings)).unwrap();
        for field in fields {
            assert!(synced.get(field).is_none(), "{field} must remain local");
        }
        let mut legacy = serde_json::to_value(&settings).unwrap();
        for field in fields {
            legacy.as_object_mut().unwrap().remove(field);
        }
        let loaded: Settings = serde_json::from_value(legacy).unwrap();
        assert_eq!(loaded.personal_ai_provider, "assemblyai");
        assert_eq!(loaded.claude_code_path, "claude");
        assert!(!loaded.claude_code_enabled);
        assert!(loaded.claude_code_model.is_empty());
        assert!(loaded.claude_code_effort.is_empty());
        assert!(loaded.openai_effort.is_empty());
        assert!(loaded.anthropic_effort.is_empty());
        assert!(loaded.openai_api_key.is_none());
        assert!(loaded.anthropic_api_key.is_none());
    }

    #[test]
    fn synced_payload_includes_speaker_settings_keys() {
        let json =
            serde_json::to_string(&SyncedSettingsPayload::from_settings(&Settings::default()))
                .expect("serialize");
        assert!(json.contains("\"maxSpeakers\""));
        assert!(json.contains("\"speakerMatchThreshold\""));
        assert!(json.contains("\"summaryTemplate\""));
        assert!(json.contains("\"chatModel\""));
        assert!(json.contains("\"summaryOutputLanguage\""));
        assert!(json.contains("\"assemblyAiLlmGatewayModel\""));
    }

    #[test]
    fn synced_payload_stale_when_required_keys_missing() {
        let stale = r#"{"theme":"midnight","speakerMatchThreshold":0.82,"maxSpeakers":10}"#;
        assert!(super::synced_user_preferences_payload_stale(stale));
        let fresh =
            serde_json::to_string(&SyncedSettingsPayload::from_settings(&Settings::default()))
                .expect("serialize");
        assert!(!super::synced_user_preferences_payload_stale(&fresh));
    }

    #[test]
    fn merge_round_trips_max_speakers() {
        let local = Settings {
            max_speakers: 7,
            ..Settings::default()
        };
        let p = SyncedSettingsPayload::from_settings(&local);
        let json = serde_json::to_string(&p).expect("serialize");
        let pulled: SyncedSettingsPayload = serde_json::from_str(&json).expect("deserialize");
        let mut merged = Settings {
            max_speakers: 99,
            ..Settings::default()
        };
        pulled.merge_into(&mut merged);
        assert_eq!(merged.max_speakers, 7);
    }

    #[test]
    fn merge_round_trips_recap_template_and_chat_model() {
        let local = Settings {
            summary_template: "custom:abc".into(),
            chat_model: "gpt-5.2".into(),
            ..Settings::default()
        };
        let p = SyncedSettingsPayload::from_settings(&local);
        let json = serde_json::to_string(&p).expect("serialize");
        let pulled: SyncedSettingsPayload = serde_json::from_str(&json).expect("deserialize");
        let mut merged = Settings::default();
        pulled.merge_into(&mut merged);
        assert_eq!(merged.summary_template, "custom:abc");
        assert_eq!(merged.chat_model, "gpt-5.2");
    }
}
