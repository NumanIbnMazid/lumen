//! Local `transcript_document` row — compressed JSON snapshot of a meeting transcript
//! (brief 0015 phase 2 dual-write; phase 3 rebuilds relational tables from this document).
//!
//! Document schema v5 adds immutable presentation lineage beside revisable
//! acoustic turn membership (v4).
//! Schema v3 (LUM-0130) added bounded
//! provider-native lexical evidence for labelled-data calibration. v2 added
//! speaker aliases; v1/v2 documents parse through the same structs via serde
//! defaults.

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::ops::Deref;

use crate::live_transcript_buffer::TranscriptStreamEvidence;

use super::{
    document_codec, materialised_view, meeting_locally_purged_conn, meeting_row_exists_conn,
    DbError, DbHandle,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranscriptJson {
    pub schema: i32,
    pub speakers: Vec<TranscriptSpeakerJson>,
    pub segments: Vec<TranscriptSegmentJson>,
    pub metadata: TranscriptMetadataJson,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranscriptSpeakerJson {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_profile_id: Option<String>,
    pub match_source: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedding_b64: Option<String>,
    /// Opaque Speechmatics `speaker_identifiers` stashed for this diarized speaker
    /// while still anonymous. Carried across devices so naming the speaker on a
    /// secondary device (after pulling the transcript_document) can still wire up
    /// `voice_profile_identifier` rows for next-session enrollment. Omitted on the
    /// wire when empty so older client builds that don't know this field are
    /// unaffected.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_speechmatics_identifiers: Vec<String>,
    /// Schema v2: every label (`S{n}`, `lumen-{pid}`, `L{n}`, `M{n}`) that
    /// resolved to this speaker's cluster during the session. Forensic record
    /// of the engine's alias index; absent in v1 documents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
}

/// Current transcript document schema written by this build. Readers accept
/// any version ≥ 1 (fields degrade through serde defaults).
pub const TRANSCRIPT_DOC_SCHEMA: i32 = 5;

fn normalized_live_speaker_budget(configured_max_speakers: u32) -> usize {
    configured_max_speakers.clamp(2, 20) as usize
}

fn effective_live_speaker_budget() -> usize {
    let configured_max_speakers = crate::cloud::entitlements::trusted_config()
        .map(|c| c.max_speakers as u32)
        .unwrap_or_else(|| crate::ipc::settings::load_settings_from_disk().max_speakers);
    // `max_speakers` is the signed, dashboard-controlled product policy. Do
    // not shadow it with a second plan-name rule here: doing so silently
    // discarded valid local clusters at persistence time while the live engine
    // correctly continued up to the configured limit.
    normalized_live_speaker_budget(configured_max_speakers)
}

/// A manual/named speaker owns every diarization alias explicitly routed to
/// it. If an anonymous fork survives with one of those labels, keeping both
/// rows makes the speaker rail say the rename worked while transcript rows
/// still render the orphan as `Speaker N`. Collapse that contradiction at the
/// durable snapshot boundary; ambiguous aliases shared by named people are
/// deliberately left untouched.
fn manual_alias_redirects(
    speakers: &[super::SpeakerRow],
    aliases_by_speaker: &std::collections::HashMap<String, Vec<String>>,
) -> std::collections::HashMap<String, String> {
    let mut alias_owner = std::collections::HashMap::<String, String>::new();
    let mut ambiguous = std::collections::HashSet::<String>::new();

    for speaker in speakers {
        let authoritative = speaker
            .name
            .as_ref()
            .is_some_and(|name| !name.trim().is_empty())
            || speaker
                .voice_profile_id
                .as_ref()
                .is_some_and(|profile| !profile.trim().is_empty())
            || speaker.match_source == "manual";
        if !authoritative {
            continue;
        }
        for alias in aliases_by_speaker
            .get(&speaker.id)
            .into_iter()
            .flatten()
            .chain(std::iter::once(&speaker.label))
        {
            match alias_owner.get(alias) {
                Some(existing) if existing != &speaker.id => {
                    ambiguous.insert(alias.clone());
                }
                None => {
                    alias_owner.insert(alias.clone(), speaker.id.clone());
                }
                _ => {}
            }
        }
    }

    let mut redirects = std::collections::HashMap::new();
    for speaker in speakers {
        let anonymous = speaker
            .name
            .as_ref()
            .is_none_or(|name| name.trim().is_empty())
            && speaker
                .voice_profile_id
                .as_ref()
                .is_none_or(|profile| profile.trim().is_empty())
            && speaker.match_source != "manual";
        if !anonymous || ambiguous.contains(&speaker.label) {
            continue;
        }
        if let Some(owner) = alias_owner.get(&speaker.label) {
            if owner != &speaker.id {
                redirects.insert(speaker.id.clone(), owner.clone());
            }
        }
    }
    redirects
}

fn document_manual_alias_redirects(
    speakers: &[TranscriptSpeakerJson],
) -> std::collections::HashMap<String, String> {
    let mut alias_owner = std::collections::HashMap::<String, String>::new();
    let mut ambiguous = std::collections::HashSet::<String>::new();
    for speaker in speakers {
        let authoritative = speaker
            .name
            .as_ref()
            .is_some_and(|name| !name.trim().is_empty())
            || speaker
                .voice_profile_id
                .as_ref()
                .is_some_and(|profile| !profile.trim().is_empty())
            || speaker.match_source == "manual";
        if !authoritative {
            continue;
        }
        for alias in speaker
            .aliases
            .iter()
            .chain(std::iter::once(&speaker.label))
        {
            match alias_owner.get(alias) {
                Some(existing) if existing != &speaker.id => {
                    ambiguous.insert(alias.clone());
                }
                None => {
                    alias_owner.insert(alias.clone(), speaker.id.clone());
                }
                _ => {}
            }
        }
    }

    speakers
        .iter()
        .filter(|speaker| {
            speaker
                .name
                .as_ref()
                .is_none_or(|name| name.trim().is_empty())
                && speaker
                    .voice_profile_id
                    .as_ref()
                    .is_none_or(|profile| profile.trim().is_empty())
                && speaker.match_source != "manual"
                && !ambiguous.contains(&speaker.label)
        })
        .filter_map(|speaker| {
            alias_owner
                .get(&speaker.label)
                .filter(|owner| *owner != &speaker.id)
                .map(|owner| (speaker.id.clone(), owner.clone()))
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranscriptLexicalEvidenceJson {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranscriptSegmentJson {
    pub id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    /// Provider-rendered lexical units retained only for local calibration and
    /// claim-span verification. Empty on legacy and batch documents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lexical_evidence: Vec<TranscriptLexicalEvidenceJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_id: Option<String>,
    /// Acoustic turn membership, revisable by evidence-backed repair.
    #[serde(
        default,
        skip_serializing_if = "turn_key_is_absent_or_invalid",
        deserialize_with = "deserialize_turn_key",
        serialize_with = "serialize_turn_key"
    )]
    pub turn_key: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_presentation"
    )]
    pub presentation: Option<TranscriptPresentationJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_update_reason: Option<String>,
    /// Omitted in older on-disk blobs; materialised view falls back to `now_ms` when absent.
    #[serde(default)]
    pub created_at: Option<i64>,
    #[serde(default)]
    pub speaker_updated_at: Option<i64>,
}

pub fn is_valid_turn_key(value: &str) -> bool {
    value.len() == 37
        && value.starts_with("turn-")
        && value[5..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn validated_turn_key(value: Option<String>) -> Option<String> {
    value.filter(|key| is_valid_turn_key(key))
}

/// Immutable display lineage of a committed source and its acoustic descendants.
/// Offsets count UTF-8 bytes in the original source, never UTF-16 code units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TranscriptPresentationJson {
    pub turn_key: String,
    pub source_id: String,
    /// Original monotonic commit cursor; safe to compare in JavaScript.
    pub source_order: u64,
    pub source_bytes: u32,
    pub byte_start: u32,
    pub byte_end: u32,
}

impl TranscriptPresentationJson {
    pub fn is_valid(&self) -> bool {
        is_valid_turn_key(&self.turn_key)
            && self.source_id.len() == 36
            && uuid::Uuid::parse_str(&self.source_id)
                .is_ok_and(|id| id.to_string() == self.source_id)
            && (1..=9_007_199_254_740_991).contains(&self.source_order)
            && (1..=65_536).contains(&self.source_bytes)
            && self.byte_start < self.byte_end
            && self.byte_end <= self.source_bytes
    }

    pub fn for_source(turn_key: &str, source_id: &str, order: i64, text: &str) -> Option<Self> {
        let value = Self {
            turn_key: turn_key.to_owned(),
            source_id: source_id.to_owned(),
            source_order: u64::try_from(order).ok()?,
            source_bytes: u32::try_from(text.len()).ok()?,
            byte_start: 0,
            byte_end: u32::try_from(text.len()).ok()?,
        };
        value.is_valid().then_some(value)
    }

    pub fn partition(&self, text: &str, start: usize, end: usize) -> Option<Self> {
        if !self.is_valid()
            || text.len() != (self.byte_end - self.byte_start) as usize
            || start >= end
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
        {
            return None;
        }
        let mut child = self.clone();
        child.byte_start = self.byte_start.checked_add(u32::try_from(start).ok()?)?;
        child.byte_end = self.byte_start.checked_add(u32::try_from(end).ok()?)?;
        child.is_valid().then_some(child)
    }
}

fn deserialize_presentation<'de, D>(
    deserializer: D,
) -> Result<Option<TranscriptPresentationJson>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value::<TranscriptPresentationJson>(raw)
        .ok()
        .filter(TranscriptPresentationJson::is_valid))
}

/// Malformed optional lineage never removes the transcript itself.
pub fn validated_presentation(
    value: Option<TranscriptPresentationJson>,
    text: &str,
) -> Option<TranscriptPresentationJson> {
    value.filter(|value| {
        value.is_valid() && (value.byte_end - value.byte_start) as usize == text.len()
    })
}

pub fn presentation_from_sql(
    raw: Option<String>,
    text: &str,
) -> Option<TranscriptPresentationJson> {
    validated_presentation(
        raw.filter(|raw| raw.len() <= 512)
            .and_then(|raw| serde_json::from_str(&raw).ok()),
        text,
    )
}

/// A full snapshot must prove complete, non-overlapping source coverage. Delta
/// rows only prove their own range; their consumer joins them with prior rows.
pub(super) fn validated_document_presentations(
    segments: &[TranscriptSegmentJson],
) -> Vec<Option<TranscriptPresentationJson>> {
    use std::collections::{HashMap, HashSet};
    let mut values: Vec<_> = segments
        .iter()
        .map(|row| validated_presentation(row.presentation.clone(), &row.text))
        .collect();
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, value) in values.iter().enumerate() {
        if let Some(value) = value {
            groups
                .entry(value.source_id.clone())
                .or_default()
                .push(index);
        }
    }
    let mut orders: HashMap<u64, String> = HashMap::new();
    let mut invalid = HashSet::new();
    for (source, indices) in &mut groups {
        indices.sort_unstable_by_key(|index| values[*index].as_ref().unwrap().byte_start);
        let first = values[indices[0]].as_ref().unwrap();
        let mut frontier = 0;
        let mut ids = HashSet::new();
        let valid = indices.len() <= 512
            && segments[indices[0]].id == *source
            && indices.iter().all(|index| {
                let value = values[*index].as_ref().unwrap();
                let contiguous = value.turn_key == first.turn_key
                    && value.source_order == first.source_order
                    && value.source_bytes == first.source_bytes
                    && value.byte_start == frontier
                    && ids.insert(&segments[*index].id);
                frontier = value.byte_end;
                contiguous
            })
            && frontier == first.source_bytes;
        if !valid {
            invalid.insert(source.clone());
        }
        if let Some(previous) = orders.insert(first.source_order, source.clone()) {
            invalid.insert(previous);
            invalid.insert(source.clone());
        }
    }
    for value in &mut values {
        if value
            .as_ref()
            .is_some_and(|value| invalid.contains(&value.source_id))
        {
            *value = None;
        }
    }
    values
}

fn turn_key_is_absent_or_invalid(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|key| !is_valid_turn_key(key))
}

fn deserialize_turn_key<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(validated_turn_key(Option::<String>::deserialize(
        deserializer,
    )?))
}

fn serialize_turn_key<S>(value: &Option<String>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    value
        .as_deref()
        .filter(|key| is_valid_turn_key(key))
        .serialize(serializer)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranscriptMetadataJson {
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asr_duration_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Unit carried by `segments[].confidence`. Scores are provider-native and
    /// uncalibrated; this discriminator prevents a Speechmatics/Soniox 0–1
    /// score from being pooled with an ElevenLabs log probability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence_kind: Option<String>,
    /// Unit carried by `segments[].lexical_evidence[].score`. Kept separate
    /// from `confidence_kind`, whose values explicitly describe segment means.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lexical_evidence_score_kind: Option<String>,
    /// Session-level evidence for whether the live provider processed all
    /// audio sent to it. Kept distinct from lexical confidence: a transcript
    /// may contain highly confident words while still missing its tail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_evidence: Option<TranscriptStreamEvidence>,
}

fn confidence_kind_for_source(source: &str) -> Option<String> {
    match source.trim().to_ascii_lowercase().as_str() {
        "live_speechmatics" => Some("speechmatics_final_alternative_confidence_mean".to_string()),
        "live_soniox" => Some("soniox_final_token_confidence_mean".to_string()),
        "live_elevenlabs" => Some("elevenlabs_final_word_logprob_mean".to_string()),
        _ => None,
    }
}

fn lexical_evidence_score_kind_for_source(source: &str) -> Option<String> {
    match source.trim().to_ascii_lowercase().as_str() {
        "live_speechmatics" => Some("speechmatics_final_alternative_confidence".to_string()),
        "live_soniox" => Some("soniox_final_token_confidence".to_string()),
        "live_elevenlabs" => Some("elevenlabs_final_word_logprob".to_string()),
        _ => None,
    }
}

// `embedding_to_b64` removed (Phase 4b): speaker embeddings are no longer
// written into the transcript JSON document since the pyannote sidecar
// is gone.

fn build_json_from_conn(
    conn: &Connection,
    meeting_id: &str,
    source: &str,
) -> Result<Option<TranscriptJson>, DbError> {
    let segments = DbHandle::get_transcript_segments_conn(conn, meeting_id)?;
    let speakers = DbHandle::get_speakers_conn(conn, meeting_id)?;
    if segments.is_empty() && speakers.is_empty() {
        return Ok(None);
    }

    // F25: collect every speaker id we may need an embedding for (own-meeting speakers
    // plus orphan speakers referenced by segments) and fetch them all in one query.
    let mut all_speaker_ids: Vec<String> = speakers.iter().map(|s| s.id.clone()).collect();
    for t in &segments {
        if let Some(raw) = t
            .speaker_id
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            if !all_speaker_ids.iter().any(|id| id == raw) {
                all_speaker_ids.push(raw.to_string());
            }
        }
    }
    // Phase 4b (brief 0018): speaker embeddings are gone alongside the
    // pyannote sidecar. The encoded blob is always None now; this thunk
    // stays as `None` to keep the document JSON shape identical for
    // backward-compat with older snapshots that may still carry b64
    // embedding strings (they get ignored on read).
    let _ = all_speaker_ids;
    let embed_b64_for = |_id: &str| -> Option<String> { None };

    let mut speaker_json: Vec<TranscriptSpeakerJson> = Vec::with_capacity(speakers.len());
    for s in &speakers {
        let pending_ids =
            DbHandle::get_pending_speechmatics_identifiers_for_speaker_conn(conn, &s.id)
                .unwrap_or_default();
        let aliases = DbHandle::get_speaker_aliases_conn(conn, &s.id).unwrap_or_default();
        speaker_json.push(TranscriptSpeakerJson {
            id: s.id.clone(),
            label: s.label.clone(),
            name: s.name.clone(),
            voice_profile_id: s.voice_profile_id.clone(),
            match_source: s.match_source.clone(),
            created_at: s.created_at,
            updated_at: s.updated_at.unwrap_or(s.created_at),
            embedding_b64: embed_b64_for(&s.id),
            pending_speechmatics_identifiers: pending_ids,
            aliases,
        });
    }

    let mut seen_ids: std::collections::HashSet<String> =
        speaker_json.iter().map(|s| s.id.clone()).collect();
    for t in &segments {
        let Some(raw) = t
            .speaker_id
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if seen_ids.contains(raw) {
            continue;
        }
        seen_ids.insert(raw.to_string());
        if let Some(sp) = DbHandle::get_speaker_conn(conn, raw)? {
            if sp.meeting_id == meeting_id {
                let emb_b64 = embed_b64_for(&sp.id);
                let pending_ids =
                    DbHandle::get_pending_speechmatics_identifiers_for_speaker_conn(conn, &sp.id)
                        .unwrap_or_default();
                let aliases = DbHandle::get_speaker_aliases_conn(conn, &sp.id).unwrap_or_default();
                speaker_json.push(TranscriptSpeakerJson {
                    id: sp.id,
                    label: sp.label,
                    name: sp.name,
                    voice_profile_id: sp.voice_profile_id,
                    match_source: sp.match_source,
                    created_at: sp.created_at,
                    updated_at: sp.updated_at.unwrap_or(sp.created_at),
                    embedding_b64: emb_b64,
                    pending_speechmatics_identifiers: pending_ids,
                    aliases,
                });
            } else {
                speaker_json.push(TranscriptSpeakerJson {
                    id: raw.to_string(),
                    label: "Speaker".into(),
                    name: None,
                    voice_profile_id: None,
                    match_source: "unknown".into(),
                    created_at: t.created_at,
                    updated_at: t.created_at,
                    embedding_b64: None,
                    pending_speechmatics_identifiers: Vec::new(),
                    aliases: Vec::new(),
                });
            }
        } else {
            speaker_json.push(TranscriptSpeakerJson {
                id: raw.to_string(),
                label: "Speaker".into(),
                name: None,
                voice_profile_id: None,
                match_source: "unknown".into(),
                created_at: t.created_at,
                updated_at: t.created_at,
                embedding_b64: None,
                pending_speechmatics_identifiers: Vec::new(),
                aliases: Vec::new(),
            });
        }
    }

    let redirects = document_manual_alias_redirects(&speaker_json);
    speaker_json.retain(|speaker| !redirects.contains_key(&speaker.id));
    speaker_json.sort_by(|a, b| {
        a.label
            .to_lowercase()
            .cmp(&b.label.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut seg_json: Vec<TranscriptSegmentJson> = Vec::with_capacity(segments.len());
    let mut max_end_ms: i64 = 0;
    let mut first_lang: Option<String> = None;
    for t in &segments {
        max_end_ms = max_end_ms.max(t.end_ms);
        if first_lang.is_none() {
            first_lang = t.language.clone();
        }
        seg_json.push(TranscriptSegmentJson {
            presentation: validated_presentation(t.presentation.clone(), &t.text),
            id: t.id.clone(),
            start_ms: t.start_ms,
            end_ms: t.end_ms,
            text: t.text.clone(),
            language: t.language.clone(),
            confidence: t.confidence,
            lexical_evidence: Vec::new(),
            speaker_id: t
                .speaker_id
                .as_ref()
                .map(|id| redirects.get(id).cloned().unwrap_or_else(|| id.clone())),
            turn_key: validated_turn_key(t.turn_key.clone()),
            speaker_update_reason: t.speaker_update_reason.clone(),
            created_at: Some(t.created_at),
            speaker_updated_at: t.speaker_updated_at,
        });
    }

    Ok(Some(TranscriptJson {
        schema: TRANSCRIPT_DOC_SCHEMA,
        speakers: speaker_json,
        segments: seg_json,
        metadata: TranscriptMetadataJson {
            source: source.to_string(),
            asr_duration_ms: Some(max_end_ms),
            language: first_lang,
            confidence_kind: confidence_kind_for_source(source),
            lexical_evidence_score_kind: lexical_evidence_score_kind_for_source(source),
            stream_evidence: None,
        },
    }))
}

/// Build [`TranscriptJson`] from a live RAM buffer (recording finalize path).
pub(crate) fn transcript_json_from_live_buffer(
    buffer: &crate::live_transcript_buffer::LiveTranscriptBuffer,
    metadata_source: &str,
) -> Result<Option<TranscriptJson>, DbError> {
    transcript_json_from_live_buffer_with_budget(
        buffer,
        metadata_source,
        effective_live_speaker_budget(),
    )
}

/// LUM-0146. The speaker budget is a **display** policy, so it may decide what
/// the rail shows — it may never decide whether a line keeps the speaker the
/// engine gave it.
///
/// This used to drop every cluster past the budget from the document and then
/// null the `speaker_id` of every segment those clusters owned, re-creating
/// exactly the permanent-`Unknown` failure the comment below warns about.
/// Synthetic over-budget regression cases prove that rows attributed by
/// `local_first_window` retain their speaker after persistence.
///
/// Every evidence-bearing cluster is now persisted. The budget is recorded
/// rather than applied destructively: a cluster outside it is written as
/// `provisional`, which `meeting_visible_speaker_count_sql`,
/// `get_terminal_visible_speakers`, `useSpeakers` and `recap_safe_speaker_labels`
/// already exclude — so the rail, the session-list voice count and the summary
/// prompt are byte-for-byte unchanged, while the transcript row keeps a real,
/// groupable, correctable speaker id instead of a NULL. Post-meeting the rail
/// has no budget of its own, so persisting the decision is what keeps the saved
/// view identical to the live one.
pub(crate) fn transcript_json_from_live_buffer_with_budget(
    buffer: &crate::live_transcript_buffer::LiveTranscriptBuffer,
    metadata_source: &str,
    live_speaker_budget: usize,
) -> Result<Option<TranscriptJson>, DbError> {
    let (segments, lexical_evidence) = buffer.snapshot_segments_with_lexical_evidence();
    #[cfg(test)]
    AFTER_SEGMENT_SNAPSHOT.with(|hook| {
        let callback = hook.borrow_mut().take();
        if let Some(callback) = callback {
            callback();
        }
    });
    // Filtered snapshot: anonymous zero-segment ghost rows (proactive
    // partial/SpeakersResult creations, abandoned forks) must not be
    // persisted into SQLite or the synced transcript document.
    // Read without the live views' resting state: what is saved is what was saved before
    // that state existed, also when Stop saves before the last speaker pass came back
    // (LUM-0329).
    let rail_visible_ids: std::collections::HashSet<String> = buffer
        .snapshot_speakers_for_saving(live_speaker_budget)
        .into_iter()
        .map(|speaker| speaker.id)
        .collect();
    let mut speakers = buffer.snapshot_speakers_for_saving(usize::MAX);
    for speaker in &mut speakers {
        if rail_visible_ids.contains(&speaker.id) {
            continue;
        }
        // Defensive: the budget already protects these, so this branch should
        // be unreachable. A named or profile-linked identity must never be
        // demoted by a display cap.
        let has_identity = speaker.name.as_ref().is_some_and(|n| !n.trim().is_empty())
            || speaker
                .voice_profile_id
                .as_ref()
                .is_some_and(|p| !p.trim().is_empty())
            || speaker.match_source == "manual";
        if has_identity {
            continue;
        }
        speaker.match_source = "provisional".to_string();
    }
    // A weak local cluster stays hidden from the speaker rail via its
    // `provisional` source, but its turn boundary remains valuable evidence.
    // Persist both together: discarding the speaker while retaining its words
    // manufactured permanent null/`Identifying…` transcript rows.
    let aliases_by_speaker: std::collections::HashMap<String, Vec<String>> = speakers
        .iter()
        .map(|speaker| (speaker.id.clone(), buffer.aliases_for_speaker(&speaker.id)))
        .collect();
    let redirects = manual_alias_redirects(&speakers, &aliases_by_speaker);
    speakers.retain(|speaker| !redirects.contains_key(&speaker.id));
    // Referential integrity only: `speaker_id` must resolve to a row we are
    // about to write. After LUM-0146 the only way to miss this set is a
    // genuinely dangling cluster id (a merge that failed to rewrite its
    // segments), which is a defect worth seeing rather than a routine drop.
    let persisted_speaker_ids: std::collections::HashSet<String> =
        speakers.iter().map(|s| s.id.clone()).collect();
    if speakers.is_empty() && segments.is_empty() {
        return Ok(None);
    }
    speakers.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.label.cmp(&b.label))
    });

    let speaker_json: Vec<TranscriptSpeakerJson> = speakers
        .into_iter()
        .map(|s| {
            let pending = buffer.pending_identifiers_for_speaker(&s.id);
            let aliases = aliases_by_speaker.get(&s.id).cloned().unwrap_or_default();
            TranscriptSpeakerJson {
                id: s.id,
                label: s.label,
                name: s.name,
                voice_profile_id: s.voice_profile_id,
                match_source: s.match_source,
                created_at: s.created_at,
                updated_at: s.updated_at.unwrap_or(s.created_at),
                embedding_b64: None,
                pending_speechmatics_identifiers: pending,
                aliases,
            }
        })
        .collect();

    let mut seg_json: Vec<TranscriptSegmentJson> = Vec::with_capacity(segments.len());
    let mut max_end_ms: i64 = 0;
    let mut first_lang: Option<String> = None;
    let mut dangling_attributions = 0usize;
    for t in segments {
        max_end_ms = max_end_ms.max(t.end_ms);
        if first_lang.is_none() {
            first_lang = t.language.clone();
        }
        seg_json.push(TranscriptSegmentJson {
            presentation: validated_presentation(t.presentation.clone(), &t.text),
            id: t.id.clone(),
            start_ms: t.start_ms,
            end_ms: t.end_ms,
            text: t.text,
            language: t.language,
            confidence: t.confidence,
            lexical_evidence: lexical_evidence.get(&t.id).cloned().unwrap_or_default(),
            speaker_id: t.speaker_id.and_then(|id| {
                let canonical = redirects.get(&id).cloned().unwrap_or(id);
                if persisted_speaker_ids.contains(&canonical) {
                    Some(canonical)
                } else {
                    dangling_attributions += 1;
                    None
                }
            }),
            turn_key: validated_turn_key(t.turn_key),
            speaker_update_reason: t.speaker_update_reason,
            created_at: Some(t.created_at),
            speaker_updated_at: t.speaker_updated_at,
        });
    }
    if dangling_attributions > 0 {
        log::warn!(
            "[transcript-document] {} attributed segment(s) for {} referenced a speaker that no \
             longer exists in the engine and were persisted unattributed",
            dangling_attributions,
            buffer.meeting_id(),
        );
    }

    Ok(Some(TranscriptJson {
        schema: TRANSCRIPT_DOC_SCHEMA,
        speakers: speaker_json,
        segments: seg_json,
        metadata: TranscriptMetadataJson {
            source: metadata_source.to_string(),
            asr_duration_ms: Some(max_end_ms),
            language: first_lang,
            confidence_kind: confidence_kind_for_source(metadata_source),
            lexical_evidence_score_kind: lexical_evidence_score_kind_for_source(metadata_source),
            stream_evidence: Some(buffer.stream_evidence_snapshot()),
        },
    }))
}

/// Inside a pull transaction: apply remote `transcript_document` without
/// cloud enqueue (audit F1).
///
/// Uses [`crate::sync::conflict::classify_pull_merge`] to decide whether to
/// adopt the remote document, keep local, or escalate to `sync_conflict`.
/// The classifier reads the current local `(row_version, updated_at,
/// content_size)` so simultaneous edits on two devices don't silently
/// lose work — the loser is preserved as a `sync_conflict` row for the
/// resolution UI (Phase 6c).
pub(crate) fn apply_transcript_document_from_remote_pull_tx(
    tx: &Transaction<'_>,
    row: &crate::sync::TranscriptDocumentPushRow,
) -> Result<(), DbError> {
    if meeting_locally_purged_conn(tx, &row.meeting_id)? {
        return Ok(());
    }
    if !meeting_row_exists_conn(tx.deref(), &row.meeting_id)? {
        log::warn!(
            "transcript_document pull skipped: meeting {} not present locally",
            row.meeting_id
        );
        return Ok(());
    }

    // Read local (row_version, updated_at, content) for the comparator.
    let local: Option<(i64, i64, Vec<u8>)> = tx
        .query_row(
            "SELECT row_version, updated_at, content
             FROM transcript_document WHERE meeting_id = ?1",
            params![row.meeting_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let local_version = local.as_ref().map(|(v, _, _)| *v);
    let local_updated_at = local.as_ref().map(|(_, u, _)| *u);
    let content_equal = local
        .as_ref()
        .map(|(_, _, c)| {
            document_codec::transcript_blobs_semantically_equal(c.as_slice(), row.content.as_ref())
        })
        .unwrap_or(false);
    let decision = crate::sync::conflict::classify_pull_merge(
        local_version,
        local_updated_at,
        row.row_version,
        Some(row.updated_at),
        content_equal,
    );

    use crate::sync::conflict::PullMergeDecision;
    match decision {
        PullMergeDecision::Insert | PullMergeDecision::AcceptRemote => {
            adopt_transcript_document_from_remote_pull_tx(tx, row)?;
        }
        PullMergeDecision::KeepLocal => {
            log::info!(
                "transcript_document pull: keeping local for {} \
                 (local v{} > remote v{})",
                row.meeting_id,
                local_version.unwrap_or(0),
                row.row_version
            );
        }
        PullMergeDecision::Conflict => {
            if DbHandle::transcript_force_cloud_push_conn(tx.deref(), &row.meeting_id) {
                log::info!(
                    "transcript_document pull: keeping local for {} (force push pending)",
                    row.meeting_id
                );
                return Ok(());
            }
            if let Some((local_v, _local_at, local_blob)) = local.as_ref() {
                if crate::sync::conflict::try_suppress_recurring_transcript_conflict_conn(
                    tx.deref(),
                    &row.meeting_id,
                    *local_v,
                    local_blob,
                    row.row_version,
                    row.content.as_ref(),
                )? {
                    return Ok(());
                }
            }
            log::warn!(
                "transcript_document pull: concurrent edit conflict for {} \
                 at v{} — writing to sync_conflict for user resolution",
                row.meeting_id,
                row.row_version
            );
            if let Some((local_v, _local_at, local_blob)) = local {
                let now = super::now_ms();
                let _ = crate::sync::conflict::record_transcript_conflict(
                    tx.deref(),
                    &row.meeting_id,
                    local_v,
                    row.row_version,
                    &local_blob,
                    &row.content,
                    now,
                );
            }
        }
    }
    Ok(())
}

/// Materialises relational transcript tables from remote JSON, then stores the **remote gzip
/// bytes verbatim** so local `content` matches Turso (avoids re-gzip OCC loops at equal version).
/// Adopts a remote transcript body only where this device has none (LUM-0269).
///
/// Used for pre-containment unsealed bodies. Those rows are the one chance an
/// owner who reinstalled has of seeing an old meeting again, but they are also
/// plaintext on a server and possibly years stale, so they are allowed to fill
/// a hole and never to fill anything else. A meeting that already has a
/// transcript here — sealed, newer, or edited — keeps it untouched, and no
/// conflict is recorded, because there is no disagreement to resolve: this
/// device simply already knows better.
pub(crate) fn fill_transcript_document_if_absent_pull_tx(
    tx: &Transaction<'_>,
    row: &crate::sync::TranscriptDocumentPushRow,
) -> Result<(), DbError> {
    if meeting_locally_purged_conn(tx, &row.meeting_id)? {
        return Ok(());
    }
    if !meeting_row_exists_conn(tx.deref(), &row.meeting_id)? {
        return Ok(());
    }
    let local_has_body: bool = tx
        .query_row(
            "SELECT 1 FROM transcript_document
             WHERE meeting_id = ?1 AND deleted_at IS NULL AND LENGTH(content) > 0",
            params![row.meeting_id],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);
    if local_has_body {
        return Ok(());
    }
    log::info!(
        "transcript_document pull: recovering a pre-containment body for {} \
         (no local transcript existed)",
        row.meeting_id
    );
    adopt_transcript_document_from_remote_pull_tx(tx, row)
}

fn adopt_transcript_document_from_remote_pull_tx(
    tx: &Transaction<'_>,
    row: &crate::sync::TranscriptDocumentPushRow,
) -> Result<(), DbError> {
    let json = document_codec::gunzip_json_bytes(&row.content).map_err(DbError::Io)?;
    let doc: TranscriptJson = serde_json::from_slice(&json)?;
    materialised_view::apply_transcript_document_in_transaction(tx, &row.meeting_id, &doc)?;
    overwrite_transcript_document_from_remote_tx(tx, row)?;
    clear_transcript_document_push_queue_tx(tx, &row.meeting_id)?;
    if let Ok(Some(uid)) =
        super::resolve_replicated_user_id_for_meeting_conn(tx.deref(), &row.meeting_id)
    {
        tx.execute(
            "UPDATE transcript_document SET user_id = ?1
             WHERE meeting_id = ?2
               AND (user_id IS NULL OR TRIM(COALESCE(user_id, '')) = '')",
            params![uid, row.meeting_id],
        )?;
    }
    Ok(())
}

pub(crate) fn overwrite_transcript_document_from_remote_tx(
    tx: &Transaction<'_>,
    row: &crate::sync::TranscriptDocumentPushRow,
) -> Result<(), DbError> {
    tx.execute(
        "UPDATE transcript_document SET
            content = ?1,
            content_size = ?2,
            segment_count = ?3,
            doc_schema = ?4,
            row_version = ?5,
            user_id = COALESCE(?6, user_id),
            updated_at = ?7,
            deleted_at = ?8,
            model = COALESCE(?9, model)
         WHERE meeting_id = ?10",
        params![
            row.content.as_ref(),
            row.content_size,
            row.segment_count,
            row.doc_schema,
            row.row_version,
            row.user_id,
            row.updated_at,
            row.deleted_at,
            row.model,
            row.meeting_id,
        ],
    )?;
    Ok(())
}

pub(crate) fn clear_transcript_document_push_queue_tx(
    tx: &Transaction<'_>,
    meeting_id: &str,
) -> Result<(), DbError> {
    tx.execute(
        "DELETE FROM sync_state
         WHERE table_name = 'transcript_document' AND row_id = ?1",
        params![meeting_id],
    )?;
    Ok(())
}

/// Writes transcript gzip bytes and `row_version` without re-serialising JSON (used after conflict
/// resolution / ledger auto-heal so local bytes match what we push or keep).
pub(crate) fn align_transcript_document_bytes_conn(
    conn: &Connection,
    meeting_id: &str,
    blob: &[u8],
    row_version: i64,
) -> Result<(), DbError> {
    let content_size = i64::try_from(blob.len()).unwrap_or(i64::MAX);
    conn.execute(
        "UPDATE transcript_document SET content = ?1, content_size = ?2, row_version = ?3
         WHERE meeting_id = ?4",
        params![blob, content_size, row_version, meeting_id],
    )?;
    Ok(())
}

/// True when any speaker in `doc` still carries a Speechmatics speaker print.
///
/// Cheap pre-check so the common (clean) case never pays for a clone.
pub(crate) fn doc_carries_vendor_speaker_prints(doc: &TranscriptJson) -> bool {
    doc.speakers
        .iter()
        .any(|s| !s.pending_speechmatics_identifiers.is_empty())
}

/// Drops every Speechmatics speaker print from `doc`, returning how many were removed.
///
/// `pending_speechmatics_identifiers` is `skip_serializing_if = "Vec::is_empty"`, so clearing
/// the vector removes the key from the JSON entirely rather than emitting `[]`.
pub(crate) fn strip_vendor_speaker_prints(doc: &mut TranscriptJson) -> usize {
    let mut removed = 0usize;
    for speaker in &mut doc.speakers {
        removed += speaker.pending_speechmatics_identifiers.len();
        speaker.pending_speechmatics_identifiers.clear();
    }
    removed
}

/// Upserts the gzip JSON blob for `meeting_id` from `doc` (no relational writes).
///
/// **LUM-0159 — biometric egress choke point.** Every write path that persists a transcript
/// document funnels through here, and this row is *also* the verbatim cloud sync payload:
/// `sync::push_tick` reads `content` and `sync::turso::upsert_transcript_document_remote` binds
/// those exact bytes as a BLOB. The blob is gzip, **not** encrypted, so anything serialised here
/// is readable by whoever holds the Turso replica.
///
/// A Speechmatics `speaker_identifier` is a ~1.1 KB per-speaker voice-derived template that
/// re-identifies that person when replayed into a later job — i.e. biometric data under GDPR
/// Art. 4(14)/Art. 9, and the same class of value that `db::voice_profile_identifier_row_for_cloud_push`
/// already fails closed on (LUM-0145/0155). Carrying it in the document routed straight around
/// that gate and made the pinned consent sentence *"Voices of other people in your meetings are
/// never synced to the cloud"* (`VOICEPRINT_CONSENT_TEXT_V1`) false.
///
/// So the template is stripped at serialisation. It stays in the **local, unsynced**
/// `speaker.pending_speechmatics_identifiers` column, which is what the same-device
/// next-session enrolment path actually reads — the relational rebuild in
/// `super::materialised_view` preserves that column when the document omits it. Nothing local
/// is lost; nothing biometric leaves.
///
/// Consistent with `db::identifier_egress_is_sealed`: narrow the code to the copy rather than
/// widen the copy to the code, so no user is owed a re-ask.
pub(crate) fn upsert_transcript_document_row(
    conn: &Connection,
    meeting_id: &str,
    doc: &TranscriptJson,
) -> Result<(), DbError> {
    let scrubbed;
    let doc = if doc_carries_vendor_speaker_prints(doc) {
        let mut copy = doc.clone();
        let removed = strip_vendor_speaker_prints(&mut copy);
        log::debug!(
            "[privacy] transcript_document {meeting_id}: withheld {removed} vendor speaker print(s) from the synced document"
        );
        scrubbed = copy;
        &scrubbed
    } else {
        doc
    };

    let json = serde_json::to_vec(doc)?;
    let content_size = json.len() as i64;
    let segment_count = doc.segments.len() as i64;
    let gz = document_codec::gzip_json_bytes(&json).map_err(DbError::Io)?;

    let now = super::now_ms();

    let user_id = super::resolve_replicated_user_id_for_meeting_conn(conn, meeting_id)?;

    let existing: Option<(i64, i64)> = conn
        .query_row(
            "SELECT created_at, row_version FROM transcript_document WHERE meeting_id = ?1",
            params![meeting_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    let model = Some(doc.metadata.source.as_str());
    if let Some((_created_at, _rv)) = existing {
        conn.execute(
            "UPDATE transcript_document
             SET content = ?1,
                 content_size = ?2,
                 segment_count = ?3,
                 doc_schema = ?4,
                 row_version = row_version + 1,
                 user_id = ?5,
                 updated_at = ?6,
                 deleted_at = NULL,
                 model = ?7
             WHERE meeting_id = ?8",
            params![
                gz,
                content_size,
                segment_count,
                doc.schema,
                user_id,
                now,
                model,
                meeting_id
            ],
        )?;
    } else {
        conn.execute(
            "INSERT INTO transcript_document (
                meeting_id, content, content_size, segment_count,
                doc_schema, row_version, user_id, updated_at, deleted_at, created_at, model
            ) VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7, NULL, ?8, ?9)",
            params![
                meeting_id,
                gz,
                content_size,
                segment_count,
                doc.schema,
                user_id,
                now,
                now,
                model,
            ],
        )?;
    }
    Ok(())
}

impl DbHandle {
    /// Replaces `transcript_segment` / `speaker` / `speaker_embedding` for `meeting_id` from
    /// `doc`, refreshes FTS, and upserts `transcript_document` (brief 0015 phase 3).
    ///
    /// When `enqueue_cloud` is true, queues `transcript_document` for Turso push (brief 0015 phase 4).
    pub fn apply_transcript_document_with_rebuild(
        &self,
        meeting_id: &str,
        doc: &TranscriptJson,
    ) -> Result<(), DbError> {
        self.apply_transcript_document_with_rebuild_inner(meeting_id, doc, true)
    }

    fn apply_transcript_document_with_rebuild_inner(
        &self,
        meeting_id: &str,
        doc: &TranscriptJson,
        enqueue_cloud: bool,
    ) -> Result<(), DbError> {
        // F22: keep the mutex held across both the transaction commit and the
        // cloud-push enqueue. The enqueue runs *inside* the same transaction so
        // a concurrent writer cannot squeeze a stale document between commit
        // and enqueue.
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        materialised_view::apply_transcript_document_in_transaction(&tx, meeting_id, doc)?;
        if enqueue_cloud {
            let now = super::now_ms();
            tx.execute(
                "UPDATE meeting SET updated_at = ?1 WHERE id = ?2",
                params![now, meeting_id],
            )?;
            DbHandle::sync_enqueue_row_push_conn(
                tx.deref(),
                crate::sync::SyncPushTable::Meeting,
                meeting_id,
            )?;
            DbHandle::sync_enqueue_row_push_conn(
                tx.deref(),
                crate::sync::SyncPushTable::TranscriptDocument,
                meeting_id,
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Reads `transcript_document` for Turso upsert (`sync_state.row_id` is `meeting_id`).
    pub fn transcript_document_row_for_cloud_push(
        &self,
        meeting_id: &str,
    ) -> Result<Option<crate::sync::TranscriptDocumentPushRow>, DbError> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT meeting_id, content, content_size, segment_count, doc_schema, row_version, \
                 user_id, updated_at, deleted_at, created_at, model \
                 FROM transcript_document WHERE meeting_id = ?1",
                params![meeting_id],
                |r| {
                    Ok(crate::sync::TranscriptDocumentPushRow {
                        meeting_id: r.get(0)?,
                        content: std::sync::Arc::<[u8]>::from(r.get::<_, Vec<u8>>(1)?),
                        content_size: r.get(2)?,
                        segment_count: r.get(3)?,
                        doc_schema: r.get(4)?,
                        row_version: r.get(5)?,
                        user_id: r.get(6)?,
                        updated_at: r.get(7)?,
                        deleted_at: r.get(8)?,
                        created_at: r.get(9)?,
                        model: r.get(10)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Snapshot relational transcript into JSON and rebuild tables + document from that snapshot.
    pub fn sync_transcript_document_snapshot(
        &self,
        meeting_id: &str,
        metadata_source: &str,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        Self::sync_transcript_document_snapshot_tx(&tx, meeting_id, metadata_source)?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn sync_transcript_document_snapshot_tx(
        tx: &Transaction<'_>,
        meeting_id: &str,
        metadata_source: &str,
    ) -> Result<(), DbError> {
        let stream_evidence = Self::transcript_document_stream_evidence_conn(tx, meeting_id)?;
        let lexical_evidence = Self::transcript_document_lexical_evidence_conn(tx, meeting_id)?;
        let Some(mut doc) = build_json_from_conn(tx, meeting_id, metadata_source)? else {
            // Relational transcript is empty but a stale `transcript_document` row can remain
            // (e.g. early-returned empty applies before brief 0015 hygiene). Drop it so cloud
            // snapshot / diagnostics never show a non-empty blob over an empty meeting.
            tx.execute(
                "DELETE FROM sync_state WHERE table_name = 'transcript_document' AND row_id = ?1",
                params![meeting_id],
            )?;
            tx.execute(
                "DELETE FROM transcript_document WHERE meeting_id = ?1",
                params![meeting_id],
            )?;
            return Ok(());
        };
        doc.metadata.stream_evidence = stream_evidence;
        for segment in &mut doc.segments {
            let Some((start_ms, end_ms, text, evidence)) = lexical_evidence.get(&segment.id) else {
                continue;
            };
            if *start_ms == segment.start_ms && *end_ms == segment.end_ms && text == &segment.text {
                segment.lexical_evidence = evidence.clone();
            }
        }
        materialised_view::apply_transcript_document_in_transaction(tx, meeting_id, &doc)?;
        let now = super::now_ms();
        tx.execute(
            "UPDATE meeting SET updated_at = ?1 WHERE id = ?2",
            params![now, meeting_id],
        )?;
        Self::sync_enqueue_row_push_conn(tx, crate::sync::SyncPushTable::Meeting, meeting_id)?;
        Self::sync_enqueue_row_push_conn(
            tx,
            crate::sync::SyncPushTable::TranscriptDocument,
            meeting_id,
        )?;
        Ok(())
    }

    pub(crate) fn transcript_document_stream_evidence(
        &self,
        meeting_id: &str,
    ) -> Result<Option<TranscriptStreamEvidence>, DbError> {
        let conn = self.conn.lock().unwrap();
        Self::transcript_document_stream_evidence_conn(&conn, meeting_id)
    }

    fn transcript_document_stream_evidence_conn(
        conn: &Connection,
        meeting_id: &str,
    ) -> Result<Option<TranscriptStreamEvidence>, DbError> {
        let blob: Option<Vec<u8>> = conn
            .query_row(
                "SELECT content FROM transcript_document WHERE meeting_id = ?1",
                params![meeting_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(gz) = blob else {
            return Ok(None);
        };
        let json = match document_codec::gunzip_json_bytes(&gz) {
            Ok(json) => json,
            Err(error) => {
                log::warn!(
                    "could not preserve transcript stream evidence for {meeting_id}: {error}"
                );
                return Ok(None);
            }
        };
        let doc: TranscriptJson = match serde_json::from_slice(&json) {
            Ok(doc) => doc,
            Err(error) => {
                log::warn!("could not parse transcript stream evidence for {meeting_id}: {error}");
                return Ok(None);
            }
        };
        Ok(doc.metadata.stream_evidence)
    }

    #[expect(
        clippy::type_complexity,
        reason = "the lookup value mirrors the persisted transcript segment document shape"
    )]
    fn transcript_document_lexical_evidence_conn(
        conn: &Connection,
        meeting_id: &str,
    ) -> Result<
        std::collections::HashMap<String, (i64, i64, String, Vec<TranscriptLexicalEvidenceJson>)>,
        DbError,
    > {
        let blob: Option<Vec<u8>> = conn
            .query_row(
                "SELECT content FROM transcript_document WHERE meeting_id = ?1",
                params![meeting_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(gz) = blob else {
            return Ok(std::collections::HashMap::new());
        };
        let json = match document_codec::gunzip_json_bytes(&gz) {
            Ok(json) => json,
            Err(error) => {
                log::warn!(
                    "could not preserve transcript lexical evidence for {meeting_id}: {error}"
                );
                return Ok(std::collections::HashMap::new());
            }
        };
        let doc: TranscriptJson = match serde_json::from_slice(&json) {
            Ok(doc) => doc,
            Err(error) => {
                log::warn!("could not parse transcript lexical evidence for {meeting_id}: {error}");
                return Ok(std::collections::HashMap::new());
            }
        };
        Ok(doc
            .segments
            .into_iter()
            .filter(|segment| !segment.lexical_evidence.is_empty())
            .map(|segment| {
                (
                    segment.id,
                    (
                        segment.start_ms,
                        segment.end_ms,
                        segment.text,
                        segment.lexical_evidence,
                    ),
                )
            })
            .collect())
    }

    /// Current transcript provenance, used when a later metadata-only rebuild
    /// must not erase the live vendor cohort needed to interpret confidence.
    pub(crate) fn transcript_document_source(
        &self,
        meeting_id: &str,
    ) -> Result<Option<String>, DbError> {
        let conn = self.conn.lock().unwrap();
        let source: Option<Option<String>> = conn
            .query_row(
                "SELECT model FROM transcript_document WHERE meeting_id = ?1",
                params![meeting_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(source.flatten())
    }

    /// Read + decompress + parse (for tests and future IPC); returns `None` when no row.
    #[cfg(test)]
    pub(crate) fn test_read_transcript_document_json(
        &self,
        meeting_id: &str,
    ) -> Result<Option<TranscriptJson>, DbError> {
        let conn = self.conn.lock().unwrap();
        let blob: Option<Vec<u8>> = conn
            .query_row(
                "SELECT content FROM transcript_document WHERE meeting_id = ?1",
                params![meeting_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(gz) = blob else {
            return Ok(None);
        };
        let json = document_codec::gunzip_json_bytes(&gz).map_err(DbError::Io)?;
        Ok(Some(serde_json::from_slice(&json)?))
    }

    /// Writes `doc` verbatim, **bypassing the LUM-0159 speaker-print strip**, to reproduce a
    /// blob written by a build that predates that guard. Only a pre-existing row is updated —
    /// this never invents a document.
    #[cfg(test)]
    pub(crate) fn test_write_unscrubbed_transcript_document(
        &self,
        meeting_id: &str,
        doc: &TranscriptJson,
    ) -> Result<(), DbError> {
        let json = serde_json::to_vec(doc)?;
        let gz = document_codec::gzip_json_bytes(&json).map_err(DbError::Io)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE transcript_document SET content = ?1, content_size = ?2 WHERE meeting_id = ?3",
            params![gz, json.len() as i64, meeting_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    // One-shot and local to the saving thread, so a test can schedule a buffer
    // repair at this read boundary without affecting parallel document tests.
    static AFTER_SEGMENT_SNAPSHOT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        std::cell::RefCell::new(None);
}

#[cfg(test)]
mod tests {
    use super::{
        confidence_kind_for_source, document_manual_alias_redirects,
        lexical_evidence_score_kind_for_source, manual_alias_redirects,
        normalized_live_speaker_budget, transcript_json_from_live_buffer,
        transcript_json_from_live_buffer_with_budget, TranscriptSegmentJson, TRANSCRIPT_DOC_SCHEMA,
    };
    use crate::db::SpeakerRow;
    use crate::live_transcript_buffer::{LiveTranscriptBuffer, LocalRangeEvidence, TurnEvidence};
    use std::collections::HashMap;

    fn late_boundary_buffer(
        meeting: &str,
    ) -> (
        LiveTranscriptBuffer,
        crate::db::TranscriptSegmentRow,
        Vec<super::TranscriptLexicalEvidenceJson>,
        [String; 2],
    ) {
        let buffer = LiveTranscriptBuffer::new(meeting.into());
        buffer.set_local_first(true);
        buffer.begin_vendor_epoch("elevenlabs");
        let mut first_voice = vec![0.0; 256];
        first_voice[0] = 1.0;
        let mut second_voice = vec![0.0; 256];
        second_voice[1] = 1.0;
        let owners = [
            buffer.assign_turn_acoustically(&first_voice).unwrap(),
            buffer.originate_pending_voice(&second_voice).unwrap(),
        ];
        assert_ne!(owners[0], owners[1]);
        let lexical = vec![
            super::TranscriptLexicalEvidenceJson {
                text: "Alpha".into(),
                start_ms: 0,
                end_ms: 1_800,
                score: Some(0.91),
            },
            super::TranscriptLexicalEvidenceJson {
                text: "bêta".into(),
                start_ms: 2_000,
                end_ms: 3_800,
                score: None,
            },
        ];
        let (source, _) = buffer.push_final_segment_with_lexical_evidence(
            0,
            4_000,
            "“Alpha,”  bêta!".into(),
            Some("en".into()),
            Some(0.83),
            None,
            lexical.clone(),
        );
        buffer.record_local_speaker_segment(0, 2_000, owners[0].clone());
        buffer.record_local_speaker_segment(2_000, 4_000, owners[1].clone());
        (buffer, source, lexical, owners)
    }

    #[test]
    fn late_boundary_save_raced_with_repair_keeps_one_complete_generation() {
        let meeting = "synthetic-save-race";
        let (buffer, source, lexical, _) = late_boundary_buffer(meeting);
        let buffer = std::sync::Arc::new(buffer);
        let writer = std::sync::Arc::clone(&buffer);
        super::AFTER_SEGMENT_SNAPSHOT.with(|hook| {
            assert!(hook.borrow().is_none());
            *hook.borrow_mut() = Some(Box::new(move || {
                let repair = writer.repair_late_acoustic_boundaries();
                assert_eq!(repair.added_rows, 1);
            }));
        });
        let document = transcript_json_from_live_buffer(&buffer, "live_elevenlabs")
            .unwrap()
            .unwrap();
        assert_eq!(
            buffer.snapshot_segments().len(),
            2,
            "repair occurred during save"
        );
        assert_eq!(
            document.segments.len(),
            1,
            "save captured the source before repair"
        );
        assert_eq!(document.segments[0].id, source.id);
        assert_eq!(document.segments[0].text, source.text);
        assert_eq!(document.segments[0].lexical_evidence, lexical);
        assert_eq!(document.segments[0].turn_key, source.turn_key);

        let db = crate::db::DbHandle::open_in_memory().unwrap();
        db.insert_meeting(meeting).unwrap();
        db.apply_transcript_document_with_rebuild(meeting, &document)
            .unwrap();
        let reloaded = db
            .test_read_transcript_document_json(meeting)
            .unwrap()
            .unwrap();
        assert_eq!(reloaded.segments[0].text, source.text);
        assert_eq!(reloaded.segments[0].lexical_evidence, lexical);
    }

    #[test]
    fn late_boundary_save_reload_and_rebuild_conserve_text_evidence_and_owners() {
        let meeting = "synthetic-repaired-save";
        let (buffer, source, lexical, owners) = late_boundary_buffer(meeting);
        let repair = buffer.repair_late_acoustic_boundaries();
        assert_eq!(repair.added_rows, 1);
        let expected = buffer.snapshot_segments();
        let db = crate::db::DbHandle::open_in_memory().unwrap();
        db.insert_meeting(meeting).unwrap();
        db.flush_live_transcript_buffer_with_source(meeting, &buffer, "live_elevenlabs")
            .unwrap();
        for rebuild in [false, true] {
            if rebuild {
                db.sync_transcript_document_snapshot(meeting, "live_elevenlabs")
                    .unwrap();
            }
            let document = db
                .test_read_transcript_document_json(meeting)
                .unwrap()
                .unwrap();
            assert_eq!(document.segments.len(), 2);
            assert_eq!(document.segments[0].id, source.id);
            assert_eq!(
                document
                    .segments
                    .iter()
                    .map(|row| row.text.as_str())
                    .collect::<String>(),
                source.text
            );
            assert_eq!(
                document
                    .segments
                    .iter()
                    .flat_map(|row| row.lexical_evidence.clone())
                    .collect::<Vec<_>>(),
                lexical
            );
            assert_ne!(document.segments[0].turn_key, document.segments[1].turn_key);
            for (index, row) in document.segments.iter().enumerate() {
                assert_eq!(row.id, expected[index].id);
                assert_eq!(row.speaker_id.as_deref(), Some(owners[index].as_str()));
                assert_eq!(row.turn_key, expected[index].turn_key);
                assert_eq!(row.presentation, expected[index].presentation);
                assert_eq!(row.start_ms, expected[index].start_ms);
                assert_eq!(row.end_ms, expected[index].end_ms);
                assert_eq!(row.text, expected[index].text);
                assert_eq!(row.language.as_deref(), Some("en"));
                assert_eq!(row.confidence, Some(0.83));
            }
            let relational = db.get_transcript_segments(meeting).unwrap();
            let delta = db
                .get_transcript_segments_since(meeting, source.created_at)
                .unwrap();
            assert_eq!(delta.len(), 2);
            for (row, expected) in relational.iter().zip(&expected) {
                assert_eq!(row.presentation, expected.presentation);
            }
            for row in delta {
                assert_eq!(
                    row.presentation,
                    expected
                        .iter()
                        .find(|value| value.id == row.id)
                        .unwrap()
                        .presentation
                );
            }
        }
    }

    #[test]
    fn presentation_lineage_rejects_malformed_metadata_without_losing_legacy_text() {
        let lineage = super::TranscriptPresentationJson::for_source(
            "turn-0123456789abcdef0123456789abcdef",
            "01234567-89ab-4cde-8f01-23456789abcd",
            1,
            "Héllo",
        )
        .unwrap();
        let valid = serde_json::to_value(&lineage).unwrap();
        for (field, value) in [
            ("turn_key", serde_json::json!("turn-bad")),
            ("source_id", serde_json::json!("private-name")),
            ("source_order", serde_json::json!(0)),
            ("source_order", serde_json::json!(9_007_199_254_740_992u64)),
            ("source_order", serde_json::json!(1.5)),
            ("source_bytes", serde_json::json!(65_537)),
            ("byte_start", serde_json::json!(6)),
            ("byte_end", serde_json::json!(7)),
            ("unexpected", serde_json::json!(true)),
        ] {
            let mut bad = valid.clone();
            bad[field] = value;
            let segment: TranscriptSegmentJson = serde_json::from_value(serde_json::json!({
                "id":"legacy", "start_ms":0, "end_ms":100, "text":"Héllo", "presentation":bad,
            }))
            .unwrap();
            assert!(segment.presentation.is_none(), "{field}");
            assert_eq!(segment.text, "Héllo");
        }
        assert!(super::validated_presentation(Some(lineage.clone()), "short").is_none());
        assert!(
            lineage.partition("Héllo", 0, 2).is_none(),
            "cannot split a UTF-8 code point"
        );
        let tail = lineage.partition("Héllo", 1, 6).unwrap();
        let second = tail.partition("éllo", 2, 5).unwrap();
        assert_eq!((second.byte_start, second.byte_end), (3, 6));
        assert_eq!(second.source_id, lineage.source_id);
        assert!(super::TranscriptPresentationJson::for_source(
            &lineage.turn_key,
            &lineage.source_id,
            1,
            &"x".repeat(65_537)
        )
        .is_none());
    }

    #[test]
    fn presentation_lineage_full_document_refuses_missing_overlap_and_conflicting_children() {
        let meeting = "synthetic-lineage-invalid";
        let (buffer, _, _, _) = late_boundary_buffer(meeting);
        buffer.repair_late_acoustic_boundaries();
        let original = transcript_json_from_live_buffer(&buffer, "live_elevenlabs")
            .unwrap()
            .unwrap();
        assert!(super::validated_document_presentations(&original.segments)
            .iter()
            .all(Option::is_some));
        for case in ["missing", "overlap", "key", "order", "total", "length"] {
            let mut doc = original.clone();
            match case {
                "missing" => {
                    doc.segments.pop();
                }
                "overlap" => {
                    let value = doc.segments[1].presentation.as_mut().unwrap();
                    value.byte_start -= 1;
                }
                "key" => {
                    doc.segments[1].presentation.as_mut().unwrap().turn_key =
                        "turn-ffffffffffffffffffffffffffffffff".into();
                }
                "order" => {
                    doc.segments[1].presentation.as_mut().unwrap().source_order += 1;
                }
                "total" => {
                    doc.segments[1].presentation.as_mut().unwrap().source_bytes += 1;
                }
                "length" => {
                    doc.segments[1].text.push('!');
                }
                _ => unreachable!(),
            }
            let db = crate::db::DbHandle::open_in_memory().unwrap();
            db.insert_meeting(meeting).unwrap();
            db.apply_transcript_document_with_rebuild(meeting, &doc)
                .unwrap();
            let rows = db.get_transcript_segments(meeting).unwrap();
            assert_eq!(rows.len(), doc.segments.len());
            assert!(rows.iter().all(|row| row.presentation.is_none()), "{case}");
            assert_eq!(
                rows.iter().map(|row| row.text.as_str()).collect::<String>(),
                doc.segments
                    .iter()
                    .map(|row| row.text.as_str())
                    .collect::<String>()
            );
            assert!(db
                .test_read_transcript_document_json(meeting)
                .unwrap()
                .unwrap()
                .segments
                .iter()
                .all(|row| row.presentation.is_none()));
        }
    }

    #[test]
    fn presentation_lineage_manual_text_edit_invalidates_the_entire_turn() {
        let meeting = "synthetic-lineage-edit";
        let (buffer, _, _, _) = late_boundary_buffer(meeting);
        buffer.repair_late_acoustic_boundaries();
        let db = crate::db::DbHandle::open_in_memory().unwrap();
        db.insert_meeting(meeting).unwrap();
        db.flush_live_transcript_buffer_with_source(meeting, &buffer, "live_elevenlabs")
            .unwrap();
        let before = db.get_transcript_segments(meeting).unwrap();
        assert_eq!(before.len(), 2);
        assert!(before.iter().all(|row| row.presentation.is_some()));
        let cursor = before
            .iter()
            .filter_map(|row| row.speaker_updated_at)
            .max()
            .unwrap();
        // Same byte length is still an explicit edit of the source text.
        let edit = "x".repeat(before[0].text.len());
        db.edit_transcript_segment_text(meeting, before[0].start_ms, before[0].end_ms, &edit)
            .unwrap();
        let after = db.get_transcript_segments(meeting).unwrap();
        assert_eq!(after[0].text, edit);
        assert_eq!(after[1].text, before[1].text);
        assert!(after.iter().all(|row| row.presentation.is_none()));
        let delta = db.get_transcript_segments_since(meeting, cursor).unwrap();
        assert_eq!(
            delta.len(),
            2,
            "invalidation reaches children outside the edited span"
        );
        assert!(delta.iter().all(|row| row.presentation.is_none()));
        assert!(db
            .test_read_transcript_document_json(meeting)
            .unwrap()
            .unwrap()
            .segments
            .iter()
            .all(|row| row.presentation.is_none()));
    }

    #[test]
    fn presentation_lineage_text_edit_rolls_back_rows_and_document_on_abort() {
        for stage in ["text", "document"] {
            let meeting = "synthetic-lineage-rollback";
            let (buffer, _, _, _) = late_boundary_buffer(meeting);
            buffer.repair_late_acoustic_boundaries();
            let db = crate::db::DbHandle::open_in_memory().unwrap();
            db.insert_meeting(meeting).unwrap();
            db.flush_live_transcript_buffer_with_source(meeting, &buffer, "live_elevenlabs")
                .unwrap();
            let before = db.get_transcript_segments(meeting).unwrap();
            let before_wire = serde_json::to_value(&before).unwrap();
            let document = db.with_test_conn(|conn| conn.query_row(
                "SELECT content, row_version, updated_at FROM transcript_document WHERE meeting_id = ?1", [meeting],
                |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)),
            ).unwrap());
            db.with_test_conn(|conn| conn.execute_batch(if stage == "text" {
                "CREATE TRIGGER fail_lineage_edit BEFORE UPDATE OF text ON transcript_segment BEGIN SELECT RAISE(ABORT, 'synthetic text abort'); END;"
            } else {
                "CREATE TRIGGER fail_lineage_document BEFORE UPDATE ON transcript_document BEGIN SELECT RAISE(ABORT, 'synthetic document abort'); END;"
            }).unwrap());
            assert!(db
                .edit_transcript_segment_text(
                    meeting,
                    before[0].start_ms,
                    before[0].end_ms,
                    "Edited."
                )
                .is_err());
            assert_eq!(
                serde_json::to_value(db.get_transcript_segments(meeting).unwrap()).unwrap(),
                before_wire,
                "{stage}: failed edit must preserve all child text, lineage and cursors"
            );
            let after_document = db.with_test_conn(|conn| conn.query_row(
                "SELECT content, row_version, updated_at FROM transcript_document WHERE meeting_id = ?1", [meeting],
                |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)),
            ).unwrap());
            assert_eq!(
                after_document, document,
                "{stage}: document bytes and revision must roll back"
            );
        }
    }

    /// Builds `clusters` distinct local acoustic clusters, cluster `i` owning
    /// `i + 1` short finals. This deterministic weak-tail shape exercises a
    /// cluster count above the visible rail budget.
    fn buffer_with_weak_cluster_tail(meeting: &str, clusters: usize) -> LiveTranscriptBuffer {
        let buffer = LiveTranscriptBuffer::new(meeting.into());
        buffer.set_local_first(true);
        let mut clock = 0i64;
        for index in 0..clusters {
            let mut embedding = vec![0.0f32; clusters];
            embedding[index] = 1.0;
            let speaker_id = buffer
                .assign_turn_acoustically(&embedding)
                .expect("distinct local cluster");
            for _ in 0..=index {
                let (segment, _) = buffer.push_final_segment(
                    clock,
                    clock + 300,
                    format!("cluster {index} turn"),
                    None,
                    None,
                    None,
                );
                assert!(buffer.assign_segment_speaker(
                    &segment.id,
                    &speaker_id,
                    "local_first_window"
                ));
                clock += 1_000;
            }
        }
        buffer
    }

    #[test]
    fn confidence_kind_is_namespaced_by_live_vendor() {
        assert_eq!(
            confidence_kind_for_source("live_speechmatics").as_deref(),
            Some("speechmatics_final_alternative_confidence_mean")
        );
        assert_eq!(
            confidence_kind_for_source("live_soniox").as_deref(),
            Some("soniox_final_token_confidence_mean")
        );
        assert_eq!(
            confidence_kind_for_source("live_elevenlabs").as_deref(),
            Some("elevenlabs_final_word_logprob_mean")
        );
        assert_eq!(confidence_kind_for_source("live_only"), None);
        assert_eq!(
            lexical_evidence_score_kind_for_source("live_speechmatics").as_deref(),
            Some("speechmatics_final_alternative_confidence")
        );
        assert_eq!(
            lexical_evidence_score_kind_for_source("live_soniox").as_deref(),
            Some("soniox_final_token_confidence")
        );
        assert_eq!(
            lexical_evidence_score_kind_for_source("live_elevenlabs").as_deref(),
            Some("elevenlabs_final_word_logprob")
        );
        assert_eq!(lexical_evidence_score_kind_for_source("live_only"), None);
    }

    #[test]
    fn legacy_segment_without_turn_key_deserializes_as_none() {
        let segment: TranscriptSegmentJson = serde_json::from_value(serde_json::json!({
            "id": "legacy-segment",
            "start_ms": 0,
            "end_ms": 900,
            "text": "legacy words"
        }))
        .expect("legacy transcript segment should remain readable");

        assert_eq!(segment.turn_key, None);
    }

    #[test]
    fn schema_v4_segment_round_trip_preserves_turn_key() {
        assert_eq!(TRANSCRIPT_DOC_SCHEMA, 5);
        let segment = TranscriptSegmentJson {
            presentation: None,
            id: "segment-v4".into(),
            start_ms: 1_000,
            end_ms: 1_900,
            text: "stable words".into(),
            language: Some("en".into()),
            confidence: Some(0.9),
            lexical_evidence: Vec::new(),
            speaker_id: Some("speaker-1".into()),
            turn_key: Some("turn-0123456789abcdef0123456789abcdef".into()),
            speaker_update_reason: Some("local_first_window".into()),
            created_at: Some(1),
            speaker_updated_at: Some(2),
        };

        let encoded = serde_json::to_vec(&segment).expect("serialize v4 segment");
        let decoded: TranscriptSegmentJson =
            serde_json::from_slice(&encoded).expect("deserialize v4 segment");
        assert_eq!(
            decoded.turn_key.as_deref(),
            Some("turn-0123456789abcdef0123456789abcdef")
        );
    }

    #[test]
    fn malformed_turn_keys_never_deserialize_or_serialize_as_grouping_authority() {
        for malformed in [
            "turn-S1",
            "turn-0123456789ABCDEF0123456789ABCDEF",
            "turn-0123456789abcdef0123456789abcdeg",
            "S1-private-provider-label",
            "turn-0123456789abcdef0123456789abcdef-extra",
        ] {
            let decoded: TranscriptSegmentJson = serde_json::from_value(serde_json::json!({
                "id": "malformed",
                "start_ms": 0,
                "end_ms": 900,
                "text": "words",
                "turn_key": malformed,
            }))
            .expect("malformed optional key must degrade safely");
            assert_eq!(decoded.turn_key, None, "accepted malformed {malformed}");

            let encoded = serde_json::to_string(&TranscriptSegmentJson {
                presentation: None,
                id: "malformed".into(),
                start_ms: 0,
                end_ms: 900,
                text: "words".into(),
                language: None,
                confidence: None,
                lexical_evidence: Vec::new(),
                speaker_id: None,
                turn_key: Some(malformed.to_string()),
                speaker_update_reason: None,
                created_at: None,
                speaker_updated_at: None,
            })
            .expect("serialize malformed optional key safely");
            assert!(
                !encoded.contains(malformed),
                "raw malformed key leaked: {encoded}"
            );
            assert!(
                !encoded.contains("turn_key"),
                "invalid authority was serialized: {encoded}"
            );
        }
    }

    #[test]
    fn cross_vendor_acceptance_document_keeps_keys_and_never_serializes_provider_labels() {
        let buffer = LiveTranscriptBuffer::new("cross-vendor-document".into());
        buffer.set_local_first(true);
        let owner_a = buffer
            .assign_turn_acoustically(&[1.0, 0.0])
            .expect("owner A cluster");
        let owner_b = buffer
            .assign_turn_acoustically(&[0.0, 1.0])
            .expect("owner B cluster");
        buffer.record_local_speaker_segment(0, 2_000, owner_a.clone());
        buffer.record_local_speaker_segment(2_000, 3_500, owner_b.clone());
        let epoch = buffer.begin_vendor_epoch("speechmatics");
        let commit = |start_ms, end_ms, text: &str, raw_label: &str, owner: &str| {
            buffer
                .push_final_segment_with_turn_evidence(
                    start_ms,
                    end_ms,
                    text.to_string(),
                    Some("en".to_string()),
                    Some(0.9),
                    Some(raw_label),
                    Vec::new(),
                    Some(&TurnEvidence {
                        epoch: epoch.clone(),
                        provider_token: Some(raw_label.to_string()),
                        local_evidence: LocalRangeEvidence::Unique(owner.to_string()),
                        continues_previous_word: false,
                    }),
                )
                .0
        };
        let first = commit(0, 2_000, "opening words", "S7", &owner_a);
        buffer.close_epoch_turns(&epoch, "speaker_change");
        let second = commit(2_000, 3_500, "brief reply", "S8", &owner_b);
        let original_keys = vec![first.turn_key.clone(), second.turn_key.clone()];
        assert!(buffer.assign_segment_speaker(&second.id, &owner_a, "late_repair"));

        let document = transcript_json_from_live_buffer(&buffer, "live_speechmatics")
            .expect("build live document")
            .expect("non-empty live document");
        assert_eq!(
            document
                .segments
                .iter()
                .map(|segment| segment.turn_key.clone())
                .collect::<Vec<_>>(),
            original_keys,
            "late ownership repair changed immutable membership"
        );
        assert!(document.segments.iter().all(|segment| {
            segment
                .turn_key
                .as_deref()
                .is_some_and(super::is_valid_turn_key)
        }));
        let serialized = serde_json::to_string(&document).expect("serialize live document");
        for forbidden in ["S7", "S8", "provider-"] {
            assert!(
                !serialized.contains(forbidden),
                "raw provider identity escaped into persistence: {serialized}"
            );
        }
    }

    #[test]
    fn live_document_budget_preserves_the_configured_high_cardinality_limit() {
        assert_eq!(normalized_live_speaker_budget(1), 2);
        assert_eq!(normalized_live_speaker_budget(8), 8);
        assert_eq!(normalized_live_speaker_budget(20), 20);
        assert_eq!(normalized_live_speaker_budget(99), 20);
    }

    #[test]
    fn live_document_preserves_attribution_to_an_evidence_bearing_provisional_cluster() {
        let buffer = LiveTranscriptBuffer::new("m-provisional-persist".into());
        buffer.set_local_first(true);
        let speaker_id = buffer
            .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
            .expect("local cluster");
        buffer.record_local_speaker_segment(0, 1_000, speaker_id.clone());
        let (segment, _) =
            buffer.push_final_segment(0, 1_000, "Short turn".into(), None, None, None);
        assert_eq!(segment.speaker_id.as_deref(), Some(speaker_id.as_str()));

        let document = transcript_json_from_live_buffer(&buffer, "live_only")
            .expect("snapshot")
            .expect("document");

        assert_eq!(document.speakers.len(), 1);
        assert_eq!(document.speakers[0].match_source, "provisional");
        assert_eq!(
            document.segments[0].speaker_id.as_deref(),
            Some(speaker_id.as_str())
        );
    }

    // LUM-0146 — the display budget must never null an attributed row.
    //
    // The synthetic fixture deliberately exceeds the display budget. Every row
    // attributed by the engine must retain its speaker in the saved document.
    #[test]
    fn live_document_never_nulls_a_row_the_engine_attributed() {
        let buffer = buffer_with_weak_cluster_tail("m-budget-strip", 6);
        let document = transcript_json_from_live_buffer_with_budget(&buffer, "live_soniox", 2)
            .expect("snapshot")
            .expect("document");

        let attributed_live = buffer
            .snapshot_segments()
            .iter()
            .filter(|segment| segment.speaker_id.is_some())
            .count();
        assert_eq!(attributed_live, 21, "6 clusters owning 1..=6 finals");

        let stripped: Vec<_> = document
            .segments
            .iter()
            .filter(|segment| {
                segment.speaker_id.is_none() && segment.speaker_update_reason.is_some()
            })
            .collect();
        assert!(
            stripped.is_empty(),
            "a budget of 2 nulled {} row(s) that were attributed live",
            stripped.len(),
        );
        assert_eq!(
            document
                .segments
                .iter()
                .filter(|segment| segment.speaker_id.is_some())
                .count(),
            attributed_live,
        );

        // Every attributed row still resolves to a speaker row we wrote.
        let persisted: std::collections::HashSet<&str> = document
            .speakers
            .iter()
            .map(|speaker| speaker.id.as_str())
            .collect();
        for segment in &document.segments {
            if let Some(ref id) = segment.speaker_id {
                assert!(persisted.contains(id.as_str()), "dangling speaker {id}");
            }
        }
    }

    #[test]
    fn live_speaker_budget_hides_the_tail_instead_of_deleting_it() {
        let buffer = buffer_with_weak_cluster_tail("m-budget-visibility", 6);
        let document = transcript_json_from_live_buffer_with_budget(&buffer, "live_soniox", 2)
            .expect("snapshot")
            .expect("document");

        assert_eq!(
            document.speakers.len(),
            6,
            "every evidence-bearing cluster is persisted"
        );
        // `meeting_visible_speaker_count_sql`, `get_terminal_visible_speakers`,
        // `useSpeakers` and `recap_safe_speaker_labels` all exclude
        // `provisional`, so this is what the user actually counts.
        let visible = document
            .speakers
            .iter()
            .filter(|speaker| speaker.match_source != "provisional")
            .count();
        assert!(
            visible <= 2,
            "the rail budget must still bound what the user sees, got {visible}"
        );

        // Raising the budget must not change attribution, only visibility.
        let unbudgeted =
            transcript_json_from_live_buffer_with_budget(&buffer, "live_soniox", usize::MAX)
                .expect("snapshot")
                .expect("document");
        let ids = |doc: &super::TranscriptJson| -> Vec<Option<String>> {
            doc.segments
                .iter()
                .map(|segment| segment.speaker_id.clone())
                .collect()
        };
        assert_eq!(
            ids(&document),
            ids(&unbudgeted),
            "the budget must not decide which speaker a row belongs to"
        );
    }

    #[test]
    fn live_speaker_budget_never_demotes_a_named_identity() {
        let buffer = buffer_with_weak_cluster_tail("m-budget-named", 5);
        let weakest = buffer
            .snapshot_speakers_for_ui()
            .into_iter()
            .min_by_key(|speaker| speaker.created_at)
            .expect("a cluster");
        assert_eq!(
            buffer.apply_speaker_name_if_in_buffer(&weakest.id, "Imran"),
            Some("m-budget-named".into())
        );

        let document = transcript_json_from_live_buffer_with_budget(&buffer, "live_soniox", 2)
            .expect("snapshot")
            .expect("document");
        let named = document
            .speakers
            .iter()
            .find(|speaker| speaker.id == weakest.id)
            .expect("named speaker survives the budget");
        assert_eq!(named.name.as_deref(), Some("Imran"));
        assert_ne!(named.match_source, "provisional");
    }

    #[test]
    fn live_document_bounds_and_sanitizes_lexical_evidence() {
        let buffer = LiveTranscriptBuffer::new("m-bounded-lexical-evidence".into());
        let mut evidence = vec![
            super::TranscriptLexicalEvidenceJson {
                text: "   ".into(),
                start_ms: 0,
                end_ms: 10,
                score: Some(0.5),
            },
            super::TranscriptLexicalEvidenceJson {
                text: "uncertain".into(),
                start_ms: 10,
                end_ms: 20,
                score: Some(f64::NAN),
            },
        ];
        evidence.extend((0..600).map(|index| super::TranscriptLexicalEvidenceJson {
            text: format!("word{index}"),
            start_ms: 20 + index,
            end_ms: 21 + index,
            score: Some(0.8),
        }));
        buffer.push_final_segment_with_lexical_evidence(
            0,
            1_000,
            "bounded evidence".into(),
            Some("en".into()),
            None,
            None,
            evidence,
        );

        let document = transcript_json_from_live_buffer(&buffer, "live_speechmatics")
            .expect("snapshot")
            .expect("document");
        let retained = &document.segments[0].lexical_evidence;
        assert_eq!(retained.len(), 512);
        assert_eq!(retained[0].text, "uncertain");
        assert_eq!(retained[0].score, None);
        assert_eq!(
            retained.last().map(|unit| unit.text.as_str()),
            Some("word510")
        );
    }

    #[test]
    fn manual_alias_redirects_a_duplicate_anonymous_fork_to_the_named_speaker() {
        let named = SpeakerRow {
            id: "imran".into(),
            meeting_id: "m".into(),
            label: "M1".into(),
            name: Some("Imran".into()),
            voice_profile_id: Some("profile-imran".into()),
            match_source: "manual".into(),
            created_at: 1,
            updated_at: Some(2),
        };
        let fork = SpeakerRow {
            id: "fork".into(),
            meeting_id: "m".into(),
            label: "A19".into(),
            name: None,
            voice_profile_id: None,
            match_source: "unknown".into(),
            created_at: 3,
            updated_at: None,
        };
        let aliases = HashMap::from([
            ("imran".into(), vec!["M1".into(), "A19".into()]),
            ("fork".into(), Vec::new()),
        ]);

        assert_eq!(
            manual_alias_redirects(&[named, fork], &aliases),
            HashMap::from([("fork".into(), "imran".into())])
        );
    }

    #[test]
    fn persisted_document_alias_redirects_the_reported_a19_fork_to_imran() {
        let speaker = |id: &str,
                       label: &str,
                       name: Option<&str>,
                       profile: Option<&str>,
                       source: &str,
                       aliases: Vec<&str>| super::TranscriptSpeakerJson {
            id: id.into(),
            label: label.into(),
            name: name.map(str::to_string),
            voice_profile_id: profile.map(str::to_string),
            match_source: source.into(),
            created_at: 1,
            updated_at: 1,
            embedding_b64: None,
            pending_speechmatics_identifiers: Vec::new(),
            aliases: aliases.into_iter().map(str::to_string).collect(),
        };
        let speakers = vec![
            speaker(
                "imran",
                "M1",
                Some("Imran"),
                Some("profile-imran"),
                "manual",
                vec!["A19", "M1"],
            ),
            speaker("fork", "A19", None, None, "unknown", Vec::new()),
        ];

        assert_eq!(
            document_manual_alias_redirects(&speakers),
            HashMap::from([("fork".into(), "imran".into())])
        );
    }
}
