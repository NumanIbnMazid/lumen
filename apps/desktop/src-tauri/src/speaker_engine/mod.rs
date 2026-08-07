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
pub mod segmentation;
pub mod turn_audio;
pub mod vad;

use std::collections::{HashMap, HashSet};
use std::sync::RwLock;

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

/// Outcome of feeding a turn embedding to a label (LUM-0055).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnEmbeddingOutcome {
    /// Cluster that absorbed the embedding (the fork when one happened).
    pub cluster_id: String,
    /// A fresh cluster was forked: the audio says this label now carries a
    /// different physical voice than the cluster's established centroid.
    pub forked: bool,
}

/// Verdict of an acoustic voice-library match for a cluster (LUM-0055
/// D-SPK-2 core). `Unknown` is a real answer: below-threshold or ambiguous
/// evidence must surface as "unknown speaker", never a guessed name.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryMatchVerdict {
    /// Confident, unambiguous acoustic match against one enrolled profile.
    Match { profile_id: String, cosine: f32 },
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
const MAX_PENDING_VOICES: usize = 8;

struct EngineState {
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
                clusters: HashMap::new(),
                alias_index: HashMap::new(),
                routed_labels: HashSet::new(),
                correction_detached: HashSet::new(),
                active_partial: None,
                fork_divergence_streak: HashMap::new(),
                pending_voices: Vec::new(),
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

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, EngineState> {
        self.state.write().unwrap_or_else(|e| e.into_inner())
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
        if label.is_empty() {
            return None;
        }
        if let Some(id) = self.read().alias_index.get(label) {
            return Some(Resolved {
                cluster_id: id.clone(),
                created: false,
            });
        }
        let mut st = self.write();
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
                st.alias_index.insert(label.to_string(), existing.clone());
                return Some(Resolved {
                    cluster_id: existing,
                    created: false,
                });
            }
            st.next_wire_ordinal += 1;
            let internal = format!("L{}", st.next_wire_ordinal);
            let id = Self::insert_cluster(&mut st, &internal, Identity::Anonymous);
            st.alias_index.insert(label.to_string(), id.clone());
            return Some(Resolved {
                cluster_id: id,
                created: true,
            });
        }
        let id = Self::insert_cluster(&mut st, label, Identity::Anonymous);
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

    fn insert_cluster(st: &mut EngineState, label: &str, identity: Identity) -> String {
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
                created_at: now_ms(),
                updated_at: None,
            },
        );
        st.alias_index.insert(label.to_string(), id.clone());
        id
    }

    /// Next unused native-style label (`S{n}`), for fork clusters. Scans both
    /// primary labels and aliases so an allocation can never collide with a
    /// Speechmatics-issued label seen so far.
    fn next_fork_label(st: &EngineState) -> String {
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
        format!("S{}", max_n.saturating_add(1))
    }

    // ------------------------------------------------------------------
    // Live observation
    // ------------------------------------------------------------------

    /// An in-flight partial is tagged with `label`. Creates the cluster when
    /// unseen and marks it the active talker (UI evidence before the first
    /// final commits).
    pub fn observe_partial(&self, label: &str) -> Option<Resolved> {
        let resolved = self.resolve_label(label)?;
        self.write().active_partial = Some(resolved.cluster_id.clone());
        Some(resolved)
    }

    /// A final segment committed for `label`. Clears the active partial.
    pub fn observe_final(&self, label: &str) -> Option<Resolved> {
        let resolved = self.resolve_label(label)?;
        self.write().active_partial = None;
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
        let trimmed: Vec<String> = incoming
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if trimmed.is_empty() {
            return None;
        }
        let resolved = self.resolve_label(label)?;
        let mut st = self.write();
        let label_key = label.trim().to_string();
        let existing = st
            .clusters
            .get(&resolved.cluster_id)
            .map(|c| c.prints.clone())
            .unwrap_or_default();

        if !st.routed_labels.contains(&label_key)
            && gates::should_fork_on_prints(&existing, &trimmed)
        {
            let fork_label = Self::next_fork_label(&st);
            let fork_id = Self::insert_cluster(&mut st, &fork_label, Identity::Anonymous);
            if let Some(c) = st.clusters.get_mut(&fork_id) {
                c.prints = trimmed;
            }
            // Future words bearing this label belong to the new voice; past
            // segments keep their original cluster.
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
        let mut st = self.write();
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
        self.read()
            .clusters
            .get(cluster_id)
            .map(|c| c.prints.clone())
            .unwrap_or_default()
    }

    /// Drain the print stash for enrollment (prints move to the DB).
    pub fn take_prints_for_cluster(&self, cluster_id: &str) -> Vec<String> {
        let mut st = self.write();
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
        if !is_usable_embedding(embedding) {
            return None;
        }
        let cluster_id = self.cluster_id_for_label(label)?;
        let mut incoming = embedding.to_vec();
        l2_normalize(&mut incoming);

        let mut st = self.write();
        let label_key = label.trim().to_string();
        let divergent = !st.routed_labels.contains(&label_key)
            && st.clusters.get(&cluster_id).is_some_and(|c| {
                c.embedding.as_deref().is_some_and(|centroid| {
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
            let streak = st
                .fork_divergence_streak
                .entry(label_key.clone())
                .or_insert(0);
            *streak = streak.saturating_add(1);
            if *streak < gates::MIN_CONSECUTIVE_DIVERGENT_TURNS_FOR_FORK {
                log::info!(
                    "[speaker-engine] divergent turn for label '{label}' withheld \
                     (streak {streak} < {}); centroid untouched",
                    gates::MIN_CONSECUTIVE_DIVERGENT_TURNS_FOR_FORK,
                );
                return Some(TurnEmbeddingOutcome {
                    cluster_id,
                    forked: false,
                });
            }
            st.fork_divergence_streak.remove(&label_key);
            let fork_label = Self::next_fork_label(&st);
            let fork_id = Self::insert_cluster(&mut st, &fork_label, Identity::Anonymous);
            if let Some(c) = st.clusters.get_mut(&fork_id) {
                c.embedding = Some(incoming);
                c.embedding_count = 1;
            }
            st.alias_index.insert(label_key, fork_id.clone());
            log::info!(
                "[speaker-engine] acoustic fork: label '{label}' re-pointed to fresh \
                 cluster '{fork_label}' (consecutive turn embeddings confidently \
                 distinct from the cluster centroid — vendor writing two voices \
                 under one label)",
            );
            return Some(TurnEmbeddingOutcome {
                cluster_id: fork_id,
                forked: true,
            });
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
                let n = c.embedding_count as f32;
                for (acc, x) in centroid.iter_mut().zip(incoming.iter()) {
                    *acc = (*acc * n + *x) / (n + 1.0);
                }
                l2_normalize(centroid);
                c.embedding_count = c.embedding_count.saturating_add(1);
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
        Some(TurnEmbeddingOutcome {
            cluster_id,
            forked: false,
        })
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
    pub fn assign_turn_acoustically(&self, embedding: &[f32]) -> Option<String> {
        self.assign_turn_acoustically_inner(embedding, false)
    }

    /// Attribute a turn to an existing voice, but never originate a new one.
    ///
    /// This is for evidence that is good enough to recognise someone with and
    /// not good enough to assert that a new person exists — a short turn whose
    /// embedding window had to be padded with its neighbours' audio (LUM-0192).
    /// The asymmetry is the point: a wrong match mislabels one row, while a
    /// wrong new cluster invents a participant that then attracts more rows and
    /// shows up in the speaker strip as somebody who was never in the meeting.
    ///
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
        self.assign_turn_acoustically_inner(embedding, true)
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
        if !is_usable_embedding(embedding) {
            return false;
        }
        let mut incoming = embedding.to_vec();
        l2_normalize(&mut incoming);
        let mut st = self.write();
        let Some(cluster) = st.clusters.get_mut(cluster_id) else {
            return false;
        };
        if !teach {
            return true;
        }
        match cluster.embedding.as_mut() {
            Some(centroid) if centroid.len() == incoming.len() => {
                let n = cluster.embedding_count as f32;
                for (acc, x) in centroid.iter_mut().zip(incoming.iter()) {
                    *acc = (*acc * n + *x) / (n + 1.0);
                }
                l2_normalize(centroid);
                cluster.embedding_count = cluster.embedding_count.saturating_add(1);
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

    /// `padded_window` is the one fact both asymmetries hang off: the embedder
    /// saw audio that reaches past the run's own speech, so part of the vector is
    /// somebody else. Such evidence may match (a wrong match costs one row) but
    /// may neither originate a cluster nor teach one (either costs every later
    /// row).
    fn assign_turn_acoustically_inner(
        &self,
        embedding: &[f32],
        padded_window: bool,
    ) -> Option<String> {
        if !is_usable_embedding(embedding) {
            return None;
        }
        let mut incoming = embedding.to_vec();
        l2_normalize(&mut incoming);

        let mut st = self.write();
        // Nearest existing cluster by centroid cosine.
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

        if let Some((cos, id)) = best.clone() {
            if cos >= self.match_threshold {
                // A padded window recognises but never teaches — see
                // `attribute_turn_to_known_voice`. The guard sits on the whole
                // block, not just the averaging arm: the arm under it *replaces*
                // the centroid outright (no centroid yet, or one of another
                // width), which is a bigger claim on the cluster than folding is,
                // not a smaller one.
                if let Some(c) = st.clusters.get_mut(&id).filter(|_| !padded_window) {
                    match c.embedding.as_mut() {
                        Some(centroid) if centroid.len() == incoming.len() => {
                            let n = c.embedding_count as f32;
                            for (acc, x) in centroid.iter_mut().zip(incoming.iter()) {
                                *acc = (*acc * n + *x) / (n + 1.0);
                            }
                            l2_normalize(centroid);
                            c.embedding_count = c.embedding_count.saturating_add(1);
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
                return Some(id);
            }
        }

        // Padded evidence needs two things before it may assert a new person:
        // to be clearly unlike everyone known, AND to have happened before.
        //
        // Distinctness alone is not enough. One padded window can come out odd
        // for reasons that have nothing to do with a new voice — a bad boundary,
        // a cough, music — and admitting it invents a participant. But a person
        // who is really in the room speaks more than once, so a second unmatched
        // window that resembles the first is corroboration no single window can
        // fake. A brief participant clears this easily: they say four short
        // things, not one.
        let nearest = best.as_ref().map(|(cosine, _)| *cosine).unwrap_or(-1.0);
        if padded_window {
            let distinct = nearest < gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT;
            let corroborated = distinct && st.corroborate_pending_voice(&incoming);
            if !distinct || !corroborated {
                #[cfg(test)]
                record_assignment(AssignmentTrace {
                    best_cosine: nearest,
                    matched: false,
                    refused: true,
                });
                return None;
            }
        }

        // No same-voice cluster — originate a new acoustic identity.
        st.next_acoustic_ordinal += 1;
        let label = format!("A{}", st.next_acoustic_ordinal);
        let id = Self::insert_cluster(&mut st, &label, Identity::Anonymous);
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
        Some(id)
    }

    /// The cluster's acoustic centroid and observation count, when present.
    pub fn embedding_for_cluster(&self, cluster_id: &str) -> Option<(Vec<f32>, u32)> {
        let st = self.read();
        let c = st.clusters.get(cluster_id)?;
        c.embedding.as_ref().map(|e| (e.clone(), c.embedding_count))
    }

    /// Acoustic voice-library match for a cluster (D-SPK-2 decision point).
    /// `candidates` are `(profile_id, stored_embedding)` pairs the caller
    /// loaded from the voice library. Precision-first: the best candidate
    /// must clear [`gates::MIN_ACOUSTIC_COSINE_FOR_MATCH`], beat the
    /// runner-up by [`gates::MIN_ACOUSTIC_RUNNER_UP_MARGIN`], and not sit in
    /// negative-example territory for that profile — otherwise `Unknown`.
    pub fn acoustic_library_match(
        &self,
        cluster_id: &str,
        candidates: &[(String, Vec<f32>)],
    ) -> LibraryMatchVerdict {
        let st = self.read();
        let Some(c) = st.clusters.get(cluster_id) else {
            return LibraryMatchVerdict::NoEvidence;
        };
        let Some(centroid) = c.embedding.as_deref() else {
            return LibraryMatchVerdict::NoEvidence;
        };
        if candidates.is_empty() {
            return LibraryMatchVerdict::NoEvidence;
        }
        // A cluster below authority (1 turn) may still be NAMED immediately when
        // its single embedding matches an enrolled voice with high confidence
        // (LUM-0073) — this removes the ~2-turn "why isn't the name showing yet"
        // lag for known voices. Below the confident bar it waits for the second
        // turn. `c.embedding` implies count >= 1, so count == 0 never reaches here.
        let single_obs = c.embedding_count < gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY;
        let effective_floor = if single_obs {
            self.match_threshold
                .max(gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH)
        } else {
            self.match_threshold
        };

        let mut best: Option<(f32, &str)> = None;
        let mut second: f32 = -1.0;
        for (profile_id, stored) in candidates {
            let cos = gates::cosine_similarity(centroid, stored);
            match best {
                Some((b, _)) if cos > b => {
                    second = b;
                    best = Some((cos, profile_id.as_str()));
                }
                Some(_) => {
                    if cos > second {
                        second = cos;
                    }
                }
                None => best = Some((cos, profile_id.as_str())),
            }
        }
        let Some((best_cos, best_profile)) = best else {
            return LibraryMatchVerdict::NoEvidence;
        };

        // Continuous learning (LUM-0025): a past correction saying "this
        // voice is NOT that profile" blocks a repeat of the same mistake.
        if let Some(negatives) = st.profile_negatives.get(best_profile) {
            if gates::negative_evidence_blocks_match(centroid, negatives, self.match_threshold) {
                log::info!(
                    "[speaker-engine] acoustic library match for cluster {cluster_id} \
                     blocked by negative evidence on profile {best_profile} — staying unknown",
                );
                return LibraryMatchVerdict::Unknown;
            }
        }

        match gates::acoustic_match(
            best_cos,
            second,
            effective_floor,
            gates::MIN_ACOUSTIC_RUNNER_UP_MARGIN,
        ) {
            gates::AcousticVerdict::Match => LibraryMatchVerdict::Match {
                profile_id: best_profile.to_string(),
                cosine: best_cos,
            },
            // Log WHY a cluster with a real centroid stayed unnamed. This is the
            // answer to "the local engine embeds but never names" (the Soniox /
            // no-wire-echo path): a best cosine just under `match_threshold`
            // means the enrolled voice IS this speaker but enrollment and live
            // centroids are slightly misaligned (tune the floor / enrollment);
            // a far-lower best cosine means the enrolled voices simply are not
            // the people in this meeting and "Speaker N" is correct.
            gates::AcousticVerdict::Unknown => {
                log::info!(
                    "[speaker-engine] cluster {cluster_id} unnamed: best cosine {best_cos:.3} \
                     vs '{best_profile}' (runner-up {second:.3}, floor {effective_floor:.2}{}, \
                     margin {:.2}, {} candidate voices, {} obs) — no confident library match",
                    if single_obs { " single-obs" } else { "" },
                    gates::MIN_ACOUSTIC_RUNNER_UP_MARGIN,
                    candidates.len(),
                    c.embedding_count,
                );
                LibraryMatchVerdict::Unknown
            }
        }
    }

    /// Seed the canonical voice-library embeddings (one per profile) from
    /// the DB at session start. These power the D-SPK-2 veto in `recognize`
    /// and are the candidate set for [`Self::acoustic_library_match`].
    pub fn load_profile_embeddings(&self, embeddings: Vec<(String, Vec<f32>)>) {
        let mut st = self.write();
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

    /// `(profile_id, embedding)` candidate list for acoustic library
    /// matching, from the seeded voice-library embeddings.
    pub fn profile_embedding_candidates(&self) -> Vec<(String, Vec<f32>)> {
        self.read()
            .profile_embeddings
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Number of enrolled voice-library profiles seeded into the engine — the
    /// candidate pool for acoustic recognition (LUM-0073c diagnostic).
    pub fn profile_count(&self) -> usize {
        self.read().profile_embeddings.len()
    }

    /// Seed the display name for each enrolled profile (LUM-0064), so an
    /// acoustic match can attach the right name.
    pub fn load_profile_names(&self, names: Vec<(String, String)>) {
        let mut st = self.write();
        for (profile_id, name) in names {
            let name = name.trim();
            if profile_id.trim().is_empty() || name.is_empty() {
                continue;
            }
            st.profile_names
                .insert(profile_id.trim().to_string(), name.to_string());
        }
    }

    /// Vendor-agnostic acoustic recognition (LUM-0064): when a cluster's own
    /// acoustic centroid confidently matches ONE enrolled profile, attach that
    /// profile's name — regardless of vendor. This is what gives Soniox /
    /// ElevenLabs / relay (which have no wire-echo recognition path) a way to
    /// name known voices at all. Precision-first, and deliberately conservative:
    ///
    /// - only upgrades an **Anonymous** cluster (never overrides an Auto name
    ///   or a Manual/user assertion);
    /// - only when the acoustic gate returns a confident `Match` (clears the
    ///   cosine threshold, beats the runner-up, not blocked by negatives);
    /// - respects one-profile-one-cluster (skips if the profile already lives
    ///   on another cluster).
    ///
    /// Returns the attached identity when it fired (so the caller can refresh
    /// the UI), else `None`.
    pub fn apply_acoustic_recognition(&self, cluster_id: &str) -> Option<AcousticRecognition> {
        // Cheap pre-check: only anonymous clusters are eligible.
        if !self
            .read()
            .clusters
            .get(cluster_id)
            .is_some_and(|c| matches!(c.identity, Identity::Anonymous))
        {
            return None;
        }
        let candidates = self.profile_embedding_candidates();
        let (profile_id, cosine) = match self.acoustic_library_match(cluster_id, &candidates) {
            LibraryMatchVerdict::Match { profile_id, cosine } => (profile_id, cosine),
            _ => return None,
        };
        let mut st = self.write();
        // A name is required to display the recognition.
        let name = st.profile_names.get(&profile_id)?.clone();
        // Re-verify under the write lock (the cluster may have been named or
        // the profile may have landed on another cluster since the read).
        if !st
            .clusters
            .get(cluster_id)
            .is_some_and(|c| matches!(c.identity, Identity::Anonymous))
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
        c.identity = Identity::Auto {
            profile_id: profile_id.clone(),
            name: name.clone(),
        };
        c.updated_at = Some(now_ms());
        log::info!(
            "[speaker-engine] acoustic recognition: cluster {cluster_id} named '{name}' \
             (profile {profile_id}, cosine {cosine:.3}) — vendor-agnostic",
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
        let mut st = self.write();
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
        let wrong_profile_id = wrong_profile_id.trim();
        if wrong_profile_id.is_empty() {
            return false;
        }
        let mut st = self.write();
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
        std::mem::take(&mut self.write().pending_negative_persist)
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
        self.write()
            .acoustic_enrolled
            .insert((cluster_id.to_string(), profile_id.to_string()))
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
        let name = display_name.trim();
        let profile_id = profile_id.trim();
        if name.is_empty() || profile_id.is_empty() {
            return RecognitionOutcome::Refused;
        }
        let Some(cluster_id) = self.cluster_id_for_label(label) else {
            return RecognitionOutcome::Refused;
        };

        let mut st = self.write();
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
        let mut st = self.write();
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
        let mut st = self.write();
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
        let label = label.trim();
        if id.is_empty() || label.is_empty() {
            return false;
        }
        let mut st = self.write();
        if let Some(existing) = st.alias_index.get(label) {
            if existing != id {
                log::warn!(
                    "[speaker-engine] register_manual_cluster: label '{label}' already \
                     used by cluster {existing}",
                );
                return false;
            }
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
        let label = label.trim();
        if label.is_empty() {
            return false;
        }
        let mut st = self.write();
        if !st.clusters.contains_key(target_cluster_id) {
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
        let mut st = self.write();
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
    ///   clusters merge into the earlier one.
    pub fn consolidate(&self) -> Vec<MergeEffect> {
        self.consolidate_with_single_observation_heal(true)
    }

    /// Local-first attribution deliberately has a stricter consolidation
    /// posture than provider-label reconciliation.  It begins with anonymous
    /// acoustic clusters only, so a new person at a handoff can resemble the
    /// outgoing speaker in one short or mixed context.  Requiring authority
    /// on both sides prevents that one-off similarity from permanently
    /// swallowing the new speaker.  Cross-vendor and named-library healing
    /// still go through recognition or the normal [`Self::consolidate`] path.
    pub fn consolidate_local_first(&self) -> Vec<MergeEffect> {
        // `assign_turn_acoustically` is already the local-first cluster
        // decision: it compares each context with the current centroids at the
        // session's managed threshold. Re-running a centroid-to-centroid merge
        // afterwards is not an independent confirmation. In particular, two
        // adjacent people can each have several internally consistent contexts
        // yet still be close enough to collapse here, as the labelled native
        // Soniox replay demonstrated (15 readers became 13). Preserve the
        // original acoustic boundaries. A user-named/profiled voice still
        // reconciles across vendors through `apply_acoustic_recognition`, which
        // has its own profile and runner-up guards.
        Vec::new()
    }

    fn consolidate_with_single_observation_heal(
        &self,
        allow_single_observation_heal: bool,
    ) -> Vec<MergeEffect> {
        let mut effects = Vec::new();
        loop {
            let mut st = self.write();
            let Some((dup_id, canonical_id)) = Self::find_consolidation_candidate(
                &st,
                self.match_threshold,
                allow_single_observation_heal,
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
                // Canonical side: manual beats auto beats anonymous; ties go
                // to the earlier cluster.
                let rank = |c: &Cluster| match &c.identity {
                    Identity::Manual { .. } => 2,
                    Identity::Auto { .. } => 1,
                    Identity::Anonymous => 0,
                };
                let (dup, canonical) = if rank(b) > rank(a)
                    || (rank(b) == rank(a) && b.established() && !a.established())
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

    /// Every label currently resolving to `cluster_id` through the alias
    /// index (primary label included when it still points here), sorted for
    /// stable persistence. This is the `aliases` column / document field of
    /// schema v2 (brief 0024).
    pub fn aliases_for_cluster(&self, cluster_id: &str) -> Vec<String> {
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
        let own = self.cluster_id_for_label(label);
        self.read().clusters.values().any(|c| {
            c.identity.profile_id() == Some(profile_id) && own.as_deref() != Some(c.id.as_str())
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod der_eval;

#[cfg(test)]
mod degenerate_audio;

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
