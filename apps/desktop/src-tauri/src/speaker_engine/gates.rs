//! Pure recognition gates for the speaker engine.
//!
//! Every threshold that decides whether two voice-print sets belong to the
//! same physical voice lives here, as side-effect-free functions over plain
//! slices. The engine and the Speechmatics event handlers call these; nothing
//! in this module touches locks, the DB, or the network, so each rule is
//! testable in isolation and the thresholds are documented in one place.
//!
//! Background: Speechmatics `speaker_identifiers` are opaque fingerprints of
//! one voice. `GetSpeakers`/`SpeakersResult` snapshots accumulate prints over
//! a session, so two snapshots of the *same* voice overlap heavily (often by
//! containment after label churn), while snapshots of *different* voices
//! share zero prints. One stray shared print can appear after a bad earlier
//! union, which is why single-print evidence is never enough on its own.

/// Minimum prints on BOTH sides before disjointness may fork a new cluster.
/// A 1-print stash vs a 1-print incoming set is far too weak to conclude
/// Speechmatics recycled the label — that shape was a major source of
/// phantom "Speaker N" proliferation.
pub const MIN_IDENTIFIERS_FOR_JACCARD_CHECK: usize = 2;

/// Below this Jaccard similarity two well-evidenced print sets for the same
/// label are treated as different physical voices (vendor merged two voices
/// into one cluster, or recycled the label).
pub const MIN_JACCARD_SIMILARITY_FOR_SAME_VOICE: f64 = 0.5;

/// Minimum overlapping prints before auto-attaching a profile to a new cluster.
pub const MIN_PRINTS_FOR_AUTO_RECOGNITION: usize = 3;

/// Minimum overlapping prints when the cluster was already manually linked to
/// the same profile this session (re-confirmation, not first contact).
pub const MIN_PRINTS_FOR_RECONFIRMATION: usize = 2;

/// Minimum incoming prints in a SpeakersResult batch before a match is evaluated.
pub const MIN_INCOMING_IDENTIFIERS: usize = 2;

/// Overlap hits must cover at least this fraction of the incoming identifier set.
pub const MIN_OVERLAP_RATIO: f64 = 0.45;

/// Best profile must beat the runner-up by at least this many overlapping prints.
pub const MIN_RUNNER_UP_MARGIN: usize = 2;

/// Minimum Jaccard similarity between session prints and a stored enrollment.
pub const MIN_PROFILE_JACCARD: f64 = 0.35;

/// Minimum session prints before a wire-label echo may be considered.
pub const MIN_WIRE_SESSION_PRINTS: usize = 2;

/// Stored prints required to trust auto-established profiles (no manual rename).
pub const MIN_STORED_PRINTS_FOR_WIRE_ONLY: usize = 3;

/// True when any print appears in both sets (whitespace-insensitive).
pub fn identifiers_overlap(existing: &[String], incoming: &[String]) -> bool {
    existing
        .iter()
        .any(|left| incoming.iter().any(|right| left.trim() == right.trim()))
}

/// Jaccard similarity between two identifier sets: 0.0 (disjoint) ..= 1.0
/// (identical). Two empty sets are defined as identical.
pub fn jaccard_similarity(set_a: &[String], set_b: &[String]) -> f64 {
    if set_a.is_empty() && set_b.is_empty() {
        return 1.0;
    }
    let set_a: std::collections::HashSet<&str> = set_a.iter().map(|s| s.trim()).collect();
    let set_b: std::collections::HashSet<&str> = set_b.iter().map(|s| s.trim()).collect();
    let intersection = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();
    if union == 0 {
        0.0
    } else {
        intersection as f64 / union as f64
    }
}

/// Should an incoming print batch for a label FORK a fresh cluster instead of
/// merging into the existing stash? Yes when both sides carry enough evidence
/// and they are either fully disjoint (label recycled for a new voice) or
/// well below the same-voice Jaccard floor (vendor merged two voices).
pub fn should_fork_on_prints(existing: &[String], incoming: &[String]) -> bool {
    if existing.len() < MIN_IDENTIFIERS_FOR_JACCARD_CHECK
        || incoming.len() < MIN_IDENTIFIERS_FOR_JACCARD_CHECK
    {
        return false;
    }
    if !identifiers_overlap(existing, incoming) {
        return true;
    }
    jaccard_similarity(existing, incoming) < MIN_JACCARD_SIMILARITY_FOR_SAME_VOICE
}

/// Same-cluster test for consolidation. `GetSpeakers` snapshots accumulate,
/// so when a cluster is re-labelled mid-session the old label's frozen stash
/// is a subset of the new label's growing one. Jaccard punishes exactly that
/// containment shape, so gate on either: the smaller set fully contained in
/// the larger (the churn shape), or at least two shared prints with overlap
/// coefficient >= 0.5. Genuinely distinct voices share zero prints; one
/// stray shared print is never enough on its own.
pub fn prints_suggest_same_cluster(a: &[String], b: &[String]) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let set_a: std::collections::HashSet<&str> = a.iter().map(|s| s.trim()).collect();
    let set_b: std::collections::HashSet<&str> = b.iter().map(|s| s.trim()).collect();
    let intersection = set_a.intersection(&set_b).count();
    if intersection == 0 {
        return false;
    }
    let min_len = set_a.len().min(set_b.len());
    if intersection == min_len {
        return true;
    }
    intersection >= 2 && intersection as f64 / min_len as f64 >= 0.5
}

/// Looser same-voice check used when deciding whether a voice-profile
/// collision between two clusters is "same person under a new label" (merge)
/// or a likely false positive (refuse). With thin evidence on either side
/// any overlap counts; with enough evidence require the Jaccard floor.
pub fn identifiers_suggest_same_voice(a: &[String], b: &[String]) -> bool {
    if a.len() < MIN_IDENTIFIERS_FOR_JACCARD_CHECK || b.len() < MIN_IDENTIFIERS_FOR_JACCARD_CHECK {
        return identifiers_overlap(a, b);
    }
    jaccard_similarity(a, b) >= MIN_JACCARD_SIMILARITY_FOR_SAME_VOICE
}

/// Outcome of [`evaluate_print_overlap_candidate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlapVerdict {
    /// All gates passed — the candidate profile is a confident match.
    Match,
    /// Evidence too weak / ambiguous; leave the cluster anonymous.
    Reject,
}

/// Precision-first print-overlap gate, pure core. The caller supplies the
/// strongest candidate found in storage (`best_hits` overlapping prints, the
/// runner-up's `second_hits`) plus the profile's stored enrollment prints.
///
/// Rules (all must pass):
/// 1. enough incoming prints (>= [`MIN_INCOMING_IDENTIFIERS`]);
/// 2. best overlap >= `min_hits` (caller picks the tier);
/// 3. overlap covers >= [`MIN_OVERLAP_RATIO`] of the incoming set;
/// 4. best beats runner-up by >= [`MIN_RUNNER_UP_MARGIN`] when contested;
/// 5. Jaccard(incoming, stored enrollment) >= [`MIN_PROFILE_JACCARD`] when
///    the margin was thin and stored prints exist.
pub fn evaluate_print_overlap_candidate(
    incoming: &[String],
    best_hits: usize,
    second_hits: usize,
    stored_profile_prints: &[String],
    min_hits: usize,
) -> OverlapVerdict {
    if incoming.len() < MIN_INCOMING_IDENTIFIERS {
        return OverlapVerdict::Reject;
    }
    if best_hits < min_hits {
        return OverlapVerdict::Reject;
    }
    let ratio = best_hits as f64 / incoming.len() as f64;
    if ratio < MIN_OVERLAP_RATIO {
        return OverlapVerdict::Reject;
    }
    if second_hits > 0 && best_hits.saturating_sub(second_hits) < MIN_RUNNER_UP_MARGIN {
        if stored_profile_prints.is_empty() {
            return OverlapVerdict::Reject;
        }
        if jaccard_similarity(stored_profile_prints, incoming) < MIN_PROFILE_JACCARD {
            return OverlapVerdict::Reject;
        }
    }
    OverlapVerdict::Match
}

/// Trust tier for a wire-label echo (`lumen-{profile_id}` appearing in the
/// word stream / SpeakersResult): Speechmatics' biometric matcher claims an
/// enrolled voice is speaking. Pure core of the trust decision; the caller
/// supplies what it fetched from the DB.
///
/// - User-confirmed profiles (manual rename / explicit confirmation) are
///   trusted with >= 1 stored print.
/// - Auto-established profiles need a deep enrollment
///   (>= [`MIN_STORED_PRINTS_FOR_WIRE_ONLY`] stored prints) — these were
///   never verified by a human, so demand more biometric evidence.
/// - Otherwise the echo alone is not enough; the caller should fall back to
///   the print-overlap gate.
pub fn wire_echo_trusted(user_confirmed: bool, stored_print_count: usize) -> bool {
    if user_confirmed && stored_print_count >= 1 {
        return true;
    }
    stored_print_count >= MIN_STORED_PRINTS_FOR_WIRE_ONLY
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prints(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn jaccard_identical_sets() {
        let a = prints(&["p1", "p2", "p3"]);
        assert!((jaccard_similarity(&a, &a) - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn jaccard_disjoint_sets() {
        let a = prints(&["p1", "p2"]);
        let b = prints(&["p3", "p4"]);
        assert!((jaccard_similarity(&a, &b) - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn jaccard_partial_overlap() {
        let a = prints(&["p1", "p2", "p3"]);
        let b = prints(&["p1", "p4", "p5"]);
        assert!((jaccard_similarity(&a, &b) - 0.2).abs() < 0.01);
    }

    #[test]
    fn fork_requires_min_evidence_on_both_sides() {
        // 1 print on either side can never fork, even fully disjoint.
        assert!(!should_fork_on_prints(
            &prints(&["a"]),
            &prints(&["x", "y"])
        ));
        assert!(!should_fork_on_prints(
            &prints(&["a", "b"]),
            &prints(&["x"])
        ));
        // 2+2 disjoint forks.
        assert!(should_fork_on_prints(
            &prints(&["a", "b"]),
            &prints(&["x", "y"])
        ));
    }

    #[test]
    fn fork_on_low_jaccard_with_partial_overlap() {
        // 5 vs 5 with 1 shared = Jaccard 1/9 ≈ 0.11 < 0.5 → fork.
        let a = prints(&["p1", "p2", "p3", "p4", "p5"]);
        let b = prints(&["p1", "q2", "q3", "q4", "q5"]);
        assert!(should_fork_on_prints(&a, &b));
        // Heavy overlap → no fork.
        let c = prints(&["p1", "p2", "p3", "p4", "q5"]);
        assert!(!should_fork_on_prints(&a, &c));
    }

    #[test]
    fn same_cluster_requires_containment_or_two_shared() {
        // Containment (label-churn shape): {a,b} ⊂ {a,b,c,d}.
        assert!(prints_suggest_same_cluster(
            &prints(&["a", "b"]),
            &prints(&["a", "b", "c", "d"])
        ));
        // One stray shared print in small stashes is not enough.
        assert!(!prints_suggest_same_cluster(
            &prints(&["a", "x"]),
            &prints(&["a", "y"])
        ));
        // Two shared prints with coefficient >= 0.5 is.
        assert!(prints_suggest_same_cluster(
            &prints(&["a", "b", "x"]),
            &prints(&["a", "b", "y"])
        ));
        // Disjoint never matches.
        assert!(!prints_suggest_same_cluster(
            &prints(&["a", "b"]),
            &prints(&["x", "y"])
        ));
    }

    #[test]
    fn overlap_gate_rejects_thin_incoming() {
        assert_eq!(
            evaluate_print_overlap_candidate(&prints(&["p1"]), 5, 0, &[], 3),
            OverlapVerdict::Reject
        );
    }

    #[test]
    fn overlap_gate_rejects_low_ratio() {
        // 3 hits over 10 incoming = 0.3 < 0.45.
        let incoming: Vec<String> = (0..10).map(|i| format!("p{i}")).collect();
        assert_eq!(
            evaluate_print_overlap_candidate(&incoming, 3, 0, &[], 3),
            OverlapVerdict::Reject
        );
    }

    #[test]
    fn overlap_gate_rejects_contested_match_without_jaccard_backup() {
        let incoming = prints(&["p1", "p2", "p3", "p4"]);
        // best=3, second=2 → margin 1 < 2, no stored prints → reject.
        assert_eq!(
            evaluate_print_overlap_candidate(&incoming, 3, 2, &[], 3),
            OverlapVerdict::Reject
        );
        // Same but stored enrollment strongly matches → accept.
        let stored = prints(&["p1", "p2", "p3", "p4", "p5"]);
        assert_eq!(
            evaluate_print_overlap_candidate(&incoming, 3, 2, &stored, 3),
            OverlapVerdict::Match
        );
    }

    #[test]
    fn overlap_gate_accepts_clean_match() {
        let incoming = prints(&["p1", "p2", "p3", "p4"]);
        assert_eq!(
            evaluate_print_overlap_candidate(&incoming, 3, 0, &[], 3),
            OverlapVerdict::Match
        );
    }

    #[test]
    fn wire_echo_trust_tiers() {
        assert!(wire_echo_trusted(true, 1));
        assert!(!wire_echo_trusted(true, 0));
        assert!(!wire_echo_trusted(false, 2));
        assert!(wire_echo_trusted(false, 3));
    }
}
