//! SpeakerEngine — single source of truth for live speaker identity.
//!
//! Replaces the four label-keyed maps that previously co-owned speaker state
//! (`speakers_by_label`, `future_label_redirect`, `wire_label_to_internal`,
//! `pending_identifiers_by_label`) plus the GUARD 0/1/2 patches layered on
//! top. The engine is built around two structures:
//!
//! - **`clusters`**: `ClusterId -> Cluster` — one entry per distinct voice
//!   this session. A cluster owns its identity, voice-print stash, and
//!   creation time. The cluster id doubles as the public `speaker_id`.
//! - **`alias_index`**: `label -> ClusterId` — every vendor label (native
//!   `S{n}`, enrollment wire `lumen-{profile_id}`, engine-allocated `L{n}` /
//!   fork labels, manual `M{n}`) resolves through this one map. Merge,
//!   per-line correction, and fork are all alias re-pointing, so a label can
//!   never resolve to a merged-away cluster — ghost resurrection is
//!   impossible by construction rather than by guard.
//!
//! **Identity lattice**: `Anonymous -> AutoRecognized -> Manual`. Identity
//! only moves up; `Manual` is terminal — the recognizer can never rename,
//! re-profile, or merge away a cluster the user has touched, except by
//! another explicit manual op.
//!
//! The engine owns **no transcript segments** and performs **no I/O**. Ops
//! that affect segment attribution return a [`MergeEffect`] which the caller
//! (`LiveTranscriptBuffer`) applies to its segment store; recognition
//! thresholds live in [`gates`] as pure functions.

pub mod embedder;
pub mod embedding_worker;
pub mod fbank;
pub mod gates;
pub mod offline_enroll;
pub mod reference_cohort;
pub mod row_attribution;
pub mod segmentation;
pub mod turn_audio;
pub mod vad;

use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::sync::{RwLock, RwLockWriteGuard};

use crate::db::SpeakerRow;

/// Speechmatics enrollment wire-label prefix: `lumen-{voice_profile_id}`.
pub const ENROLLMENT_WIRE_LABEL_PREFIX: &str = "lumen-";

/// Extract the voice-profile id from an enrollment wire label, if it is one.
pub fn parse_enrollment_wire_label(label: &str) -> Option<&str> {
    label
        .strip_prefix(ENROLLMENT_WIRE_LABEL_PREFIX)
        .filter(|s| !s.is_empty())
}

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn new_cluster_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Where a cluster's identity came from. Ordered: identity only moves up,
/// and `Manual` is terminal authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Identity {
    /// No name, no profile — "Speaker N" in the UI.
    Anonymous,
    /// Attached by the recognizer (wire-label echo or print-overlap gate).
    Auto { profile_id: String, name: String },
    /// Asserted by the user (rename, merge, voice assignment, line
    /// correction). `name`/`profile_id` may each be absent — e.g. clearing a
    /// name keeps the cluster `Manual` so auto-recognition cannot reclaim it.
    Manual {
        name: Option<String>,
        profile_id: Option<String>,
    },
}

impl Identity {
    pub fn name(&self) -> Option<&str> {
        match self {
            Identity::Anonymous => None,
            Identity::Auto { name, .. } => Some(name.as_str()),
            Identity::Manual { name, .. } => name.as_deref(),
        }
        .map(str::trim)
        .filter(|n| !n.is_empty())
    }

    pub fn profile_id(&self) -> Option<&str> {
        match self {
            Identity::Anonymous => None,
            Identity::Auto { profile_id, .. } => Some(profile_id.as_str()),
            Identity::Manual { profile_id, .. } => profile_id.as_deref(),
        }
        .map(str::trim)
        .filter(|p| !p.is_empty())
    }

    pub fn is_manual(&self) -> bool {
        matches!(self, Identity::Manual { .. })
    }

    fn match_source(&self) -> &'static str {
        match self {
            Identity::Anonymous => "unknown",
            Identity::Auto { .. } => "voice_library",
            Identity::Manual { .. } => "manual",
        }
    }
}

/// One distinct voice in this session.
#[derive(Debug, Clone)]
pub struct Cluster {
    pub id: String,
    /// Primary display label (`S1`, `L2`, `M3`, …) — feeds `SpeakerRow.label`
    /// and "Speaker N" ordering. Aliases may differ from this.
    pub label: String,
    pub identity: Identity,
    /// Accumulated vendor voice-prints awaiting enrollment. EPHEMERAL session
    /// hints only (LUM-0055 vendor-neutrality invariant) — never identity.
    pub prints: Vec<String>,
    /// Acoustic voiceprint: running L2-normalized centroid of this cluster's
    /// turn embeddings from OUR local embedding model (LUM-0055). This is the
    /// canonical identity space; `prints` is only a cheap prior.
    pub embedding: Option<Vec<f32>>,
    /// How many turn embeddings were folded into `embedding`. Authority
    /// requires `gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`.
    pub embedding_count: u32,
    /// Set when [`SpeakerEngine::apply_acoustic_recognition`] attaches an
    /// `Identity::Auto` name via the single-observation shortcut (LUM-0073)
    /// while `embedding_count` was still below
    /// `gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY` — a real person's
    /// name asserted on thinner evidence than the bar a placeholder must
    /// clear (LUM-0231). While set, the cluster stays eligible for acoustic
    /// re-evaluation on every later turn instead of being treated as settled:
    /// the caller may confirm the same profile, switch to a better-matching
    /// one, or withdraw to `Anonymous` when nothing clears the bar any more.
    /// Cleared the moment a re-evaluation lands with `embedding_count` at or
    /// above authority, whatever the outcome — from then on the cluster is
    /// exactly as settled as it is today. Only `apply_acoustic_recognition`
    /// sets or clears this; it is never touched by the print/wire-echo
    /// recognition path (`recognize`), and never by `Identity::Manual` (a
    /// user assertion is terminal and this flag is meaningless on it).
    pub auto_named_below_authority: bool,
    /// `embedding_count` at the moment this cluster's `Identity::Auto` name
    /// was last checked against the audio (LUM-0245).
    ///
    /// Before this existed, an automatic name that reached authority was
    /// frozen: `eligible_for_acoustic_naming` re-checks only `Anonymous`
    /// clusters and still-thin `Auto` ones, so however much contradicting
    /// audio arrived afterwards, the name stayed. Across a five-meeting field
    /// replay, three names survived to the end of a recording whose own
    /// centroid scored 0.361, 0.158 and **0.043** against the profile they
    /// carried — the last is very nearly orthogonal, a real person's name
    /// printed on somebody else's row for an hour.
    ///
    /// Re-checking on every turn would let a centroid wobbling near a decision
    /// boundary flip the name back and forth, so a name is only re-checked
    /// once the evidence behind it has grown by half again. Each re-check
    /// therefore sees materially new audio, and at most one change can happen
    /// per growth step.
    pub auto_name_verified_at: u32,
    /// True when this cluster's `Identity::Auto` name was decided by the
    /// cohort-normalised path rather than the absolute-cosine fallback
    /// (LUM-0245).
    ///
    /// The two are not equally trustworthy and the display layer needs to tell
    /// them apart. A normalised decision measured a real roster: across 140
    /// held-out turns at four chunk lengths, zero came back as the wrong
    /// person. The fallback runs when the library is too small to estimate a
    /// noise floor at all, which is exactly the thin single-observation match
    /// LUM-0231 was written to distrust — and it is still right to distrust it.
    pub auto_name_cohort_normalised: bool,
    pub created_at: i64,
    pub updated_at: Option<i64>,
}

impl Cluster {
    fn established(&self) -> bool {
        self.identity.name().is_some() || self.identity.profile_id().is_some()
    }
}

/// Result of resolving a label through the alias index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub cluster_id: String,
    /// True when this resolution created a brand-new cluster.
    pub created: bool,
}

/// Segment-attribution change the caller must apply to its segment store:
/// every segment of `orphan_id` now belongs to `canonical_id`, and the
/// orphan cluster no longer exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeEffect {
    pub orphan_id: String,
    pub canonical_id: String,
    pub reason: String,
}

/// How much a cluster already owns on screen: finalized transcript rows and
/// their total spoken duration. The engine keeps no segments of its own (see
/// the module doc), so it cannot compute this — the caller (`LiveTranscriptBuffer`,
/// which owns the segment store) measures it and passes it in. Used only to
/// break a consolidation survivor tie in [`SpeakerEngine::find_consolidation_candidate`]
/// once identity rank, `established()`, and `embedding_count` have already
/// tied; it never decides whether two clusters match, only which of two
/// already-agreed-same-voice clusters keeps its rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClusterRowEvidence {
    /// Finalized transcript rows currently attributed to this cluster.
    pub finalized_rows: usize,
    /// Sum of `end_ms - start_ms` across those rows.
    pub duration_ms: i64,
}

/// The refusal and its version are captured under the same engine lock.
#[derive(Debug)]
pub(crate) struct SourceIdentityConflict {
    pub(crate) cluster_id: String,
    pub(crate) revision: (u64, u64),
}

/// Outcome of feeding a turn embedding to a label (LUM-0055).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnEmbeddingOutcome {
    /// Cluster that absorbed the embedding (the fork when one happened).
    pub cluster_id: String,
    /// A fresh cluster was forked: the audio says this label now carries a
    /// different physical voice than the cluster's established centroid.
    pub forked: bool,
}

pub(crate) enum SourceIdentityDecision {
    Retain,
    Assign(String),
    Withdraw,
}

/// Verdict of an acoustic voice-library match for a cluster (LUM-0055
/// D-SPK-2 core). `Unknown` is a real answer: below-threshold or ambiguous
/// evidence must surface as "unknown speaker", never a guessed name.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryMatchVerdict {
    /// Confident, unambiguous acoustic match against one enrolled profile.
    Match {
        profile_id: String,
        cosine: f32,
        /// True when the cohort-normalised path decided this, false when the
        /// absolute-cosine fallback did (LUM-0245).
        normalised: bool,
    },
    /// Candidates exist but none clears the confidence gate (or the best is
    /// blocked by negative evidence / too close to the runner-up).
    Unknown,
    /// The cluster has no authority-grade centroid yet — acoustic layer
    /// cannot answer either way.
    NoEvidence,
}

/// A vendor-agnostic acoustic recognition that attached a name to a cluster
/// (LUM-0064). Returned so the caller can persist / refresh the UI.
#[derive(Debug, Clone, PartialEq)]
pub struct AcousticRecognition {
    pub cluster_id: String,
    pub profile_id: String,
    pub name: String,
    pub cosine: f32,
    /// Set when the recognition healed a vendor re-label: the anonymous
    /// cluster was MERGED into the cluster already holding this profile
    /// (LUM-0070). The caller must apply the effect to the segment store.
    pub merged: Option<MergeEffect>,
}

/// Outcome of feeding a SpeakersResult print batch to a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintsOutcome {
    /// Cluster that ended up holding the incoming prints (the fork when one
    /// happened, otherwise the label's cluster).
    pub cluster_id: String,
    /// A fresh cluster was forked because the prints say the vendor recycled
    /// the label for a different physical voice.
    pub forked: bool,
    pub changed: bool,
}

/// How a voice-profile recognition reached the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecognitionSource {
    /// Speechmatics tagged the audio with the enrollment wire label
    /// (`lumen-{pid}`) — its biometric matcher is confident.
    WireEcho,
    /// Our print-overlap gate matched session prints to a stored enrollment.
    PrintOverlap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecognitionOutcome {
    /// Identity attached to the cluster.
    Applied { cluster_id: String },
    /// The profile already lived on another cluster and the evidence said
    /// same voice — the duplicate folded into the canonical cluster.
    Merged(MergeEffect),
    /// Already carried exactly this identity; nothing changed.
    Unchanged { cluster_id: String },
    /// Gates or the identity lattice refused the attachment.
    Refused,
}

/// How many unmatched distinct voices may wait for corroboration at once.
pub(crate) const MAX_PENDING_VOICES: usize = 8;
pub(crate) const MAX_AUTOMATIC_SESSION_CLUSTERS: usize = 240;
pub(crate) const MAX_SESSION_CLUSTERS: usize = 256;
pub(crate) const MAX_ALIAS_ENTRIES: usize = 512;
pub(crate) const MAX_ROUTED_LABELS: usize = 256;
pub(crate) const MAX_FORK_DIVERGENCE_STREAKS: usize = 256;
pub(crate) const MAX_ENGINE_KEY_BYTES: usize = 64;
pub(crate) const MAX_BOUNDARY_ENGINE_PROJECTION_BYTES: usize = 384 * 1024;
/// Fixed numeric matcher scratch reserved before any planner engine read lock.
pub(crate) const MAX_BOUNDARY_LIBRARY_SCRATCH_BYTES: usize = 64 * 1024;

fn bounded_engine_key(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_ENGINE_KEY_BYTES && value.is_ascii()
}

enum BorrowedLibraryMatch<'a> {
    Match {
        profile_id: &'a str,
        cosine: f32,
        normalised: bool,
    },
    Unknown,
    NoEvidence,
}

struct LibraryMatchScratch {
    scores: Vec<f32>,
    cohort: Vec<f32>,
}

impl LibraryMatchScratch {
    fn new(profiles: usize) -> Self {
        let references =
            reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG).len();
        Self {
            scores: Vec::with_capacity(profiles),
            cohort: Vec::with_capacity(profiles + references),
        }
    }
}

/// Admission only for bounded planner reads; the library itself is retained.
/// Check borrowed keys before any matcher hashes them repeatedly.
fn boundary_library_key_work<'a>(
    st: &EngineState,
    candidates: impl Iterator<Item = &'a str>,
) -> Result<usize, BoundaryPlanError> {
    let mut work = st.profile_embeddings.capacity();
    for key in st.profile_embeddings.keys() {
        if key.len() > MAX_ENGINE_KEY_BYTES {
            return Err(BoundaryPlanError::OverCapacity);
        }
        work = work.saturating_add(key.len());
    }
    for id in candidates {
        if id.len() > MAX_ENGINE_KEY_BYTES {
            return Err(BoundaryPlanError::OverCapacity);
        }
        work = work.saturating_add(1);
        if let Some(profile) = st.clusters.get(id).and_then(|c| c.identity.profile_id()) {
            if profile.len() > MAX_ENGINE_KEY_BYTES {
                return Err(BoundaryPlanError::OverCapacity);
            }
            work = work.saturating_add(profile.len());
        }
    }
    if work > 800_000 {
        return Err(BoundaryPlanError::OverCapacity);
    }
    Ok(work)
}

struct EngineState {
    /// Non-wrapping audit epoch for every attempted write family.
    global_write_epoch: u64,
    /// Non-wrapping dependency epoch for acoustic assignment inputs only.
    acoustic_assignment_epoch: u64,
    library_identity_epoch: u64,
    clusters: HashMap<String, Cluster>,
    alias_index: HashMap<String, String>,
    /// Labels whose alias was explicitly re-pointed (line correction or
    /// merge). Print batches for these labels must not fork: the re-pointing
    /// already asserted where the voice belongs.
    routed_labels: HashSet<String>,
    /// Clusters detached from their label by a per-line correction. They keep
    /// their past segments but consolidation must not fold them into the
    /// correction target — the user said only *some* lines were misattributed.
    correction_detached: HashSet<String>,
    /// Cluster of the in-flight partial, if any (counts as UI evidence).
    active_partial: Option<String>,
    /// Consecutive confidently-divergent turn embeddings per label. A label
    /// forks only when the streak reaches
    /// [`gates::MIN_CONSECUTIVE_DIVERGENT_TURNS_FOR_FORK`]; any same-voice
    /// turn resets it. Guards named speakers against one noisy sub-turn
    /// stealing their label (2026-07-10 over-splitting regression).
    fork_divergence_streak: HashMap<String, u32>,
    /// Unmatched, clearly-distinct padded embeddings still waiting for a second
    /// sighting before they are allowed to become a person (LUM-0193). Bounded:
    /// a meeting cannot accumulate more pending voices than
    /// [`MAX_PENDING_VOICES`], and the oldest is dropped first.
    pending_voices: Vec<Vec<f32>>,
    /// Next ordinal for engine-allocated wire-label clusters (`L{n}`).
    next_wire_ordinal: u32,
    /// Next ordinal for acoustic-only clusters (`A{n}`) originated by the
    /// engine when the vendor gives no diarization label (LUM-0066).
    next_acoustic_ordinal: u32,
    /// Canonical acoustic embedding per enrolled voice profile (LUM-0055),
    /// seeded from the voice library at session start. Lets `recognize`
    /// veto a string/wire match whose audio contradicts the enrollment, and
    /// powers vendor-agnostic acoustic recognition (LUM-0064).
    profile_embeddings: HashMap<String, Vec<f32>>,
    /// Display name per enrolled voice profile, seeded alongside the
    /// embeddings — the name attached when acoustic recognition fires.
    profile_names: HashMap<String, String>,
    /// Negative acoustic examples per voice profile (LUM-0025 continuous
    /// learning): embeddings the user asserted are NOT this profile's voice.
    /// Seeded from the DB at session start; grown by corrections.
    profile_negatives: HashMap<String, Vec<Vec<f32>>>,
    /// Correction-time negatives awaiting persistence — drained by the
    /// caller (pipeline) which owns DB I/O.
    pending_negative_persist: Vec<(String, Vec<f32>)>,
    /// `(cluster_id, profile_id)` pairs already folded into the persisted
    /// voice-library centroid this session. Enrollment (rename → link, or
    /// repeat link) can fire more than once for the same cluster/profile; the
    /// DB save is a count-weighted MERGE, so re-persisting the same session
    /// centroid would count its observations twice and drag the stored
    /// centroid toward this one session with ever-growing weight. This gates
    /// the acoustic save to once per pair per session.
    acoustic_enrolled: HashSet<(String, String)>,
}

/// Checked engine write guard. Epoch successors are reserved before mutable
/// access and published exactly once on drop, so `u64::MAX` closes mutation
/// without reusing an ABA token.
struct EngineWriteGuard<'a> {
    state: RwLockWriteGuard<'a, EngineState>,
    next_global_epoch: u64,
    next_assignment_epoch: Option<u64>,
    next_library_identity_epoch: Option<u64>,
}

impl Deref for EngineWriteGuard<'_> {
    type Target = EngineState;

    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

impl DerefMut for EngineWriteGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.state
    }
}

impl Drop for EngineWriteGuard<'_> {
    fn drop(&mut self) {
        self.state.global_write_epoch = self.next_global_epoch;
        if let Some(next) = self.next_library_identity_epoch {
            self.state.library_identity_epoch = next;
        }
        if let Some(next) = self.next_assignment_epoch {
            self.state.acoustic_assignment_epoch = next;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoundaryPlanError {
    OverCapacity,
    RevisionExhausted,
    UnsupportedEmbedding,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FixedBoundaryKey {
    len: u8,
    bytes: [u8; MAX_ENGINE_KEY_BYTES],
}

impl FixedBoundaryKey {
    pub(crate) fn from_str(value: &str) -> Result<Self, BoundaryPlanError> {
        if !bounded_engine_key(value) {
            return Err(BoundaryPlanError::OverCapacity);
        }
        let mut bytes = [0; MAX_ENGINE_KEY_BYTES];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            len: value.len() as u8,
            bytes,
        })
    }

    pub(crate) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FixedBoundaryEmbedding {
    len: u16,
    values: [f32; 256],
}

impl FixedBoundaryEmbedding {
    pub(crate) fn from_slice(value: &[f32]) -> Result<Self, BoundaryPlanError> {
        if !matches!(value.len(), 192 | 256) || !is_usable_embedding(value) {
            return Err(BoundaryPlanError::UnsupportedEmbedding);
        }
        let mut values = [0.0; 256];
        values[..value.len()].copy_from_slice(value);
        Ok(Self {
            len: value.len() as u16,
            values,
        })
    }

    pub(crate) fn as_slice(&self) -> &[f32] {
        &self.values[..self.len as usize]
    }

    fn as_mut_slice(&mut self) -> &mut [f32] {
        &mut self.values[..self.len as usize]
    }

    fn to_vec(self) -> Vec<f32> {
        self.as_slice().to_vec()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BoundaryAcousticCandidate {
    pub(crate) id: FixedBoundaryKey,
    pub(crate) label: FixedBoundaryKey,
    pub(crate) centroid: FixedBoundaryEmbedding,
    pub(crate) observations: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoundaryEngineProjection {
    pub(crate) assignment_epoch: u64,
    pub(crate) library_identity_epoch: u64,
    pub(crate) next_acoustic_ordinal: u32,
    pub(crate) candidates: Vec<BoundaryAcousticCandidate>,
    pub(crate) cluster_count: usize,
    pub(crate) alias_count: usize,
    pub(crate) lock_visits: usize,
    pub(crate) bytes: usize,
    pending_voices: Vec<FixedBoundaryEmbedding>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BoundaryEmbeddingInput {
    pub(crate) embedding: FixedBoundaryEmbedding,
    pub(crate) padded: bool,
}

#[derive(Debug)]
enum BoundaryEngineOperation {
    ReplaceEmbedding {
        id: String,
        embedding: Vec<f32>,
        observations: u32,
        updated_at: i64,
    },
    Insert {
        id: String,
        cluster: Cluster,
        alias_label: String,
        alias_target: String,
    },
}

#[derive(Debug)]
pub(crate) struct BoundaryEnginePlan {
    expected_assignment_epoch: u64,
    expected_library_identity_epoch: u64,
    expected_next_acoustic_ordinal: u32,
    planned_next_acoustic_ordinal: u32,
    expected_cluster_count: usize,
    expected_alias_count: usize,
    operations: [Option<BoundaryEngineOperation>; 2],
    result_cluster_ids: [Option<FixedBoundaryKey>; 2],
    pending_voices: Vec<Vec<f32>>,
    pub(crate) primitive_visits: usize,
    pub(crate) owned_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoundaryCommitError {
    Stale,
    Exhausted,
    Capacity,
}

pub(crate) struct SealedBoundaryEngineCommit<'a> {
    state: RwLockWriteGuard<'a, EngineState>,
    plan: BoundaryEnginePlan,
    next_global_epoch: u64,
    next_assignment_epoch: u64,
    next_library_identity_epoch: u64,
    applied: bool,
}

pub(crate) struct BoundaryEngineGarbage {
    displaced_pending_voices: Option<Vec<Vec<f32>>>,
}

impl BoundaryEngineGarbage {
    fn empty() -> Self {
        Self {
            displaced_pending_voices: None,
        }
    }
}

pub(crate) struct BoundaryEngineCommitOutput {
    pub(crate) _result_cluster_ids: [Option<FixedBoundaryKey>; 2],
    pub(crate) operation_count: usize,
    pub(crate) _garbage: BoundaryEngineGarbage,
    #[cfg(test)]
    pub(crate) allocation_marks: [usize; 6],
}

impl BoundaryEnginePlan {
    pub(crate) fn result_cluster_ids(&self) -> [Option<FixedBoundaryKey>; 2] {
        self.result_cluster_ids
    }
}

impl SealedBoundaryEngineCommit<'_> {
    pub(crate) fn expected_assignment_epoch(&self) -> u64 {
        self.plan.expected_assignment_epoch
    }

    /// Infallible after the coordinator validated every engine/buffer
    /// precondition. All displaced heap owners move into fixed garbage slots
    /// and are dropped by the caller after releasing every commit lock/gate.
    pub(crate) fn apply_prevalidated(&mut self) -> BoundaryEngineCommitOutput {
        debug_assert!(!self.applied);
        #[cfg(test)]
        let mut allocation_marks = [0usize; 6];
        #[cfg(test)]
        {
            allocation_marks[0] =
                crate::live_transcript_buffer::boundary_commit_allocations::count();
        }
        let mut garbage = BoundaryEngineGarbage::empty();
        let mut operation_count = 0usize;
        #[allow(clippy::unused_enumerate_index)]
        for (_index, operation) in self.plan.operations.iter_mut().enumerate() {
            let Some(operation) = operation.take() else {
                continue;
            };
            operation_count += 1;
            match operation {
                BoundaryEngineOperation::ReplaceEmbedding {
                    id,
                    embedding,
                    observations,
                    updated_at,
                } => {
                    let cluster = self
                        .state
                        .clusters
                        .get_mut(&id)
                        .expect("sealed replacement cluster prevalidated");
                    cluster.embedding = Some(embedding);
                    cluster.embedding_count = observations;
                    cluster.updated_at = Some(updated_at);
                }
                BoundaryEngineOperation::Insert {
                    id,
                    cluster,
                    alias_label,
                    alias_target,
                } => {
                    debug_assert!(self.state.clusters.insert(id, cluster).is_none());
                    debug_assert!(self
                        .state
                        .alias_index
                        .insert(alias_label, alias_target)
                        .is_none());
                }
            }
            #[cfg(test)]
            {
                allocation_marks[_index + 1] =
                    crate::live_transcript_buffer::boundary_commit_allocations::count();
            }
        }
        std::mem::swap(
            &mut self.state.pending_voices,
            &mut self.plan.pending_voices,
        );
        garbage.displaced_pending_voices = Some(std::mem::take(&mut self.plan.pending_voices));
        #[cfg(test)]
        {
            allocation_marks[3] =
                crate::live_transcript_buffer::boundary_commit_allocations::count();
        }
        self.state.next_acoustic_ordinal = self.plan.planned_next_acoustic_ordinal;
        self.applied = true;
        let result_cluster_ids = std::mem::take(&mut self.plan.result_cluster_ids);
        #[cfg(test)]
        {
            allocation_marks[4] =
                crate::live_transcript_buffer::boundary_commit_allocations::count();
            allocation_marks[5] = operation_count;
        }
        BoundaryEngineCommitOutput {
            _result_cluster_ids: result_cluster_ids,
            operation_count,
            _garbage: garbage,
            #[cfg(test)]
            allocation_marks,
        }
    }
}

impl Drop for SealedBoundaryEngineCommit<'_> {
    fn drop(&mut self) {
        if self.applied {
            self.state.global_write_epoch = self.next_global_epoch;
            self.state.acoustic_assignment_epoch = self.next_assignment_epoch;
            self.state.library_identity_epoch = self.next_library_identity_epoch;
        }
    }
}

/// Cap on stored negative examples per profile — oldest are dropped. Keeps
/// the match loop cheap and bounds the effect of ancient corrections.
const MAX_NEGATIVES_PER_PROFILE: usize = 16;

/// Two negative examples this close in cosine are treated as the SAME
/// correction — a re-seed (session restart, streamer reconnect) or a repeat
/// correction of the same voice must not stack duplicate negatives, which
/// would silently over-bias the profile toward `Unknown`.
const NEGATIVE_DEDUP_COSINE: f32 = 0.999;

/// Push a (normalized) negative example into a bucket, skipping near-duplicates
/// and evicting the oldest past the cap. Shared by the DB seed path and
/// correction-time recording so neither can inflate the bucket. Returns `true`
/// when the example was genuinely new (not a near-duplicate).
fn push_negative_dedup(bucket: &mut Vec<Vec<f32>>, emb: Vec<f32>) -> bool {
    if bucket
        .iter()
        .any(|existing| gates::cosine_similarity(existing, &emb) >= NEGATIVE_DEDUP_COSINE)
    {
        return false;
    }
    bucket.push(emb);
    let overflow = bucket.len().saturating_sub(MAX_NEGATIVES_PER_PROFILE);
    if overflow > 0 {
        bucket.drain(0..overflow);
    }
    true
}

/// L2-normalize in place; leaves an all-zero vector untouched.
/// Count-weighted centroid fold (shared by the in-session cluster merge and
/// the LUM-0078 pull-time voiceprint merge): folds `other` (n_b observations)
/// into `centroid` (n_a observations), L2-normalizes, and returns the merged
/// observation count. No-ops on dimension mismatch or zero total weight.
pub(crate) fn count_weighted_fold(centroid: &mut [f32], n_a: u32, other: &[f32], n_b: u32) -> u32 {
    if centroid.len() != other.len() {
        return n_a;
    }
    let (wa, wb) = (n_a as f32, n_b as f32);
    if wa + wb <= 0.0 {
        return n_a;
    }
    for (acc, x) in centroid.iter_mut().zip(other.iter()) {
        *acc = (*acc * wa + *x * wb) / (wa + wb);
    }
    l2_normalize(centroid);
    n_a.saturating_add(n_b)
}

pub(crate) fn l2_normalize(v: &mut [f32]) {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    // A NaN norm fails `> 0.0` and leaves the NaN in place, so the finite check
    // is doing real work.
    //
    // The `MIN_POSITIVE` floor is not, and the comment here used to claim it
    // was: measured, the smallest nonzero norm any f32 vector can produce is
    // 3.74e-23, because the sum of squares underflows to exactly zero before a
    // denormal norm is reachable. `norm > 0.0` already covers it. Kept as a
    // floor rather than widened back, because it costs nothing and states the
    // intent — but it is not load-bearing, and the test that claimed to exercise
    // it was passing before the guard existed (LUM-0199).
    if norm.is_finite() && norm > f32::MIN_POSITIVE {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

/// A turn embedding is only evidence if every component is a real number.
///
/// Non-finite components arrive from a corrupt frame, a resampler that divided
/// by zero, or a profile vector loaded from somewhere it should not have been.
/// Clustering state outlives the turn that created it, so admitting one here
/// does not spoil one row — it spoils that voice for the rest of the meeting.
pub(crate) fn is_usable_embedding(embedding: &[f32]) -> bool {
    if embedding.is_empty() || !embedding.iter().all(|value| value.is_finite()) {
        return false;
    }
    // Finite components are not enough: components large enough to overflow the
    // sum of squares give an infinite norm, so the vector survives this check
    // and is then left un-normalised by `l2_normalize`. Requiring the norm
    // itself to be usable closes that, and is the same question the caller is
    // really asking.
    let norm_squared: f32 = embedding.iter().map(|value| value * value).sum();
    norm_squared.is_finite() && norm_squared > 0.0
}

/// Single source of truth for speaker identity during a live session.
pub struct SpeakerEngine {
    meeting_id: String,
    /// Cosine cutoff for folding a turn into an existing acoustic voice
    /// (LUM-0056). Server/dashboard-tunable; defaults to
    /// [`gates::MIN_ACOUSTIC_COSINE_FOR_MATCH`] when config is unset.
    match_threshold: f32,
    state: RwLock<EngineState>,
}

/// The internal outcome of one acoustic assignment decision.
enum InnerAssignment {
    /// Folded into an existing voice.
    Matched(String),
    /// Originated a new cluster.
    Originated(String),
    /// Origination was refused. `remembered` is true when the embedding was
    /// distinct enough to be remembered as a pending voice (a second
    /// resembling sighting can still originate it), false when it fell in
    /// the gray zone between the match and distinct floors and was forgotten
    /// outright — same-voice drift lives there.
    Refused { remembered: bool },
}

impl InnerAssignment {
    fn cluster_id(self) -> Option<String> {
        match self {
            Self::Matched(id) | Self::Originated(id) => Some(id),
            Self::Refused { .. } => None,
        }
    }
}

/// What a corroborated acoustic assignment decided (LUM-0244) — the live
/// path's richer answer, so the embedding worker can tell "a voice was born"
/// apart from "a voice was only suspected", and keep the first sighting's
/// span for the re-point that makes the suspicion retroactively useful.
#[derive(Debug)]
pub enum AcousticAssignment {
    /// The turn folded into an existing voice.
    Matched(String),
    /// A new cluster was created — only after the voice was seen twice (or a
    /// cannot-link verdict stood in for the second sighting).
    Originated(String),
    /// Clearly a new voice, but seen for the first time: remembered as a
    /// pending voice; a second resembling sighting originates it. The caller
    /// should remember this turn's span so the first sighting's rows can be
    /// re-pointed to the cluster once the voice is born.
    PendingFirstSighting,
    /// In the gray zone between the match and distinct floors: refused and
    /// forgotten — the decided trade prefers an unattributed row over an
    /// invented participant.
    Refused,
}

impl SpeakerEngine {
    /// Compiled-default constructor. Production resolves the managed threshold
    /// and calls [`Self::with_threshold`]; only tests use this convenience.
    #[cfg(test)]
    pub fn new(meeting_id: String) -> Self {
        Self::with_threshold(meeting_id, gates::MIN_ACOUSTIC_COSINE_FOR_MATCH)
    }

    /// Construct with an explicit acoustic match threshold (from managed
    /// config). Clamped to a sane band so a bad config value can't disable
    /// clustering (too high → everything splits) or collapse it (too low →
    /// everyone merges).
    pub fn with_threshold(meeting_id: String, match_threshold: f32) -> Self {
        Self {
            meeting_id,
            match_threshold: match_threshold.clamp(0.35, 0.90),
            state: RwLock::new(EngineState {
                global_write_epoch: 0,
                acoustic_assignment_epoch: 0,
                library_identity_epoch: 0,
                clusters: HashMap::with_capacity(MAX_SESSION_CLUSTERS),
                alias_index: HashMap::with_capacity(MAX_ALIAS_ENTRIES),
                routed_labels: HashSet::with_capacity(MAX_ROUTED_LABELS),
                correction_detached: HashSet::new(),
                active_partial: None,
                fork_divergence_streak: HashMap::with_capacity(MAX_FORK_DIVERGENCE_STREAKS),
                pending_voices: Vec::with_capacity(MAX_PENDING_VOICES),
                next_wire_ordinal: 0,
                next_acoustic_ordinal: 0,
                profile_embeddings: HashMap::new(),
                profile_names: HashMap::new(),
                profile_negatives: HashMap::new(),
                pending_negative_persist: Vec::new(),
                acoustic_enrolled: HashSet::new(),
            }),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, EngineState> {
        self.state.read().unwrap_or_else(|e| e.into_inner())
    }

    /// The sole raw write-lock constructor. No other production or test path
    /// may call `state.write()` directly.
    fn state_write_lock(&self) -> RwLockWriteGuard<'_, EngineState> {
        self.state.write().unwrap_or_else(|e| e.into_inner())
    }

    fn write_checked(&self, assignment: bool, library: bool) -> Option<EngineWriteGuard<'_>> {
        let state = self.state_write_lock();
        if state.clusters.len() > MAX_SESSION_CLUSTERS {
            return None;
        }
        let next_global_epoch = state.global_write_epoch.checked_add(1)?;
        let next_assignment_epoch = if assignment {
            Some(state.acoustic_assignment_epoch.checked_add(1)?)
        } else {
            None
        };
        let next_library_identity_epoch = if assignment || library {
            Some(state.library_identity_epoch.checked_add(1)?)
        } else {
            None
        };
        Some(EngineWriteGuard {
            state,
            next_global_epoch,
            next_assignment_epoch,
            next_library_identity_epoch,
        })
    }

    fn write_assignment(&self) -> Option<EngineWriteGuard<'_>> {
        self.write_checked(true, true)
    }

    fn write_metadata(&self) -> Option<EngineWriteGuard<'_>> {
        self.write_checked(false, false)
    }

    fn write_library(&self) -> Option<EngineWriteGuard<'_>> {
        self.write_checked(false, true)
    }

    /// Legacy databases may contain sessions produced before the hard cluster
    /// cap existed. Once observed, ordinary live identity work must quarantine
    /// that state before any scan, allocation, or mutation; boundary planning
    /// is not a special case.
    fn legacy_cluster_state_over_capacity(&self) -> bool {
        self.read().clusters.len() > MAX_SESSION_CLUSTERS
    }

    /// Restore a historical centroid for migration/withdrawal regression tests.
    /// Live callers must use admission-checked observation APIs.
    #[cfg(test)]
    pub(crate) fn restore_historical_embedding_for_test(
        &self,
        id: &str,
        mut embedding: Vec<f32>,
        observations: u32,
    ) {
        assert!(observations > 0 && is_usable_embedding(&embedding));
        l2_normalize(&mut embedding);
        let mut st = self.write_assignment().unwrap();
        let c = st.clusters.get_mut(id).unwrap();
        c.embedding = Some(embedding);
        c.embedding_count = observations;
    }

    /// Nonallocating dependency check for the prepared late row transaction.
    pub(crate) fn acoustic_assignment_epoch(&self) -> (u64, u64) {
        let st = self.read();
        (st.acoustic_assignment_epoch, st.library_identity_epoch)
    }

    pub(crate) fn snapshot_local_boundary_candidates(
        &self,
    ) -> Result<BoundaryEngineProjection, BoundaryPlanError> {
        let mut candidates = Vec::with_capacity(MAX_SESSION_CLUSTERS);
        let mut pending_voices = Vec::with_capacity(MAX_PENDING_VOICES);
        let state = self.read();
        #[cfg(test)]
        let lock_allocations_before =
            crate::live_transcript_buffer::boundary_commit_allocations::counts();
        if state.clusters.len() > MAX_SESSION_CLUSTERS
            || state.alias_index.len() > MAX_ALIAS_ENTRIES
            || state.routed_labels.len() > MAX_ROUTED_LABELS
            || state.fork_divergence_streak.len() > MAX_FORK_DIVERGENCE_STREAKS
            || state.pending_voices.len() > MAX_PENDING_VOICES
        {
            return Err(BoundaryPlanError::OverCapacity);
        }
        let mut bytes = 0usize;
        let mut lock_visits = 0usize;
        for cluster in state.clusters.values() {
            lock_visits += 1;
            if !bounded_engine_key(&cluster.id) || !bounded_engine_key(&cluster.label) {
                return Err(BoundaryPlanError::OverCapacity);
            }
            let Some(centroid) = cluster.embedding.as_ref() else {
                continue;
            };
            if !matches!(centroid.len(), 192 | 256) || !is_usable_embedding(centroid) {
                return Err(BoundaryPlanError::UnsupportedEmbedding);
            }
            bytes = bytes
                .checked_add(cluster.id.len())
                .and_then(|value| value.checked_add(cluster.label.len()))
                .and_then(|value| value.checked_add(centroid.len() * size_of::<f32>()))
                .ok_or(BoundaryPlanError::OverCapacity)?;
            if bytes > MAX_BOUNDARY_ENGINE_PROJECTION_BYTES {
                return Err(BoundaryPlanError::OverCapacity);
            }
            candidates.push(BoundaryAcousticCandidate {
                id: FixedBoundaryKey::from_str(&cluster.id)?,
                label: FixedBoundaryKey::from_str(&cluster.label)?,
                centroid: FixedBoundaryEmbedding::from_slice(centroid)?,
                observations: cluster.embedding_count,
            });
        }
        for embedding in &state.pending_voices {
            let fixed = FixedBoundaryEmbedding::from_slice(embedding)?;
            bytes = bytes
                .checked_add(size_of_val(fixed.as_slice()))
                .filter(|value| *value <= MAX_BOUNDARY_ENGINE_PROJECTION_BYTES)
                .ok_or(BoundaryPlanError::OverCapacity)?;
            pending_voices.push(fixed);
        }
        #[cfg(test)]
        crate::live_transcript_buffer::boundary_planner_test_metrics::record_engine_lock(
            lock_allocations_before,
        );
        Ok(BoundaryEngineProjection {
            assignment_epoch: state.acoustic_assignment_epoch,
            library_identity_epoch: state.library_identity_epoch,
            next_acoustic_ordinal: state.next_acoustic_ordinal,
            candidates,
            cluster_count: state.clusters.len(),
            alias_count: state.alias_index.len(),
            lock_visits,
            bytes,
            pending_voices,
        })
    }

    #[cfg(test)]
    pub(crate) fn plan_local_boundary_assignments(
        &self,
        inputs: [Option<BoundaryEmbeddingInput>; 2],
        cancelled: &dyn crate::live_transcript_buffer::BoundaryCancellation,
    ) -> Result<BoundaryEnginePlan, BoundaryPlanError> {
        if inputs.iter().all(Option::is_none) {
            return Err(BoundaryPlanError::UnsupportedEmbedding);
        }
        let projection = self.snapshot_local_boundary_candidates()?;
        Self::plan_local_boundary_assignments_from_projection(
            projection,
            self.match_threshold,
            inputs,
            cancelled,
            &mut |assignment, library, candidates, input, visits| {
                self.boundary_library_eligibility(
                    assignment, library, candidates, input, visits, cancelled,
                )
            },
        )
    }

    pub(crate) fn boundary_match_threshold(&self) -> f32 {
        self.match_threshold
    }

    pub(crate) fn plan_local_boundary_assignments_from_projection(
        projection: BoundaryEngineProjection,
        match_threshold: f32,
        inputs: [Option<BoundaryEmbeddingInput>; 2],
        cancelled: &dyn crate::live_transcript_buffer::BoundaryCancellation,
        guard: &mut impl FnMut(
            u64,
            u64,
            &[BoundaryAcousticCandidate],
            &BoundaryEmbeddingInput,
            &mut usize,
        ) -> Result<[bool; MAX_SESSION_CLUSTERS], BoundaryPlanError>,
    ) -> Result<BoundaryEnginePlan, BoundaryPlanError> {
        if inputs.iter().all(Option::is_none) {
            return Err(BoundaryPlanError::UnsupportedEmbedding);
        }
        if cancelled.cancelled() {
            return Err(BoundaryPlanError::Cancelled);
        }
        let mut simulated = projection.candidates;
        let mut pending_voices = projection.pending_voices;
        let mut replacements: [Option<(FixedBoundaryKey, FixedBoundaryEmbedding, u32)>; 2] =
            std::array::from_fn(|_| None);
        let mut inserts: [Option<Cluster>; 2] = std::array::from_fn(|_| None);
        let mut insert_count = 0usize;
        let mut result_cluster_ids: [Option<FixedBoundaryKey>; 2] = std::array::from_fn(|_| None);
        let mut next_acoustic_ordinal = projection.next_acoustic_ordinal;
        let mut primitive_visits = projection.lock_visits;

        for (input_index, mut input) in inputs.into_iter().enumerate() {
            let Some(mut input) = input.take() else {
                continue;
            };
            if !matches!(input.embedding.as_slice().len(), 192 | 256)
                || !is_usable_embedding(input.embedding.as_slice())
            {
                return Err(BoundaryPlanError::UnsupportedEmbedding);
            }
            l2_normalize(input.embedding.as_mut_slice());
            let allowed = guard(
                projection.assignment_epoch,
                projection.library_identity_epoch,
                &simulated,
                &input,
                &mut primitive_visits,
            )?;
            let mut best: Option<(f32, usize)> = None;
            for (candidate_index, candidate) in simulated.iter().enumerate() {
                primitive_visits = primitive_visits
                    .checked_add(1)
                    .ok_or(BoundaryPlanError::OverCapacity)?;
                if primitive_visits > 800_000 {
                    return Err(BoundaryPlanError::OverCapacity);
                }
                if primitive_visits % 64 == 0 && cancelled.cancelled() {
                    return Err(BoundaryPlanError::Cancelled);
                }
                if !allowed[candidate_index] {
                    continue;
                }
                if candidate.centroid.as_slice().len() != input.embedding.as_slice().len() {
                    continue;
                }
                let cosine = gates::cosine_similarity(
                    candidate.centroid.as_slice(),
                    input.embedding.as_slice(),
                );
                if best.as_ref().is_none_or(|(score, _)| cosine > *score) {
                    best = Some((cosine, candidate_index));
                }
            }
            if let Some((cosine, candidate_index)) = best {
                if cosine >= match_threshold {
                    let candidate = &mut simulated[candidate_index];
                    result_cluster_ids[input_index] = Some(candidate.id);
                    if !input.padded {
                        let count = candidate.observations;
                        let centroid_len = candidate.centroid.len as usize;
                        count_weighted_fold(
                            &mut candidate.centroid.values[..centroid_len],
                            count,
                            input.embedding.as_slice(),
                            1,
                        );
                        candidate.observations = count
                            .checked_add(1)
                            .ok_or(BoundaryPlanError::RevisionExhausted)?;
                        if let Some(created) = inserts
                            .iter_mut()
                            .flatten()
                            .find(|c| c.id == candidate.id.as_str())
                        {
                            created.embedding = Some(candidate.centroid.to_vec());
                            created.embedding_count = candidate.observations;
                            continue;
                        }
                        if let Some(existing) = replacements
                            .iter_mut()
                            .flatten()
                            .find(|(id, _, _)| id == &candidate.id)
                        {
                            existing.1 = candidate.centroid;
                            existing.2 = candidate.observations;
                        } else {
                            let Some(slot) = replacements.iter_mut().find(|slot| slot.is_none())
                            else {
                                return Err(BoundaryPlanError::OverCapacity);
                            };
                            *slot =
                                Some((candidate.id, candidate.centroid, candidate.observations));
                        }
                    }
                    continue;
                }
            }

            // Only padded inputs are corroboration-gated here. An unpadded
            // boundary inference still originates on first sighting, and that
            // is deliberate (LUM-0244): this job exists because the vendor
            // itself signalled a boundary, and that signal is the
            // corroboration analog pyannote's cannot-link verdict provides on
            // the worker path. The signal-free 4 s clock contexts are where
            // uncorroborated origination minted phantoms; that gate lives in
            // `assign_turn_acoustically_corroborated`, not here.
            if input.padded {
                let corroborated = pending_voices.iter().position(|pending| {
                    pending.as_slice().len() == input.embedding.as_slice().len()
                        && (gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
                            ..gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION)
                            .contains(&gates::cosine_similarity(
                                pending.as_slice(),
                                input.embedding.as_slice(),
                            ))
                });
                if let Some(index) = corroborated {
                    pending_voices.remove(index);
                } else {
                    if pending_voices.len() >= MAX_PENDING_VOICES {
                        pending_voices.remove(0);
                    }
                    pending_voices.push(input.embedding);
                    continue;
                }
            }

            if projection.cluster_count + insert_count >= MAX_AUTOMATIC_SESSION_CLUSTERS {
                continue;
            }
            next_acoustic_ordinal = next_acoustic_ordinal
                .checked_add(1)
                .ok_or(BoundaryPlanError::RevisionExhausted)?;
            let label = format!("A{next_acoustic_ordinal}");
            if !bounded_engine_key(&label) {
                return Err(BoundaryPlanError::OverCapacity);
            }
            let id = new_cluster_id();
            let cluster = Cluster {
                id: id.clone(),
                label: label.clone(),
                identity: Identity::Anonymous,
                prints: Vec::new(),
                embedding: Some(input.embedding.as_slice().to_vec()),
                embedding_count: 1,
                auto_named_below_authority: false,
                auto_name_verified_at: 0,
                auto_name_cohort_normalised: false,
                created_at: now_ms(),
                updated_at: None,
            };
            simulated.push(BoundaryAcousticCandidate {
                id: FixedBoundaryKey::from_str(&id)?,
                label: FixedBoundaryKey::from_str(&label)?,
                centroid: input.embedding,
                observations: 1,
            });
            result_cluster_ids[input_index] = Some(FixedBoundaryKey::from_str(&id)?);
            inserts[insert_count] = Some(cluster);
            insert_count += 1;
        }

        if cancelled.cancelled() {
            return Err(BoundaryPlanError::Cancelled);
        }
        let mut operations: [Option<BoundaryEngineOperation>; 2] = std::array::from_fn(|_| None);
        let mut operation_index = 0usize;
        for (id, centroid, observations) in replacements.into_iter().flatten() {
            operations[operation_index] = Some(BoundaryEngineOperation::ReplaceEmbedding {
                id: id.as_str().to_string(),
                embedding: centroid.to_vec(),
                observations,
                updated_at: now_ms(),
            });
            operation_index += 1;
        }
        for cluster in inserts.into_iter().flatten() {
            if operation_index >= operations.len() {
                return Err(BoundaryPlanError::OverCapacity);
            }
            let id = cluster.id.clone();
            operations[operation_index] = Some(BoundaryEngineOperation::Insert {
                id: id.clone(),
                alias_label: cluster.label.clone(),
                alias_target: id,
                cluster,
            });
            operation_index += 1;
        }
        let owned_bytes = projection
            .bytes
            .saturating_add(MAX_BOUNDARY_LIBRARY_SCRATCH_BYTES)
            .saturating_add(
                simulated
                    .iter()
                    .map(|candidate| {
                        candidate.id.as_str().len()
                            + candidate.label.as_str().len()
                            + size_of_val(candidate.centroid.as_slice())
                    })
                    .sum::<usize>(),
            )
            .saturating_add(
                pending_voices
                    .iter()
                    .map(|embedding| size_of_val(embedding.as_slice()))
                    .sum::<usize>(),
            );
        if owned_bytes > 8 * 1024 * 1024 {
            return Err(BoundaryPlanError::OverCapacity);
        }
        Ok(BoundaryEnginePlan {
            expected_assignment_epoch: projection.assignment_epoch,
            expected_library_identity_epoch: projection.library_identity_epoch,
            expected_next_acoustic_ordinal: projection.next_acoustic_ordinal,
            planned_next_acoustic_ordinal: next_acoustic_ordinal,
            expected_cluster_count: projection.cluster_count,
            expected_alias_count: projection.alias_count,
            operations,
            result_cluster_ids,
            pending_voices: pending_voices
                .into_iter()
                .map(FixedBoundaryEmbedding::to_vec)
                .collect(),
            primitive_visits,
            owned_bytes,
        })
    }

    /// Acquire the engine stage of the sealed boundary transaction. The caller
    /// must then acquire segments and timeline in the documented coordinator
    /// order before invoking `apply_prevalidated`.
    pub(crate) fn prepare_local_boundary_commit(
        &self,
        plan: BoundaryEnginePlan,
    ) -> Result<SealedBoundaryEngineCommit<'_>, BoundaryCommitError> {
        let state = self.state_write_lock();
        let next_global_epoch = state
            .global_write_epoch
            .checked_add(1)
            .ok_or(BoundaryCommitError::Exhausted)?;
        let next_assignment_epoch = state
            .acoustic_assignment_epoch
            .checked_add(1)
            .ok_or(BoundaryCommitError::Exhausted)?;
        if state.acoustic_assignment_epoch != plan.expected_assignment_epoch
            || state.library_identity_epoch != plan.expected_library_identity_epoch
            || state.next_acoustic_ordinal != plan.expected_next_acoustic_ordinal
            || state.clusters.len() != plan.expected_cluster_count
            || state.alias_index.len() != plan.expected_alias_count
        {
            return Err(BoundaryCommitError::Stale);
        }
        let inserts = plan
            .operations
            .iter()
            .filter(|operation| matches!(operation, Some(BoundaryEngineOperation::Insert { .. })))
            .count();
        if state.clusters.len().saturating_add(inserts) > MAX_AUTOMATIC_SESSION_CLUSTERS
            || state.alias_index.len().saturating_add(inserts) > MAX_ALIAS_ENTRIES
            || state.clusters.capacity() < state.clusters.len().saturating_add(inserts)
            || state.alias_index.capacity() < state.alias_index.len().saturating_add(inserts)
        {
            return Err(BoundaryCommitError::Capacity);
        }
        for operation in plan.operations.iter().flatten() {
            match operation {
                BoundaryEngineOperation::ReplaceEmbedding { id, .. }
                    if !state.clusters.contains_key(id) =>
                {
                    return Err(BoundaryCommitError::Stale);
                }
                BoundaryEngineOperation::Insert {
                    id, alias_label, ..
                } if state.clusters.contains_key(id)
                    || state.alias_index.contains_key(alias_label) =>
                {
                    return Err(BoundaryCommitError::Stale);
                }
                _ => {}
            }
        }
        let next_library_identity_epoch = state
            .library_identity_epoch
            .checked_add(1)
            .ok_or(BoundaryCommitError::Exhausted)?;
        Ok(SealedBoundaryEngineCommit {
            state,
            plan,
            next_global_epoch,
            next_assignment_epoch,
            next_library_identity_epoch,
            applied: false,
        })
    }

    // ------------------------------------------------------------------
    // Label resolution
    // ------------------------------------------------------------------

    /// Resolve a vendor label to its cluster, creating one when unseen.
    /// Wire labels (`lumen-{pid}`) reuse the cluster already linked to that
    /// profile when one exists; otherwise they allocate a session-internal
    /// `L{n}` cluster (never stealing a native `S{n}` slot).
    pub fn resolve_label(&self, raw_label: &str) -> Option<Resolved> {
        let label = raw_label.trim();
        if !bounded_engine_key(label) {
            return None;
        }
        if let Some(id) = self.read().alias_index.get(label) {
            return Some(Resolved {
                cluster_id: id.clone(),
                created: false,
            });
        }
        if self.legacy_cluster_state_over_capacity() {
            return None;
        }
        let mut st = self.write_assignment()?;
        // Re-check under the write lock (another thread may have raced).
        if let Some(id) = st.alias_index.get(label) {
            return Some(Resolved {
                cluster_id: id.clone(),
                created: false,
            });
        }
        if let Some(profile_id) = parse_enrollment_wire_label(label) {
            // Same enrolled voice already present this session — alias the
            // wire label onto that cluster instead of forking a new one.
            if let Some(existing) = st
                .clusters
                .values()
                .find(|c| c.identity.profile_id() == Some(profile_id))
                .map(|c| c.id.clone())
            {
                if !Self::can_insert_alias(&st, label) {
                    return None;
                }
                st.alias_index.insert(label.to_string(), existing.clone());
                return Some(Resolved {
                    cluster_id: existing,
                    created: false,
                });
            }
            if st.alias_index.len() > MAX_ALIAS_ENTRIES.saturating_sub(2) {
                return None;
            }
            st.next_wire_ordinal = st.next_wire_ordinal.checked_add(1)?;
            let internal = format!("L{}", st.next_wire_ordinal);
            let id = Self::insert_automatic_cluster(&mut st, &internal, Identity::Anonymous)?;
            st.alias_index.insert(label.to_string(), id.clone());
            return Some(Resolved {
                cluster_id: id,
                created: true,
            });
        }
        let id = Self::insert_automatic_cluster(&mut st, label, Identity::Anonymous)?;
        Some(Resolved {
            cluster_id: id,
            created: true,
        })
    }

    /// Alias lookup without creation. `None` for labels never seen.
    pub fn cluster_id_for_label(&self, raw_label: &str) -> Option<String> {
        let label = raw_label.trim();
        if label.is_empty() {
            return None;
        }
        self.read().alias_index.get(label).cloned()
    }

    fn can_insert_alias(st: &EngineState, label: &str) -> bool {
        bounded_engine_key(label)
            && (st.alias_index.contains_key(label) || st.alias_index.len() < MAX_ALIAS_ENTRIES)
    }

    fn advance_fork_streak(st: &mut EngineState, label: &str) -> Option<u32> {
        if !bounded_engine_key(label)
            || (!st.fork_divergence_streak.contains_key(label)
                && st.fork_divergence_streak.len() >= MAX_FORK_DIVERGENCE_STREAKS)
        {
            return None;
        }
        let streak = st
            .fork_divergence_streak
            .entry(label.to_string())
            .or_insert(0);
        *streak = streak.checked_add(1)?;
        Some(*streak)
    }

    #[cfg(test)]
    fn remember_pending_voice(pending_voices: &mut Vec<Vec<f32>>, embedding: Vec<f32>) -> bool {
        if !matches!(embedding.len(), 192 | 256) || !is_usable_embedding(&embedding) {
            return false;
        }
        if pending_voices.len() >= MAX_PENDING_VOICES {
            pending_voices.remove(0);
        }
        pending_voices.push(embedding);
        true
    }

    fn insert_automatic_cluster(
        st: &mut EngineState,
        label: &str,
        identity: Identity,
    ) -> Option<String> {
        if st.clusters.len() >= MAX_AUTOMATIC_SESSION_CLUSTERS
            || st.clusters.len() > MAX_SESSION_CLUSTERS
            || !Self::can_insert_alias(st, label)
        {
            return None;
        }
        let id = new_cluster_id();
        st.clusters.insert(
            id.clone(),
            Cluster {
                id: id.clone(),
                label: label.to_string(),
                identity,
                prints: Vec::new(),
                embedding: None,
                embedding_count: 0,
                auto_named_below_authority: false,
                auto_name_verified_at: 0,
                auto_name_cohort_normalised: false,
                created_at: now_ms(),
                updated_at: None,
            },
        );
        st.alias_index.insert(label.to_string(), id.clone());
        Some(id)
    }

    /// Next unused native-style label (`S{n}`), for fork clusters. Scans both
    /// primary labels and aliases so an allocation can never collide with a
    /// Speechmatics-issued label seen so far.
    fn next_fork_label(st: &EngineState) -> Option<String> {
        let mut max_n: u32 = 0;
        let candidates = st
            .clusters
            .values()
            .map(|c| c.label.as_str())
            .chain(st.alias_index.keys().map(String::as_str));
        for lab in candidates {
            let upper = lab.trim().to_ascii_uppercase();
            if let Some(rest) = upper.strip_prefix('S') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u32>() {
                        max_n = max_n.max(n);
                    }
                }
            }
        }
        Some(format!("S{}", max_n.checked_add(1)?))
    }

    // ------------------------------------------------------------------
    // Live observation
    // ------------------------------------------------------------------

    /// An in-flight partial is tagged with `label`. Creates the cluster when
    /// unseen and marks it the active talker (UI evidence before the first
    /// final commits).
    pub fn observe_partial(&self, label: &str) -> Option<Resolved> {
        if self.legacy_cluster_state_over_capacity() {
            return None;
        }
        let resolved = self.resolve_label(label)?;
        self.write_metadata()?.active_partial = Some(resolved.cluster_id.clone());
        Some(resolved)
    }

    /// A final segment committed for `label`. Clears the active partial.
    pub fn observe_final(&self, label: &str) -> Option<Resolved> {
        if self.legacy_cluster_state_over_capacity() {
            return None;
        }
        let resolved = self.resolve_label(label)?;
        self.write_metadata()?.active_partial = None;
        Some(resolved)
    }

    pub fn active_partial_cluster_id(&self) -> Option<String> {
        self.read().active_partial.clone()
    }

    /// Feed a SpeakersResult print batch for `label`. Unions into the
    /// cluster's stash, or — when both sides carry enough evidence and the
    /// sets are disjoint / far below the same-voice floor — forks a fresh
    /// cluster and re-points the label at it (vendor recycled the label for
    /// a different physical voice). Labels re-pointed by a correction or
    /// merge never fork: the re-pointing already asserted the voice.
    pub fn observe_prints(&self, label: &str, incoming: &[String]) -> Option<PrintsOutcome> {
        if self.legacy_cluster_state_over_capacity() {
            return None;
        }
        let trimmed: Vec<String> = incoming
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if trimmed.is_empty() {
            return None;
        }
        let resolved = self.resolve_label(label)?;
        let mut st = self.write_assignment()?;
        let label_key = label.trim().to_string();
        let existing = st
            .clusters
            .get(&resolved.cluster_id)
            .map(|c| c.prints.clone())
            .unwrap_or_default();

        if !st.routed_labels.contains(&label_key)
            && gates::should_fork_on_prints(&existing, &trimmed)
        {
            let fork_label = Self::next_fork_label(&st)?;
            let fork_id =
                Self::insert_automatic_cluster(&mut st, &fork_label, Identity::Anonymous)?;
            if let Some(c) = st.clusters.get_mut(&fork_id) {
                c.prints = trimmed;
            }
            // Future words bearing this label belong to the new voice; past
            // segments keep their original cluster.
            if !Self::can_insert_alias(&st, &label_key) {
                return None;
            }
            st.alias_index.insert(label_key, fork_id.clone());
            log::info!(
                "[speaker-engine] forked label '{label}' onto fresh cluster '{fork_label}' \
                 (disjoint voice-prints — vendor likely recycled the label)",
            );
            return Some(PrintsOutcome {
                cluster_id: fork_id,
                forked: true,
                changed: true,
            });
        }

        let mut changed = false;
        if let Some(c) = st.clusters.get_mut(&resolved.cluster_id) {
            for p in &trimmed {
                if !c.prints.iter().any(|e| e == p) {
                    c.prints.push(p.clone());
                    changed = true;
                }
            }
        }
        Some(PrintsOutcome {
            cluster_id: resolved.cluster_id,
            forked: false,
            changed,
        })
    }

    /// Unconditionally union prints into a cluster's stash — no fork
    /// heuristics. For paths where a human (or an established merge) already
    /// asserted the prints belong to this voice.
    pub fn union_prints(&self, cluster_id: &str, prints: &[String]) {
        if self.legacy_cluster_state_over_capacity() {
            return;
        }
        let Some(mut st) = self.write_metadata() else {
            return;
        };
        if let Some(c) = st.clusters.get_mut(cluster_id) {
            for p in prints {
                let t = p.trim();
                if t.is_empty() || c.prints.iter().any(|e| e == t) {
                    continue;
                }
                c.prints.push(t.to_string());
            }
        }
    }

    pub fn prints_for_cluster(&self, cluster_id: &str) -> Vec<String> {
        if self.legacy_cluster_state_over_capacity() {
            return Vec::new();
        }
        self.read()
            .clusters
            .get(cluster_id)
            .map(|c| c.prints.clone())
            .unwrap_or_default()
    }

    /// Drain the print stash for enrollment (prints move to the DB).
    pub fn take_prints_for_cluster(&self, cluster_id: &str) -> Vec<String> {
        if self.legacy_cluster_state_over_capacity() {
            return Vec::new();
        }
        let Some(mut st) = self.write_metadata() else {
            return Vec::new();
        };
        st.clusters
            .get_mut(cluster_id)
            .map(|c| std::mem::take(&mut c.prints))
            .unwrap_or_default()
    }

    // ------------------------------------------------------------------
    // Acoustic authority (LUM-0055)
    // ------------------------------------------------------------------

    /// Feed a turn's acoustic embedding for `label`. The embedding is
    /// L2-normalized and folded into the label's cluster centroid — unless
    /// the cluster already carries an authority-grade centroid and the turn
    /// is confidently a DIFFERENT voice, in which case the label forks onto
    /// a fresh cluster seeded with this embedding (the vendor is writing two
    /// people under one label — live D-SPK-1). Labels re-pointed by a
    /// correction or merge never fork; a human already asserted the voice.
    ///
    /// Never creates a cluster for an unseen label: embeddings trail finals,
    /// so a missing label means the turn was already superseded.
    pub fn observe_turn_embedding(
        &self,
        label: &str,
        embedding: &[f32],
    ) -> Option<TurnEmbeddingOutcome> {
        self.observe_turn_embedding_with_conflict(label, embedding)?
            .ok()
    }

    pub(crate) fn observe_turn_embedding_with_conflict(
        &self,
        label: &str,
        embedding: &[f32],
    ) -> Option<Result<TurnEmbeddingOutcome, SourceIdentityConflict>> {
        if self.legacy_cluster_state_over_capacity() || !is_usable_embedding(embedding) {
            return None;
        }
        let cluster_id = self.cluster_id_for_label(label)?;
        let mut incoming = embedding.to_vec();
        l2_normalize(&mut incoming);

        let mut st = self.write_assignment()?;
        let label_key = label.trim().to_string();
        let incoming_profile = self.confident_incoming_profile(&st, &incoming);
        let refused = st.clusters.get(&cluster_id).is_some_and(|c| {
            !self.library_allows_cluster_observation(&st, c, &incoming, incoming_profile.as_deref())
        });
        if refused
            && (st.routed_labels.contains(&label_key)
                || st
                    .clusters
                    .get(&cluster_id)
                    .is_some_and(|c| matches!(c.identity, Identity::Manual { .. })))
        {
            return None;
        }
        let divergent = !st.routed_labels.contains(&label_key)
            && st.clusters.get(&cluster_id).is_some_and(|c| {
                refused
                    || c.embedding.as_deref().is_some_and(|centroid| {
                        gates::should_fork_on_embedding(
                            gates::CentroidEvidence {
                                centroid,
                                count: c.embedding_count,
                            },
                            &incoming,
                        )
                    })
            });

        if divergent {
            // Hysteresis (2026-07-10 over-splitting fix): one divergent turn
            // can be noise or a segmenter-attributed interjection — it must
            // not steal a (possibly named) label. Withhold the fork until the
            // divergence persists, and do NOT fold the divergent embedding
            // into the centroid meanwhile (it is confidently another voice).
            let streak = Self::advance_fork_streak(&mut st, &label_key)?;
            if streak < gates::MIN_CONSECUTIVE_DIVERGENT_TURNS_FOR_FORK {
                log::info!(
                    "[speaker-engine] divergent turn for label '{label}' withheld \
                     (streak {streak} < {}); centroid untouched",
                    gates::MIN_CONSECUTIVE_DIVERGENT_TURNS_FOR_FORK,
                );
                if refused {
                    return Some(Err(SourceIdentityConflict {
                        cluster_id,
                        revision: (st.next_assignment_epoch?, st.next_library_identity_epoch?),
                    }));
                }
                return Some(Ok(TurnEmbeddingOutcome {
                    cluster_id,
                    forked: false,
                }));
            }
            st.fork_divergence_streak.remove(&label_key);
            let fork_label = Self::next_fork_label(&st)?;
            let fork_id =
                Self::insert_automatic_cluster(&mut st, &fork_label, Identity::Anonymous)?;
            if let Some(c) = st.clusters.get_mut(&fork_id) {
                c.embedding = Some(incoming);
                c.embedding_count = 1;
            }
            if !Self::can_insert_alias(&st, &label_key) {
                return None;
            }
            st.alias_index.insert(label_key, fork_id.clone());
            log::info!(
                "[speaker-engine] acoustic fork: label '{label}' re-pointed to fresh \
                 cluster '{fork_label}' (consecutive turn embeddings confidently \
                 distinct from the cluster centroid — vendor writing two voices \
                 under one label)",
            );
            return Some(Ok(TurnEmbeddingOutcome {
                cluster_id: fork_id,
                forked: true,
            }));
        }
        // Same-voice (or unsure) turn: any divergence streak is broken.
        st.fork_divergence_streak.remove(&label_key);

        let c = st.clusters.get_mut(&cluster_id)?;
        match c.embedding.as_mut() {
            None => {
                c.embedding = Some(incoming);
                c.embedding_count = 1;
            }
            Some(centroid) if centroid.len() == incoming.len() => {
                let next_count = c.embedding_count.checked_add(1)?;
                let n = c.embedding_count as f32;
                for (acc, x) in centroid.iter_mut().zip(incoming.iter()) {
                    *acc = (*acc * n + *x) / (n + 1.0);
                }
                l2_normalize(centroid);
                c.embedding_count = next_count;
            }
            Some(_) => {
                // Dimension mismatch — embedding-model change mid-session.
                // The turn wins nothing; keep the established centroid.
                log::warn!(
                    "[speaker-engine] dropping turn embedding for '{label}': dimension \
                     mismatch with the cluster centroid (embedding model changed?)",
                );
                return None;
            }
        }
        Some(Ok(TurnEmbeddingOutcome {
            cluster_id,
            forked: false,
        }))
    }

    /// Acoustic-first assignment (LUM-0066) for a turn that has NO usable
    /// vendor label — the vendor gave no diarization (ElevenLabs) so identity
    /// must be originated by our own model. Folds the embedding into the
    /// nearest existing cluster whose centroid is the same voice (cosine >=
    /// [`gates::MIN_ACOUSTIC_COSINE_FOR_MATCH`]), else creates a fresh acoustic
    /// cluster (`A{n}`). Returns the owning cluster id.
    ///
    /// Unlike [`Self::observe_turn_embedding`] this MAY create a cluster: with
    /// no vendor label there is nothing else to seed identity from. Short /
    /// quiet turns are already filtered upstream (the embedder returns `None`),
    /// so this only ever sees turns that carry a real voice signature.
    /// Test-only: production uses `assign_turn_acoustically_corroborated`.
    #[cfg(test)]
    pub fn assign_turn_acoustically(&self, embedding: &[f32]) -> Option<String> {
        self.assign_turn_acoustically_inner(embedding, false, false, false)
            .cluster_id()
    }

    /// [`Self::assign_turn_acoustically`] with origination gated on
    /// corroboration (LUM-0244). Before this gate existed, one odd embedding —
    /// a boundary-mixed 4 s context, a cough, music — minted a new `A{n}`
    /// cluster on the spot, and with in-session consolidation a deliberate
    /// no-op every phantom lived for the rest of the meeting and could be
    /// promoted into a numbered "Speaker N" (owner's 2026-08-26 report: 5
    /// people rendered as 9–10 speakers). Distinctness alone cannot tell a
    /// new voice from a bad window; a second sighting can. A real participant
    /// speaks more than once, so the second turn arrives one context later,
    /// while a phantom never recurs in the same shape.
    ///
    /// The legacy ungated entry point stays: it is the baseline the offline
    /// sweep and most engine tests are written against. Live paths (the
    /// embedding worker, and the offline legs that model it) use this one.
    pub fn assign_turn_acoustically_corroborated(&self, embedding: &[f32]) -> AcousticAssignment {
        match self.assign_turn_acoustically_inner(embedding, false, false, true) {
            InnerAssignment::Matched(id) => AcousticAssignment::Matched(id),
            InnerAssignment::Originated(id) => AcousticAssignment::Originated(id),
            InnerAssignment::Refused { remembered: true } => {
                AcousticAssignment::PendingFirstSighting
            }
            InnerAssignment::Refused { remembered: false } => AcousticAssignment::Refused,
        }
    }

    /// Stop-time-only origination for a remembered first sighting (LUM-0244):
    /// the meeting is over, so no second sighting can ever corroborate this
    /// one. A clearly-distinct pending voice gets its cluster for the record;
    /// the gray zone stays refused, because stop-time does not turn
    /// same-voice drift into a person either. A match still folds (and
    /// teaches — this is unpadded evidence), so a sighting that turns out to
    /// belong to a voice established later lands where it belongs instead of
    /// duplicating it.
    pub fn originate_pending_voice(&self, embedding: &[f32]) -> Option<String> {
        self.assign_turn_acoustically_inner(embedding, false, true, true)
            .cluster_id()
    }

    /// The nearest cluster centroid and its cosine to this embedding,
    /// read-only: no fold, no teach, no originate. Exists for callers that
    /// must apply their own bar to the match (LUM-0244's stop-time drain
    /// folds only at the single-observation bar, below which a weak match
    /// would merge one person into another's cluster).
    /// Whether a settled span still belongs to any cluster, judged against its
    /// own noise floor rather than a constant (LUM-0276).
    ///
    /// The stop-time pass demotes a span whose evidence has gone weak, and it
    /// decided that with a fixed cosine floor. A fixed floor is exactly what
    /// this file has already learned does not transfer between recording
    /// conditions: on a degraded leg every cosine compresses upward, and 9 of
    /// 37 spans on the conference fixture fall under 0.60 while sitting
    /// perfectly clear of every rival cluster. Demoting those costs their rows
    /// a name for a reason that is about the codec, not the speaker.
    ///
    /// Read-only, and the same two bars live assignment applies — so a span
    /// kept here is never one live assignment would have refused.
    pub fn settled_span_still_belongs(&self, embedding: &[f32]) -> bool {
        if self.legacy_cluster_state_over_capacity() || !is_usable_embedding(embedding) {
            return false;
        }
        let mut incoming = embedding.to_vec();
        l2_normalize(&mut incoming);
        let st = self.read();
        let mut best: Option<f32> = None;
        let mut cohort: Vec<f32> = Vec::new();
        for c in st.clusters.values() {
            let Some(centroid) = c.embedding.as_deref() else {
                continue;
            };
            if centroid.len() != incoming.len() {
                continue;
            }
            let cos = gates::cosine_similarity(centroid, &incoming);
            match best {
                Some(b) if cos <= b => cohort.push(cos),
                Some(b) => {
                    cohort.push(b);
                    best = Some(cos);
                }
                None => best = Some(cos),
            }
        }
        let Some(cos) = best else { return false };
        // The old constant stays exactly as it was, as the confident path. It
        // is load-bearing: LUM-0267 drew it at 0.60 because two spans at 0.556
        // and 0.584 were the entire evidence for a 4 500 ms row named after the
        // wrong reader, and lowering it puts that row back — measured, on the
        // clean live leg, wrong rows 1 → 2.
        //
        // Normalisation is a RESCUE beneath it, not a replacement for it. A
        // span under the constant survives only if it is decisively closer to
        // its own cluster than to anything else, at a bar deliberately higher
        // than assignment's. That is the difference between "weak but
        // unambiguous", which a compressed scale produces in bulk, and "weak
        // and contested", which is what the constant was drawn to catch.
        if cos >= gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH {
            return true;
        }
        if cos < gates::MIN_ACOUSTIC_COSINE_TO_SURVIVE_DEMOTION {
            return false;
        }
        if cohort.len() < gates::MIN_COHORT_FOR_NORMALISED_MATCH {
            cohort.extend(
                reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG)
                    .iter()
                    .map(|reference| gates::cosine_similarity(&incoming, reference)),
            );
        }
        // No cohort means no floor to judge against, so fall back to the
        // constant this replaces rather than keeping a span on an unjudged
        // score. That is the one case where the old behaviour is still the
        // best available answer.
        match gates::cohort_z_score(cos, &cohort) {
            Some(z) => z >= gates::MIN_COHORT_Z_TO_RESCUE_FROM_DEMOTION,
            // No cohort, no floor to judge against: fall back to the constant,
            // which here means demoting, because the span is already known to
            // be under it.
            None => false,
        }
    }

    pub fn nearest_cluster_cosine(&self, embedding: &[f32]) -> Option<(String, f32)> {
        if self.legacy_cluster_state_over_capacity() || !is_usable_embedding(embedding) {
            return None;
        }
        let mut incoming = embedding.to_vec();
        l2_normalize(&mut incoming);
        let st = self.read();
        let mut best: Option<(f32, String)> = None;
        for c in st.clusters.values() {
            let Some(centroid) = c.embedding.as_deref() else {
                continue;
            };
            if centroid.len() != incoming.len() {
                continue;
            }
            let cos = gates::cosine_similarity(centroid, &incoming);
            if best.as_ref().is_none_or(|(b, _)| cos > *b) {
                best = Some((cos, c.id.clone()));
            }
        }
        best.map(|(cos, id)| (id, cos))
    }

    /// Attribute a turn to an existing voice, but never originate a new one.
    ///
    /// This is for evidence that is good enough to recognise someone with and
    /// not good enough to assert that a new person exists — a short turn whose
    /// embedding window had to be padded with its neighbours' audio (LUM-0192).
    /// The asymmetry is the point: a wrong match mislabels one row, while a
    /// wrong new cluster invents a participant that then attracts more rows and
    /// shows up in the speaker strip as somebody who was never in the meeting.    ///
    /// **Letting clearly-distinct padded evidence originate was tried and
    /// rejected** (LUM-0193). On the brief-speaker fixture that evidence sits at
    /// cosine 0.294, 0.174, 0.226 and 0.266 to the nearest known voice — below
    /// [`gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT`] — so it looked safe to admit.
    /// Measured, it recovered nobody on that fixture and cost two unattributed
    /// rows and a phantom hypothesis on the balanced one. The brief speaker is
    /// lost further downstream, not here.
    ///
    /// **It does not teach either, and that is the whole point of the split.**
    /// [`Self::attach_embedding_to_cluster`] argues at length that a padded
    /// window must never be folded into a centroid, because at
    /// `embedding_count = 1` the next fold lands at weight one half and drags the
    /// voice half-way to a stranger for the rest of the meeting. This function
    /// used to fold on every match and so contradicted that argument for exactly
    /// the same evidence: `attribute_turn_to_known_voice` is only ever called
    /// with a window the segmenter had to widen past the real speech. Recognising
    /// is safe because a wrong match costs one row; folding is not, because a
    /// wrong fold costs every later row. A caller that does have unpadded audio
    /// and wants the cluster to learn from it says so through
    /// `attach_embedding_to_cluster`'s explicit `teach`.
    pub fn attribute_turn_to_known_voice(&self, embedding: &[f32]) -> Option<String> {
        self.assign_turn_acoustically_inner(embedding, true, false, false)
            .cluster_id()
    }

    /// [`Self::attribute_turn_to_known_voice`], plus one more door: when the
    /// caller already holds pyannote's own cannot-link verdict for this turn
    /// ([`segmentation::TurnOrigin::same_speaker_as`] returning `Some(false)`
    /// against another run in the same 10 s window), that verdict stands in
    /// for the second sighting [`EngineState::corroborate_pending_voice`]
    /// would otherwise demand.
    ///
    /// A speaker who only ever talks briefly cannot clear
    /// `attribute_turn_to_known_voice`'s corroboration bar: every one of their
    /// windows is padded, padded windows never teach
    /// (`.filter(|_| !padded_window)` above), so `embedding_count` never
    /// passes one and no acoustic second sighting can ever exist to compare
    /// against. The segmenter already resolved this — it looked at the whole
    /// window and said this run is a different local speaker than the one
    /// beside it — and until now that verdict was computed and thrown away.
    /// This is the visible mechanism behind the "Unknown speaker" rows
    /// LUM-0206 tracks; it does not close that ticket, only the gap in the
    /// engine underneath it.
    ///
    /// `cannot_link` takes the exact `Option<bool>` shape
    /// [`segmentation::TurnOrigin::same_speaker_as`] returns, and a caller
    /// should pass that value straight through with no conversion of its own
    /// — that is the point of the type. Only `Some(false)` (a genuine
    /// cannot-link verdict for THIS turn against another run in the SAME
    /// window) changes anything; `Some(true)` (a must-link) and `None` (no
    /// opinion — unrelated windows carry none, see `same_speaker_as`) both
    /// behave exactly like `attribute_turn_to_known_voice`: unchanged
    /// corroboration, unchanged refusal. A bare `bool` was tried first and
    /// rejected: it let a caller fumble an absent verdict into a `true` by
    /// picking the wrong default, a mistake this signature no longer has a
    /// spelling for.
    ///
    /// Every other rule here is untouched. The distinctness floor
    /// (`nearest < `[`gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT`]`) still gates
    /// origination on both sides of `cannot_link` — a cannot-link verdict says
    /// "not that turn", not "nobody known", so evidence that still resembles
    /// an established voice must still be refused. And this still never
    /// teaches: padded audio is still padded audio, and the argument at
    /// [`Self::attribute_turn_to_known_voice`] for why it must not fold a
    /// centroid does not depend on how the turn was corroborated.
    ///
    /// **Known risk, not mitigated here: the LUM-0204 0.90 acoustic-
    /// corroboration ceiling is bypassed on this path.**
    /// [`gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION`] lives inside
    /// [`EngineState::corroborate_pending_voice`], and `||` short-circuits
    /// past it the moment `cannot_link` is `Some(false)` — that check simply
    /// never runs. The 0.30 distinctness floor above still gates both paths,
    /// but `nearest` is `-1.0` when no cluster yet has a comparable centroid
    /// (see `best` below), so on a first turn that floor is vacuous and
    /// caller discipline — passing a genuine `Some(false)` and nothing looser
    /// — is the only guard left.
    ///
    /// **Known risk, not mitigated here: short-circuiting never drains the
    /// pending sighting.** When `cannot_link` decides the corroboration,
    /// `st.corroborate_pending_voice(&incoming)` never runs, so whatever
    /// pending sighting this voice already had, if any, is left exactly as it
    /// was — untouched, not consumed. That stale sighting can go on to
    /// corroborate a LATER turn that acoustic corroboration alone would not
    /// have allowed, because minting through this door does not spend it the
    /// way minting through the old door does.
    ///
    /// Called from production by `embedding_worker`'s
    /// `attribute_padded_turn_via_cannot_link_door`, which computes the verdict
    /// from [`segmentation::TurnOrigin::same_speaker_as`] over the siblings
    /// already decided in the same job. That caller is what turns a brief
    /// speaker from "never named" into their own identity; the headless
    /// short-turn gate in `der_eval` measures it end to end.
    pub fn attribute_turn_with_cannot_link(
        &self,
        embedding: &[f32],
        cannot_link: Option<bool>,
    ) -> Option<String> {
        self.assign_turn_acoustically_inner(embedding, true, cannot_link == Some(false), false)
            .cluster_id()
    }

    /// Bind a turn to a cluster somebody else already chose, and optionally let
    /// that cluster learn from it.
    ///
    /// Neither an assignment nor a fork: the caller has independent evidence
    /// that this audio belongs to `cluster_id` — the segmentation model has
    /// said two turns in one window are the same local speaker
    /// ([`segmentation::TurnOrigin::same_speaker_as`]). Re-deciding that
    /// acoustically per sub-turn is what let a two-second fragment mint a
    /// cluster of its own beside the forty-second turn it belongs to.
    ///
    /// **`teach` must be false for a padded turn**, and the caller owns that
    /// decision because only it knows. A recovered short run's embedding window
    /// deliberately reaches into its neighbours' audio, and with other voices
    /// on both sides `embedding_window` falls back to a symmetric window with no
    /// mask check at all — so the vector can be mostly somebody else. LUM-0192
    /// accepts that on the explicit grounds that such a window "costs at most
    /// one mislabelled row and can never invent a participant". Folding it would
    /// break exactly that: at `embedding_count = 1`, which is a cluster's whole
    /// first window, the next fold lands at weight one half and drags the
    /// centroid half-way to a stranger for the rest of the meeting. It would
    /// also push the count to
    /// [`gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`], lowering the bar for
    /// naming that voice from the library and arming it to veto a correct merge.
    ///
    /// Returns whether the binding is sound — the embedding is usable and the
    /// cluster still exists. `false` means the caller has nothing to attribute
    /// and must not record a span: a cluster can be merged away on another
    /// thread between the group's decision and this call.
    pub fn attach_embedding_to_cluster(
        &self,
        cluster_id: &str,
        embedding: &[f32],
        teach: bool,
    ) -> bool {
        if self.legacy_cluster_state_over_capacity() || !is_usable_embedding(embedding) {
            return false;
        }
        let mut incoming = embedding.to_vec();
        l2_normalize(&mut incoming);
        let Some(mut st) = self.write_assignment() else {
            return false;
        };
        let profile = self.confident_incoming_profile(&st, &incoming);
        if st.clusters.get(cluster_id).is_some_and(|cluster| {
            !self.library_allows_cluster_observation(&st, cluster, &incoming, profile.as_deref())
        }) {
            return false;
        }
        let Some(cluster) = st.clusters.get_mut(cluster_id) else {
            return false;
        };
        if !teach {
            return true;
        }
        match cluster.embedding.as_mut() {
            Some(centroid) if centroid.len() == incoming.len() => {
                let Some(next_count) = cluster.embedding_count.checked_add(1) else {
                    return false;
                };
                let n = cluster.embedding_count as f32;
                for (acc, x) in centroid.iter_mut().zip(incoming.iter()) {
                    *acc = (*acc * n + *x) / (n + 1.0);
                }
                l2_normalize(centroid);
                cluster.embedding_count = next_count;
            }
            // An established centroid of a different width means the embedding
            // model changed mid-session. The turn wins nothing; keep what the
            // cluster has learned, exactly as `observe_turn_embedding` does.
            Some(_) => {
                log::warn!(
                    "[speaker-engine] embedding dim changed mid-session; keeping cluster centroid"
                );
                return false;
            }
            None => {
                cluster.embedding = Some(incoming);
                cluster.embedding_count = 1;
            }
        }
        cluster.updated_at = Some(now_ms());
        true
    }

    /// A clean re-extraction is evidence about one source, not a second
    /// independent observation to add to the meeting centroid.
    pub(crate) fn source_identity_decision(
        &self,
        previous: &str,
        incoming: &[f32],
        expected: (u64, u64),
    ) -> Option<SourceIdentityDecision> {
        if self.legacy_cluster_state_over_capacity() || !is_usable_embedding(incoming) {
            return None;
        }
        let state = self.read();
        if (
            state.acoustic_assignment_epoch,
            state.library_identity_epoch,
        ) != expected
        {
            return None;
        }
        let old = state.clusters.get(previous)?;
        if matches!(old.identity, Identity::Manual { .. }) {
            return None;
        }
        // A dimension mismatch is malformed evidence, not an unfamiliar voice.
        // The matcher reports dissimilarity for it, which must not withdraw an
        // otherwise valid source identity.
        if old.embedding.as_ref()?.len() != incoming.len() {
            return None;
        }
        // This is the actual naming verdict, including cohort normalization,
        // negatives and duplicate profiles. The stronger incoming-veto helper
        // serves a different question and must not add a second raw floor here.
        let source_match = |embedding: &[f32]| {
            self.acoustic_library_match_embedding(
                &state,
                embedding,
                1,
                state
                    .profile_embeddings
                    .iter()
                    .map(|(id, vector)| (id.as_str(), vector.as_slice())),
                state.profile_embeddings.len(),
            )
        };
        let source_profile = |embedding: &[f32]| match source_match(embedding) {
            LibraryMatchVerdict::Match { profile_id, .. } => Some(profile_id),
            _ => None,
        };
        let old_profile = old
            .identity
            .profile_id()
            .map(str::to_string)
            .or_else(|| source_profile(old.embedding.as_deref()?))?;
        let incoming_profile = match source_match(incoming) {
            LibraryMatchVerdict::Match { profile_id, .. } => profile_id,
            LibraryMatchVerdict::Unknown => return Some(SourceIdentityDecision::Withdraw),
            LibraryMatchVerdict::NoEvidence => return None,
        };
        if incoming_profile == old_profile
            || gates::cosine_similarity(
                state.profile_embeddings.get(&incoming_profile)?,
                state.profile_embeddings.get(&old_profile)?,
            ) >= gates::MIN_COSINE_FOR_DUPLICATE_PROFILES
        {
            return Some(SourceIdentityDecision::Retain);
        }
        let target = state
            .clusters
            .values()
            .filter_map(|candidate| {
                if candidate.id == previous {
                    return None;
                }
                let centroid = candidate.embedding.as_deref()?;
                let profile = candidate
                    .identity
                    .profile_id()
                    .map(str::to_string)
                    .or_else(|| source_profile(centroid))?;
                if profile != incoming_profile
                    || !self.library_allows_cluster_observation(
                        &state,
                        candidate,
                        incoming,
                        Some(&incoming_profile),
                    )
                {
                    return None;
                }
                let cosine = gates::cosine_similarity(centroid, incoming);
                // The incoming crop already passed the complete single-
                // observation library matcher. Reuse ordinary existing-cluster
                // admission here; the naming floor is not a second pairwise
                // requirement between two different utterances of that voice.
                (cosine >= self.match_threshold).then_some((candidate.id.as_str(), cosine))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0)))
            .map(|(id, _)| id.to_string());
        Some(
            target
                .map(SourceIdentityDecision::Assign)
                .unwrap_or(SourceIdentityDecision::Withdraw),
        )
    }

    pub(crate) fn with_source_identity_revision<T>(
        &self,
        expected: (u64, u64),
        previous: &str,
        operation: impl FnOnce() -> T,
    ) -> Option<T> {
        let state = self.read();
        if (
            state.acoustic_assignment_epoch,
            state.library_identity_epoch,
        ) != expected
            || state
                .clusters
                .get(previous)
                .is_none_or(|cluster| matches!(cluster.identity, Identity::Manual { .. }))
        {
            return None;
        }
        Some(operation())
    }

    /// Reuse an independently resolved same-window sibling for a turn whose
    /// embedding crossed voices or is mostly borrowed. Never learns from audio.
    pub(crate) fn bind_borrowed_sibling(&self, cluster_id: &str) -> bool {
        let st = self.read();
        st.clusters.len() <= MAX_SESSION_CLUSTERS && st.clusters.contains_key(cluster_id)
    }

    fn confident_incoming_profile(&self, st: &EngineState, embedding: &[f32]) -> Option<String> {
        match self.acoustic_library_match_embedding(
            st,
            embedding,
            1,
            st.profile_embeddings
                .iter()
                .map(|(id, vector)| (id.as_str(), vector.as_slice())),
            st.profile_embeddings.len(),
        ) {
            LibraryMatchVerdict::Match {
                profile_id, cosine, ..
            } if cosine
                >= self
                    .match_threshold
                    .max(gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH) =>
            {
                Some(profile_id)
            }
            _ => None,
        }
    }

    fn confident_profile_borrowed<'a>(
        &self,
        st: &'a EngineState,
        embedding: &[f32],
        scratch: &mut LibraryMatchScratch,
    ) -> Option<&'a str> {
        match self.acoustic_library_match_borrowed(
            st,
            embedding,
            1,
            st.profile_embeddings
                .iter()
                .map(|(id, vector)| (id.as_str(), vector.as_slice())),
            st.profile_embeddings.len(),
            scratch,
        ) {
            BorrowedLibraryMatch::Match {
                profile_id, cosine, ..
            } if cosine
                >= self
                    .match_threshold
                    .max(gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH) =>
            {
                Some(profile_id)
            }
            _ => None,
        }
    }

    /// Independent complete library verdicts can distinguish two voices even
    /// when their pairwise cosine lies in the acoustic clustering gray zone.
    pub(crate) fn trusted_distinct_library_profiles(
        &self,
        a: &str,
        b: &str,
        visits: &mut usize,
    ) -> bool {
        let st = self.read();
        let references =
            reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG).len();
        let capacity =
            (MAX_BOUNDARY_LIBRARY_SCRATCH_BYTES / size_of::<f32>()).saturating_sub(references) / 2;
        let cost = st
            .profile_embeddings
            .capacity()
            .saturating_mul(8)
            .saturating_add(st.clusters.capacity().saturating_mul(4))
            .saturating_add(references.saturating_mul(4))
            .saturating_add(64);
        if st.clusters.len() > MAX_SESSION_CLUSTERS
            || st.profile_embeddings.len() > capacity
            || visits.saturating_add(cost) > 800_000
        {
            return false;
        }
        let Ok(key_work) = boundary_library_key_work(&st, [a, b].into_iter()) else {
            return false;
        };
        if visits.saturating_add(cost).saturating_add(key_work) > 800_000 {
            return false;
        }
        *visits += cost + key_work;
        let (Some(a), Some(b)) = (st.clusters.get(a), st.clusters.get(b)) else {
            return false;
        };
        if matches!(a.identity, Identity::Manual { .. })
            || matches!(b.identity, Identity::Manual { .. })
        {
            return false;
        }
        let (Some(a), Some(b)) = (a.embedding.as_deref(), b.embedding.as_deref()) else {
            return false;
        };
        let mut scratch = LibraryMatchScratch::new(st.profile_embeddings.len());
        let (Some(pa), Some(pb)) = (
            self.confident_profile_borrowed(&st, a, &mut scratch),
            self.confident_profile_borrowed(&st, b, &mut scratch),
        ) else {
            return false;
        };
        pa != pb
            && match (st.profile_embeddings.get(pa), st.profile_embeddings.get(pb)) {
                (Some(a), Some(b)) => {
                    gates::cosine_similarity(a, b) < gates::MIN_COSINE_FOR_DUPLICATE_PROFILES
                }
                _ => false,
            }
    }

    fn library_allows_cluster_observation(
        &self,
        st: &EngineState,
        cluster: &Cluster,
        incoming: &[f32],
        incoming_profile: Option<&str>,
    ) -> bool {
        let mut scratch = LibraryMatchScratch::new(st.profile_embeddings.len());
        self.library_allows_observation(
            st,
            (cluster.identity.profile_id(), cluster.embedding.as_deref()),
            incoming,
            incoming_profile,
            &mut scratch,
        )
    }

    fn library_allows_observation(
        &self,
        st: &EngineState,
        (own_profile, centroid): (Option<&str>, Option<&[f32]>),
        incoming: &[f32],
        incoming_profile: Option<&str>,
        scratch: &mut LibraryMatchScratch,
    ) -> bool {
        let acoustic_profile = if own_profile.is_none() {
            centroid.and_then(|embedding| self.confident_profile_borrowed(st, embedding, scratch))
        } else {
            None
        };
        let own_profile = own_profile.or(acoustic_profile);
        if own_profile
            .and_then(|id| st.profile_negatives.get(id))
            .is_some_and(|negatives| {
                gates::negative_evidence_blocks_match(incoming, negatives, self.match_threshold)
            })
        {
            return false;
        }
        if let Some(stored) = own_profile.and_then(|id| st.profile_embeddings.get(id)) {
            if gates::cosine_similarity(incoming, stored) < self.match_threshold {
                return false;
            }
        }
        let (Some(incoming_profile), Some(own_profile)) = (incoming_profile, own_profile) else {
            return true;
        };
        own_profile == incoming_profile
            || match (
                st.profile_embeddings.get(own_profile),
                st.profile_embeddings.get(incoming_profile),
            ) {
                (Some(a), Some(b)) => {
                    gates::cosine_similarity(a, b) >= gates::MIN_COSINE_FOR_DUPLICATE_PROFILES
                }
                _ => false,
            }
    }

    /// Evaluate one simulated input with exact library policy. Only the fixed
    /// eligibility mask escapes the read lock; names and profile vectors do not.
    pub(crate) fn boundary_library_eligibility(
        &self,
        assignment_epoch: u64,
        library_epoch: u64,
        candidates: &[BoundaryAcousticCandidate],
        input: &BoundaryEmbeddingInput,
        visits: &mut usize,
        cancelled: &dyn crate::live_transcript_buffer::BoundaryCancellation,
    ) -> Result<[bool; MAX_SESSION_CLUSTERS], BoundaryPlanError> {
        let references =
            reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG).len();
        let capacity =
            (MAX_BOUNDARY_LIBRARY_SCRATCH_BYTES / size_of::<f32>()).saturating_sub(references) / 2;
        let mut scratch = LibraryMatchScratch::new(capacity);
        let mut allowed = [false; MAX_SESSION_CLUSTERS];
        if candidates.len() > allowed.len() || cancelled.cancelled() {
            return Err(BoundaryPlanError::Cancelled);
        }
        let state = self.read();
        #[cfg(test)]
        let lock_allocations_before =
            crate::live_transcript_buffer::boundary_commit_allocations::counts();
        if state.acoustic_assignment_epoch != assignment_epoch
            || state.library_identity_epoch != library_epoch
        {
            return Err(BoundaryPlanError::RevisionExhausted);
        }
        if state.profile_embeddings.is_empty() && state.profile_negatives.is_empty() {
            allowed[..candidates.len()].fill(true);
            *visits = visits.saturating_add(1);
            #[cfg(test)]
            crate::live_transcript_buffer::boundary_planner_test_metrics::record_engine_lock(
                lock_allocations_before,
            );
            return Ok(allowed);
        }
        // Capacity includes empty hash buckets. Each exact matcher visits the
        // library twice, duplicate pairs, reference pairs, a negative bucket
        // (bounded to 16), and at most two meeting-roster scans. Reserve the
        // worst case before scanning so exhaustion never means "Unknown".
        let per_match = state
            .profile_embeddings
            .capacity()
            .saturating_mul(4)
            .saturating_add(references.saturating_mul(2))
            .saturating_add(state.clusters.capacity().saturating_mul(2))
            .saturating_add(32);
        let cost = per_match
            .saturating_mul(candidates.len().saturating_add(1))
            .saturating_add(candidates.len().saturating_mul(20));
        if state.profile_embeddings.len() > capacity || visits.saturating_add(cost) > 800_000 {
            return Err(BoundaryPlanError::OverCapacity);
        }
        let key_work = boundary_library_key_work(&state, candidates.iter().map(|c| c.id.as_str()))?;
        if visits.saturating_add(cost).saturating_add(key_work) > 800_000 {
            return Err(BoundaryPlanError::OverCapacity);
        }
        *visits += cost + key_work;
        let incoming =
            self.confident_profile_borrowed(&state, input.embedding.as_slice(), &mut scratch);
        for (index, candidate) in candidates.iter().enumerate() {
            if cancelled.cancelled() {
                return Err(BoundaryPlanError::Cancelled);
            }
            let own = state
                .clusters
                .get(candidate.id.as_str())
                .and_then(|cluster| cluster.identity.profile_id());
            allowed[index] = self.library_allows_observation(
                &state,
                (own, Some(candidate.centroid.as_slice())),
                input.embedding.as_slice(),
                incoming,
                &mut scratch,
            );
        }
        #[cfg(test)]
        crate::live_transcript_buffer::boundary_planner_test_metrics::record_engine_lock(
            lock_allocations_before,
        );
        Ok(allowed)
    }

    /// `padded_window` is the one fact both asymmetries hang off: the embedder
    /// saw audio that reaches past the run's own speech, so part of the vector is
    /// somebody else. Such evidence may match (a wrong match costs one row) but
    /// may neither originate a cluster nor teach one (either costs every later
    /// row).
    ///
    /// `cannot_link` only matters when `padded_window` is true — see
    /// [`Self::attribute_turn_with_cannot_link`]. `assign_turn_acoustically`
    /// and `attribute_turn_to_known_voice` always pass `false`, which keeps
    /// this identical to the corroboration this function has always required.
    ///
    /// `gate_unpadded` (LUM-0244) applies the same distinct+corroborated gate
    /// to *unpadded* evidence, and is what
    /// [`Self::assign_turn_acoustically_corroborated`] passes. The legacy
    /// ungated spelling (`false`) stays for the offline sweep and the engine
    /// tests written against first-sighting origination.
    fn assign_turn_acoustically_inner(
        &self,
        embedding: &[f32],
        padded_window: bool,
        cannot_link: bool,
        gate_unpadded: bool,
    ) -> InnerAssignment {
        self.assign_turn_acoustically_excluding(
            embedding,
            padded_window,
            cannot_link,
            gate_unpadded,
            &[],
        )
    }

    pub(crate) fn assign_corroborated_excluding(
        &self,
        embedding: &[f32],
        excluded: &[&str],
    ) -> AcousticAssignment {
        match self.assign_turn_acoustically_excluding(embedding, false, false, true, excluded) {
            InnerAssignment::Matched(id) => AcousticAssignment::Matched(id),
            InnerAssignment::Originated(id) => AcousticAssignment::Originated(id),
            InnerAssignment::Refused { remembered: true } => {
                AcousticAssignment::PendingFirstSighting
            }
            InnerAssignment::Refused { remembered: false } => AcousticAssignment::Refused,
        }
    }

    fn assign_turn_acoustically_excluding(
        &self,
        embedding: &[f32],
        padded_window: bool,
        cannot_link: bool,
        gate_unpadded: bool,
        excluded: &[&str],
    ) -> InnerAssignment {
        if self.legacy_cluster_state_over_capacity() || !is_usable_embedding(embedding) {
            return InnerAssignment::Refused { remembered: false };
        }
        let mut incoming = embedding.to_vec();
        l2_normalize(&mut incoming);

        let Some(mut st) = self.write_assignment() else {
            return InnerAssignment::Refused { remembered: false };
        };
        let incoming_profile = self.confident_incoming_profile(&st, &incoming);
        // Nearest existing cluster by centroid cosine, and the similarity to
        // every other cluster — that spread is this turn's own noise floor.
        let mut best: Option<(f32, String)> = None;
        let mut cohort: Vec<f32> = Vec::new();
        for c in st.clusters.values() {
            if excluded.contains(&c.id.as_str()) {
                continue;
            }
            if !self.library_allows_cluster_observation(
                &st,
                c,
                &incoming,
                incoming_profile.as_deref(),
            ) {
                continue;
            }
            let Some(centroid) = c.embedding.as_deref() else {
                continue;
            };
            if centroid.len() != incoming.len() {
                continue;
            }
            let cos = gates::cosine_similarity(centroid, &incoming);
            if let Some((b, _)) = best.as_ref() {
                if cos > *b {
                    let (prev, _) = best.replace((cos, c.id.clone())).expect("checked");
                    cohort.push(prev);
                } else {
                    cohort.push(cos);
                }
            } else {
                best = Some((cos, c.id.clone()));
            }
        }

        // LUM-0276. A raw cosine floor does not transfer between recording
        // conditions, and this is the decision that suffers most for it —
        // "which existing person is this", asked before origination is ever
        // reached, so a wrong answer here merges two people and no later gate
        // can undo it.
        //
        // Measured on a conference fixture at 8 kbit/s narrowband, which is an
        // ordinary VoIP leg: every cosine compresses upward, and a cluster
        // scored best=0.568 against a runner-up of 0.525. Both clear the 0.40
        // floor comfortably, so the floor matches whichever happened to be
        // nearer — and one cluster absorbed thirteen turns while a fourth
        // speaker never appeared at all. That is the owner's report exactly:
        // one cluster holding the meeting, and a person who cannot be named
        // because they were never allowed to exist separately.
        //
        // The answer is the one this file already trusts for the *naming*
        // decision (`acoustic_library_match_iter`): judge the best score
        // against this candidate's own noise floor rather than against a
        // constant. 0.568 is decisive when its rivals sit near 0.2; it is a
        // coin flip when they sit at 0.525, and only a normalised score can
        // tell those apart. The reference cohort fills in when too few clusters
        // exist to estimate a floor, and when normalisation is impossible the
        // absolute gate below stays exactly as it was.
        let normalised_refusal = best.as_ref().is_some_and(|(cos, _)| {
            if *cos < self.match_threshold {
                return false;
            }
            let mut cohort = cohort.clone();
            if cohort.len() < gates::MIN_COHORT_FOR_NORMALISED_MATCH {
                cohort.extend(
                    reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG)
                        .iter()
                        .map(|reference| gates::cosine_similarity(&incoming, reference)),
                );
            }
            // The z bar is this decision's own, not the library matcher's.
            // Naming somebody across sessions is a claim that outlives the
            // meeting and is rightly held to 3.5; deciding which of the voices
            // already in *this* room a turn belongs to is cheaper to get wrong
            // in one direction — a refusal costs one unnamed row, which the
            // stop-time passes can still resolve — and far more expensive in
            // the other, where a wrong match welds two people together for the
            // rest of the meeting. At 3.5 this refused 60% of rows; the bar
            // below was swept on the conference fixture.
            gates::cohort_z_score(*cos, &cohort)
                .is_some_and(|z| z < gates::MIN_COHORT_Z_FOR_CLUSTER_MATCH)
        });

        if let Some((cos, id)) = best.clone() {
            if cos >= self.match_threshold && !normalised_refusal {
                // A padded window recognises but never teaches — see
                // `attribute_turn_to_known_voice`. The guard sits on the whole
                // block, not just the averaging arm: the arm under it *replaces*
                // the centroid outright (no centroid yet, or one of another
                // width), which is a bigger claim on the cluster than folding is,
                // not a smaller one.
                if let Some(c) = st.clusters.get_mut(&id).filter(|_| !padded_window) {
                    match c.embedding.as_mut() {
                        Some(centroid) if centroid.len() == incoming.len() => {
                            let Some(next_count) = c.embedding_count.checked_add(1) else {
                                return InnerAssignment::Refused { remembered: false };
                            };
                            let n = c.embedding_count as f32;
                            for (acc, x) in centroid.iter_mut().zip(incoming.iter()) {
                                *acc = (*acc * n + *x) / (n + 1.0);
                            }
                            l2_normalize(centroid);
                            c.embedding_count = next_count;
                        }
                        _ => {
                            c.embedding = Some(incoming);
                            c.embedding_count = 1;
                        }
                    }
                    c.updated_at = Some(now_ms());
                }
                #[cfg(test)]
                record_assignment(AssignmentTrace {
                    best_cosine: cos,
                    matched: true,
                    refused: false,
                });
                return InnerAssignment::Matched(id);
            }
        }

        // Padded evidence needs two things before it may assert a new person:
        // to be clearly unlike everyone known, AND to have happened before —
        // OR to carry the segmenter's own word that it happened before,
        // which is what `cannot_link` is. `gate_unpadded` holds unpadded
        // evidence to the same standard (LUM-0244).
        //
        // Distinctness alone is not enough. One padded window can come out odd
        // for reasons that have nothing to do with a new voice — a bad boundary,
        // a cough, music — and admitting it invents a participant. But a person
        // who is really in the room speaks more than once, so a second unmatched
        // window that resembles the first is corroboration no single window can
        // fake. A brief participant clears this easily: they say four short
        // things, not one. `cannot_link` is the same corroboration by another
        // route: pyannote already compared this run against a sibling in the
        // same 10 s window and said they are different local speakers, which is
        // independent evidence of a second voice without waiting for this exact
        // vector to reappear (`||` short-circuits, so a true `cannot_link` never
        // touches the pending-voice list — it neither pollutes it nor *drains*
        // it, and the second half is the one to remember: a pending sighting
        // left behind here survives to corroborate a later turn that minting
        // today would not. See the "Known risk" paragraphs on
        // `attribute_turn_with_cannot_link`).
        let nearest = best.as_ref().map(|(cosine, _)| *cosine).unwrap_or(-1.0);
        if padded_window || gate_unpadded {
            // A separately enrolled voice is independent corroboration. It
            // must clear the complete library matcher and the stricter single
            // observation floor; borrowed neighbour audio cannot use this door.
            let enrolled = !padded_window && incoming_profile.is_some();
            let distinct = enrolled || nearest < gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT;
            let corroborated =
                distinct && (enrolled || cannot_link || st.corroborate_pending_voice(&incoming));
            if !distinct || !corroborated {
                #[cfg(test)]
                record_assignment(AssignmentTrace {
                    best_cosine: nearest,
                    matched: false,
                    refused: true,
                });
                // `distinct` is exactly the case `corroborate_pending_voice`
                // ran and remembered this embedding as a pending sighting;
                // the gray zone below the distinct floor is forgotten
                // outright, because same-voice drift lives there.
                return InnerAssignment::Refused {
                    remembered: distinct,
                };
            }
        }

        // No same-voice cluster — originate a new acoustic identity.
        if st.clusters.len() >= MAX_AUTOMATIC_SESSION_CLUSTERS {
            return InnerAssignment::Refused { remembered: false };
        }
        let Some(next_ordinal) = st.next_acoustic_ordinal.checked_add(1) else {
            return InnerAssignment::Refused { remembered: false };
        };
        st.next_acoustic_ordinal = next_ordinal;
        let label = format!("A{}", st.next_acoustic_ordinal);
        let Some(id) = Self::insert_automatic_cluster(&mut st, &label, Identity::Anonymous) else {
            return InnerAssignment::Refused { remembered: false };
        };
        if let Some(c) = st.clusters.get_mut(&id) {
            c.embedding = Some(incoming);
            c.embedding_count = 1;
        }
        log::info!("[speaker-engine] acoustic-first cluster '{label}' created (label-less vendor)");
        #[cfg(test)]
        record_assignment(AssignmentTrace {
            best_cosine: best.as_ref().map(|(c, _)| *c).unwrap_or(-1.0),
            matched: false,
            refused: false,
        });
        InnerAssignment::Originated(id)
    }

    /// The cluster's acoustic centroid and observation count, when present.
    pub fn embedding_for_cluster(&self, cluster_id: &str) -> Option<(Vec<f32>, u32)> {
        if self.legacy_cluster_state_over_capacity() {
            return None;
        }
        let st = self.read();
        let c = st.clusters.get(cluster_id)?;
        c.embedding.as_ref().map(|e| (e.clone(), c.embedding_count))
    }

    /// Acoustic voice-library match over an explicit candidate slice. Kept for
    /// offline evaluation lanes that compare controlled subsets; production
    /// recognition uses [`Self::seeded_acoustic_library_match`] so it can scan
    /// the engine-owned library without materialising this slice.
    #[cfg(test)]
    pub fn acoustic_library_match(
        &self,
        cluster_id: &str,
        candidates: &[(String, Vec<f32>)],
    ) -> LibraryMatchVerdict {
        if self.legacy_cluster_state_over_capacity() {
            return LibraryMatchVerdict::NoEvidence;
        }
        let st = self.read();
        self.acoustic_library_match_iter(
            &st,
            cluster_id,
            candidates
                .iter()
                .map(|(profile_id, embedding)| (profile_id.as_str(), embedding.as_slice())),
            candidates.len(),
        )
    }

    /// Production D-SPK-2 decision point. Scans the seeded voice library in
    /// place under the engine read lock; only a successful winning profile id
    /// is copied into the verdict, rather than cloning every profile embedding
    /// on every recognition attempt.
    fn seeded_acoustic_library_match(&self, cluster_id: &str) -> LibraryMatchVerdict {
        let st = self.read();
        self.acoustic_library_match_iter(
            &st,
            cluster_id,
            st.profile_embeddings
                .iter()
                .map(|(profile_id, embedding)| (profile_id.as_str(), embedding.as_slice())),
            st.profile_embeddings.len(),
        )
    }

    /// Shared exact scan for both production's borrowed library and controlled
    /// offline candidate subsets. The scan order and strict `>` comparisons
    /// intentionally preserve the original best/runner-up/tie semantics.
    fn acoustic_library_match_iter<'a>(
        &self,
        st: &EngineState,
        cluster_id: &str,
        candidates: impl Iterator<Item = (&'a str, &'a [f32])> + Clone,
        candidate_count: usize,
    ) -> LibraryMatchVerdict {
        let Some(c) = st.clusters.get(cluster_id) else {
            return LibraryMatchVerdict::NoEvidence;
        };
        let Some(centroid) = c.embedding.as_deref() else {
            return LibraryMatchVerdict::NoEvidence;
        };
        self.acoustic_library_match_embedding(
            st,
            centroid,
            c.embedding_count,
            candidates,
            candidate_count,
        )
    }

    fn acoustic_library_match_embedding<'a>(
        &self,
        st: &EngineState,
        centroid: &[f32],
        observations: u32,
        candidates: impl Iterator<Item = (&'a str, &'a [f32])> + Clone,
        candidate_count: usize,
    ) -> LibraryMatchVerdict {
        let mut scratch = LibraryMatchScratch::new(candidate_count);
        match self.acoustic_library_match_borrowed(
            st,
            centroid,
            observations,
            candidates,
            candidate_count,
            &mut scratch,
        ) {
            BorrowedLibraryMatch::Match {
                profile_id,
                cosine,
                normalised,
            } => LibraryMatchVerdict::Match {
                profile_id: profile_id.to_string(),
                cosine,
                normalised,
            },
            BorrowedLibraryMatch::Unknown => LibraryMatchVerdict::Unknown,
            BorrowedLibraryMatch::NoEvidence => LibraryMatchVerdict::NoEvidence,
        }
    }

    fn acoustic_library_match_borrowed<'a>(
        &self,
        st: &EngineState,
        centroid: &[f32],
        observations: u32,
        candidates: impl Iterator<Item = (&'a str, &'a [f32])> + Clone,
        candidate_count: usize,
        scratch: &mut LibraryMatchScratch,
    ) -> BorrowedLibraryMatch<'a> {
        if candidate_count == 0 {
            return BorrowedLibraryMatch::NoEvidence;
        }
        // A cluster below authority (1 turn) may still be NAMED immediately when
        // its single embedding matches an enrolled voice with high confidence
        // (LUM-0073) — this removes the ~2-turn "why isn't the name showing yet"
        // lag for known voices. Below the confident bar it waits for the second
        // turn. `c.embedding` implies count >= 1, so count == 0 never reaches here.
        let single_obs = observations < gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY;
        let effective_floor = if single_obs {
            self.match_threshold
                .max(gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH)
        } else {
            self.match_threshold
        };

        let mut best: Option<(f32, &str)> = None;
        let mut second: f32 = -1.0;
        let mut second_profile: Option<&str> = None;
        // Every similarity is kept, not just the top two: they are the impostor
        // cohort that turns an absolute cosine into a scale-free decision
        // (LUM-0245). Computing them is free — the scan already visits each.
        scratch.scores.clear();
        scratch.cohort.clear();
        for (profile_id, stored) in candidates.clone() {
            let cos = gates::cosine_similarity(centroid, stored);
            scratch.scores.push(cos);
            match best {
                Some((b, bp)) if cos > b => {
                    second = b;
                    second_profile = Some(bp);
                    best = Some((cos, profile_id));
                }
                Some(_) => {
                    if cos > second {
                        second = cos;
                        second_profile = Some(profile_id);
                    }
                }
                None => best = Some((cos, profile_id)),
            }
        }
        let Some((best_cos, best_profile)) = best else {
            return BorrowedLibraryMatch::NoEvidence;
        };

        // Continuous learning (LUM-0025): a past correction saying "this
        // voice is NOT that profile" blocks a repeat of the same mistake.
        if let Some(negatives) = st.profile_negatives.get(best_profile) {
            if gates::negative_evidence_blocks_match(centroid, negatives, self.match_threshold) {
                return BorrowedLibraryMatch::Unknown;
            }
        }

        // Two enrolled profiles that are each other's near-duplicate are one
        // person enrolled twice, so the runner-up margin has no choice to
        // refuse between them (LUM-0245).
        // When the two candidates ARE the same person enrolled twice, which of
        // the two names gets printed is decided by whichever vector scored a
        // hair higher — noise, between profiles that are 0.97 alike. Left
        // alone, one voice could be printed under both names inside a single
        // meeting, which is the "same person, two speakers" shape this ticket
        // exists to remove.
        //
        // So when a duplicate is already established on a cluster in THIS
        // meeting, that one wins. The library keeps both entries (merging them
        // is the owner's call, not the engine's); the meeting stays internally
        // consistent, and the existing heal can then fold the new cluster into
        // the one already holding that voice.
        let profile_already_in_meeting = |pid: &str| {
            st.clusters
                .values()
                .any(|c| c.identity.profile_id() == Some(pid))
        };
        let runner_up_is_same_identity = second_profile.is_some_and(|sp| {
            match (
                st.profile_embeddings.get(best_profile),
                st.profile_embeddings.get(sp),
            ) {
                (Some(a), Some(b)) => {
                    gates::cosine_similarity(a, b) >= gates::MIN_COSINE_FOR_DUPLICATE_PROFILES
                }
                _ => false,
            }
        });

        // The impostor cohort: every other enrolled voice, minus any that is a
        // duplicate of the best (a duplicate is not an impostor and would
        // inflate the noise floor this candidate is measured against).
        for ((profile_id, _), cosine) in candidates.zip(scratch.scores.iter()) {
            if profile_id == best_profile {
                continue;
            }
            let duplicate = match (
                st.profile_embeddings.get(best_profile),
                st.profile_embeddings.get(profile_id),
            ) {
                (Some(a), Some(b)) => {
                    gates::cosine_similarity(a, b) >= gates::MIN_COSINE_FOR_DUPLICATE_PROFILES
                }
                _ => false,
            };
            if !duplicate {
                scratch.cohort.push(*cosine);
            }
        }

        // A small library cannot supply a noise floor: below
        // `MIN_COHORT_FOR_NORMALISED_MATCH` there is nothing to estimate from
        // and the decision falls back to the absolute-cosine gate this replaced.
        // Measured on held-out audio at 1.3 s chunks, that fallback scores
        // 58.3% correct with 4 enrolled voices against 96.7% with 20 — so
        // somebody who has enrolled three colleagues gets the old behaviour,
        // and most people start there.
        //
        // Pad with reference voices that ship with the app. They are impostors
        // and nothing else: they widen the distribution the best score is
        // judged against, and can never be matched, named, or taught to a
        // cluster. Ignored outright when they belong to a different embedding
        // model than the one in use.
        let cohort = &mut scratch.cohort;
        if cohort.len() < gates::MIN_COHORT_FOR_NORMALISED_MATCH {
            let references = reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG);
            let best_vector = st.profile_embeddings.get(best_profile);
            cohort.extend(
                references
                    .iter()
                    // An impostor cohort must contain only impostors. A
                    // reference voice that resembles the candidate's OWN
                    // enrolled profile is not one: it would raise the noise
                    // floor with what is effectively the right answer and
                    // suppress the very match it is meant to help judge. Rare
                    // in the field and certain in a test whose fixtures come
                    // from the same corpus as the references, which is how this
                    // was found.
                    .filter(|reference| {
                        best_vector.is_none_or(|best| {
                            gates::cosine_similarity(best, reference)
                                < gates::MIN_COSINE_FOR_DUPLICATE_PROFILES
                        })
                    })
                    .map(|reference| gates::cosine_similarity(centroid, reference)),
            );
        }

        // Preferred path: decide where the best score sits relative to this
        // candidate's OWN noise floor. The absolute-cosine gate below stays as
        // the fallback for a roster too small to estimate that floor, and for
        // the offline sweep's controlled candidate subsets.
        let mut normalised = true;
        let verdict = gates::cohort_normalised_match(
            best_cos,
            second,
            cohort,
            observations,
            gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
            runner_up_is_same_identity,
        )
        .unwrap_or_else(|| {
            normalised = false;
            if runner_up_is_same_identity {
                gates::acoustic_match(best_cos, -1.0, effective_floor, 0.0)
            } else {
                gates::acoustic_match(
                    best_cos,
                    second,
                    effective_floor,
                    gates::MIN_ACOUSTIC_RUNNER_UP_MARGIN,
                )
            }
        });
        match verdict {
            gates::AcousticVerdict::Match => {
                let chosen = match second_profile {
                    Some(sp)
                        if runner_up_is_same_identity
                            && !profile_already_in_meeting(best_profile)
                            && profile_already_in_meeting(sp) =>
                    {
                        sp
                    }
                    _ => best_profile,
                };
                BorrowedLibraryMatch::Match {
                    profile_id: chosen,
                    cosine: best_cos,
                    normalised,
                }
            }
            // Routine Unknown decisions can repeat after every eligible turn.
            // Keep this path silent: cluster and profile ids are linkable
            // meeting/participant identifiers, while even identifier-free
            // per-attempt diagnostics would be unbounded log amplification.
            gates::AcousticVerdict::Unknown => BorrowedLibraryMatch::Unknown,
        }
    }

    /// Seed the canonical voice-library embeddings (one per profile) from
    /// the DB at session start. These power the D-SPK-2 veto in `recognize`
    /// and are the candidate set for [`Self::acoustic_library_match`].
    pub fn load_profile_embeddings(&self, embeddings: Vec<(String, Vec<f32>)>) {
        let Some(mut st) = self.write_library() else {
            return;
        };
        for (profile_id, mut emb) in embeddings {
            // Profile vectors come from the database and from cross-device
            // sync, so they are as untrusted as a turn embedding and get the
            // same admission test (LUM-0199). An unusable one is dropped rather
            // than stored inert: a profile that can never match is a person the
            // user enrolled and will never be recognised as, and that is worth
            // failing loudly in the logs.
            if !is_usable_embedding(&emb) {
                log::warn!(
                    "[speaker-engine] profile '{profile_id}' has an unusable voice vector; \
                     it cannot be matched until re-enrolled"
                );
                continue;
            }
            l2_normalize(&mut emb);
            st.profile_embeddings.insert(profile_id, emb);
        }
    }

    /// Number of enrolled voice-library profiles seeded into the engine — the
    /// candidate pool for acoustic recognition (LUM-0073c diagnostic).
    pub fn profile_count(&self) -> usize {
        self.read().profile_embeddings.len()
    }

    /// Seed the display name for each enrolled profile (LUM-0064), so an
    /// acoustic match can attach the right name.
    pub fn load_profile_names(&self, names: Vec<(String, String)>) {
        let Some(mut st) = self.write_metadata() else {
            return;
        };
        for (profile_id, name) in names {
            let name = name.trim();
            if profile_id.trim().is_empty() || name.is_empty() {
                continue;
            }
            st.profile_names
                .insert(profile_id.trim().to_string(), name.to_string());
        }
    }

    /// A cluster is eligible for [`Self::apply_acoustic_recognition`] to
    /// (re-)decide its identity: `Anonymous` (never named), or an `Auto`
    /// identity that was attached below acoustic authority and has not yet
    /// been confirmed (LUM-0231, [`Cluster::auto_named_below_authority`]).
    /// `Manual` — a user assertion — is never eligible; neither is an `Auto`
    /// identity that already reached authority when it was named, which
    /// keeps today's one-shot behaviour for the common case.
    fn eligible_for_acoustic_naming(c: &Cluster) -> bool {
        match c.identity {
            Identity::Anonymous => true,
            Identity::Auto { .. } => c.auto_named_below_authority,
            Identity::Manual { .. } => false,
        }
    }

    /// A cluster's library name was attached below acoustic authority
    /// (LUM-0231) and a later re-evaluation found nothing that clears the
    /// match bar any more — withdraw the tentative name instead of letting it
    /// stick. No-op (and no lock taken beyond this check) once the cluster
    /// isn't actually a still-thin `Auto` identity. Returns `None` always:
    /// withdrawing is not a naming event.
    fn withdraw_thin_acoustic_name(&self, cluster_id: &str) -> Option<AcousticRecognition> {
        let mut st = self.write_assignment()?;
        let c = st.clusters.get_mut(cluster_id)?;
        if !c.auto_named_below_authority || !matches!(c.identity, Identity::Auto { .. }) {
            return None;
        }
        let withdrawn_name = c.identity.name().unwrap_or("").to_string();
        c.identity = Identity::Anonymous;
        c.auto_named_below_authority = false;
        c.updated_at = Some(now_ms());
        log::info!(
            "[speaker-engine] withdrew below-authority library name '{withdrawn_name}' from \
             cluster {cluster_id}: later acoustic evidence no longer clears the match bar \
             (LUM-0231)",
        );
        None
    }

    /// Revisit an automatic identity when its acoustic evidence has grown by
    /// half. Withdraw a refuted match or one overtaken by a different profile
    /// that clears the ordinary library gates, so this call can resolve it again.
    /// Ambiguous alternatives retain a supported name; manual identities are
    /// never changed. The observation count and identity are checked again under
    /// the write lock before applying the read-side decision.
    fn withdraw_refuted_auto_name(&self, cluster_id: &str) -> bool {
        // Cheap read-only pre-check: the common case is "nothing to do", and it
        // must not take the write lock to discover that.
        let (verified_profile, verified_count, verified_at, should_withdraw) = {
            let st = self.read();
            let Some(c) = st.clusters.get(cluster_id) else {
                return false;
            };
            let Some(profile_id) = c.identity.profile_id() else {
                return false;
            };
            if !matches!(c.identity, Identity::Auto { .. })
                || c.auto_named_below_authority
                || c.embedding_count < gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY
            {
                return false;
            }
            // Evidence must have grown by half again since the last check.
            // `saturating_add` keeps a pathological count from wrapping the
            // milestone backwards and re-checking every turn.
            let milestone = c
                .auto_name_verified_at
                .saturating_add(c.auto_name_verified_at / 2)
                .max(c.auto_name_verified_at.saturating_add(1));
            if c.embedding_count < milestone {
                return false;
            }
            let (Some(centroid), Some(stored)) = (
                c.embedding.as_deref(),
                st.profile_embeddings.get(profile_id),
            ) else {
                // No acoustic evidence on one side or the other: nothing to
                // refute the name with, so the name stands.
                return false;
            };
            let unsupported = gates::cosine_similarity(centroid, stored)
                < gates::MIN_ACOUSTIC_COSINE_TO_RETAIN_AUTO_NAME;
            // The retention floor alone cannot distinguish moderately similar
            // voices. A different profile that clears every normal naming gate
            // is evidence for correction even while the old profile clears it.
            let challenger = matches!(
                self.acoustic_library_match_iter(
                    &st,
                    cluster_id,
                    st.profile_embeddings.iter().map(|(id, vector)| (id.as_str(), vector.as_slice())),
                    st.profile_embeddings.len(),
                ),
                LibraryMatchVerdict::Match { profile_id: candidate, .. }
                    if candidate != profile_id && st.profile_names.contains_key(&candidate)
            );
            (
                profile_id.to_string(),
                c.embedding_count,
                c.auto_name_verified_at,
                unsupported || challenger,
            )
        };
        let Some(mut st) = self.write_assignment() else {
            return false;
        };
        let Some(c) = st.clusters.get_mut(cluster_id) else {
            return false;
        };
        // Re-verify under the write lock: the identity may have been confirmed,
        // corrected, or made Manual since the read above.
        if !matches!(c.identity, Identity::Auto { .. })
            || c.auto_named_below_authority
            || c.identity.profile_id() != Some(verified_profile.as_str())
            || c.embedding_count != verified_count
            || c.auto_name_verified_at != verified_at
        {
            return false;
        }
        if !should_withdraw {
            c.auto_name_verified_at = c.embedding_count;
            return false;
        }
        c.identity = Identity::Anonymous;
        c.auto_named_below_authority = false;
        c.auto_name_verified_at = 0;
        c.updated_at = Some(now_ms());
        log::info!(
            "[speaker-engine] withdrew automatic name from cluster {cluster_id}: its own \
             centroid no longer supports the enrolled voice it carried (LUM-0245)",
        );
        true
    }

    /// Name a cluster using its acoustic centroid and the enrolled library.
    /// Existing manual assertions are terminal. Automatic names can be revised
    /// as evidence grows; removals without a replacement return `None` too.
    pub fn apply_acoustic_recognition(&self, cluster_id: &str) -> Option<AcousticRecognition> {
        if self.legacy_cluster_state_over_capacity() {
            return None;
        }
        // A settled automatic name that the growing centroid now refutes is
        // withdrawn first, so the rest of this call can re-resolve the cluster
        // in the same pass instead of leaving a wrong name up (LUM-0245).
        self.withdraw_refuted_auto_name(cluster_id);
        // Cheap pre-check, and remember whether this is a re-evaluation of an
        // existing (still-thin) `Auto` name rather than a first naming — an
        // Unknown verdict means different things for the two cases below.
        let revisiting_thin_match = match self.read().clusters.get(cluster_id) {
            Some(c) if Self::eligible_for_acoustic_naming(c) => {
                matches!(c.identity, Identity::Auto { .. })
            }
            _ => return None,
        };
        let (profile_id, cosine, normalised) = match self.seeded_acoustic_library_match(cluster_id)
        {
            LibraryMatchVerdict::Match {
                profile_id,
                cosine,
                normalised,
            } => (profile_id, cosine, normalised),
            LibraryMatchVerdict::Unknown | LibraryMatchVerdict::NoEvidence => {
                return if revisiting_thin_match {
                    self.withdraw_thin_acoustic_name(cluster_id)
                } else {
                    None
                };
            }
        };
        let mut st = self.write_assignment()?;
        // A name is required to display the recognition.
        let name = st.profile_names.get(&profile_id)?.clone();
        // Re-verify under the write lock (the cluster may have changed
        // identity, been confirmed, or the profile may have landed on
        // another cluster since the read).
        if !st
            .clusters
            .get(cluster_id)
            .is_some_and(Self::eligible_for_acoustic_naming)
        {
            return None;
        }
        let elsewhere = st
            .clusters
            .values()
            .find(|c| c.id != cluster_id && c.identity.profile_id() == Some(profile_id.as_str()))
            .map(|c| c.id.clone());
        if let Some(holder_id) = elsewhere {
            // The profile already lives on another cluster — the classic
            // vendor re-label split (LUM-0070): Speechmatics moved this voice
            // to a fresh label mid-meeting, and the audio now proves the new
            // cluster is the SAME enrolled person. Heal by merging this
            // anonymous cluster into the holder instead of refusing — unless
            // the user separated them (correction) or the two centroids are
            // confidently distinct voices (D-SPK-1 veto: the profile match
            // would then be the wrong-label case, not a re-label).
            if st.correction_detached.contains(cluster_id)
                || st.correction_detached.contains(&holder_id)
            {
                return None;
            }
            let veto = gates::acoustic_veto_on_merge(
                st.clusters
                    .get(cluster_id)
                    .and_then(Self::centroid_evidence),
                st.clusters
                    .get(&holder_id)
                    .and_then(Self::centroid_evidence),
            );
            if veto {
                return None;
            }
            let effect = Self::merge_inner(
                &mut st,
                cluster_id,
                &holder_id,
                "acoustic_relabel_heal",
                false,
            )?;
            log::info!(
                "[speaker-engine] acoustic recognition healed a vendor re-label: cluster \
                 {cluster_id} merged into {holder_id} (profile {profile_id}, cosine {cosine:.3})",
            );
            return Some(AcousticRecognition {
                cluster_id: holder_id,
                profile_id,
                name,
                cosine,
                merged: Some(effect),
            });
        }
        let c = st.clusters.get_mut(cluster_id)?;
        // Below authority: LUM-0073's single-observation shortcut named (or
        // is re-confirming/switching) this cluster on thinner evidence than
        // authority requires. Keep it revisable until a later turn's
        // embedding pushes it to authority (LUM-0231) — from then on this
        // behaves exactly like an ordinary confirmed match.
        let below_authority = c.embedding_count < gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY;
        c.identity = Identity::Auto {
            profile_id: profile_id.clone(),
            name: name.clone(),
        };
        c.auto_named_below_authority = below_authority;
        c.auto_name_cohort_normalised = normalised;
        // The name has just been checked against exactly this much evidence.
        c.auto_name_verified_at = c.embedding_count;
        c.updated_at = Some(now_ms());
        log::info!(
            "[speaker-engine] acoustic recognition: cluster {cluster_id} named '{name}' \
             (profile {profile_id}, cosine {cosine:.3}){} — vendor-agnostic",
            if below_authority {
                " [below authority — still revisable]"
            } else {
                ""
            },
        );
        Some(AcousticRecognition {
            cluster_id: cluster_id.to_string(),
            profile_id,
            name,
            cosine,
            merged: None,
        })
    }

    /// Seed negative acoustic examples persisted from earlier sessions.
    pub fn load_profile_negatives(&self, negatives: Vec<(String, Vec<f32>)>) {
        let Some(mut st) = self.write_library() else {
            return;
        };
        for (profile_id, mut emb) in negatives {
            // The same admission test the positive profile vectors get. A
            // negative is what blocks a wrong match from repeating, so an
            // unusable one silently removes a correction the user already made
            // (LUM-0199).
            if !is_usable_embedding(&emb) {
                log::warn!(
                    "[speaker-engine] profile '{profile_id}' has an unusable negative example; \
                     the correction it recorded cannot be enforced"
                );
                continue;
            }
            l2_normalize(&mut emb);
            let bucket = st.profile_negatives.entry(profile_id).or_default();
            push_negative_dedup(bucket, emb);
        }
    }

    /// Record that `cluster_id`'s voice is NOT `wrong_profile_id` (the user
    /// corrected an auto-attachment). The cluster's centroid becomes a
    /// negative example for that profile — in memory immediately, and queued
    /// for the caller to persist.
    pub fn record_correction_negative(&self, cluster_id: &str, wrong_profile_id: &str) -> bool {
        if self.legacy_cluster_state_over_capacity() {
            return false;
        }
        let wrong_profile_id = wrong_profile_id.trim();
        if wrong_profile_id.is_empty() {
            return false;
        }
        let Some(mut st) = self.write_library() else {
            return false;
        };
        let Some(centroid) = st
            .clusters
            .get(cluster_id)
            .and_then(|c| c.embedding.clone())
        else {
            return false;
        };
        let mut normalized = centroid.clone();
        l2_normalize(&mut normalized);
        let bucket = st
            .profile_negatives
            .entry(wrong_profile_id.to_string())
            .or_default();
        if !push_negative_dedup(bucket, normalized) {
            // Already knew this correction — don't re-queue a persist either.
            log::debug!(
                "[speaker-engine] negative for profile {wrong_profile_id} already recorded — skipping",
            );
            return true;
        }
        st.pending_negative_persist
            .push((wrong_profile_id.to_string(), centroid));
        log::info!(
            "[speaker-engine] recorded negative example: cluster {cluster_id} is NOT \
             profile {wrong_profile_id}",
        );
        true
    }

    /// Correction-time negatives awaiting DB persistence (drained).
    pub fn drain_pending_negative_examples(&self) -> Vec<(String, Vec<f32>)> {
        self.write_metadata()
            .map(|mut state| std::mem::take(&mut state.pending_negative_persist))
            .unwrap_or_default()
    }

    /// Claim the (one-time, this-session) right to fold `cluster_id`'s acoustic
    /// centroid into `profile_id`'s persisted voice-library embedding. Returns
    /// `true` the FIRST time a given `(cluster, profile)` pair is enrolled and
    /// `false` on every repeat — the DB save is a count-weighted merge, so the
    /// caller must skip the acoustic persist when this returns `false` to avoid
    /// double-counting the same session's observations (DOUBLE-COUNT).
    pub fn claim_acoustic_enrollment(&self, cluster_id: &str, profile_id: &str) -> bool {
        let cluster_id = cluster_id.trim();
        let profile_id = profile_id.trim();
        if cluster_id.is_empty() || profile_id.is_empty() {
            return false;
        }
        self.write_metadata().is_some_and(|mut state| {
            state
                .acoustic_enrolled
                .insert((cluster_id.to_string(), profile_id.to_string()))
        })
    }

    fn centroid_evidence(c: &Cluster) -> Option<gates::CentroidEvidence<'_>> {
        c.embedding
            .as_deref()
            .map(|centroid| gates::CentroidEvidence {
                centroid,
                count: c.embedding_count,
            })
    }

    // ------------------------------------------------------------------
    // Recognition (single decision point)
    // ------------------------------------------------------------------

    /// Attach a recognized voice profile to the cluster behind `label`.
    /// Enforces the identity lattice and the one-profile-one-cluster
    /// invariant; the *trust* decision (wire echo tiers, print-overlap
    /// gates) is the caller's job via [`gates`].
    pub fn recognize(
        &self,
        label: &str,
        profile_id: &str,
        display_name: &str,
        source: RecognitionSource,
    ) -> RecognitionOutcome {
        if self.legacy_cluster_state_over_capacity() {
            return RecognitionOutcome::Refused;
        }
        let name = display_name.trim();
        let profile_id = profile_id.trim();
        if name.is_empty() || profile_id.is_empty() {
            return RecognitionOutcome::Refused;
        }
        let Some(cluster_id) = self.cluster_id_for_label(label) else {
            return RecognitionOutcome::Refused;
        };

        let Some(mut st) = self.write_assignment() else {
            return RecognitionOutcome::Refused;
        };
        let Some(cluster) = st.clusters.get(&cluster_id) else {
            return RecognitionOutcome::Refused;
        };

        // Acoustic D-SPK-2 veto: the vendor's strings/biometric matcher claim
        // this cluster IS `profile_id`, but when the cluster's own acoustic
        // centroid confidently contradicts the profile's enrolled embedding,
        // the name must NOT be attached — a wrong name is strictly worse
        // than "unknown". Silent when either side lacks acoustic evidence.
        if let (Some(centroid_ev), Some(profile_emb)) = (
            Self::centroid_evidence(cluster),
            st.profile_embeddings.get(profile_id),
        ) {
            if centroid_ev.count >= gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY
                && gates::cosine_similarity(centroid_ev.centroid, profile_emb)
                    < gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT
            {
                log::warn!(
                    "[speaker-engine] recognition refused for label '{label}': cluster \
                     audio confidently contradicts profile {profile_id}'s enrolled \
                     voice — keeping the speaker unknown instead of guessing a name",
                );
                return RecognitionOutcome::Refused;
            }
        }

        // Lattice: manual identity is terminal. The only permitted automatic
        // upgrade is attaching the profile to a manually-named cluster whose
        // name matches the profile (completes the link the user implied).
        if let Identity::Manual {
            name: manual_name,
            profile_id: manual_profile,
        } = &cluster.identity
        {
            match manual_profile.as_deref() {
                Some(existing) if existing == profile_id => {
                    return RecognitionOutcome::Unchanged { cluster_id };
                }
                Some(_) => return RecognitionOutcome::Refused,
                None => {
                    let matches_name = manual_name
                        .as_deref()
                        .is_some_and(|n| n.trim().eq_ignore_ascii_case(name));
                    if !matches_name {
                        return RecognitionOutcome::Refused;
                    }
                    // One profile, one cluster: refuse if it lives elsewhere.
                    let elsewhere = st
                        .clusters
                        .values()
                        .any(|c| c.id != cluster_id && c.identity.profile_id() == Some(profile_id));
                    if elsewhere {
                        return RecognitionOutcome::Refused;
                    }
                    let keep_name = manual_name.clone();
                    if let Some(c) = st.clusters.get_mut(&cluster_id) {
                        c.identity = Identity::Manual {
                            name: keep_name,
                            profile_id: Some(profile_id.to_string()),
                        };
                        c.updated_at = Some(now_ms());
                    }
                    return RecognitionOutcome::Applied { cluster_id };
                }
            }
        }

        // One real person speaks as one cluster: if the profile already
        // lives on another cluster, this recognition is either the same
        // voice under a churned label (merge) or a biometric false positive
        // (refuse). Never let two visible clusters share a person.
        let canonical = st
            .clusters
            .values()
            .find(|c| c.id != cluster_id && c.identity.profile_id() == Some(profile_id))
            .map(|c| (c.id.clone(), c.prints.clone()));
        if let Some((canonical_id, canonical_prints)) = canonical {
            // Acoustic authority (LUM-0055): when both clusters carry
            // authority-grade centroids that are confidently DIFFERENT
            // voices, the merge is refused no matter what the vendor's
            // strings or biometric matcher claim — the audio outranks them.
            let acoustic_veto = gates::acoustic_veto_on_merge(
                st.clusters
                    .get(&cluster_id)
                    .and_then(Self::centroid_evidence),
                st.clusters
                    .get(&canonical_id)
                    .and_then(Self::centroid_evidence),
            );
            if acoustic_veto {
                log::warn!(
                    "[speaker-engine] recognition merge refused for label '{label}': \
                     acoustic centroids say these are two different people even though \
                     profile {profile_id} matched both — leaving this cluster anonymous",
                );
                return RecognitionOutcome::Refused;
            }
            let dup_prints = st
                .clusters
                .get(&cluster_id)
                .map(|c| c.prints.clone())
                .unwrap_or_default();
            let same_voice = match source {
                // The vendor's biometric matcher asserted this label IS the
                // enrolled voice — trust it for the merge decision.
                RecognitionSource::WireEcho => true,
                RecognitionSource::PrintOverlap => {
                    gates::identifiers_suggest_same_voice(&dup_prints, &canonical_prints)
                }
            };
            if !same_voice {
                log::warn!(
                    "[speaker-engine] recognition refused for label '{label}': profile \
                     {profile_id} already on another cluster and prints don't support \
                     same-voice — leaving this cluster anonymous so two people don't merge",
                );
                return RecognitionOutcome::Refused;
            }
            let reason = match source {
                RecognitionSource::WireEcho => "voice_library_wire_redirect",
                RecognitionSource::PrintOverlap => "voice_library_overlap_redirect",
            };
            match Self::merge_inner(&mut st, &cluster_id, &canonical_id, reason, false) {
                Some(effect) => return RecognitionOutcome::Merged(effect),
                None => return RecognitionOutcome::Refused,
            }
        }

        let Some(cluster) = st.clusters.get_mut(&cluster_id) else {
            return RecognitionOutcome::Refused;
        };
        match &cluster.identity {
            Identity::Auto {
                profile_id: existing,
                name: existing_name,
            } => {
                if existing != profile_id {
                    // Mid-session flip on a single cluster: first match wins.
                    log::warn!(
                        "[speaker-engine] recognition flip suppressed for label '{label}' \
                         (current profile {existing}, incoming {profile_id}); keeping first \
                         attachment — manual reassignment is the escape hatch",
                    );
                    return RecognitionOutcome::Refused;
                }
                if existing_name == name {
                    return RecognitionOutcome::Unchanged { cluster_id };
                }
                cluster.identity = Identity::Auto {
                    profile_id: profile_id.to_string(),
                    name: name.to_string(),
                };
                cluster.updated_at = Some(now_ms());
                RecognitionOutcome::Applied { cluster_id }
            }
            Identity::Anonymous => {
                cluster.identity = Identity::Auto {
                    profile_id: profile_id.to_string(),
                    name: name.to_string(),
                };
                cluster.updated_at = Some(now_ms());
                RecognitionOutcome::Applied { cluster_id }
            }
            Identity::Manual { .. } => unreachable!("manual handled above"),
        }
    }

    // ------------------------------------------------------------------
    // Manual operations (terminal authority)
    // ------------------------------------------------------------------

    /// User renamed the speaker. Empty name clears it but keeps the cluster
    /// `Manual` so the recognizer cannot reclaim it this session.
    pub fn rename(&self, cluster_id: &str, name: &str) -> bool {
        let trimmed = name.trim();
        let Some(mut st) = self.write_metadata() else {
            return false;
        };
        let Some(c) = st.clusters.get_mut(cluster_id) else {
            return false;
        };
        let profile_id = c.identity.profile_id().map(str::to_string);
        c.identity = Identity::Manual {
            name: (!trimmed.is_empty()).then(|| trimmed.to_string()),
            profile_id,
        };
        c.updated_at = Some(now_ms());
        true
    }

    /// User (or the rename flow) linked a voice profile to this cluster.
    pub fn link_profile(&self, cluster_id: &str, profile_id: &str) -> bool {
        let trimmed = profile_id.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Some(mut st) = self.write_metadata() else {
            return false;
        };
        let changed = st
            .clusters
            .get(cluster_id)
            .is_some_and(|c| c.identity.profile_id() != Some(trimmed));
        if changed {
            let Some(next) = st.library_identity_epoch.checked_add(1) else {
                return false;
            };
            st.next_library_identity_epoch = Some(next);
        }
        let Some(c) = st.clusters.get_mut(cluster_id) else {
            return false;
        };
        let name = c.identity.name().map(str::to_string);
        c.identity = Identity::Manual {
            name,
            profile_id: Some(trimmed.to_string()),
        };
        c.updated_at = Some(now_ms());
        true
    }

    /// Register an externally-created speaker row (per-line correction's
    /// `M{n}` speakers, or a DB row pulled into the session). Refuses when
    /// the label already belongs to a different cluster.
    pub fn register_manual_cluster(
        &self,
        id: &str,
        label: &str,
        name: Option<&str>,
        profile_id: Option<&str>,
    ) -> bool {
        if self.legacy_cluster_state_over_capacity() {
            return false;
        }
        let label = label.trim();
        if !bounded_engine_key(id) || !bounded_engine_key(label) {
            return false;
        }
        let Some(mut st) = self.write_assignment() else {
            return false;
        };
        if let Some(existing) = st.alias_index.get(label) {
            if existing != id {
                log::warn!(
                    "[speaker-engine] register_manual_cluster: label '{label}' already \
                     used by cluster {existing}",
                );
                return false;
            }
        }
        let creating = !st.clusters.contains_key(id);
        if creating && st.clusters.len() >= MAX_SESSION_CLUSTERS {
            return false;
        }
        if !Self::can_insert_alias(&st, label) {
            return false;
        }
        let identity = Identity::Manual {
            name: name
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_string),
            profile_id: profile_id
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_string),
        };
        match st.clusters.get_mut(id) {
            Some(c) => {
                c.identity = identity;
                c.updated_at = Some(now_ms());
            }
            None => {
                st.clusters.insert(
                    id.to_string(),
                    Cluster {
                        id: id.to_string(),
                        label: label.to_string(),
                        identity,
                        prints: Vec::new(),
                        embedding: None,
                        embedding_count: 0,
                        auto_named_below_authority: false,
                        auto_name_verified_at: 0,
                        auto_name_cohort_normalised: false,
                        created_at: now_ms(),
                        updated_at: None,
                    },
                );
            }
        }
        st.alias_index.insert(label.to_string(), id.to_string());
        true
    }

    /// Per-line correction: future words tagged `label` belong to
    /// `target_cluster_id`. The label's previous cluster keeps its past
    /// segments and is protected from consolidation into the target — the
    /// user said only some lines were misattributed, not that the clusters
    /// are one voice.
    pub fn route_label_to_cluster(&self, label: &str, target_cluster_id: &str) -> bool {
        if self.legacy_cluster_state_over_capacity() {
            return false;
        }
        let label = label.trim();
        if !bounded_engine_key(label) || !bounded_engine_key(target_cluster_id) {
            return false;
        }
        let Some(mut st) = self.write_assignment() else {
            return false;
        };
        if !st.clusters.contains_key(target_cluster_id) {
            return false;
        }
        if !Self::can_insert_alias(&st, label)
            || (!st.routed_labels.contains(label) && st.routed_labels.len() >= MAX_ROUTED_LABELS)
        {
            return false;
        }
        if let Some(previous) = st.alias_index.get(label).cloned() {
            if previous != target_cluster_id {
                st.correction_detached.insert(previous);
            }
        }
        st.alias_index
            .insert(label.to_string(), target_cluster_id.to_string());
        st.routed_labels.insert(label.to_string());
        if st.active_partial.is_some() {
            // The in-flight partial may still carry the corrected label; the
            // next observe_partial re-resolves through the new alias.
            st.active_partial = Some(target_cluster_id.to_string());
        }
        true
    }

    /// Manual merge: every alias and print of `from` moves to `into`, the
    /// `from` cluster is dropped, and `into` becomes `Manual` (the user
    /// asserted the two are one person). Returns the segment-reassignment
    /// effect, or `None` when either side is missing / identical.
    pub fn merge_clusters(
        &self,
        from_cluster_id: &str,
        into_cluster_id: &str,
        reason: &str,
    ) -> Option<MergeEffect> {
        if self.legacy_cluster_state_over_capacity() {
            return None;
        }
        let mut st = self.write_assignment()?;
        let orphan_identity = st
            .clusters
            .get(from_cluster_id)
            .map(|c| c.identity.clone())?;
        let effect = Self::merge_inner(&mut st, from_cluster_id, into_cluster_id, reason, true)?;
        if let Some(c) = st.clusters.get_mut(into_cluster_id) {
            // The user asserted these are one person. Keep the canonical
            // identity when it has one; otherwise the merged person's known
            // identity travels with the merge (one person, one identity).
            let name = c
                .identity
                .name()
                .or(orphan_identity.name())
                .map(str::to_string);
            let profile_id = c
                .identity
                .profile_id()
                .or(orphan_identity.profile_id())
                .map(str::to_string);
            c.identity = Identity::Manual { name, profile_id };
            c.updated_at = Some(now_ms());
        }
        Some(effect)
    }

    /// Shared merge core. `allow_manual_orphan` is true only for explicit
    /// user merges — the recognizer must never fold away a cluster the user
    /// touched.
    fn merge_inner(
        st: &mut EngineState,
        from_id: &str,
        into_id: &str,
        reason: &str,
        allow_manual_orphan: bool,
    ) -> Option<MergeEffect> {
        if from_id == into_id {
            return None;
        }
        if !st.clusters.contains_key(into_id) {
            return None;
        }
        let orphan = st.clusters.get(from_id)?;
        if orphan.identity.is_manual() && !allow_manual_orphan {
            log::warn!(
                "[speaker-engine] refusing automatic merge of manual cluster {from_id} \
                 into {into_id} ({reason}) — manual identity is terminal",
            );
            return None;
        }
        if !st.routed_labels.contains(&orphan.label) && st.routed_labels.len() >= MAX_ROUTED_LABELS
        {
            return None;
        }
        let orphan_prints = orphan.prints.clone();
        let orphan_label = orphan.label.clone();
        let orphan_embedding = orphan.embedding.clone();
        let orphan_embedding_count = orphan.embedding_count;

        st.clusters.remove(from_id);
        if let Some(c) = st.clusters.get_mut(into_id) {
            for p in orphan_prints {
                if !c.prints.iter().any(|e| e == &p) {
                    c.prints.push(p);
                }
            }
            // The merged person's acoustic evidence travels with the merge:
            // count-weighted centroid fold (or adoption when the canonical
            // side had none). Dimension mismatch keeps the canonical side.
            if let Some(orphan_emb) = orphan_embedding {
                match c.embedding.as_mut() {
                    None => {
                        c.embedding = Some(orphan_emb);
                        c.embedding_count = orphan_embedding_count;
                    }
                    Some(centroid) if centroid.len() == orphan_emb.len() => {
                        c.embedding_count = count_weighted_fold(
                            centroid,
                            c.embedding_count,
                            &orphan_emb,
                            orphan_embedding_count,
                        );
                    }
                    Some(_) => {}
                }
            }
            c.updated_at = Some(now_ms());
        }
        // Re-point every alias (native, wire, fork, manual) of the orphan at
        // the canonical cluster — this is what makes resurrection impossible.
        for target in st.alias_index.values_mut() {
            if target == from_id {
                *target = into_id.to_string();
            }
        }
        st.routed_labels.insert(orphan_label);
        if st.active_partial.as_deref() == Some(from_id) {
            st.active_partial = Some(into_id.to_string());
        }
        st.correction_detached.remove(from_id);
        log::info!("[speaker-engine] merged cluster {from_id} into {into_id} ({reason})");
        Some(MergeEffect {
            orphan_id: from_id.to_string(),
            canonical_id: into_id.to_string(),
            reason: reason.to_string(),
        })
    }

    // ------------------------------------------------------------------
    // Consolidation
    // ------------------------------------------------------------------

    /// Merge clusters whose accumulated voice-prints say they are the same
    /// physical voice (vendor label churn split one person, or a warm-up
    /// cluster preceded a biometric lock).
    ///
    /// Guards — a consolidation must never collapse two real people:
    /// - never merges clusters carrying different names or profiles;
    /// - never merges two manual clusters (user intent wins);
    /// - never folds a manual cluster into an automatic one;
    /// - skips clusters detached by a per-line correction;
    /// - the established (named/profiled) side is canonical; two anonymous
    ///   clusters merge into whichever has more evidence (embedding count,
    ///   then caller-supplied row evidence — see
    ///   [`Self::consolidate_with_row_evidence`]), falling back to the
    ///   earlier one only once evidence also ties.
    ///
    /// Row-evidence-blind: the live path calls
    /// [`Self::consolidate_with_row_evidence`] instead so a correctly
    /// identified new speaker with more finalized rows isn't relabelled onto
    /// whichever cluster merely existed first. This entry point now only
    /// backs the engine's own unit tests, which exercise the tie-break
    /// without a segment store to measure evidence from.
    #[cfg(test)]
    pub fn consolidate(&self) -> Vec<MergeEffect> {
        self.consolidate_with_single_observation_heal(true, None)
    }

    /// Same merge as the engine's `consolidate` test entry point, but with
    /// row-level evidence for the survivor tie-break (LUM-0222
    /// `heal-overwrites-correct-speaker`): when
    /// two clusters are tied on identity rank, `established()`, and
    /// `embedding_count`, the side with more finalized rows (then more
    /// spoken duration) survives instead of unconditionally the earlier
    /// `created_at`. `row_evidence` is keyed by cluster id; a cluster absent
    /// from the map is treated as owning nothing, which reproduces the old
    /// unconditional-`created_at` behavior for that side. This is the entry
    /// point the live path (`LiveTranscriptBuffer::consolidate_speaker_clusters`)
    /// uses; `consolidate()` stays evidence-blind for callers with no segment
    /// store to measure from.
    pub fn consolidate_with_row_evidence(
        &self,
        row_evidence: &HashMap<String, ClusterRowEvidence>,
    ) -> Vec<MergeEffect> {
        self.consolidate_with_single_observation_heal(true, Some(row_evidence))
    }

    /// Local-first attribution deliberately has a stricter consolidation
    /// posture than provider-label reconciliation.  It begins with anonymous
    /// acoustic clusters only, so a new person at a handoff can resemble the
    /// outgoing speaker in one short or mixed context.  Requiring authority
    /// on both sides prevents that one-off similarity from permanently
    /// swallowing the new speaker.  Cross-vendor and named-library healing
    /// still go through recognition or the normal
    /// [`Self::consolidate_with_row_evidence`] path.
    pub fn consolidate_local_first(&self) -> Vec<MergeEffect> {
        // A symmetric centroid-to-centroid merge stays refused.
        // `assign_turn_acoustically` is already the local-first cluster
        // decision: it compares each context with the current centroids at the
        // session's managed threshold, so re-running the same comparison
        // afterwards is not independent confirmation. In particular, two
        // adjacent people can each have several internally consistent contexts
        // yet still be close enough to collapse here, as the labelled native
        // Soniox replay demonstrated (15 readers became 13).
        //
        // What runs instead is strictly ASYMMETRIC — see
        // [`Self::absorb_thin_clusters_into_established_voices`]. It can only
        // move a thin, unnamed cluster into a well-evidenced one, so the
        // 15-readers failure cannot recur: every one of those readers was
        // well-evidenced, and a well-evidenced cluster is never absorbed.
        self.absorb_thin_clusters_into_established_voices()
    }

    /// Absorb a thin, unnamed cluster into the one established voice in this
    /// room that it decisively resembles (LUM-0245).
    ///
    /// This is the other half of the over-split. `apply_acoustic_recognition`
    /// already heals a fragment whose voice matches an ENROLLED profile that
    /// another cluster holds. A fragment belonging to somebody who is not in
    /// the library — or whose library match is not decisive — had no path back
    /// at all, so it lived out the meeting as its own "Speaker N" or as an
    /// Unknown row. Across a five-meeting field replay that is most of the
    /// extra speakers: one 32-row recording held 9 substantial clusters and 23
    /// carrying between 1 and 8 rows each.
    ///
    /// Three properties keep this away from the merge trap above:
    ///
    /// - **Asymmetric.** Only a cluster below
    ///   [`gates::MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z`] observations can be
    ///   absorbed, and only into one at or above it. The 15 readers were all
    ///   well-evidenced, so none of them was ever a candidate to disappear.
    /// - **Decisive, not merely near.** The fragment must prefer its winner
    ///   over every other established voice by
    ///   [`gates::MIN_IN_ROOM_MARGIN_FOR_ABSORPTION`]. Two adjacent people who
    ///   are simply close do not produce that gap.
    /// - **Never overrules a person.** A cluster with any identity, and either
    ///   side of a user correction, is left alone.
    fn absorb_thin_clusters_into_established_voices(&self) -> Vec<MergeEffect> {
        if self.legacy_cluster_state_over_capacity() {
            return Vec::new();
        }
        let mut effects = Vec::new();
        loop {
            let Some(mut st) = self.write_assignment() else {
                break;
            };
            let established: Vec<(String, Vec<f32>)> = st
                .clusters
                .values()
                .filter(|c| c.embedding_count >= gates::MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z)
                .filter(|c| !st.correction_detached.contains(&c.id))
                .filter_map(|c| c.embedding.clone().map(|e| (c.id.clone(), e)))
                .collect();
            // With one established voice there is no runner-up, so "decisively
            // prefers this one" cannot be evidenced and everything would fold
            // into whoever spoke most.
            if established.len() < 2 {
                break;
            }
            let candidate = st
                .clusters
                .values()
                .filter(|c| matches!(c.identity, Identity::Anonymous))
                .filter(|c| c.embedding_count < gates::MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z)
                .filter(|c| !st.correction_detached.contains(&c.id))
                .filter_map(|c| c.embedding.as_deref().map(|e| (c.id.clone(), e)))
                .filter_map(|(id, centroid)| {
                    let mut best = (-1.0f32, String::new());
                    let mut second = -1.0f32;
                    for (other_id, other) in &established {
                        if *other_id == id || other.len() != centroid.len() {
                            continue;
                        }
                        let cos = gates::cosine_similarity(centroid, other);
                        if cos > best.0 {
                            second = best.0;
                            best = (cos, other_id.clone());
                        } else if cos > second {
                            second = cos;
                        }
                    }
                    let decisive = best.0 > gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT
                        && second >= 0.0
                        && best.0 - second >= gates::MIN_IN_ROOM_MARGIN_FOR_ABSORPTION;
                    decisive.then_some((best.0 - second, id, best.1))
                })
                // Settle the most clear-cut fragment first; the next pass sees
                // the centroid it just taught.
                .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let Some((_, thin_id, into_id)) = candidate else {
                break;
            };
            match Self::merge_inner(&mut st, &thin_id, &into_id, "in_room_absorption", false) {
                Some(effect) => {
                    log::info!(
                        "[speaker-engine] absorbed thin cluster {thin_id} into established                          voice {into_id} (LUM-0245)"
                    );
                    effects.push(effect);
                }
                None => break,
            }
        }
        effects
    }

    fn consolidate_with_single_observation_heal(
        &self,
        allow_single_observation_heal: bool,
        row_evidence: Option<&HashMap<String, ClusterRowEvidence>>,
    ) -> Vec<MergeEffect> {
        if self.legacy_cluster_state_over_capacity() {
            return Vec::new();
        }
        let mut effects = Vec::new();
        loop {
            let Some(mut st) = self.write_assignment() else {
                break;
            };
            let Some((dup_id, canonical_id)) = Self::find_consolidation_candidate(
                &st,
                self.match_threshold,
                allow_single_observation_heal,
                row_evidence,
            ) else {
                break;
            };
            let allow_manual = st
                .clusters
                .get(&dup_id)
                .is_some_and(|c| c.identity.is_manual());
            match Self::merge_inner(
                &mut st,
                &dup_id,
                &canonical_id,
                "print_overlap_consolidation",
                allow_manual,
            ) {
                Some(effect) => effects.push(effect),
                // Defensive: a refused merge means the candidate finder and
                // the merge disagree — bail rather than livelock.
                None => break,
            }
        }
        effects
    }

    fn find_consolidation_candidate(
        st: &EngineState,
        merge_threshold: f32,
        allow_single_observation_heal: bool,
        row_evidence: Option<&HashMap<String, ClusterRowEvidence>>,
    ) -> Option<(String, String)> {
        let mut rows: Vec<&Cluster> = st
            .clusters
            .values()
            .filter(|c| !st.correction_detached.contains(&c.id))
            .collect();
        rows.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.label.cmp(&b.label))
        });

        for i in 0..rows.len() {
            for j in (i + 1)..rows.len() {
                let a = rows[i];
                let b = rows[j];
                // Two distinct identified people must never collapse.
                if let (Some(na), Some(nb)) = (a.identity.name(), b.identity.name()) {
                    if !na.eq_ignore_ascii_case(nb) {
                        continue;
                    }
                }
                if let (Some(pa), Some(pb)) = (a.identity.profile_id(), b.identity.profile_id()) {
                    if pa != pb {
                        continue;
                    }
                }
                // Don't second-guess two explicit user actions.
                if a.identity.is_manual() && b.identity.is_manual() {
                    continue;
                }
                // Acoustic authority (LUM-0055): confidently distinct
                // centroids can never consolidate, whatever the prints say.
                if gates::acoustic_veto_on_merge(
                    Self::centroid_evidence(a),
                    Self::centroid_evidence(b),
                ) {
                    continue;
                }
                // Same-voice evidence: voice-prints (Speechmatics identifier
                // overlap) OR — LUM-0070 — the acoustic centroids themselves.
                // Vendors re-label one voice mid-meeting (S1 → S2 → S4 around
                // an interjection); prints rarely arrive for the new label, so
                // without the acoustic path the split never healed and one
                // person showed as several "Speaker N" rows forever.
                let same_voice_prints = gates::prints_suggest_same_cluster(&a.prints, &b.prints);
                // Auto-merge on the MANAGED, calibrated match threshold — the
                // same value that separates same/different voices for
                // assignment. Both centroids must be authority-grade (averaged
                // over >=2 turns, cleaner than a single turn); the D-SPK-1 veto
                // above still blocks confidently-distinct pairs. Using the
                // managed threshold (not a fixed 0.70) is what makes the heal
                // actually fire for ResNet34, whose same-voice cosine is ~0.45
                // (LUM-0071).
                let same_voice_acoustic =
                    match (Self::centroid_evidence(a), Self::centroid_evidence(b)) {
                        (Some(ea), Some(eb)) if ea.centroid.len() == eb.centroid.len() => {
                            let cos = gates::cosine_similarity(ea.centroid, eb.centroid);
                            let both_authority = ea.count
                                >= gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY
                                && eb.count >= gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY;
                            // Confident single-observation heal (LUM-0089/0091):
                            // when one side is authority-grade and the other is a
                            // fresh 1-turn cluster (a relabel / a second vendor's
                            // first turn), allow the merge as soon as the cosine
                            // clears the higher SINGLE-OBS floor (0.60) instead of
                            // waiting for the new side to reach 2 turns. This cuts
                            // the ~1-turn "briefly a separate speaker" lag without
                            // loosening the 2-obs path: different voices sit at
                            // ~0.17, far below 0.60, and the D-SPK-1 veto above
                            // still blocks confidently-distinct pairs.
                            let (min_c, max_c) = (ea.count.min(eb.count), ea.count.max(eb.count));
                            let confident_single_obs = allow_single_observation_heal
                                && min_c == 1
                                && max_c >= gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY
                                && cos >= gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH;
                            // Sparse-observation heal (LUM-0103): both sides are
                            // fresh 1-turn clusters — the dead zone the other two
                            // paths can't reach (both_authority needs 2 obs each;
                            // confident_single_obs needs one side authoritative).
                            // This is the caption-lag / sparse-turn regime where
                            // a vendor's over-diarized labels each get only one
                            // embedding, so one voice shows as several phantom
                            // rows. Heal only at the confident single-obs bar
                            // (0.60), the sole over-merge guard here since the
                            // D-SPK-1 veto needs authority on both sides.
                            // The floor mirrors `acoustic_library_match`'s
                            // effective single-obs floor so a high managed
                            // threshold is honored (never undone by this heal).
                            let single_obs_floor = merge_threshold
                                .max(gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH);
                            let sparse_single_obs = allow_single_observation_heal
                                && gates::sparse_single_obs_same_voice(
                                    cos,
                                    ea.count,
                                    eb.count,
                                    single_obs_floor,
                                );
                            (both_authority && cos >= merge_threshold)
                                || confident_single_obs
                                || sparse_single_obs
                        }
                        _ => false,
                    };
                if !same_voice_prints && !same_voice_acoustic {
                    continue;
                }
                // Canonical side: manual beats auto beats anonymous; on that
                // tie, established (has a name or profile) beats not. Two
                // ordinary Anonymous clusters — the normal state for two
                // unnamed meeting participants — are tied on both of those,
                // so without a further check the branch below never fires
                // and `created_at` alone decides: the earlier-created
                // cluster survives regardless of which side has actually
                // accumulated more acoustic authority. Break that tie with
                // `embedding_count`, the number of turn embeddings folded
                // into the centroid — the engine's own evidence measure,
                // already used a few lines above (`centroid_evidence`,
                // `both_authority`) to decide whether these two clusters are
                // even the same voice. Only a STRICT improvement moves the
                // winner off the default; an equal count (including the
                // common 0-vs-0 case for two brand-new clusters) still falls
                // through to `created_at`, unchanged from before — this
                // keeps the change narrow instead of silently flipping the
                // default for every tie.
                //
                // Two clusters can still tie on embedding_count too — the
                // common case is exactly two fresh, equally-authority-grade
                // clusters (e.g. 2 folded observations each), which is the
                // normal shape of two ordinary mid-meeting participants and
                // does not by itself say anything about which one is the
                // better-evidenced identification. For that residual tie,
                // break it with row-level evidence — finalized transcript
                // rows, then total spoken duration — that the CALLER
                // measures from its segment store and passes in via
                // `row_evidence`; the engine holds no segments of its own
                // (see the module doc) so it cannot compute this itself. A
                // cluster missing from the map (or no map at all, e.g. the
                // plain `consolidate()` entry point) counts as owning
                // nothing, which reproduces the pre-existing behavior for
                // that side. As with embedding_count, only a STRICT
                // improvement moves the winner off the default; equal
                // evidence on every rung — including the common case of two
                // clusters with no rows at all — still falls through to
                // `created_at`, unchanged from before. This does not raise
                // the bar for a merge firing at all — two genuinely distinct
                // voices with close-but-tied evidence can still wrongly
                // consolidate. See the LUM-0222 family finding
                // (`heal-overwrites-correct-speaker`) for the root-cause
                // framing this row-evidence tie-break implements.
                let rank = |c: &Cluster| match &c.identity {
                    Identity::Manual { .. } => 2,
                    Identity::Auto { .. } => 1,
                    Identity::Anonymous => 0,
                };
                let evidence_for = |c: &Cluster| -> ClusterRowEvidence {
                    row_evidence
                        .and_then(|m| m.get(&c.id))
                        .copied()
                        .unwrap_or_default()
                };
                let established_tie = rank(a) == rank(b) && a.established() == b.established();
                let embedding_tie = established_tie && a.embedding_count == b.embedding_count;
                let (ev_a, ev_b) = (evidence_for(a), evidence_for(b));
                let (dup, canonical) = if rank(b) > rank(a)
                    || (rank(b) == rank(a) && b.established() && !a.established())
                    || (established_tie && b.embedding_count > a.embedding_count)
                    || (embedding_tie && ev_b.finalized_rows > ev_a.finalized_rows)
                    || (embedding_tie
                        && ev_b.finalized_rows == ev_a.finalized_rows
                        && ev_b.duration_ms > ev_a.duration_ms)
                {
                    (a.id.clone(), b.id.clone())
                } else {
                    (b.id.clone(), a.id.clone())
                };
                return Some((dup, canonical));
            }
        }
        None
    }

    // ------------------------------------------------------------------
    // Projection / queries
    // ------------------------------------------------------------------

    fn cluster_to_row(&self, c: &Cluster) -> SpeakerRow {
        SpeakerRow {
            id: c.id.clone(),
            meeting_id: self.meeting_id.clone(),
            label: c.label.clone(),
            name: c.identity.name().map(str::to_string),
            voice_profile_id: c.identity.profile_id().map(str::to_string),
            match_source: c.identity.match_source().to_string(),
            created_at: c.created_at,
            updated_at: c.updated_at,
        }
    }

    /// Every cluster, ordered by first appearance.
    pub fn snapshot_rows(&self) -> Vec<SpeakerRow> {
        if self.legacy_cluster_state_over_capacity() {
            return Vec::new();
        }
        let st = self.read();
        let mut rows: Vec<SpeakerRow> = st
            .clusters
            .values()
            .map(|c| self.cluster_to_row(c))
            .collect();
        rows.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.label.cmp(&b.label))
        });
        rows
    }

    /// UI projection: clusters with evidence — at least one committed final
    /// segment (`evidence_ids`, supplied by the segment owner), the
    /// in-flight partial, a display name, or a profile link. Everything else
    /// is internal bookkeeping that must not reach the speaker strip or the
    /// flush document.
    pub fn snapshot_rows_with_evidence(&self, evidence_ids: &HashSet<String>) -> Vec<SpeakerRow> {
        if self.legacy_cluster_state_over_capacity() {
            return Vec::new();
        }
        let active = self.active_partial_cluster_id();
        self.snapshot_rows()
            .into_iter()
            .filter(|s| {
                evidence_ids.contains(&s.id)
                    || active.as_deref() == Some(s.id.as_str())
                    || s.name.as_ref().is_some_and(|n| !n.trim().is_empty())
                    || s.voice_profile_id
                        .as_ref()
                        .is_some_and(|p| !p.trim().is_empty())
            })
            .collect()
    }

    pub fn contains_cluster(&self, cluster_id: &str) -> bool {
        self.read().clusters.contains_key(cluster_id)
    }

    pub fn row_for_cluster(&self, cluster_id: &str) -> Option<SpeakerRow> {
        let st = self.read();
        st.clusters.get(cluster_id).map(|c| self.cluster_to_row(c))
    }

    /// Number of local acoustic turn embeddings supporting a cluster.
    ///
    /// Presentation code uses this only to distinguish a one-shot startup
    /// hypothesis from a confirmed anonymous voice. Identity decisions still
    /// live behind the acoustic gates above.
    pub fn embedding_count_for_cluster(&self, cluster_id: &str) -> u32 {
        self.read()
            .clusters
            .get(cluster_id)
            .map(|c| c.embedding_count)
            .unwrap_or(0)
    }

    /// True when `cluster_id` carries a library (`voice_library`) name that
    /// was attached below acoustic authority and has not yet been confirmed
    /// (LUM-0231, [`Cluster::auto_named_below_authority`]). Presentation code
    /// uses this to hold a real person's name to the same evidence budget a
    /// bare placeholder must earn, instead of printing it on the strength of
    /// one short observation. `false` for an unknown cluster, an `Anonymous`
    /// one, a confirmed `Auto` match, or a `Manual` (user) identity.
    /// True when this cluster's automatic name was decided by the
    /// cohort-normalised path (LUM-0245), which is measurably a different
    /// grade of evidence from the absolute-cosine fallback. Presentation code
    /// uses it to decide whether a below-authority name may print at once.
    pub fn acoustic_match_was_cohort_normalised(&self, cluster_id: &str) -> bool {
        self.read()
            .clusters
            .get(cluster_id)
            .is_some_and(|c| c.auto_name_cohort_normalised)
    }

    pub fn acoustic_match_is_below_authority(&self, cluster_id: &str) -> bool {
        self.read()
            .clusters
            .get(cluster_id)
            .is_some_and(|c| c.auto_named_below_authority)
    }

    /// Every label currently resolving to `cluster_id` through the alias
    /// index (primary label included when it still points here), sorted for
    /// stable persistence. This is the `aliases` column / document field of
    /// schema v2 (brief 0024).
    pub fn aliases_for_cluster(&self, cluster_id: &str) -> Vec<String> {
        if self.legacy_cluster_state_over_capacity() {
            return Vec::new();
        }
        let st = self.read();
        let mut labels: Vec<String> = st
            .alias_index
            .iter()
            .filter(|(_, id)| id.as_str() == cluster_id)
            .map(|(label, _)| label.clone())
            .collect();
        labels.sort();
        labels
    }

    /// Primary display label for a cluster.
    pub fn label_for_cluster(&self, cluster_id: &str) -> Option<String> {
        self.read()
            .clusters
            .get(cluster_id)
            .map(|c| c.label.clone())
    }

    /// Profile linked to the cluster behind `label`, if any.
    pub fn profile_id_for_label(&self, label: &str) -> Option<String> {
        let id = self.cluster_id_for_label(label)?;
        self.read()
            .clusters
            .get(&id)
            .and_then(|c| c.identity.profile_id().map(str::to_string))
    }

    /// Number of stored negative examples for a profile (test introspection).
    #[cfg(test)]
    pub fn negative_count_for_test(&self, profile_id: &str) -> usize {
        self.read()
            .profile_negatives
            .get(profile_id)
            .map(Vec::len)
            .unwrap_or(0)
    }

    /// True when a cluster other than `label`'s carries `profile_id` —
    /// cheap pre-check before paying for DB lookups on the hot path.
    pub fn profile_linked_to_other_cluster(&self, label: &str, profile_id: &str) -> bool {
        if self.legacy_cluster_state_over_capacity() {
            return false;
        }
        let own = self.cluster_id_for_label(label);
        self.read().clusters.values().any(|c| {
            c.identity.profile_id() == Some(profile_id) && own.as_deref() != Some(c.id.as_str())
        })
    }

    #[cfg(test)]
    fn boundary_state_counts_for_test(&self) -> BoundaryStateCounts {
        let state = self.read();
        BoundaryStateCounts {
            clusters: state.clusters.len(),
            aliases: state.alias_index.len(),
            routed_labels: state.routed_labels.len(),
            fork_streaks: state.fork_divergence_streak.len(),
            pending_voices: state.pending_voices.len(),
        }
    }

    #[cfg(test)]
    fn boundary_revisions_for_test(&self) -> BoundaryRevisions {
        let state = self.read();
        BoundaryRevisions {
            global: state.global_write_epoch,
            assignment: state.acoustic_assignment_epoch,
        }
    }

    #[cfg(test)]
    fn exhaust_boundary_revisions_for_test(&self) {
        let mut state = self.state_write_lock();
        state.global_write_epoch = u64::MAX;
        state.acoustic_assignment_epoch = u64::MAX;
    }

    #[cfg(test)]
    fn force_legacy_overcap_for_test(&self) {
        let mut state = self.state_write_lock();
        while state.clusters.len() <= MAX_SESSION_CLUSTERS {
            let index = state.clusters.len();
            let id = format!("legacy-{index}");
            state.clusters.insert(
                id.clone(),
                Cluster {
                    id,
                    label: format!("X{index}"),
                    identity: Identity::Anonymous,
                    prints: Vec::new(),
                    embedding: None,
                    embedding_count: 0,
                    auto_named_below_authority: false,
                    auto_name_verified_at: 0,
                    auto_name_cohort_normalised: false,
                    created_at: 0,
                    updated_at: None,
                },
            );
        }
    }

    #[cfg(test)]
    pub(crate) fn force_boundary_projection_cap_for_test(&self) {
        let mut state = self.state_write_lock();
        state.clusters.clear();
        state.alias_index.clear();
        for index in 0..MAX_SESSION_CLUSTERS {
            let id = format!("c{index:063}");
            let label = format!("s{index:063}");
            let mut embedding = vec![0.0; 256];
            embedding[index] = 1.0;
            state.clusters.insert(
                id.clone(),
                Cluster {
                    id,
                    label,
                    identity: Identity::Anonymous,
                    prints: Vec::new(),
                    embedding: Some(embedding),
                    embedding_count: 1,
                    auto_named_below_authority: false,
                    auto_name_verified_at: 0,
                    auto_name_cohort_normalised: false,
                    created_at: 0,
                    updated_at: None,
                },
            );
        }
    }

    #[cfg(test)]
    fn exercise_secondary_cap_helpers_for_test(&self) -> SecondaryCapExercise {
        let mut state = self.state_write_lock();
        let mut seeded_forks = true;
        for index in 0..MAX_FORK_DIVERGENCE_STREAKS {
            seeded_forks &= Self::advance_fork_streak(&mut state, &format!("f{index}")) == Some(1);
        }
        let rejected_new_fork = Self::advance_fork_streak(&mut state, "fork-overflow").is_none();
        let accepted_existing_fork = Self::advance_fork_streak(&mut state, "f0") == Some(2);
        let rejected_wide_fork =
            Self::advance_fork_streak(&mut state, &"x".repeat(MAX_ENGINE_KEY_BYTES + 1)).is_none();
        let mut seeded_pending = true;
        for index in 0..MAX_PENDING_VOICES {
            seeded_pending &= Self::remember_pending_voice(&mut state.pending_voices, {
                let mut embedding = vec![0.0; 256];
                embedding[index] = 1.0;
                embedding
            });
        }
        let bounded_pending_overflow = Self::remember_pending_voice(&mut state.pending_voices, {
            let mut embedding = vec![0.0; 256];
            embedding[MAX_PENDING_VOICES] = 1.0;
            embedding
        }) && state.pending_voices.len() == MAX_PENDING_VOICES;
        let rejected_bad_pending =
            !Self::remember_pending_voice(&mut state.pending_voices, vec![1.0; 191]);
        SecondaryCapExercise {
            seeded_forks,
            rejected_new_fork,
            accepted_existing_fork,
            rejected_wide_fork,
            seeded_pending,
            bounded_pending_overflow,
            rejected_bad_pending,
        }
    }
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BoundaryStateCounts {
    clusters: usize,
    aliases: usize,
    routed_labels: usize,
    fork_streaks: usize,
    pending_voices: usize,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BoundaryRevisions {
    global: u64,
    assignment: u64,
}

#[cfg(test)]
struct SecondaryCapExercise {
    seeded_forks: bool,
    rejected_new_fork: bool,
    accepted_existing_fork: bool,
    rejected_wide_fork: bool,
    seeded_pending: bool,
    bounded_pending_overflow: bool,
    rejected_bad_pending: bool,
}

#[cfg(test)]
mod atomic_boundary_contract_tests {
    use super::*;

    fn basis(index: usize) -> Vec<f32> {
        let mut value = vec![0.0; 256];
        value[index % 256] = 1.0;
        value
    }

    #[test]
    fn automatic_creation_stops_at_240_and_manual_reserve_ends_at_256() {
        let engine = SpeakerEngine::new("atomic-caps".into());
        for index in 0..MAX_AUTOMATIC_SESSION_CLUSTERS {
            assert!(
                engine.assign_turn_acoustically(&basis(index)).is_some(),
                "{index}"
            );
        }
        assert_eq!(engine.assign_turn_acoustically(&basis(250)), None);
        for index in MAX_AUTOMATIC_SESSION_CLUSTERS..MAX_SESSION_CLUSTERS {
            assert!(engine.register_manual_cluster(
                &format!("manual-{index}"),
                &format!("M{index}"),
                None,
                None,
            ));
        }
        assert!(!engine.register_manual_cluster("cluster-257", "M257", None, None));
        assert_eq!(engine.boundary_state_counts_for_test().clusters, 256);
    }

    #[test]
    fn secondary_caps_and_ascii_widths_fail_closed_without_displacing_existing_keys() {
        let engine = SpeakerEngine::new("secondary-caps".into());
        for index in 0..MAX_SESSION_CLUSTERS {
            assert!(engine.register_manual_cluster(
                &format!("manual-{index}"),
                &format!("M{index}"),
                None,
                None,
            ));
        }
        for index in 0..MAX_ROUTED_LABELS {
            assert!(engine.route_label_to_cluster(&format!("r{index}"), "manual-0"));
        }
        assert!(!engine.route_label_to_cluster("route-overflow", "manual-0"));
        assert!(!engine.route_label_to_cluster(&"x".repeat(MAX_ENGINE_KEY_BYTES + 1), "manual-0",));
        assert!(engine.route_label_to_cluster("r0", "manual-0"));
        let exercise = engine.exercise_secondary_cap_helpers_for_test();
        assert!(exercise.seeded_forks);
        assert!(exercise.rejected_new_fork);
        assert!(exercise.accepted_existing_fork);
        assert!(exercise.rejected_wide_fork);
        assert!(exercise.seeded_pending);
        assert!(exercise.bounded_pending_overflow);
        assert!(exercise.rejected_bad_pending);
        let counts = engine.boundary_state_counts_for_test();
        assert_eq!(counts.routed_labels, MAX_ROUTED_LABELS);
        assert_eq!(counts.aliases, MAX_ALIAS_ENTRIES);
        assert_eq!(counts.pending_voices, MAX_PENDING_VOICES);
        assert_eq!(counts.fork_streaks, MAX_FORK_DIVERGENCE_STREAKS);
    }

    #[test]
    fn assignment_and_global_epochs_are_nonwrapping_and_dependency_scoped() {
        let engine = SpeakerEngine::new("atomic-revisions".into());
        let initial = engine.boundary_revisions_for_test();
        assert!(engine.register_manual_cluster("manual", "M1", None, None));
        let assignment = engine.boundary_revisions_for_test();
        assert_eq!(assignment.global, initial.global + 1);
        assert_eq!(assignment.assignment, initial.assignment + 1);
        assert!(engine.rename("manual", "Alice"));
        let named = engine.boundary_revisions_for_test();
        assert_eq!(named.global, assignment.global + 1);
        assert_eq!(named.assignment, assignment.assignment);

        engine.exhaust_boundary_revisions_for_test();
        assert!(!engine.rename("manual", "must-refuse"));
        assert_eq!(engine.boundary_revisions_for_test().global, u64::MAX);
    }

    #[test]
    fn boundary_projection_is_fixed_bounded_and_rejects_legacy_overcap_before_scan() {
        let engine = SpeakerEngine::new("projection".into());
        for index in 0..4 {
            assert!(engine.assign_turn_acoustically(&basis(index)).is_some());
        }
        let projection = engine
            .snapshot_local_boundary_candidates()
            .expect("bounded projection");
        assert!(projection.lock_visits <= MAX_SESSION_CLUSTERS);
        assert!(projection.bytes <= MAX_BOUNDARY_ENGINE_PROJECTION_BYTES);
        assert_eq!(projection.candidates.len(), 4);

        engine.force_legacy_overcap_for_test();
        assert_eq!(
            engine.snapshot_local_boundary_candidates(),
            Err(BoundaryPlanError::OverCapacity)
        );
    }

    #[test]
    fn legacy_overcap_is_globally_quarantined_before_assignment_identity_and_routing_work() {
        let engine = SpeakerEngine::new("global-legacy-quarantine".into());
        engine.force_legacy_overcap_for_test();
        let before_counts = engine.boundary_state_counts_for_test();
        let before_revisions = engine.boundary_revisions_for_test();
        assert_eq!(before_counts.clusters, MAX_SESSION_CLUSTERS + 1);
        let assignment_embedding = basis(0);
        let known_embedding = basis(1);
        let prints = vec!["legacy-print".to_string()];
        let acoustic_candidates: Vec<(String, Vec<f32>)> = Vec::new();
        let evidence_ids = HashSet::new();

        let (
            (
                assigned,
                known,
                recognized,
                linked,
                merged,
                registered,
                routed,
                all_other_families_refused,
            ),
            allocations,
        ) = crate::live_transcript_buffer::boundary_commit_allocations::measure(|| {
            let mut all_other_families_refused = true;
            all_other_families_refused &= engine.resolve_label("legacy-new").is_none();
            all_other_families_refused &= engine.observe_partial("legacy-new").is_none();
            all_other_families_refused &= engine.observe_final("legacy-new").is_none();
            all_other_families_refused &= engine.observe_prints("legacy-new", &prints).is_none();
            engine.union_prints("legacy-0", &prints);
            all_other_families_refused &= engine.prints_for_cluster("legacy-0").is_empty();
            all_other_families_refused &= engine.take_prints_for_cluster("legacy-0").is_empty();
            all_other_families_refused &= engine
                .observe_turn_embedding("X0", &assignment_embedding)
                .is_none();
            all_other_families_refused &=
                !engine.attach_embedding_to_cluster("legacy-0", &assignment_embedding, true);
            all_other_families_refused &= engine.embedding_for_cluster("legacy-0").is_none();
            all_other_families_refused &= matches!(
                engine.acoustic_library_match("legacy-0", &acoustic_candidates),
                LibraryMatchVerdict::NoEvidence
            );
            all_other_families_refused &= matches!(
                engine.recognize(
                    "X0",
                    "legacy-profile",
                    "Legacy",
                    RecognitionSource::PrintOverlap,
                ),
                RecognitionOutcome::Refused
            );
            all_other_families_refused &= engine
                .merge_clusters("legacy-0", "legacy-1", "legacy")
                .is_none();
            all_other_families_refused &= engine.snapshot_rows().is_empty();
            all_other_families_refused &=
                engine.snapshot_rows_with_evidence(&evidence_ids).is_empty();
            all_other_families_refused &= engine.aliases_for_cluster("legacy-0").is_empty();
            all_other_families_refused &=
                !engine.record_correction_negative("legacy-0", "legacy-profile");
            (
                engine.assign_turn_acoustically(&assignment_embedding),
                engine.attribute_turn_to_known_voice(&known_embedding),
                engine.apply_acoustic_recognition("legacy-0"),
                engine.profile_linked_to_other_cluster("X0", "profile-legacy"),
                engine.consolidate(),
                engine.register_manual_cluster("legacy-manual", "LM", None, None),
                engine.route_label_to_cluster("legacy-route", "legacy-0"),
                all_other_families_refused,
            )
        });

        assert_eq!(assigned, None);
        assert_eq!(known, None);
        assert!(recognized.is_none());
        assert!(!linked);
        assert!(merged.is_empty());
        assert!(!registered);
        assert!(!routed);
        assert!(all_other_families_refused);
        assert_eq!(
            allocations, 0,
            "quarantine must be O(1) and allocation-free"
        );
        assert_eq!(engine.boundary_state_counts_for_test(), before_counts);
        assert_eq!(engine.boundary_revisions_for_test(), before_revisions);
        assert_eq!(
            engine.snapshot_local_boundary_candidates(),
            Err(BoundaryPlanError::OverCapacity)
        );
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod der_eval;

/// LUM-0286 — the row-anchored arm of the speaker gate, scored on the same
/// fixtures and the same env inputs as the grid arm in [`der_eval`].
#[cfg(test)]
mod row_attribution_eval;

#[cfg(test)]
mod degenerate_audio;

#[cfg(test)]
mod field_replay;

#[cfg(test)]
mod library_recognition;

/// Test-only record of what the online clustering actually decided, turn by turn.
///
/// The live path and the offline DER harness can disagree by a whole speaker on
/// the same audio (LUM-0193), and nothing existed to say why: the engine folds a
/// turn into a centroid and the decision leaves no trace. This captures the
/// number the argument turns on — how close the incoming turn was to the
/// centroid that claimed it — without changing a single product code path.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct AssignmentTrace {
    /// Cosine to the nearest existing centroid, or -1 when there were none.
    pub best_cosine: f32,
    /// True when the turn joined an existing cluster rather than starting one.
    pub matched: bool,
    /// True when the turn was refused entirely — no match, no origination.
    pub refused: bool,
}

#[cfg(test)]
static ASSIGNMENT_TRACE: std::sync::Mutex<Vec<AssignmentTrace>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn take_assignment_trace() -> Vec<AssignmentTrace> {
    std::mem::take(&mut *ASSIGNMENT_TRACE.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
fn record_assignment(trace: AssignmentTrace) {
    ASSIGNMENT_TRACE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(trace);
}

impl EngineState {
    /// True when this embedding has been seen before as an unmatched distinct
    /// voice — the second sighting that turns a suspicion into a person. The
    /// first sighting is remembered and refused.
    fn corroborate_pending_voice(&mut self, incoming: &[f32]) -> bool {
        if let Some(index) = self.pending_voices.iter().position(|pending| {
            if pending.len() != incoming.len() {
                return false;
            }
            let cosine = gates::cosine_similarity(pending, incoming);
            // A floor because two sightings of one person must actually
            // resemble each other, and a ceiling because they must not
            // resemble each other *too* much: a person saying two different
            // things cannot match themselves as closely as a constant signal
            // matches itself. Room tone is the one input that clears the floor
            // trivially, and it is what mints a participant from a silent
            // stretch of a meeting (LUM-0204).
            (gates::MIN_ACOUSTIC_COSINE_FOR_MATCH..gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION)
                .contains(&cosine)
        }) {
            self.pending_voices.remove(index);
            return true;
        }
        if self.pending_voices.len() >= MAX_PENDING_VOICES {
            self.pending_voices.remove(0);
        }
        self.pending_voices.push(incoming.to_vec());
        false
    }
}

/// U1 (LUM-0206's mechanism) — an explicit cannot-link verdict from the
/// segmenter may originate a cluster from a single padded sighting, standing
/// in for the second acoustic sighting `corroborate_pending_voice` would
/// otherwise demand. Lives in this file, not `tests.rs` / `degenerate_audio.rs`
/// / `der_eval.rs`, because this unit's claim is exactly this one file.
#[cfg(test)]
mod cannot_link_origination_tests {
    use super::*;

    fn engine() -> SpeakerEngine {
        SpeakerEngine::new("m-cannot-link-test".into())
    }

    /// The voice already established in the meeting, so "nearest" and
    /// "distinct" mean something.
    fn established_voice() -> Vec<f32> {
        let mut v = vec![0.0f32; 8];
        v[0] = 1.0;
        v
    }

    /// A unit vector whose cosine similarity to [`established_voice`] is
    /// exactly `cosine` (both vectors are already unit length, so
    /// `gates::cosine_similarity` returns `cosine` up to float rounding —
    /// nothing here depends on the engine's own normalisation).
    fn embedding_at_cosine(cosine: f32) -> Vec<f32> {
        let mut v = vec![0.0f32; 8];
        v[0] = cosine;
        v[1] = (1.0 - cosine * cosine).max(0.0).sqrt();
        v
    }

    #[test]
    fn cannot_link_lets_an_unrepeated_padded_sighting_originate() {
        let e = engine();
        assert!(e.assign_turn_acoustically(&established_voice()).is_some());

        let incoming = embedding_at_cosine(0.26);
        assert!(
            gates::cosine_similarity(&established_voice(), &incoming)
                < gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
            "fixture must sit below the distinctness floor to prove anything"
        );

        // No prior sighting of `incoming` exists anywhere (pending_voices is
        // empty for it) — only pyannote's own cannot-link verdict backs this.
        let originated = e.attribute_turn_with_cannot_link(&incoming, Some(false));
        assert!(
            originated.is_some(),
            "a cannot-link verdict must let a first, unrepeated sighting \
             originate a cluster, however briefly the person spoke"
        );
        assert_eq!(
            e.snapshot_rows().len(),
            2,
            "the brief speaker got their own row"
        );
    }

    #[test]
    fn without_cannot_link_the_identical_input_still_refuses() {
        // Pins today's behaviour: same fixture as above, `cannot_link=None`
        // (no verdict — the honest value when nothing computed one), one
        // call — must refuse exactly as `attribute_turn_to_known_voice`
        // already does, so the new door does not loosen the old one.
        let e = engine();
        assert!(e.assign_turn_acoustically(&established_voice()).is_some());

        let incoming = embedding_at_cosine(0.26);
        let refused = e.attribute_turn_with_cannot_link(&incoming, None);
        assert!(
            refused.is_none(),
            "without a cannot-link verdict a single padded sighting must \
             still be refused"
        );
        assert_eq!(
            e.snapshot_rows().len(),
            1,
            "no phantom participant appeared"
        );
    }

    #[test]
    fn a_must_link_verdict_is_not_a_cannot_link_verdict() {
        // `Some(true)` is the segmenter saying these two runs ARE the same
        // person — the exact opposite of what may originate a cluster. The
        // parameter is `Option<bool>` precisely so a caller cannot spell "no
        // opinion" the same way as "different speaker"; this pins the other
        // half of that, which the type alone does not enforce.
        //
        // It exists because an independent reviewer measured the gap: with
        // only the three tests above, rewriting the collapse at
        // `attribute_turn_with_cannot_link` from `cannot_link == Some(false)`
        // to `cannot_link.is_some()` — which lets a MUST-link originate —
        // left all of them green. The type had moved the hazard from the
        // caller into the collapse and nothing pinned the collapse. Mutate
        // that expression and this test is what goes red.
        let e = engine();
        assert!(e.assign_turn_acoustically(&established_voice()).is_some());

        let incoming = embedding_at_cosine(0.26);
        let refused = e.attribute_turn_with_cannot_link(&incoming, Some(true));
        assert!(
            refused.is_none(),
            "a must-link verdict must refuse exactly as no verdict does — \
             only Some(false) opens the door"
        );
        assert_eq!(
            e.snapshot_rows().len(),
            1,
            "no phantom participant appeared"
        );
    }

    /// LUM-0204 counter-test. `tone` / `barely_moved` reproduce the measured
    /// self-similarity of stationary noise (0.968-0.984,
    /// `degenerate_audio.rs`'s `room_tone_cannot_corroborate_itself_into_a_-
    /// participant`) through the NEW entry point rather than the old one, to
    /// prove the new door does not reopen LUM-0204. Both calls pass
    /// `cannot_link=None` — the door stays closed, which is the honest value
    /// for noise fed straight to the acoustic layer: a genuine `Some(false)`
    /// requires two DIFFERENT single-speaker runs inside one segmentation
    /// window, which this synthetic vector pair never went through a
    /// segmenter to earn (measured against the real segmentation model,
    /// separately, in `segmenter_produced_no_cannot_link_at_three_noise_amplitudes`
    /// below).
    #[test]
    fn stationary_dither_still_originates_nothing_with_the_door_closed() {
        let e = engine();
        assert!(e.assign_turn_acoustically(&established_voice()).is_some());

        let tone = {
            let mut v = vec![0.0f32; 8];
            for (index, value) in v.iter_mut().enumerate() {
                *value = ((index as f32) * 37.0).sin();
            }
            v
        };
        let barely_moved: Vec<f32> = tone
            .iter()
            .enumerate()
            .map(|(index, value)| value + if index == 3 { 0.01 } else { 0.0 })
            .collect();
        assert!(
            gates::cosine_similarity(&tone, &barely_moved)
                >= gates::MAX_ACOUSTIC_COSINE_FOR_CORROBORATION,
            "fixture does not reproduce stationary noise's self-similarity"
        );

        assert!(e.attribute_turn_with_cannot_link(&tone, None).is_none());
        assert!(
            e.attribute_turn_with_cannot_link(&barely_moved, None)
                .is_none(),
            "a second sighting this alike is a constant signal, not corroboration"
        );
        assert_eq!(
            e.snapshot_rows().len(),
            1,
            "no phantom participant appeared"
        );
    }

    /// U1's premise, measured rather than assumed: a cannot-link verdict
    /// ([`segmentation::TurnOrigin::same_speaker_as`] returning `Some(false)`)
    /// is only safe to trust as a substitute for acoustic corroboration if
    /// stationary noise can never produce one. That requires the real
    /// segmentation model to place two turns with DIFFERENT local-speaker
    /// labels in the SAME 10 s window — a materially different claim from the
    /// one `room_tone_cannot_corroborate_itself_into_a_participant`
    /// (`degenerate_audio.rs`) measures, which is about the acoustic
    /// EMBEDDING of noise resembling itself. This one is about whether the
    /// SEGMENTER'S OWN structural verdict can be fooled by noise into
    /// reporting two different people.
    ///
    /// Carries its own positive control (real two-speaker audio, below): a
    /// zero on noise means nothing unless this same mechanism, on this same
    /// segmenter, CAN ALSO report a cannot-link when two different people
    /// really are in one window — a segmenter that always returned `None`
    /// (dead input wiring, a model that failed to warm) would make the noise
    /// assertion pass by construction, having measured nothing.
    ///
    /// Never downloads the model — only reads the cache
    /// `ensure_segmentation_model_available` already populated for every
    /// other free benchmark in this repository (`scripts/speaker-harness.sh`,
    /// `scripts/der-real-benchmark.sh`). `#[ignore]`d rather than returning
    /// early, so a clean clone without the model shows up as SKIPPED — never
    /// silently green — and `--ignored` on a machine that has it (this one,
    /// verified before this test was written) is the real measurement.
    #[test]
    #[ignore = "audio-layer probe — needs the on-disk ONNX segmentation model; run with --ignored"]
    fn segmenter_produced_no_cannot_link_at_three_noise_amplitudes() {
        let model_path =
            segmentation::segmentation_model_path().expect("no home dir for model path");
        assert!(
            model_path.is_file(),
            "segmentation model missing at {} — run the desktop app once so it downloads, then retry",
            model_path.display()
        );
        let segmenter =
            segmentation::PyannoteSegmenter::load(&model_path).expect("load segmentation model");

        // Positive control: two of the committed LibriSpeech reader excerpts
        // `scripts/der-real-benchmark.sh` and `scripts/der-shortturn-
        // benchmark.sh` already pin as free, checksummed, checked-in audio
        // (`fixtures/audio/librispeech/*.wav`, one excerpt per reader —
        // different reader ID means a genuinely different speaker,
        // `ATTRIBUTION.md` in that directory) — 3 s of reader 121, a 1 s
        // silence gap, 3 s of reader 4507, all inside window 0.
        // `spikes/whisper_rs_metal/jfk.wav` — the control fixture
        // `degenerate_audio.rs` uses elsewhere in this crate — is ONE
        // speaker throughout an entire address and cannot produce a
        // cannot-link at all, so it cannot serve this purpose.
        //
        // The pair matters and was chosen by measurement, not guessed: this
        // same construction against readers 1089 and 1188 (the pair
        // `der-real-benchmark.sh` itself uses) produced turns but never a
        // cannot-link — pyannote's local-speaker slot for a single active
        // voice is not guaranteed to change just because the voice did, and
        // for that particular pair it never did, across five different
        // splicings tried (a straight half/half split, short alternating
        // turns, an additive overlap-then-solo-continuation, and this same
        // silence-gap shape in both speaker orders). Readers 121 and 4507
        // are the pair, of the 20 committed, found to make the segmenter's
        // own local-speaker slot actually change — verified on this machine
        // before this test was written. If this ever starts failing, that is
        // real information (the model or the decode changed), not a fixture
        // to swap back to 1089/1188 to make it pass again.
        let fixtures_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let speaker_a =
            der_eval::load_16k(&fixtures_root.join("fixtures/audio/librispeech/121.wav"))
                .expect("load LibriSpeech speaker-A fixture");
        let speaker_b =
            der_eval::load_16k(&fixtures_root.join("fixtures/audio/librispeech/4507.wav"))
                .expect("load LibriSpeech speaker-B fixture");
        const SEG: usize = 3 * 16_000;
        const GAP: usize = 16_000;
        assert!(
            speaker_a.len() >= SEG && speaker_b.len() >= SEG,
            "LibriSpeech fixtures shorter than this control needs"
        );
        let mut two_speaker_window = Vec::with_capacity(SEG * 2 + GAP);
        two_speaker_window.extend_from_slice(&speaker_a[0..SEG]);
        two_speaker_window.extend(std::iter::repeat_n(0.0f32, GAP));
        two_speaker_window.extend_from_slice(&speaker_b[0..SEG]);
        let control_turns = segmenter
            .speaker_turn_spans_with_origin(&two_speaker_window)
            .expect("segmentation must not error on real two-speaker audio");
        let mut control_cannot_link_pairs = 0usize;
        for i in 0..control_turns.len() {
            for j in (i + 1)..control_turns.len() {
                if let Some(false) = control_turns[i]
                    .origin
                    .same_speaker_as(control_turns[j].origin)
                {
                    control_cannot_link_pairs += 1;
                }
            }
        }
        println!(
            "positive control (two real speakers, one window): {} turns, \
             {control_cannot_link_pairs} cannot-link",
            control_turns.len()
        );
        assert!(
            control_cannot_link_pairs > 0,
            "positive control failed: the segmenter never reported a \
             cannot-link on two genuinely different speakers sharing one \
             window, so the zero asserted below on noise would prove \
             nothing — this test cannot stand as written if this line fails"
        );

        // Deterministic pseudo-noise (fixed LCG, reproducible), several
        // amplitudes spanning near-silent room tone through audible hiss —
        // the range a live meeting's quiet stretches actually produce. 20 s
        // per buffer covers two full 10 s segmentation windows each.
        fn stationary_dither(seconds: f32, amplitude: f32, seed: u64) -> Vec<f32> {
            let n = (seconds * 16_000.0) as usize;
            let mut state = seed;
            (0..n)
                .map(|_| {
                    state = state
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    let bits = (state >> 40) as f32 / 16_777_216.0; // [0,1)
                    amplitude * (bits * 2.0 - 1.0)
                })
                .collect()
        }

        let mut same_window_pairs = 0usize;
        let mut cannot_link_pairs = 0usize;
        for (amplitude, seed) in [
            (0.004, 0x2545_F491_4F6C_DD1D_u64),
            (0.02, 0x9E37_79B9_7F4A_7C15_u64),
            (0.08, 0x1234_5678_9ABC_DEF0_u64),
        ] {
            let pcm = stationary_dither(20.0, amplitude, seed);
            let turns = segmenter
                .speaker_turn_spans_with_origin(&pcm)
                .expect("segmentation must not error on finite, in-range noise");
            for i in 0..turns.len() {
                for j in (i + 1)..turns.len() {
                    if let Some(same) = turns[i].origin.same_speaker_as(turns[j].origin) {
                        same_window_pairs += 1;
                        if !same {
                            cannot_link_pairs += 1;
                            eprintln!(
                                "CANNOT-LINK ON NOISE: amplitude={amplitude} {:?} vs {:?}",
                                turns[i], turns[j]
                            );
                        }
                    }
                }
            }
        }
        println!(
            "stationary noise: {same_window_pairs} same-window turn pairs, \
             {cannot_link_pairs} cannot-link"
        );
        assert_eq!(
            cannot_link_pairs, 0,
            "U1's premise is falsified: stationary noise made the segmenter \
             report two different local speakers in one window — cannot_link \
             is not safe to trust unconditionally"
        );
    }
}
