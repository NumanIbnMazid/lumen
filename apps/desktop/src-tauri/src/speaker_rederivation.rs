//! LUM-0224 option A — re-derive who spoke on a **saved** meeting.
//!
//! Where a transcript row breaks (`turn_key`) and who owns it (`speaker_id`)
//! are written once, at capture time, and nothing revisits them. Every speaker
//! or boundary improvement shipped after a recording is therefore invisible for
//! that recording, forever. This module is the answer: replay the meeting's own
//! stored audio and stored finals through the *current* engine, and rewrite
//! those two columns — and only those two, plus their two stamps.
//!
//! # What it never touches
//!
//! The audio, the text, the timings, and any meeting other than the one asked
//! for. Re-derivation decides who spoke and where a row breaks; it never
//! re-transcribes. That is the whole difference from `retranscribe_meeting`
//! (`ipc/recovery.rs`), which replaces the words.
//!
//! # The rule that matters most
//!
//! A row whose `speaker_update_reason` starts with `manual_` is the reader's
//! own decision. It is never overwritten — not its speaker, not its stamps, and
//! **not its `turn_key` either**. Moving the boundary a correction sits inside
//! would let the corrected line be absorbed into a neighbour and stop reading as
//! its own row, which is visually the same betrayal as overwriting it.
//!
//! The prefix test is applied twice on purpose: once here, when the plan is
//! computed, and once in SQL on every `UPDATE`
//! ([`NOT_MANUAL_REASON_SQL`]). A bug in the planner still cannot overwrite a
//! correction.
//!
//! # Idempotence
//!
//! Turn keys are `turn-{uuid}` minted fresh on every replay, so comparing the
//! strings can never be stable. The comparison here is structural: a re-derived
//! turn is "unchanged" when its *unprotected* member rows are exactly the
//! unprotected stored rows carrying one stored key. Where that holds, the stored
//! key is kept rather than replaced, so a second run on an unchanged engine
//! plans zero rewrites and writes nothing at all.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use uuid::Uuid;

use crate::db::{DbHandle, SpeakerRederivationRewrite, SpeakerRow, TranscriptSegmentRow};

/// Every reason a **reader's own decision** is stamped with shares this prefix.
///
/// The six writers that stamp it today: `manual_sentence_assign`,
/// `manual_sentence_assign_voice_profile`, `manual_sentence_assign_new_name`,
/// `manual_sentence_reset` (`ipc/pipeline.rs`), `manual_meeting_speaker_reassign`
/// (applied to every row of a cluster), and `manual_live` (stamped on every row
/// of a speaker renamed during capture). A seventh added later is protected
/// automatically as long as it keeps the prefix — which is what
/// `manual_reason_prefix_covers_every_row_reason_writer` exists to enforce.
pub const MANUAL_REASON_PREFIX: &str = "manual_";

/// What a re-derived row is stamped with.
///
/// Deliberately **not** in the frontend's `AUTO_HEAL_REASONS`
/// (`src/lib/transcript.ts`): that set drives the "auto-corrected" marker, and a
/// marker on every row of every re-derived meeting would stop meaning anything.
pub const REDERIVED_SPEAKER_REASON: &str = "rederived_speaker_identification";

/// The write-side half of the manual guard, as a SQL fragment.
///
/// `LIKE` with an explicit `ESCAPE` so the `_` in `manual_` is a literal
/// underscore rather than a single-character wildcard — without it,
/// `manualXsomething` would also be treated as a correction.
pub const NOT_MANUAL_REASON_SQL: &str = "(speaker_update_reason IS NULL \
     OR speaker_update_reason NOT LIKE 'manual\\_%' ESCAPE '\\')";

/// Is this row the reader's own decision?
pub fn is_manual_reason(reason: Option<&str>) -> bool {
    reason.is_some_and(|value| value.starts_with(MANUAL_REASON_PREFIX))
}

fn is_reader_named(speaker: &SpeakerRow) -> bool {
    speaker.match_source.eq_ignore_ascii_case("manual")
        && speaker
            .name
            .as_ref()
            .is_some_and(|name| !name.trim().is_empty())
}

/// One stored row as the replay saw it.
///
/// `turn_group` and `cluster_id` are replay-local identities. Neither is ever
/// written: `turn_group` only says which stored rows the engine put in one turn,
/// and `cluster_id` only says which of them it thinks share a voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayedRow {
    /// The stored `transcript_segment.id` this replayed row corresponds to.
    ///
    /// Keyed, never zipped by index: `already_committed_in` folds an exactly
    /// repeated final into the existing buffer row, so a meeting with one
    /// duplicated stored line produces fewer replayed rows than stored rows and
    /// an index-based zip would shift every later row's owner by one.
    pub segment_id: String,
    /// Replay-local turn identity. Consecutive rows sharing it are one turn.
    pub turn_group: String,
    /// Replay-local voice identity. `None` means the engine formed no opinion,
    /// which is not the same as "nobody" — such a row keeps its stored speaker
    /// unless explicit negative evidence rejects that profile.
    pub cluster_id: Option<String>,
    /// Drop an old automatic owner that has no place in the supported roster.
    pub require_admitted_owner: bool,
    pub clear_automatic_owner: bool,
    /// Who the replay engine RECOGNISED this cluster as, if anyone (LUM-0245).
    ///
    /// Without this the replay's whole recognition result was discarded at this
    /// boundary: a cluster the engine had matched to an enrolled voice arrived
    /// here as a bare id, was minted as an anonymous `S<n>`, and rendered as
    /// "Speaker N". Measured end to end across five real recordings, the named
    /// speaker count was IDENTICAL before and after every re-derivation — the
    /// engine was recognising people and the plan was throwing the names away.
    ///
    /// Only ever used to name a speaker row this run CREATES. An existing
    /// speaker row is still never renamed or relinked.
    pub recognised_name: Option<String>,
    pub recognised_profile_id: Option<String>,
    /// Rejected voices cannot return through stored-owner overlap or fallback.
    pub rejected_profile_ids: Vec<String>,
    /// Qualified cannot-link refusals; never generated from absent observations.
    pub refused_cluster_ids: Vec<String>,
}

/// One row the run intends to rewrite. Absent fields are left alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowRewrite {
    pub segment_id: String,
    pub speaker_id: Option<String>,
    pub turn_key: String,
}

/// Everything a run decided, computed entirely in memory before any write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RederivationPlan {
    pub rewrites: Vec<RowRewrite>,
    /// Speaker rows to insert before the rewrites land: `(id, label, name,
    /// voice_profile_id)`. The name and profile are carried so a cluster the
    /// engine recognised is created AS that person rather than as another
    /// anonymous "Speaker N" (LUM-0245). Existing speaker rows are still never
    /// renamed, relinked, or deleted.
    pub new_speakers: Vec<NewSpeaker>,
    /// EXISTING speaker rows that have never carried a name and that the engine
    /// has now recognised (LUM-0245).
    ///
    /// LUM-0224 AC1 is "a meeting recorded before a speaker fix, re-derived
    /// after it, shows the fixed result". Without this the fixed result could
    /// not show: a cluster the engine recognised usually maps onto a speaker row
    /// that already exists, and refusing to touch ANY existing row meant the
    /// name never landed — measured across five real recordings, the named
    /// speaker count was identical before and after every run.
    ///
    /// AC2 — "a row the reader corrected by hand keeps their correction" — is
    /// what the refusal exists to protect, and it still holds: only a row with
    /// NO name, NO linked profile and a non-manual `match_source` may be named,
    /// and the guard is re-applied inside the write transaction. An existing
    /// name is never changed and an existing profile link is never moved.
    pub named_speakers: Vec<NewSpeaker>,
    /// Rows left untouched because they carry a `manual_*` reason.
    pub protected_rows: usize,
    /// Stored rows the plan considered.
    pub examined_rows: usize,
}

/// A speaker row a re-derivation intends to create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSpeaker {
    pub id: String,
    pub label: String,
    /// Set only when the replay engine recognised this cluster as an enrolled
    /// voice. `None` mints the ordinary anonymous speaker.
    pub name: Option<String>,
    pub voice_profile_id: Option<String>,
}

impl RederivationPlan {
    /// A plan that writes nothing. The whole run then skips the transaction,
    /// the document snapshot, `meeting.updated_at`, and the sync queue.
    pub fn is_empty(&self) -> bool {
        self.rewrites.is_empty() && self.new_speakers.is_empty() && self.named_speakers.is_empty()
    }
}

/// Machine-readable failure. Serialised straight to the frontend so the surface
/// renders `code` and never string-matches `message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RederiveError {
    /// One of: `meeting_not_found`, `meeting_in_trash`, `no_transcript`,
    /// `no_recording`, `audio_no_longer_available`, `audio_file_empty`,
    /// `audio_unreadable`, `engine_unavailable`, `already_running`,
    /// `cancelled`, `changed_during_run`, `replay_failed`, `write_failed`.
    pub code: String,
    pub message: String,
}

impl RederiveError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

/// What a finished run tells the reader. `unchanged` and `cancelled` are
/// deliberately distinct from each other and from a failure: "nothing changed"
/// is a result, "stopped — nothing was changed" is an interruption.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RederivationOutcome {
    pub meeting_id: String,
    /// `changed` | `unchanged` | `cancelled`.
    pub status: String,
    pub rows_examined: usize,
    pub rows_rewritten: usize,
    /// Counted separately so "nothing changed" and "everything was protected"
    /// are two different sentences to the reader.
    pub rows_protected: usize,
    pub speakers_created: usize,
}

// ---------------------------------------------------------------------------
// admission and cancellation
// ---------------------------------------------------------------------------

/// Meetings with a re-derivation in flight. Two runs can never race the same
/// rows — the shape `RECOVERY_IN_FLIGHT` (`ipc/recovery.rs`) already uses.
static REDERIVE_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// Meetings whose run the reader asked to stop — the shape
/// `CANCELLED_CHAT_MEETINGS` (`ipc/session_chat.rs`) uses.
static REDERIVE_CANCELLED: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// Removes the in-flight entry on every exit path, including a panic.
pub struct InFlightGuard(String);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = REDERIVE_IN_FLIGHT.lock() {
            set.remove(&self.0);
        }
        clear_cancel(&self.0);
    }
}

/// Claims the meeting, or `None` when a run already holds it.
///
/// Claiming also clears any stale cancel request, so a cancel pressed after the
/// previous run finished cannot kill the next one before it starts.
pub fn try_begin(meeting_id: &str) -> Option<InFlightGuard> {
    let mut in_flight = REDERIVE_IN_FLIGHT.lock().ok()?;
    if !in_flight.insert(meeting_id.to_string()) {
        return None;
    }
    drop(in_flight);
    clear_cancel(meeting_id);
    Some(InFlightGuard(meeting_id.to_string()))
}

pub fn is_running(meeting_id: &str) -> bool {
    REDERIVE_IN_FLIGHT
        .lock()
        .map(|set| set.contains(meeting_id))
        .unwrap_or(false)
}

pub fn request_cancel(meeting_id: &str) {
    if let Ok(mut set) = REDERIVE_CANCELLED.lock() {
        set.insert(meeting_id.to_string());
    }
}

pub fn is_cancel_requested(meeting_id: &str) -> bool {
    REDERIVE_CANCELLED
        .lock()
        .map(|set| set.contains(meeting_id))
        .unwrap_or(false)
}

pub fn clear_cancel(meeting_id: &str) {
    if let Ok(mut set) = REDERIVE_CANCELLED.lock() {
        set.remove(meeting_id);
    }
}

// ---------------------------------------------------------------------------
// planning
// ---------------------------------------------------------------------------

/// Order the replay is fed and the plan is computed in.
///
/// `get_transcript_segments` orders by `start_ms` alone, which leaves rows that
/// share a start in an unspecified order; the replay and the plan must agree, so
/// both use this total order.
pub fn feed_order(rows: &mut [TranscriptSegmentRow]) {
    rows.sort_by(|left, right| {
        left.start_ms
            .cmp(&right.start_ms)
            .then(left.end_ms.cmp(&right.end_ms))
            .then(left.id.cmp(&right.id))
    });
}

/// Decide every rewrite, in memory, before anything is written.
///
/// `stored` must already be in [`feed_order`]; `replayed` must be in the same
/// order, one entry per stored row that the replay accepted.
pub fn plan_rederivation(
    stored: &[TranscriptSegmentRow],
    replayed: &[ReplayedRow],
    existing_speakers: &[SpeakerRow],
) -> RederivationPlan {
    let by_id: HashMap<&str, &TranscriptSegmentRow> =
        stored.iter().map(|row| (row.id.as_str(), row)).collect();
    let reader_named: HashSet<_> = existing_speakers
        .iter()
        .filter(|s| is_reader_named(s))
        .map(|s| s.id.as_str())
        .collect();
    let protected = |id: &str| -> bool {
        by_id.get(id).is_some_and(|row| {
            is_manual_reason(row.speaker_update_reason.as_deref())
                || row
                    .speaker_id
                    .as_deref()
                    .is_some_and(|id| reader_named.contains(id))
        })
    };

    let mut plan = RederivationPlan {
        examined_rows: stored.len(),
        protected_rows: stored.iter().filter(|row| protected(&row.id)).count(),
        ..Default::default()
    };

    // Which stored rows share one stored turn key, counting only rows that a
    // re-derivation is allowed to move. A protected row carries its own key
    // forever, so including it here would make an otherwise-unchanged group
    // look changed on the second run and the feature would never be idempotent
    // on a corrected meeting.
    let mut stored_key_members: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for row in stored {
        if protected(&row.id) {
            continue;
        }
        if let Some(key) = row.turn_key.as_deref() {
            stored_key_members
                .entry(key)
                .or_default()
                .insert(row.id.as_str());
        }
    }

    // ---- turn groups -----------------------------------------------------
    // Consecutive replayed rows sharing a turn token are one re-derived turn,
    // which is exactly what the renderer reads: it opens a new visible row when
    // the stored key changes between neighbours.
    let mut groups: Vec<Vec<&ReplayedRow>> = Vec::new();
    for row in replayed {
        match groups.last_mut() {
            Some(group) if group[0].turn_group == row.turn_group => group.push(row),
            _ => groups.push(vec![row]),
        }
    }

    // ---- cluster to speaker ---------------------------------------------
    let speaker_profiles: HashMap<&str, &str> = existing_speakers
        .iter()
        .filter_map(|speaker| {
            speaker
                .voice_profile_id
                .as_deref()
                .map(|profile| (speaker.id.as_str(), profile))
        })
        .collect();
    let mut cluster_rejections: HashMap<&str, HashSet<&str>> = HashMap::new();
    for row in replayed.iter().filter(|row| !protected(&row.segment_id)) {
        if let Some(cluster) = row.cluster_id.as_deref() {
            cluster_rejections
                .entry(cluster)
                .or_default()
                .extend(row.rejected_profile_ids.iter().map(String::as_str));
        }
    }
    let recognised: HashMap<_, _> = replayed
        .iter()
        .filter(|r| !protected(&r.segment_id))
        .filter_map(|r| {
            Some((
                r.cluster_id.as_deref()?,
                r.recognised_profile_id.as_deref()?,
            ))
        })
        .collect();
    let automatically_linked: HashSet<_> = existing_speakers
        .iter()
        .filter(|s| s.match_source == "voice_library")
        .map(|s| s.id.as_str())
        .collect();
    let allowed_owner = |cluster: &str, speaker: &str| {
        !speaker_profiles.get(speaker).is_some_and(|profile| {
            (recognised
                .get(cluster)
                .is_some_and(|found| found != profile)
                && !reader_named.contains(speaker))
                || (automatically_linked.contains(speaker)
                    && recognised.get(cluster) != Some(profile))
                || cluster_rejections
                    .get(cluster)
                    .is_some_and(|rejected| rejected.contains(profile))
        })
    };
    let cluster_owner = map_clusters_to_speakers(
        replayed,
        &by_id,
        &protected,
        &allowed_owner,
        existing_speakers,
        &recognised,
    );

    // An existing row the engine recognised, which nobody has ever named, may
    // take that name (LUM-0245 / LUM-0224 AC1). Never a named row, never a
    // linked row, never a manual one.
    let nameable: HashMap<&str, &SpeakerRow> = existing_speakers
        .iter()
        .filter(|speaker| speaker.name.as_ref().is_none_or(|n| n.trim().is_empty()))
        .filter(|speaker| {
            speaker
                .voice_profile_id
                .as_ref()
                .is_none_or(|p| p.trim().is_empty())
        })
        .map(|speaker| (speaker.id.as_str(), speaker))
        .collect();
    for (cluster, owner) in cluster_owner.iter() {
        let Some(existing) = nameable.get(owner.as_str()) else {
            continue;
        };
        let Some(row) = replayed
            .iter()
            .find(|row| row.cluster_id.as_deref() == Some(*cluster))
        else {
            continue;
        };
        let (Some(name), Some(profile)) = (
            row.recognised_name.clone(),
            row.recognised_profile_id.clone(),
        ) else {
            continue;
        };
        plan.named_speakers.push(NewSpeaker {
            id: existing.id.clone(),
            label: existing.label.clone(),
            name: Some(name),
            voice_profile_id: Some(profile),
        });
    }

    let mut next_label = next_free_speaker_label(existing_speakers);
    let mut minted: HashMap<&str, String> = HashMap::new();
    for cluster in ordered_clusters(replayed) {
        if cluster_owner.contains_key(cluster) {
            continue;
        }
        // The fix split one cluster into two: the new half loses the overlap
        // contest against the reader's existing speaker and gets a row of its
        // own. That is the right outcome, and it means a re-derivation can leave
        // a meeting with more unnamed speakers than it started with.
        let id = Uuid::new_v4().to_string();
        let label = format!("S{next_label}");
        next_label += 1;
        // If the engine recognised this cluster, create it as that person. Any
        // row of the cluster carries the verdict; they agree by construction.
        let recognised = replayed
            .iter()
            .find(|row| row.cluster_id.as_deref() == Some(cluster));
        plan.new_speakers.push(NewSpeaker {
            id: id.clone(),
            label,
            name: recognised.and_then(|row| row.recognised_name.clone()),
            voice_profile_id: recognised.and_then(|row| row.recognised_profile_id.clone()),
        });
        minted.insert(cluster, id);
    }

    let admitted: HashSet<&str> = cluster_owner
        .values()
        .map(String::as_str)
        .chain(
            existing_speakers
                .iter()
                .filter(|speaker| is_reader_named(speaker))
                .map(|speaker| speaker.id.as_str()),
        )
        .chain(
            stored
                .iter()
                .filter(|row| protected(&row.id))
                .filter_map(|row| row.speaker_id.as_deref()),
        )
        .collect();

    // ---- per group -------------------------------------------------------
    for group in groups {
        let movable: Vec<&ReplayedRow> = group
            .iter()
            .copied()
            .filter(|row| !protected(&row.segment_id))
            .collect();
        if movable.is_empty() {
            continue;
        }
        let member_ids: BTreeSet<&str> =
            movable.iter().map(|row| row.segment_id.as_str()).collect();

        // Keep the stored key when this turn's movable membership is exactly
        // the movable membership that key already has. Strings can't be
        // compared across replays; sets can.
        let unchanged_key = movable
            .first()
            .and_then(|first| by_id.get(first.segment_id.as_str()))
            .and_then(|row| row.turn_key.clone())
            .filter(|key| {
                movable.iter().all(|row| {
                    by_id
                        .get(row.segment_id.as_str())
                        .and_then(|stored| stored.turn_key.as_deref())
                        == Some(key.as_str())
                }) && stored_key_members
                    .get(key.as_str())
                    .is_some_and(|members| *members == member_ids)
            });
        let group_key =
            unchanged_key.unwrap_or_else(|| format!("turn-{}", Uuid::new_v4().simple()));

        for row in movable {
            let Some(stored_row) = by_id.get(row.segment_id.as_str()) else {
                continue;
            };
            let stored_owner = stored_row.speaker_id.clone().filter(|speaker| {
                !speaker_profiles
                    .get(speaker.as_str())
                    .is_some_and(|profile| {
                        row.rejected_profile_ids
                            .iter()
                            .any(|rejected| rejected == profile)
                    })
            });
            let owner = match row.cluster_id.as_deref() {
                // No opinion is not an opinion of "nobody" — leave the stored
                // owner alone unless explicit negative evidence rejects it.
                None => stored_owner.clone().filter(|id| {
                    !row.clear_automatic_owner
                        && (!row.require_admitted_owner || admitted.contains(id.as_str()))
                }),
                Some(cluster) => cluster_owner
                    .get(cluster)
                    .cloned()
                    .or_else(|| minted.get(cluster).cloned())
                    .or_else(|| stored_owner.filter(|speaker| allowed_owner(cluster, speaker))),
            };
            // Refusing an observed candidate must survive the no-opinion
            // fallback even when that candidate has no enrolled profile. Veto
            // only its resolved owner, preserving unrelated/alternative owners.
            let owner = owner.filter(|speaker| {
                row.refused_cluster_ids.iter().all(|refused| {
                    cluster_owner
                        .get(refused.as_str())
                        .or_else(|| minted.get(refused.as_str()))
                        .is_none_or(|other| other != speaker)
                })
            });
            let key_changed = stored_row.turn_key.as_deref() != Some(group_key.as_str());
            let owner_changed = stored_row.speaker_id != owner;
            if !key_changed && !owner_changed {
                continue;
            }
            plan.rewrites.push(RowRewrite {
                segment_id: stored_row.id.clone(),
                speaker_id: owner,
                turn_key: group_key.clone(),
            });
        }
    }

    // A minted speaker whose cluster produced no rewrite would be an orphan row.
    let used: HashSet<&str> = plan
        .rewrites
        .iter()
        .filter_map(|rewrite| rewrite.speaker_id.as_deref())
        .collect();
    plan.new_speakers
        .retain(|speaker| used.contains(speaker.id.as_str()));

    plan
}

/// Replay clusters in first-appearance order — deterministic, and independent
/// of any hash iteration order.
fn ordered_clusters(replayed: &[ReplayedRow]) -> Vec<&str> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for row in replayed {
        if let Some(cluster) = row.cluster_id.as_deref() {
            if seen.insert(cluster) {
                out.push(cluster);
            }
        }
    }
    out
}

/// Map each replayed cluster onto at most one of the reader's existing speaker
/// rows, by maximum spoken time, highest pair first.
///
/// This is the repository's existing answer to the same problem
/// (`batch_transcript_persist::best_speaker_id_by_live_overlap`), made
/// one-to-one so two replayed clusters cannot collapse onto one name.
///
/// A protected row casts no vote: one corrected line must not be able to drag a
/// whole re-derived cluster onto its speaker.
fn map_clusters_to_speakers<'a>(
    replayed: &'a [ReplayedRow],
    by_id: &HashMap<&'a str, &'a TranscriptSegmentRow>,
    protected: &dyn Fn(&str) -> bool,
    allowed_owner: &dyn Fn(&str, &str) -> bool,
    existing: &[SpeakerRow],
    recognised: &HashMap<&'a str, &str>,
) -> HashMap<&'a str, String> {
    let mut weight: HashMap<(&str, String), i64> = HashMap::new();
    for row in replayed {
        let (Some(cluster), Some(stored_row)) = (
            row.cluster_id.as_deref(),
            by_id.get(row.segment_id.as_str()),
        ) else {
            continue;
        };
        if protected(&row.segment_id) {
            continue;
        }
        let Some(speaker_id) = stored_row.speaker_id.clone() else {
            continue;
        };
        if !allowed_owner(cluster, &speaker_id) {
            continue;
        }
        let duration = stored_row.end_ms.saturating_sub(stored_row.start_ms).max(0);
        if duration == 0 {
            continue;
        }
        *weight.entry((cluster, speaker_id)).or_insert(0) += duration;
    }

    let mut pairs: Vec<((&str, String), i64)> = weight.into_iter().collect();
    // Descending weight; ties broken on the identifiers so the same input always
    // produces the same mapping.
    pairs.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then(left.0 .0.cmp(right.0 .0))
            .then(left.0 .1.cmp(&right.0 .1))
    });

    let mut cluster_owner: HashMap<&str, String> = HashMap::new();
    let mut claimed: HashSet<String> = HashSet::new();
    // Reserve the local IDs for fresh voice-library matches before overlaps from a
    // stale automatic assignment can claim those IDs for a different voice.
    let mut by_profile: HashMap<&str, Vec<&str>> = HashMap::new();
    for speaker in existing {
        if let Some(profile) = &speaker.voice_profile_id {
            by_profile.entry(profile).or_default().push(&speaker.id);
        }
    }
    for cluster in ordered_clusters(replayed) {
        if let Some(ids) = recognised
            .get(cluster)
            .and_then(|profile| by_profile.get(profile))
        {
            let preferred = pairs.iter().find_map(|((candidate, id), _)| {
                (*candidate == cluster
                    && ids.contains(&id.as_str())
                    && !claimed.contains(id)
                    && allowed_owner(cluster, id))
                .then_some(id.as_str())
            });
            if let Some(id) = preferred {
                claimed.insert(id.to_string());
                cluster_owner.insert(cluster, id.to_string());
                continue;
            }
            if let Some(&id) = ids
                .iter()
                .filter(|id| !claimed.contains(**id) && allowed_owner(cluster, id))
                .min()
            {
                claimed.insert(id.to_string());
                cluster_owner.insert(cluster, id.to_string());
            }
        }
    }
    for ((cluster, speaker_id), _) in pairs {
        if cluster_owner.contains_key(cluster) || claimed.contains(&speaker_id) {
            continue;
        }
        claimed.insert(speaker_id.clone());
        cluster_owner.insert(cluster, speaker_id);
    }
    cluster_owner
}

/// Next `S{n}` that no existing speaker row in the meeting already uses.
fn next_free_speaker_label(existing: &[SpeakerRow]) -> u32 {
    let highest = existing
        .iter()
        .filter_map(|speaker| speaker.label.strip_prefix('S'))
        .filter_map(|digits| digits.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    highest + 1
}

// ---------------------------------------------------------------------------
// running
// ---------------------------------------------------------------------------

/// What a replay is handed. The audio is read-only; the finals are the stored
/// text, timings and turn membership, and nothing else.
pub struct ReplayRequest<'a> {
    pub meeting_id: &'a str,
    pub audio_path: PathBuf,
    pub finals: &'a [TranscriptSegmentRow],
    /// The enrolled voice library, exactly as the live path seeds it
    /// (LUM-0245).
    ///
    /// Without this a replay has ZERO candidates to recognise anybody against,
    /// so `acoustic_library_match_iter` returns `NoEvidence` for every cluster
    /// and re-deriving a saved meeting could only ever produce `Speaker 1`,
    /// `Speaker 2`, … — never a real name, however clearly the audio matches an
    /// enrolled voice. The live session seeds all three of these
    /// (`ipc/transcription.rs::seed_acoustic_voice_library`); the replay must
    /// see the same library or it is not "the current engine" at all.
    ///
    /// Loaded by the caller because this layer has the DB and the replay does
    /// not — the same split the audio layer uses.
    pub profile_embeddings: Vec<(String, Vec<f32>)>,
    pub profile_names: Vec<(String, String)>,
    pub profile_negatives: Vec<(String, Vec<f32>)>,
    /// The meeting's speakers the reader named (`match_source` `manual`). A rename marks the
    /// speaker row, not its lines, so the replay treats those lines as a reader's decision: the
    /// small-group join leaves their groups where they are (LUM-0324).
    pub reader_named_speakers: Vec<String>,
}

/// Drives a meeting's own audio through the current engine.
///
/// Behind a trait so the write-back, the protection rule, the idempotence rule
/// and cancellation are all testable without ONNX models, a recording, or a
/// vendor — the engine implementation is covered separately by
/// `speaker_engine::der_eval::captured_live_local_first_replay`.
pub trait SpeakerReplaySource {
    fn expected_speaker_count(&self) -> Option<usize> {
        None
    }
    fn replay(
        &self,
        request: &ReplayRequest<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<ReplayedRow>, RederiveError>;
}

/// Where the meeting's audio is, or why it is not usable.
///
/// AC4: a meeting whose audio is gone says so plainly, and says it *before*
/// anything is written, so there is no half-rewritten state to explain.
pub fn resolve_audio(db: &DbHandle, meeting_id: &str) -> Result<PathBuf, RederiveError> {
    use crate::ipc::pipeline::{assess_playback_source, PlaybackAvailability};

    let raw = db
        .get_meeting_recording_path(meeting_id)
        .map_err(|error| RederiveError::new("no_recording", error.to_string()))?;
    match assess_playback_source(raw.as_deref(), Some(meeting_id)) {
        PlaybackAvailability::Ready(path) => Ok(path),
        PlaybackAvailability::NoRecording => Err(RederiveError::new(
            "no_recording",
            "This session has no recording on disk, so its speakers cannot be worked out again.",
        )),
        PlaybackAvailability::MissingFile(_) => Err(RederiveError::new(
            "audio_no_longer_available",
            "The audio for this session is no longer on disk, so its speakers cannot be worked \
             out again. The transcript is unchanged.",
        )),
        PlaybackAvailability::EmptyFile(_) => Err(RederiveError::new(
            "audio_file_empty",
            "This session's recording is empty — no audio was captured — so there is nothing to \
             listen to again. The transcript is unchanged.",
        )),
    }
}

/// One whole re-derivation: read, replay, plan, and one transaction.
///
/// Every write is deferred to the last step. A cancel, a crash, or a kill before
/// that step leaves the transcript byte for byte what it was; the transaction
/// itself either lands entirely or not at all. There is no window in which the
/// meeting is half-rewritten, which is how AC5 holds by construction rather than
/// by cleanup.
pub fn run_rederivation(
    db: &DbHandle,
    meeting_id: &str,
    replay: &dyn SpeakerReplaySource,
) -> Result<RederivationOutcome, RederiveError> {
    let cancelled = || {
        is_cancel_requested(meeting_id)
            || crate::meeting_abort::should_abort_post_processing(db, meeting_id)
    };

    let stopped = |examined: usize, protected: usize| RederivationOutcome {
        meeting_id: meeting_id.to_string(),
        status: "cancelled".to_string(),
        rows_examined: examined,
        rows_rewritten: 0,
        rows_protected: protected,
        speakers_created: 0,
    };

    if db
        .get_meeting(meeting_id)
        .map_err(|error| RederiveError::new("meeting_not_found", error.to_string()))?
        .is_none()
    {
        return Err(RederiveError::new(
            "meeting_not_found",
            "That session no longer exists.",
        ));
    }
    if crate::meeting_abort::should_abort_post_processing(db, meeting_id) {
        return Err(RederiveError::new(
            "meeting_in_trash",
            "This session is in Trash. Restore it before working out its speakers again.",
        ));
    }

    let mut stored = db
        .get_transcript_segments(meeting_id)
        .map_err(|error| RederiveError::new("replay_failed", error.to_string()))?;
    if stored.is_empty() {
        return Err(RederiveError::new(
            "no_transcript",
            "This session has no transcript lines, so there is nothing to re-attribute.",
        ));
    }
    feed_order(&mut stored);
    let (_, protected_rows) = db
        .saved_rederivation_counts(meeting_id)
        .map_err(|error| RederiveError::new("replay_failed", error.to_string()))?;
    let protected_rows = protected_rows as usize;

    let audio_path = resolve_audio(db, meeting_id)?;

    if cancelled() {
        return Ok(stopped(stored.len(), protected_rows));
    }

    // Naming authority requires both sides of one model/account-scoped snapshot.
    // A failed negative read must not turn existing positives into authority.
    let model_tag = crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
    let library = db.get_voice_library_snapshot(model_tag).map_err(|error| {
        log::warn!("[speaker-rederive] complete voice library unavailable: {error}");
        RederiveError::new(
            "voice_library_unavailable",
            "The complete voice library could not be read. The transcript is unchanged.",
        )
    })?;
    let profile_names = library
        .profiles
        .iter()
        .map(|(id, name, _)| (id.clone(), name.clone()))
        .collect();
    let profile_embeddings = library
        .profiles
        .into_iter()
        .map(|(id, _, embedding)| (id, embedding))
        .collect();
    let profile_negatives = library.negatives;
    let reader_named_speakers = db
        .get_speakers(meeting_id)
        .map_err(|error| RederiveError::new("replay_failed", error.to_string()))?
        .into_iter()
        .filter(|speaker| is_reader_named(speaker))
        .map(|speaker| speaker.id)
        .collect();

    let replayed = replay.replay(
        &ReplayRequest {
            meeting_id,
            audio_path,
            finals: &stored,
            profile_embeddings,
            profile_names,
            profile_negatives,
            reader_named_speakers,
        },
        &cancelled,
    )?;

    if cancelled() {
        return Ok(stopped(stored.len(), protected_rows));
    }

    let existing_speakers = db
        .get_speakers(meeting_id)
        .map_err(|error| RederiveError::new("replay_failed", error.to_string()))?;
    let plan = plan_rederivation(&stored, &replayed, &existing_speakers);
    if let Some(limit) = replay.expected_speaker_count() {
        let projected: HashMap<_, _> = plan
            .rewrites
            .iter()
            .map(|r| (r.segment_id.as_str(), r.speaker_id.as_deref()))
            .collect();
        let owners: HashSet<_> = stored
            .iter()
            .filter_map(|row| {
                projected
                    .get(row.id.as_str())
                    .copied()
                    .unwrap_or(row.speaker_id.as_deref())
            })
            .collect();
        if owners.len() > limit {
            return Err(RederiveError::new("speaker_count_conflict", "The retained speakers and your corrections exceed the supplied count. Review the speaker assignments or increase the count."));
        }
    }

    if plan.is_empty() {
        return Ok(RederivationOutcome {
            meeting_id: meeting_id.to_string(),
            status: "unchanged".to_string(),
            rows_examined: plan.examined_rows,
            rows_rewritten: 0,
            rows_protected: plan.protected_rows,
            speakers_created: 0,
        });
    }

    // Last look before the only write in the run.
    if cancelled() {
        return Ok(stopped(plan.examined_rows, plan.protected_rows));
    }

    let rewrites: Vec<SpeakerRederivationRewrite> = plan
        .rewrites
        .iter()
        .map(|rewrite| SpeakerRederivationRewrite {
            segment_id: rewrite.segment_id.clone(),
            speaker_id: rewrite.speaker_id.clone(),
            turn_key: rewrite.turn_key.clone(),
        })
        .collect();
    let applied = db
        .apply_speaker_rederivation(
            meeting_id,
            &plan.new_speakers,
            &plan.named_speakers,
            &rewrites,
        )
        .map_err(|error| RederiveError::new("write_failed", error.to_string()))?;
    let Some(applied) = applied else {
        return Err(RederiveError::new(
            "changed_during_run",
            "The transcript changed while this was running, so nothing was written. Run it again \
             and anything you corrected will be kept.",
        ));
    };

    // The one seam, stated plainly: this re-locks the connection, so it cannot
    // run inside the transaction without deadlocking. It is exactly where every
    // manual correction already calls it (`db::assign_speaker_for_range`). A
    // crash in this gap leaves the relational rows new and the document blob one
    // revision old, and the next snapshot rebuilds from the rows, which are
    // authoritative.
    db.sync_transcript_document_snapshot(meeting_id, REDERIVED_SPEAKER_REASON)
        .map_err(|error| RederiveError::new("write_failed", error.to_string()))?;

    Ok(RederivationOutcome {
        meeting_id: meeting_id.to_string(),
        status: "changed".to_string(),
        rows_examined: plan.examined_rows,
        rows_rewritten: applied.rows_updated,
        rows_protected: plan.protected_rows,
        speakers_created: applied.speakers_created,
    })
}

pub mod engine_replay;

/// LUM-0286 — the offline, row-anchored replay source. Same trait, same
/// planner, same `manual_` guards; it only decides who spoke differently.
pub mod row_replay;

#[cfg(test)]
mod real_meeting_harness;
#[cfg(test)]
mod tests;
