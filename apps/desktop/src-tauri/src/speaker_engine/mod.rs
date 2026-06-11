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

pub mod gates;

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
    /// Accumulated Speechmatics voice-prints awaiting enrollment.
    pub prints: Vec<String>,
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
    /// Next ordinal for engine-allocated wire-label clusters (`L{n}`).
    next_wire_ordinal: u32,
}

/// Single source of truth for speaker identity during a live session.
pub struct SpeakerEngine {
    meeting_id: String,
    state: RwLock<EngineState>,
}

impl SpeakerEngine {
    pub fn new(meeting_id: String) -> Self {
        Self {
            meeting_id,
            state: RwLock::new(EngineState {
                clusters: HashMap::new(),
                alias_index: HashMap::new(),
                routed_labels: HashSet::new(),
                correction_detached: HashSet::new(),
                active_partial: None,
                next_wire_ordinal: 0,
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

        st.clusters.remove(from_id);
        if let Some(c) = st.clusters.get_mut(into_id) {
            for p in orphan_prints {
                if !c.prints.iter().any(|e| e == &p) {
                    c.prints.push(p);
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
        let mut effects = Vec::new();
        loop {
            let mut st = self.write();
            let Some((dup_id, canonical_id)) = Self::find_consolidation_candidate(&st) else {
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

    fn find_consolidation_candidate(st: &EngineState) -> Option<(String, String)> {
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
                if !gates::prints_suggest_same_cluster(&a.prints, &b.prints) {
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
