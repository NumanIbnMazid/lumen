//! Local `transcript_document` row — compressed JSON snapshot of a meeting transcript
//! (brief 0015 phase 2 dual-write; phase 3 rebuilds relational tables from this document).
//!
//! Document schema v2 (brief 0024): speakers carry `aliases` — every vendor /
//! engine label that resolved to the cluster during the session. v1 documents
//! (older devices, pre-rewrite snapshots) parse through the same structs via
//! serde defaults; `aliases` is simply empty for them.

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::ops::Deref;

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
pub const TRANSCRIPT_DOC_SCHEMA: i32 = 2;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_update_reason: Option<String>,
    /// Omitted in older on-disk blobs; materialised view falls back to `now_ms` when absent.
    #[serde(default)]
    pub created_at: Option<i64>,
    #[serde(default)]
    pub speaker_updated_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranscriptMetadataJson {
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asr_duration_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

// `embedding_to_b64` removed (Phase 4b): speaker embeddings are no longer
// written into the transcript JSON document since the pyannote sidecar
// is gone.

fn build_json_from_db(
    db: &DbHandle,
    meeting_id: &str,
    source: &str,
) -> Result<Option<TranscriptJson>, DbError> {
    let segments = db.get_transcript_segments(meeting_id)?;
    let speakers = db.get_speakers(meeting_id)?;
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
        let pending_ids = db
            .get_pending_speechmatics_identifiers_for_speaker(&s.id)
            .unwrap_or_default();
        let aliases = db.get_speaker_aliases(&s.id).unwrap_or_default();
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
        if let Some(sp) = db.get_speaker(raw)? {
            if sp.meeting_id == meeting_id {
                let emb_b64 = embed_b64_for(&sp.id);
                let pending_ids = db
                    .get_pending_speechmatics_identifiers_for_speaker(&sp.id)
                    .unwrap_or_default();
                let aliases = db.get_speaker_aliases(&sp.id).unwrap_or_default();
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
            id: t.id.clone(),
            start_ms: t.start_ms,
            end_ms: t.end_ms,
            text: t.text.clone(),
            language: t.language.clone(),
            confidence: t.confidence,
            speaker_id: t
                .speaker_id
                .as_ref()
                .map(|id| redirects.get(id).cloned().unwrap_or_else(|| id.clone())),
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
        },
    }))
}

/// Build [`TranscriptJson`] from a live RAM buffer (recording finalize path).
pub(crate) fn transcript_json_from_live_buffer(
    buffer: &crate::live_transcript_buffer::LiveTranscriptBuffer,
    metadata_source: &str,
) -> Result<Option<TranscriptJson>, DbError> {
    let segments = buffer.snapshot_segments();
    // Filtered snapshot: anonymous zero-segment ghost rows (proactive
    // partial/SpeakersResult creations, abandoned forks) must not be
    // persisted into SQLite or the synced transcript document.
    let mut speakers = buffer.snapshot_speakers_for_ui_limited(effective_live_speaker_budget());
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
    let visible_speaker_ids: std::collections::HashSet<String> =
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
    for t in segments {
        max_end_ms = max_end_ms.max(t.end_ms);
        if first_lang.is_none() {
            first_lang = t.language.clone();
        }
        seg_json.push(TranscriptSegmentJson {
            id: t.id,
            start_ms: t.start_ms,
            end_ms: t.end_ms,
            text: t.text,
            language: t.language,
            confidence: t.confidence,
            speaker_id: t.speaker_id.and_then(|id| {
                let canonical = redirects.get(&id).cloned().unwrap_or(id);
                visible_speaker_ids
                    .contains(&canonical)
                    .then_some(canonical)
            }),
            speaker_update_reason: t.speaker_update_reason,
            created_at: Some(t.created_at),
            speaker_updated_at: t.speaker_updated_at,
        });
    }

    Ok(Some(TranscriptJson {
        schema: TRANSCRIPT_DOC_SCHEMA,
        speakers: speaker_json,
        segments: seg_json,
        metadata: TranscriptMetadataJson {
            source: metadata_source.to_string(),
            asr_duration_ms: Some(max_end_ms),
            language: first_lang,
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

/// Upserts the gzip JSON blob for `meeting_id` from `doc` (no relational writes).
pub(crate) fn upsert_transcript_document_row(
    conn: &Connection,
    meeting_id: &str,
    doc: &TranscriptJson,
) -> Result<(), DbError> {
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
        let Some(doc) = build_json_from_db(self, meeting_id, metadata_source)? else {
            // Relational transcript is empty but a stale `transcript_document` row can remain
            // (e.g. early-returned empty applies before brief 0015 hygiene). Drop it so cloud
            // snapshot / diagnostics never show a non-empty blob over an empty meeting.
            let conn = self.conn.lock().unwrap();
            conn.execute(
                "DELETE FROM sync_state WHERE table_name = 'transcript_document' AND row_id = ?1",
                params![meeting_id],
            )?;
            conn.execute(
                "DELETE FROM transcript_document WHERE meeting_id = ?1",
                params![meeting_id],
            )?;
            return Ok(());
        };
        self.apply_transcript_document_with_rebuild_inner(meeting_id, &doc, true)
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
}

#[cfg(test)]
mod tests {
    use super::{
        document_manual_alias_redirects, manual_alias_redirects, normalized_live_speaker_budget,
        transcript_json_from_live_buffer,
    };
    use crate::db::SpeakerRow;
    use crate::live_transcript_buffer::LiveTranscriptBuffer;
    use std::collections::HashMap;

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
