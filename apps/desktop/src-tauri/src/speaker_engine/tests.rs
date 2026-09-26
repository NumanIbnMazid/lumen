//! Engine regression suite. Most cases are ports of the hard-won invariants
//! previously encoded in `live_transcript_buffer.rs` / `speechmatics.rs`
//! tests; the scenario tests at the bottom exercise full-session shapes
//! (label churn, recycled labels, enrolled-voice warm-up, manual corrections).

use super::*;

fn prints(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

fn engine() -> SpeakerEngine {
    SpeakerEngine::new("m-test".into())
}

// ---------------------------------------------------------------------
// Label resolution
// ---------------------------------------------------------------------

#[test]
fn resolve_creates_cluster_once_per_label() {
    let e = engine();
    let a = e.resolve_label("S1").expect("resolved");
    assert!(a.created);
    let b = e.resolve_label("S1").expect("resolved");
    assert!(!b.created);
    assert_eq!(a.cluster_id, b.cluster_id);
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn resolve_rejects_empty_labels() {
    let e = engine();
    assert!(e.resolve_label("").is_none());
    assert!(e.resolve_label("   ").is_none());
}

#[test]
fn wire_label_allocates_internal_l_cluster() {
    let e = engine();
    let r = e.resolve_label("lumen-vp-1").expect("resolved");
    assert!(r.created);
    let row = e.row_for_cluster(&r.cluster_id).expect("row");
    assert_eq!(row.label, "L1");
    // Sticky: the same wire label keeps resolving to the same cluster.
    let again = e.resolve_label("lumen-vp-1").expect("resolved");
    assert!(!again.created);
    assert_eq!(again.cluster_id, r.cluster_id);
    // A different enrolled voice gets its own slot.
    let other = e.resolve_label("lumen-vp-2").expect("resolved");
    assert!(other.created);
    assert_eq!(e.row_for_cluster(&other.cluster_id).unwrap().label, "L2");
}

#[test]
fn wire_label_reuses_cluster_already_linked_to_profile() {
    let e = engine();
    // S1 was manually linked to vp-9 (e.g. rename + profile link).
    let s1 = e.resolve_label("S1").unwrap().cluster_id;
    assert!(e.rename(&s1, "Ada"));
    assert!(e.link_profile(&s1, "vp-9"));
    // First sight of the wire label must alias onto S1's cluster, not fork L1.
    let r = e.resolve_label("lumen-vp-9").expect("resolved");
    assert!(!r.created);
    assert_eq!(r.cluster_id, s1);
}

#[test]
fn fork_labels_never_collide_with_seen_native_labels() {
    let e = engine();
    let _ = e.resolve_label("S1");
    let _ = e.resolve_label("S7");
    let s7 = e.resolve_label("S7").unwrap().cluster_id;
    e.union_prints(&s7, &prints(&["a", "b"]));
    let out = e
        .observe_prints("S7", &prints(&["x", "y"]))
        .expect("outcome");
    assert!(out.forked);
    let row = e.row_for_cluster(&out.cluster_id).expect("fork row");
    assert_eq!(row.label, "S8");
}

// ---------------------------------------------------------------------
// Observation + UI evidence
// ---------------------------------------------------------------------

#[test]
fn active_partial_counts_as_ui_evidence_before_first_final() {
    let e = engine();
    let r = e.observe_partial("S1").expect("resolved");
    // No finals yet — but the talker must be visible immediately.
    let ui = e.snapshot_rows_with_evidence(&HashSet::new());
    assert_eq!(ui.len(), 1);
    assert_eq!(ui[0].id, r.cluster_id);
    // Final commits: evidence comes from the segment set instead.
    let f = e.observe_final("S1").expect("resolved");
    assert_eq!(f.cluster_id, r.cluster_id);
    assert!(e.active_partial_cluster_id().is_none());
    let mut evidence = HashSet::new();
    evidence.insert(f.cluster_id.clone());
    assert_eq!(e.snapshot_rows_with_evidence(&evidence).len(), 1);
}

#[test]
fn ui_snapshot_hides_anonymous_zero_evidence_clusters() {
    let e = engine();
    // Cluster created proactively (SpeakersResult ahead of any words).
    let ghost = e.resolve_label("S3").unwrap().cluster_id;
    assert!(e.snapshot_rows_with_evidence(&HashSet::new()).is_empty());
    // Named clusters always show.
    assert!(e.rename(&ghost, "Pat"));
    let ui = e.snapshot_rows_with_evidence(&HashSet::new());
    assert_eq!(ui.len(), 1);
    assert_eq!(ui[0].name.as_deref(), Some("Pat"));
}

// ---------------------------------------------------------------------
// Prints: union + fork
// ---------------------------------------------------------------------

#[test]
fn prints_union_and_dedupe() {
    let e = engine();
    let out1 = e.observe_prints("S1", &prints(&["a", "b"])).unwrap();
    assert!(out1.changed);
    assert!(!out1.forked);
    // Accumulating snapshot (same voice): superset of the first batch.
    let out2 = e.observe_prints("S1", &prints(&["a", "b", "c"])).unwrap();
    assert!(out2.changed);
    assert!(!out2.forked);
    let stash = e.prints_for_cluster(&out1.cluster_id);
    assert_eq!(stash, prints(&["a", "b", "c"]));
    // Re-delivering known prints is a no-op.
    let out3 = e.observe_prints("S1", &prints(&["a", "b", "c"])).unwrap();
    assert!(!out3.changed);
}

#[test]
fn single_print_disjoint_does_not_fork() {
    let e = engine();
    let out1 = e.observe_prints("S1", &prints(&["a"])).unwrap();
    let out2 = e.observe_prints("S1", &prints(&["z"])).unwrap();
    assert!(!out2.forked, "1-print evidence must never fork");
    assert_eq!(out1.cluster_id, out2.cluster_id);
    assert_eq!(e.prints_for_cluster(&out1.cluster_id), prints(&["a", "z"]));
}

#[test]
fn disjoint_prints_fork_fresh_cluster_and_route_future_words() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_prints("S1", &prints(&["a", "b", "c"]));
    // Vendor recycled S1 for a different voice.
    let out = e.observe_prints("S1", &prints(&["x", "y", "z"])).unwrap();
    assert!(out.forked);
    assert_ne!(out.cluster_id, s1);
    // Future words tagged S1 land on the fork; past cluster untouched.
    let next = e.observe_final("S1").unwrap();
    assert_eq!(next.cluster_id, out.cluster_id);
    assert_eq!(e.prints_for_cluster(&s1), prints(&["a", "b", "c"]));
    assert_eq!(
        e.prints_for_cluster(&out.cluster_id),
        prints(&["x", "y", "z"])
    );
}

#[test]
fn low_jaccard_with_enough_evidence_forks() {
    let e = engine();
    let first: Vec<String> = (1..=5).map(|i| format!("print-{i}")).collect();
    let out1 = e.observe_prints("S1", &first).unwrap();
    assert!(!out1.forked);
    let second: Vec<String> = (6..=10).map(|i| format!("print-{i}")).collect();
    let out2 = e.observe_prints("S1", &second).unwrap();
    assert!(out2.forked);
}

#[test]
fn routed_label_never_forks() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_prints("S1", &prints(&["a", "b"]));
    // User corrected S1's future words onto a manual target.
    assert!(e.register_manual_cluster("sp-g", "M1", Some("G"), None));
    assert!(e.route_label_to_cluster("S1", "sp-g"));
    // Disjoint prints arrive for S1 — must union (onto the target), not fork.
    let out = e.observe_prints("S1", &prints(&["x", "y"])).unwrap();
    assert!(!out.forked, "user-corrected labels must not fork");
    assert_eq!(out.cluster_id, "sp-g");
    let _ = s1;
}

#[test]
fn union_prints_is_unconditional() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_prints("S1", &prints(&["a", "b"]));
    // Disjoint set that observe_prints would fork on — union takes it as-is.
    e.union_prints(&s1, &prints(&["x", "y"]));
    assert_eq!(e.prints_for_cluster(&s1), prints(&["a", "b", "x", "y"]));
    // Still one cluster.
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn take_prints_drains_the_stash() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_prints("S1", &prints(&["a", "b"]));
    assert_eq!(e.take_prints_for_cluster(&s1), prints(&["a", "b"]));
    assert!(e.prints_for_cluster(&s1).is_empty());
}

// ---------------------------------------------------------------------
// Recognition + identity lattice
// ---------------------------------------------------------------------

#[test]
fn recognition_attaches_profile_to_anonymous_cluster() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let out = e.recognize("S1", "vp-1", "Alice", RecognitionSource::PrintOverlap);
    assert_eq!(
        out,
        RecognitionOutcome::Applied {
            cluster_id: s1.clone()
        }
    );
    let row = e.row_for_cluster(&s1).unwrap();
    assert_eq!(row.name.as_deref(), Some("Alice"));
    assert_eq!(row.voice_profile_id.as_deref(), Some("vp-1"));
    assert_eq!(row.match_source, "voice_library");
}

#[test]
fn recognition_refuses_to_flip_an_already_linked_cluster() {
    // When the biometric matcher flip-flops mid-session, the first match
    // (made on the strongest evidence) wins; manual reassignment is the
    // escape hatch.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    assert!(matches!(
        e.recognize("S1", "vp-alice", "Alice", RecognitionSource::PrintOverlap),
        RecognitionOutcome::Applied { .. }
    ));
    let flip = e.recognize("S1", "vp-bob", "Bob", RecognitionSource::PrintOverlap);
    assert_eq!(flip, RecognitionOutcome::Refused);
    let row = e.row_for_cluster(&s1).unwrap();
    assert_eq!(row.name.as_deref(), Some("Alice"));
    assert_eq!(row.voice_profile_id.as_deref(), Some("vp-alice"));
}

#[test]
fn recognition_is_idempotent_for_same_profile() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.recognize("S1", "vp-1", "Alice", RecognitionSource::PrintOverlap);
    let again = e.recognize("S1", "vp-1", "Alice", RecognitionSource::PrintOverlap);
    assert_eq!(again, RecognitionOutcome::Unchanged { cluster_id: s1 });
}

#[test]
fn manual_identity_is_terminal_for_recognition() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    assert!(e.rename(&s1, "Bob"));
    // Recognizer claims this is Alice — manual wins, no flip.
    let out = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho);
    assert_eq!(out, RecognitionOutcome::Refused);
    let row = e.row_for_cluster(&s1).unwrap();
    assert_eq!(row.name.as_deref(), Some("Bob"));
    assert_eq!(row.match_source, "manual");
    assert!(row.voice_profile_id.is_none());
}

#[test]
fn recognition_completes_profile_link_when_manual_name_matches() {
    // User typed "alice" before Speechmatics recognized the voice — the
    // recognizer may complete the profile link but the identity stays manual.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    assert!(e.rename(&s1, "alice"));
    let out = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::PrintOverlap);
    assert_eq!(
        out,
        RecognitionOutcome::Applied {
            cluster_id: s1.clone()
        }
    );
    let row = e.row_for_cluster(&s1).unwrap();
    assert_eq!(row.name.as_deref(), Some("alice"), "manual spelling kept");
    assert_eq!(row.voice_profile_id.as_deref(), Some("vp-alice"));
    assert_eq!(row.match_source, "manual");
}

#[test]
fn cleared_manual_name_stays_terminal() {
    // Un-naming a speaker is still a user decision; the recognizer must not
    // immediately re-claim the cluster this session.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    assert!(e.rename(&s1, "Bob"));
    assert!(e.rename(&s1, ""));
    let row = e.row_for_cluster(&s1).unwrap();
    assert!(row.name.is_none());
    assert_eq!(row.match_source, "manual");
    let out = e.recognize("S1", "vp-x", "X", RecognitionSource::WireEcho);
    assert_eq!(out, RecognitionOutcome::Refused);
}

#[test]
fn recognition_refused_for_unseen_label() {
    let e = engine();
    assert_eq!(
        e.recognize("S9", "vp-1", "Alice", RecognitionSource::PrintOverlap),
        RecognitionOutcome::Refused
    );
    assert!(
        e.snapshot_rows().is_empty(),
        "refusal must not create clusters"
    );
}

// ---------------------------------------------------------------------
// Profile collisions (one person = one cluster)
// ---------------------------------------------------------------------

#[test]
fn wire_echo_collision_merges_duplicate_into_canonical() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho);
    // Label churn: Alice's words start arriving as S4.
    let s4 = e.observe_final("S4").unwrap().cluster_id;
    let out = e.recognize("S4", "vp-alice", "Alice", RecognitionSource::WireEcho);
    match out {
        RecognitionOutcome::Merged(effect) => {
            assert_eq!(effect.orphan_id, s4);
            assert_eq!(effect.canonical_id, s1);
            assert_eq!(effect.reason, "voice_library_wire_redirect");
        }
        other => panic!("expected merge, got {other:?}"),
    }
    // S4 now resolves to the canonical cluster — no ghost can come back.
    assert_eq!(e.resolve_label("S4").unwrap().cluster_id, s1);
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn print_overlap_collision_requires_same_voice_evidence() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b", "c"]));
    let _ = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::PrintOverlap);
    // A second cluster with DISJOINT prints also matches vp-alice (false
    // positive) — must refuse, not merge two people.
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    e.union_prints(&s2, &prints(&["x", "y", "z"]));
    let out = e.recognize("S2", "vp-alice", "Alice", RecognitionSource::PrintOverlap);
    assert_eq!(out, RecognitionOutcome::Refused);
    assert_eq!(e.snapshot_rows().len(), 2);
    // With overlapping prints the same collision merges.
    let s3 = e.observe_final("S3").unwrap().cluster_id;
    e.union_prints(&s3, &prints(&["a", "b", "q"]));
    let out = e.recognize("S3", "vp-alice", "Alice", RecognitionSource::PrintOverlap);
    assert!(matches!(out, RecognitionOutcome::Merged(_)));
    let _ = s3;
}

#[test]
fn collision_merge_never_eats_a_manual_cluster() {
    // S2 was manually named Bob. A wire echo claims S2 is Alice (already on
    // S1) — merging would erase Bob's manual identity. Refuse instead.
    let e = engine();
    let _s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho);
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    assert!(e.rename(&s2, "Bob"));
    let out = e.recognize("S2", "vp-alice", "Alice", RecognitionSource::WireEcho);
    assert_eq!(out, RecognitionOutcome::Refused);
    assert_eq!(e.row_for_cluster(&s2).unwrap().name.as_deref(), Some("Bob"));
    assert_eq!(e.snapshot_rows().len(), 2);
}

#[test]
fn merge_remaps_wire_aliases_to_canonical() {
    // Regression: after a merge, the sticky wire-label alias must follow the
    // canonical cluster, or every later partial re-creates a ghost row.
    let e = engine();
    let l1 = e.resolve_label("lumen-vp-9").unwrap().cluster_id;
    let _ = e.recognize("lumen-vp-9", "vp-9", "Ida", RecognitionSource::WireEcho);
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    // Manual merge: the wire cluster folds into S1.
    let effect = e.merge_clusters(&l1, &s1, "manual_merge").expect("merged");
    assert_eq!(effect.orphan_id, l1);
    // The wire label now resolves to S1's cluster — partials cannot resurrect.
    assert_eq!(e.resolve_label("lumen-vp-9").unwrap().cluster_id, s1);
    let row = e.row_for_cluster(&s1).unwrap();
    assert_eq!(row.name.as_deref(), Some("Ida"));
    assert_eq!(row.match_source, "manual");
}

// ---------------------------------------------------------------------
// Manual merge + line correction
// ---------------------------------------------------------------------

#[test]
fn manual_merge_unions_prints_and_upgrades_to_manual() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b"]));
    let _ = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::PrintOverlap);
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    e.union_prints(&s2, &prints(&["x", "y"]));
    let effect = e
        .merge_clusters(&s2, &s1, "manual_reassign")
        .expect("merged");
    assert_eq!(effect.orphan_id, s2);
    assert_eq!(effect.canonical_id, s1);
    // Prints traveled with the merge — the engine learns from the correction.
    assert_eq!(e.prints_for_cluster(&s1), prints(&["a", "b", "x", "y"]));
    let row = e.row_for_cluster(&s1).unwrap();
    assert_eq!(row.name.as_deref(), Some("Alice"));
    assert_eq!(row.match_source, "manual", "merge is a user assertion");
    // Future S2 words follow the merge.
    assert_eq!(e.observe_final("S2").unwrap().cluster_id, s1);
    assert!(!e.contains_cluster(&s2));
}

#[test]
fn merged_label_cannot_resurrect_ghost_rows() {
    // The old map-based design re-created a row for a merged-away label on
    // the next partial/SpeakersResult. With the alias index this must be
    // structurally impossible.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let _ = e
        .merge_clusters(&s2, &s1, "manual_reassign")
        .expect("merged");
    // Partial, final, prints — none may bring S2's cluster back.
    assert_eq!(e.observe_partial("S2").unwrap().cluster_id, s1);
    assert_eq!(e.observe_final("S2").unwrap().cluster_id, s1);
    let out = e.observe_prints("S2", &prints(&["p", "q"])).unwrap();
    assert_eq!(out.cluster_id, s1);
    assert!(!out.forked);
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn line_correction_routes_future_words_and_blocks_recognition() {
    // GUARD 0 equivalent, by construction: after a per-line correction the
    // label resolves to the manual target, and manual is terminal.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    assert!(e.register_manual_cluster("sp-g", "M1", Some("G"), Some("vp-g")));
    assert!(e.route_label_to_cluster("S1", "sp-g"));
    // Future words follow the correction; the old cluster keeps its past.
    assert_eq!(e.observe_final("S1").unwrap().cluster_id, "sp-g");
    assert!(e.contains_cluster(&s1));
    // Wire echo tries to name the old label as X — refused (manual target).
    let out = e.recognize("S1", "vp-x", "X", RecognitionSource::WireEcho);
    assert_eq!(out, RecognitionOutcome::Refused);
    let g = e.row_for_cluster("sp-g").unwrap();
    assert_eq!(g.name.as_deref(), Some("G"));
}

#[test]
fn correction_detached_cluster_is_protected_from_consolidation() {
    // The user said only SOME of S1's lines were G's. Even if the stashes
    // overlap, consolidation must not fold the detached remainder into G.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b", "c"]));
    assert!(e.register_manual_cluster("sp-g", "M1", Some("G"), None));
    e.union_prints("sp-g", &prints(&["a", "b", "c"]));
    assert!(e.route_label_to_cluster("S1", "sp-g"));
    assert!(e.consolidate().is_empty());
    assert!(e.contains_cluster(&s1));
}

#[test]
fn register_manual_cluster_refuses_label_collision() {
    let e = engine();
    let _ = e.observe_final("S1");
    assert!(!e.register_manual_cluster("sp-x", "S1", Some("X"), None));
}

// ---------------------------------------------------------------------
// Consolidation
// ---------------------------------------------------------------------

#[test]
fn consolidate_merges_relabelled_cluster_into_named() {
    // Label churn: Alice spoke as S1 (named), then the vendor re-labelled
    // her as S3. S3's stash contains S1's (snapshots accumulate).
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b", "c"]));
    let _ = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::PrintOverlap);
    let s3 = e.observe_final("S3").unwrap().cluster_id;
    e.union_prints(&s3, &prints(&["a", "b", "c", "d"]));
    let effects = e.consolidate();
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].orphan_id, s3);
    assert_eq!(effects[0].canonical_id, s1);
    assert_eq!(e.snapshot_rows().len(), 1);
    // S3's future words follow.
    assert_eq!(e.observe_final("S3").unwrap().cluster_id, s1);
}

#[test]
fn consolidate_merges_two_anonymous_clusters_into_earlier() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b"]));
    std::thread::sleep(std::time::Duration::from_millis(2));
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    e.union_prints(&s2, &prints(&["a", "b", "c"]));
    let effects = e.consolidate();
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].orphan_id, s2, "later cluster folds into earlier");
    assert_eq!(effects[0].canonical_id, s1);
}

#[test]
fn consolidate_never_collapses_two_named_speakers() {
    // Even with overlapping stashes (stash pollution), two clusters carrying
    // different names are two people. Never collapse them.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b", "c"]));
    let _ = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::PrintOverlap);
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    e.union_prints(&s2, &prints(&["a", "b", "c"]));
    let _ = e.recognize("S2", "vp-bob", "Bob", RecognitionSource::PrintOverlap);
    assert!(e.consolidate().is_empty());
    assert_eq!(e.snapshot_rows().len(), 2);
}

#[test]
fn consolidate_ignores_disjoint_or_weakly_overlapping_prints() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b"]));
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    e.union_prints(&s2, &prints(&["x", "y"]));
    // One stray shared print is not enough either.
    let s3 = e.observe_final("S3").unwrap().cluster_id;
    e.union_prints(&s3, &prints(&["a", "q"]));
    assert!(e.consolidate().is_empty());
    assert_eq!(e.snapshot_rows().len(), 3);
    let _ = (s1, s2, s3);
}

#[test]
fn consolidate_never_merges_two_manual_clusters() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b", "c"]));
    assert!(e.rename(&s1, "Sam"));
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    e.union_prints(&s2, &prints(&["a", "b", "c"]));
    assert!(e.rename(&s2, "Sam"));
    // Same name, same prints — but both are explicit user actions.
    assert!(e.consolidate().is_empty());
}

#[test]
fn consolidate_folds_anonymous_into_manual_canonical() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    e.union_prints(&s1, &prints(&["a", "b", "c"]));
    assert!(e.rename(&s1, "Sam"));
    std::thread::sleep(std::time::Duration::from_millis(2));
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    e.union_prints(&s2, &prints(&["a", "b", "c", "d"]));
    let effects = e.consolidate();
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].canonical_id, s1, "manual side must be canonical");
    assert_eq!(effects[0].orphan_id, s2);
}

// ---------------------------------------------------------------------
// Full-session scenarios
// ---------------------------------------------------------------------

#[test]
fn scenario_enrolled_voice_warm_up_then_biometric_lock() {
    // Alice is enrolled. Diarization starts her as anonymous S1 (warm-up),
    // accumulating prints; once the biometric matcher locks, words arrive
    // under the wire label. The engine must end with ONE Alice cluster.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_prints("S1", &prints(&["a", "b", "c"]));
    // Biometric lock: wire label appears and is recognized.
    let _ = e.observe_partial("lumen-vp-alice");
    let out = e.recognize(
        "lumen-vp-alice",
        "vp-alice",
        "Alice",
        RecognitionSource::WireEcho,
    );
    let wire_cluster = match out {
        RecognitionOutcome::Applied { cluster_id } => cluster_id,
        other => panic!("expected applied, got {other:?}"),
    };
    // SpeakersResult for the wire label carries the accumulated stash —
    // containing the warm-up prints.
    let _ = e.observe_prints("lumen-vp-alice", &prints(&["a", "b", "c", "d"]));
    let effects = e.consolidate();
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].orphan_id, s1, "warm-up cluster folds into named");
    assert_eq!(effects[0].canonical_id, wire_cluster);
    // Both labels now resolve to Alice.
    assert_eq!(e.resolve_label("S1").unwrap().cluster_id, wire_cluster);
    assert_eq!(
        e.resolve_label("lumen-vp-alice").unwrap().cluster_id,
        wire_cluster
    );
    let ui = e.snapshot_rows_with_evidence(&HashSet::new());
    assert_eq!(ui.len(), 1);
    assert_eq!(ui[0].name.as_deref(), Some("Alice"));
}

#[test]
fn scenario_recycled_label_two_voices() {
    // S1 speaks (voice A), goes quiet; vendor recycles S1 for voice B. The
    // fork keeps A's history and routes new words to B; recognition then
    // names each correctly.
    let e = engine();
    let a = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_prints("S1", &prints(&["a1", "a2", "a3"]));
    let _ = e.recognize("S1", "vp-a", "Anna", RecognitionSource::PrintOverlap);
    // Recycle: disjoint prints arrive for S1.
    let out = e
        .observe_prints("S1", &prints(&["b1", "b2", "b3"]))
        .unwrap();
    assert!(out.forked);
    let b = out.cluster_id.clone();
    let _ = e.observe_final("S1");
    let _ = e.recognize("S1", "vp-b", "Ben", RecognitionSource::PrintOverlap);
    let rows = e.snapshot_rows();
    assert_eq!(rows.len(), 2);
    let anna = rows.iter().find(|r| r.id == a).expect("anna row");
    let ben = rows.iter().find(|r| r.id == b).expect("ben row");
    assert_eq!(anna.name.as_deref(), Some("Anna"));
    assert_eq!(ben.name.as_deref(), Some("Ben"));
    // No consolidation: disjoint stashes stay apart.
    assert!(e.consolidate().is_empty());
}

#[test]
fn scenario_mid_session_rename_survives_everything_automatic() {
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_prints("S1", &prints(&["p1", "p2", "p3"]));
    assert!(e.rename(&s1, "Coach"));
    // Recognition, collisions, consolidation — nothing automatic may touch it.
    assert_eq!(
        e.recognize("S1", "vp-x", "X", RecognitionSource::WireEcho),
        RecognitionOutcome::Refused
    );
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    e.union_prints(&s2, &prints(&["p1", "p2", "p3", "p4"]));
    let effects = e.consolidate();
    // The anonymous overlap-cluster folds INTO Coach, never the reverse.
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].canonical_id, s1);
    let row = e.row_for_cluster(&s1).unwrap();
    assert_eq!(row.name.as_deref(), Some("Coach"));
    assert_eq!(row.match_source, "manual");
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn scenario_five_person_meeting_label_churn_stays_five() {
    // 5 people, vendor churns labels mid-session (S6..S10 re-label S1..S5
    // with accumulating stashes). Consolidation must end at exactly 5.
    let e = engine();
    let mut originals = Vec::new();
    for i in 1..=5 {
        let label = format!("S{i}");
        let id = e.observe_final(&label).unwrap().cluster_id;
        let p: Vec<String> = (0..3).map(|j| format!("v{i}-p{j}")).collect();
        e.union_prints(&id, &p);
        originals.push(id);
    }
    // Re-labels always appear later than the voices they churn from.
    std::thread::sleep(std::time::Duration::from_millis(2));
    for i in 1..=5 {
        let label = format!("S{}", i + 5);
        let id = e.observe_final(&label).unwrap().cluster_id;
        let p: Vec<String> = (0..4).map(|j| format!("v{i}-p{j}")).collect();
        e.union_prints(&id, &p);
    }
    assert_eq!(e.snapshot_rows().len(), 10);
    let effects = e.consolidate();
    assert_eq!(effects.len(), 5);
    let rows = e.snapshot_rows();
    assert_eq!(rows.len(), 5);
    for id in originals {
        assert!(rows.iter().any(|r| r.id == id), "originals are canonical");
    }
}

// ---------------------------------------------------------------------
// Named acceptance fixtures
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FixtureKind {
    SameVoice,
    LabelChurn,
    FalseWireEcho,
    ManualCorrection,
    CrossSessionRecognition,
}

#[derive(Debug, Clone, Copy)]
struct NamedSpeakerFixture {
    id: &'static str,
    kind: FixtureKind,
    protects: &'static str,
}

const NAMED_SPEAKER_FIXTURES: &[NamedSpeakerFixture] = &[
    NamedSpeakerFixture {
        id: "speaker-same-voice-overlap",
        kind: FixtureKind::SameVoice,
        protects: "same physical voice split across two labels consolidates to one speaker",
    },
    NamedSpeakerFixture {
        id: "speaker-label-churn-five-voices",
        kind: FixtureKind::LabelChurn,
        protects: "five real voices stay five after vendor relabels S1..S5 as S6..S10",
    },
    NamedSpeakerFixture {
        id: "speaker-false-wire-echo-manual-refusal",
        kind: FixtureKind::FalseWireEcho,
        protects: "enrolled wire-label false positive cannot erase a manual speaker",
    },
    NamedSpeakerFixture {
        id: "speaker-manual-correction-future-routing",
        kind: FixtureKind::ManualCorrection,
        protects: "manual line correction routes future words and blocks automatic relabeling",
    },
    NamedSpeakerFixture {
        id: "speaker-cross-session-enrolled-warmup",
        kind: FixtureKind::CrossSessionRecognition,
        protects: "anonymous warm-up cluster merges into the enrolled cross-session voice",
    },
];

fn run_named_fixture(fixture: NamedSpeakerFixture) {
    match fixture.kind {
        FixtureKind::SameVoice => {
            let e = engine();
            let s1 = e.observe_final("S1").unwrap().cluster_id;
            e.union_prints(&s1, &prints(&["same-a", "same-b", "same-c"]));
            let s4 = e.observe_final("S4").unwrap().cluster_id;
            e.union_prints(&s4, &prints(&["same-a", "same-b", "same-c", "same-d"]));

            let effects = e.consolidate();

            assert_eq!(effects.len(), 1, "{}", fixture.protects);
            assert_eq!(effects[0].orphan_id, s4);
            assert_eq!(effects[0].canonical_id, s1);
            assert_eq!(e.snapshot_rows().len(), 1);
            assert_eq!(e.observe_final("S4").unwrap().cluster_id, s1);
        }
        FixtureKind::LabelChurn => {
            let e = engine();
            let mut originals = Vec::new();
            for i in 1..=5 {
                let label = format!("S{i}");
                let id = e.observe_final(&label).unwrap().cluster_id;
                e.union_prints(
                    &id,
                    &(0..3)
                        .map(|j| format!("fixture-v{i}-p{j}"))
                        .collect::<Vec<_>>(),
                );
                originals.push(id);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            for i in 1..=5 {
                let label = format!("S{}", i + 5);
                let id = e.observe_final(&label).unwrap().cluster_id;
                e.union_prints(
                    &id,
                    &(0..4)
                        .map(|j| format!("fixture-v{i}-p{j}"))
                        .collect::<Vec<_>>(),
                );
            }

            let effects = e.consolidate();
            let rows = e.snapshot_rows();

            assert_eq!(effects.len(), 5, "{}", fixture.protects);
            assert_eq!(rows.len(), 5, "{}", fixture.protects);
            for id in originals {
                assert!(rows.iter().any(|r| r.id == id), "{}", fixture.protects);
            }
        }
        FixtureKind::FalseWireEcho => {
            let e = engine();
            let _alice = e.observe_final("S1").unwrap().cluster_id;
            let _ = e.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho);
            let bob = e.observe_final("S2").unwrap().cluster_id;
            assert!(e.rename(&bob, "Bob"));

            let out = e.recognize("S2", "vp-alice", "Alice", RecognitionSource::WireEcho);

            assert_eq!(out, RecognitionOutcome::Refused, "{}", fixture.protects);
            assert_eq!(
                e.row_for_cluster(&bob).unwrap().name.as_deref(),
                Some("Bob")
            );
            assert_eq!(e.snapshot_rows().len(), 2);
        }
        FixtureKind::ManualCorrection => {
            let e = engine();
            let old = e.observe_final("S1").unwrap().cluster_id;
            e.union_prints(&old, &prints(&["old-a", "old-b", "old-c"]));
            assert!(e.register_manual_cluster("manual-target", "M1", Some("Grace"), Some("vp-g")));

            assert!(e.route_label_to_cluster("S1", "manual-target"));
            let future = e.observe_final("S1").unwrap().cluster_id;
            let recognition = e.recognize("S1", "vp-x", "X", RecognitionSource::WireEcho);

            assert_eq!(future, "manual-target", "{}", fixture.protects);
            assert_eq!(
                recognition,
                RecognitionOutcome::Refused,
                "{}",
                fixture.protects
            );
            assert!(
                e.contains_cluster(&old),
                "old lines remain on the detached cluster"
            );
            assert_eq!(
                e.row_for_cluster("manual-target").unwrap().name.as_deref(),
                Some("Grace")
            );
        }
        FixtureKind::CrossSessionRecognition => {
            let e = engine();
            let warmup = e.observe_final("S1").unwrap().cluster_id;
            let _ = e.observe_prints("S1", &prints(&["alice-a", "alice-b", "alice-c"]));
            let _ = e.observe_partial("lumen-vp-alice");
            let out = e.recognize(
                "lumen-vp-alice",
                "vp-alice",
                "Alice",
                RecognitionSource::WireEcho,
            );
            let recognized = match out {
                RecognitionOutcome::Applied { cluster_id } => cluster_id,
                other => panic!(
                    "{}: expected applied recognition, got {other:?}",
                    fixture.id
                ),
            };
            let _ = e.observe_prints(
                "lumen-vp-alice",
                &prints(&["alice-a", "alice-b", "alice-c", "alice-d"]),
            );

            let effects = e.consolidate();

            assert_eq!(effects.len(), 1, "{}", fixture.protects);
            assert_eq!(effects[0].orphan_id, warmup);
            assert_eq!(effects[0].canonical_id, recognized);
            assert_eq!(e.resolve_label("S1").unwrap().cluster_id, recognized);
            assert_eq!(
                e.resolve_label("lumen-vp-alice").unwrap().cluster_id,
                recognized
            );
            assert_eq!(e.snapshot_rows()[0].name.as_deref(), Some("Alice"));
        }
    }
}

#[test]
fn named_regression_fixture_catalog_covers_lum_0017_acceptance() {
    let required = [
        FixtureKind::SameVoice,
        FixtureKind::LabelChurn,
        FixtureKind::FalseWireEcho,
        FixtureKind::ManualCorrection,
        FixtureKind::CrossSessionRecognition,
    ];

    for kind in required {
        assert!(
            NAMED_SPEAKER_FIXTURES
                .iter()
                .any(|fixture| fixture.kind == kind),
            "missing required speaker fixture kind: {kind:?}"
        );
    }

    let mut ids = std::collections::HashSet::new();
    for fixture in NAMED_SPEAKER_FIXTURES {
        assert!(
            ids.insert(fixture.id),
            "duplicate speaker fixture id: {}",
            fixture.id
        );
        assert!(
            fixture.id.starts_with("speaker-"),
            "fixture id should be stable and searchable: {}",
            fixture.id
        );
        assert!(!fixture.protects.trim().is_empty());
    }
}

#[test]
fn named_regression_fixtures_hold_speaker_quality_invariants() {
    for fixture in NAMED_SPEAKER_FIXTURES {
        run_named_fixture(*fixture);
    }
}

// ---------------------------------------------------------------------
// Acoustic authority (LUM-0055) — embeddings outrank vendor strings
// ---------------------------------------------------------------------

/// Distinct unit vectors: cosine 0.0 — confidently different voices.
fn voice_a() -> Vec<f32> {
    vec![1.0, 0.0, 0.0, 0.0]
}
fn voice_b() -> Vec<f32> {
    vec![0.0, 1.0, 0.0, 0.0]
}
/// A second take of voice A: cosine ≈ 0.99.
fn voice_a_take2() -> Vec<f32> {
    vec![0.98, 0.05, 0.1, 0.05]
}
/// Two DIFFERENT voices that are near-tied against an A-shaped centroid:
/// each sits at cosine ≈ 0.71 to voice A, and only ≈ 0.5 to each other — so
/// they are genuinely two people, not one person enrolled twice. This is the
/// shape the runner-up margin exists to refuse.
fn rival_one() -> Vec<f32> {
    vec![
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        0.0,
    ]
}
fn rival_two() -> Vec<f32> {
    vec![
        std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        0.0,
    ]
}

#[test]
fn turn_embedding_builds_centroid_never_creates_cluster() {
    let e = engine();
    // Unseen label: embeddings trail finals, so nothing is created.
    assert!(e.observe_turn_embedding("S1", &voice_a()).is_none());
    assert!(e.snapshot_rows().is_empty());

    let r = e.resolve_label("S1").expect("resolved");
    let o1 = e.observe_turn_embedding("S1", &voice_a()).expect("o1");
    assert_eq!(o1.cluster_id, r.cluster_id);
    assert!(!o1.forked);
    let (centroid, count) = e.embedding_for_cluster(&r.cluster_id).expect("centroid");
    assert_eq!(count, 1);
    assert_eq!(centroid.len(), 4);

    let o2 = e
        .observe_turn_embedding("S1", &voice_a_take2())
        .expect("o2");
    assert!(!o2.forked);
    let (_, count) = e.embedding_for_cluster(&r.cluster_id).expect("centroid");
    assert_eq!(count, 2);
}

#[test]
fn d_spk_1_live_two_voices_under_one_label_fork_acoustically() {
    // Vendor keeps writing both people as S1. After the centroid earns
    // authority (2 turns of voice A), PERSISTENT confidently-different turns
    // (voice B twice in a row) must fork a fresh cluster instead of polluting
    // A's centroid. A single divergent turn is withheld (hysteresis) — see
    // `single_divergent_turn_never_steals_a_label`.
    let e = engine();
    let r = e.resolve_label("S1").expect("resolved");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    let first = e.observe_turn_embedding("S1", &voice_b()).expect("held");
    assert!(!first.forked, "one divergent turn is withheld, not a fork");
    assert_eq!(first.cluster_id, r.cluster_id);
    let o = e.observe_turn_embedding("S1", &voice_b()).expect("fork");
    assert!(o.forked, "second consecutive divergent turn forks");
    assert_ne!(o.cluster_id, r.cluster_id);
    assert_eq!(e.snapshot_rows().len(), 2);
    // Future S1 words now resolve to the forked cluster.
    assert_eq!(e.cluster_id_for_label("S1"), Some(o.cluster_id.clone()));
    // Original centroid untouched (still 2 observations of voice A — the
    // withheld divergent turn must not have been folded in).
    let (_, count) = e.embedding_for_cluster(&r.cluster_id).expect("kept");
    assert_eq!(count, 2);
}

#[test]
fn vendor_relabel_same_voice_consolidates_acoustically() {
    // 2026-07-11 field regression: Speechmatics re-labelled the host
    // S1 → S2 mid-meeting (around an interjection) and never went back.
    // Prints did not arrive for S2, so nothing healed the split and one
    // person showed as "Speaker N" rows forever. With acoustic
    // consolidation, once both centroids carry authority and agree they
    // are one voice, the newer cluster folds into the older one.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());

    // Vendor switches the SAME voice to a fresh label.
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    assert_ne!(s1, s2);
    let _ = e.observe_turn_embedding("S2", &voice_a());
    let _ = e.observe_turn_embedding("S2", &voice_a_take2());

    let effects = e.consolidate();
    assert_eq!(effects.len(), 1, "same-voice centroids must consolidate");
    assert_eq!(effects[0].orphan_id, s2);
    assert_eq!(effects[0].canonical_id, s1);
    // Future S2 words follow the heal; one row remains.
    assert_eq!(e.observe_final("S2").unwrap().cluster_id, s1);
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn acoustic_consolidation_never_merges_distinct_voices() {
    // D-SPK-1 no-compromise: two real people with confident centroids must
    // survive consolidation even with zero prints on either side.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S2", &voice_b());
    let _ = e.observe_turn_embedding("S2", &voice_b());

    assert!(e.consolidate().is_empty(), "distinct voices must not merge");
    assert!(e.contains_cluster(&s1));
    assert!(e.contains_cluster(&s2));
}

#[test]
fn sparse_single_obs_same_voice_consolidates() {
    // LUM-0103: the sparse-turn / caption-lag regime. A vendor writes one
    // physical voice under two fresh labels and — because turns arrive slowly
    // — each cluster only ever gets ONE embedding, so neither reaches
    // authority. The pre-0103 engine could not heal this (both_authority needs
    // 2 obs each; the 1-vs-authority heal needs one side authoritative), so the
    // owner saw several phantom "Speaker N" rows for one speaker. With the
    // sparse heal, two confident same-voice single-obs clusters consolidate.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a()); // 1 obs
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    assert_ne!(s1, s2);
    let _ = e.observe_turn_embedding("S2", &voice_a_take2()); // 1 obs, cos ~0.99

    let effects = e.consolidate();
    assert_eq!(effects.len(), 1, "same-voice single-obs clusters must heal");
    assert_eq!(effects[0].orphan_id, s2, "later cluster folds into earlier");
    assert_eq!(effects[0].canonical_id, s1);
    assert_eq!(e.snapshot_rows().len(), 1);
    // Future S2 words follow the heal.
    assert_eq!(e.observe_final("S2").unwrap().cluster_id, s1);
}

#[test]
fn local_first_consolidation_does_not_merge_fresh_anonymous_clusters() {
    // A local-first session has no trustworthy vendor identity namespace. Two
    // fresh acoustic clusters must therefore earn a second observation before
    // they can consolidate: a single boundary window is often a blend of two
    // nearby real people. The generic/vendor path intentionally keeps its
    // sparse one-observation heal for provider relabel churn; this narrower
    // local-first path is the precision guard for live diarization.
    let e = engine();
    let a1 = e.observe_final("boundary-a").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("boundary-a", &voice_a());
    let _ = e.observe_turn_embedding("boundary-a", &voice_a_take2());
    let b = e.observe_final("boundary-b").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("boundary-b", &voice_a_take2());
    let _ = e.observe_turn_embedding("boundary-b", &voice_a());
    assert_ne!(a1, b);
    assert!(
        e.consolidate_local_first().is_empty(),
        "local-first acoustic clusters must not erase a newly heard speaker"
    );
    assert_eq!(e.snapshot_rows().len(), 2);
}

#[test]
fn sparse_single_obs_distinct_voices_never_merge() {
    // The over-merge guard for the sparse path: two DIFFERENT voices, each with
    // one embedding, must stay separate. There is no D-SPK-1 authority veto at
    // 1-obs, so the 0.60 single-obs bar is the sole defense — orthogonal voices
    // (cos 0) are far below it.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a()); // 1 obs
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S2", &voice_b()); // 1 obs, cos ~0

    assert!(
        e.consolidate().is_empty(),
        "distinct single-obs voices must not merge"
    );
    assert!(e.contains_cluster(&s1));
    assert!(e.contains_cluster(&s2));
    assert_eq!(e.snapshot_rows().len(), 2);
}

#[test]
fn sparse_single_obs_unsure_band_waits_for_second_turn() {
    // Precision-first: a single-obs pair in the 0.30-0.60 "unsure" band must
    // NOT heal on the sparse path — one noisy embedding each is too weak. It
    // waits for a second observation, after which the ordinary authority /
    // distinct-voice paths (and the D-SPK-1 veto) decide.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a()); // 1 obs
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let mid = vec![0.5f32, 0.866, 0.0, 0.0]; // cos ~0.5 to voice_a — unsure band
    let _ = e.observe_turn_embedding("S2", &mid); // 1 obs

    assert!(
        e.consolidate().is_empty(),
        "unsure single-obs pair must wait, not heal"
    );
    assert_eq!(e.snapshot_rows().len(), 2);
    let _ = (s1, s2);
}

#[test]
fn sparse_single_obs_respects_high_managed_threshold() {
    // If managed config raises the acoustic threshold, the sparse heal must
    // honor it. A fixed 0.60 floor would merge this ~0.70 pair; with a managed
    // 0.80 floor it must stay split.
    let e = SpeakerEngine::with_threshold("m-sparse-high-threshold".into(), 0.80);
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a()); // 1 obs
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let maybe_same = vec![0.70f32, 0.714, 0.0, 0.0]; // cos ~0.70 to voice_a
    let _ = e.observe_turn_embedding("S2", &maybe_same); // 1 obs

    assert!(
        e.consolidate().is_empty(),
        "high managed threshold must not be bypassed by sparse heal"
    );
    assert!(e.contains_cluster(&s1));
    assert!(e.contains_cluster(&s2));
}

#[test]
fn sparse_single_obs_never_overrides_a_manual_identity() {
    // Owner-critical D-SPK invariant at the new 1-obs/1-obs cell (LUM-0103):
    // a manually named 1-obs cluster paired with a SAME-voice anonymous 1-obs
    // cluster must fold the ANONYMOUS side into the manual one — the manual
    // identity stays canonical and keeps its name, it is never eaten.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a()); // 1 obs
    assert!(e.rename(&s1, "Sam"));
    std::thread::sleep(std::time::Duration::from_millis(2));
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S2", &voice_a_take2()); // 1 obs, cos ~0.99

    let effects = e.consolidate();
    assert_eq!(effects.len(), 1, "same-voice sparse pair heals");
    assert_eq!(effects[0].canonical_id, s1, "manual side stays canonical");
    assert_eq!(effects[0].orphan_id, s2, "anonymous side is the orphan");
    assert_eq!(e.snapshot_rows().len(), 1);
    assert_eq!(e.row_for_cluster(&s1).unwrap().name.as_deref(), Some("Sam"));
}

#[test]
fn sparse_single_obs_distinct_voice_never_touches_a_manual_identity() {
    // The over-merge guard for the manual case: a manually named 1-obs cluster
    // and a DIFFERENT-voice anonymous 1-obs cluster must never merge (cos ~0 is
    // far below the 0.60 single-obs bar — the sole guard at 1-obs, since the
    // D-SPK-1 authority veto can't fire here). Two people, two rows, name kept.
    let e = engine();
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a()); // 1 obs
    assert!(e.rename(&s1, "Sam"));
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S2", &voice_b()); // 1 obs, cos ~0

    assert!(
        e.consolidate().is_empty(),
        "distinct voice must not merge into a manual identity"
    );
    assert!(e.contains_cluster(&s1));
    assert!(e.contains_cluster(&s2));
    assert_eq!(e.row_for_cluster(&s1).unwrap().name.as_deref(), Some("Sam"));
}

#[test]
fn recognition_heals_vendor_relabel_into_profile_holder() {
    // The enrolled-voice variant of the same field regression: the host is
    // recognized ("Gitlab Host") on S1; the vendor re-labels the host S2.
    // S2's centroid confidently matches the enrolled profile — but the
    // profile already lives on S1. Refusing (the old one-profile-one-cluster
    // behavior) froze the split; the heal merges S2 into S1 instead.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-host".into(), voice_a())]);
    e.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);

    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    let rec = e.apply_acoustic_recognition(&s1).expect("named");
    assert_eq!(rec.name, "Gitlab Host");
    assert!(rec.merged.is_none());

    // Vendor re-label: same voice arrives as S2.
    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S2", &voice_a());
    let _ = e.observe_turn_embedding("S2", &voice_a_take2());
    let rec = e.apply_acoustic_recognition(&s2).expect("healed");
    assert_eq!(rec.cluster_id, s1, "recognition lands on the holder");
    let effect = rec.merged.expect("merge effect for the segment store");
    assert_eq!(effect.orphan_id, s2);
    assert_eq!(effect.canonical_id, s1);
    // Future S2 words follow; one named row remains.
    assert_eq!(e.observe_final("S2").unwrap().cluster_id, s1);
    assert_eq!(e.snapshot_rows().len(), 1);
    assert_eq!(
        e.row_for_cluster(&s1).unwrap().name.as_deref(),
        Some("Gitlab Host")
    );
}

#[test]
fn confident_single_observation_names_immediately() {
    // LUM-0073: a known voice must be named on the FIRST turn when the match is
    // unambiguous (~0.97 in the field), instead of waiting for a 2nd turn to
    // reach authority — this is the fix for the ~5-6s "why isn't the name
    // showing yet" lag. voice_a vs the enrolled voice_a is ~1.0, well over 0.60.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-host".into(), voice_a())]);
    e.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a()); // ONE observation only
    let rec = e
        .apply_acoustic_recognition(&s1)
        .expect("named on the first turn");
    assert_eq!(rec.name, "Gitlab Host");
}

#[test]
fn borderline_single_observation_waits_for_second_turn() {
    // The precision guard on the fast path: a ~0.5 cosine is above the 0.45
    // authority floor but below the 0.60 confident-single-obs bar, so one noisy
    // turn must NOT name — it names only once a 2nd observation makes the
    // cluster authority-grade and the ordinary 0.45 floor applies.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-host".into(), voice_a())]);
    e.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let mid = vec![0.5f32, 0.866, 0.0, 0.0]; // ~0.5 cosine to voice_a
    let _ = e.observe_turn_embedding("S1", &mid);
    assert!(
        e.apply_acoustic_recognition(&s1).is_none(),
        "1 obs at 0.5 is below the single-obs bar — must wait"
    );
    let _ = e.observe_turn_embedding("S1", &mid);
    let rec = e
        .apply_acoustic_recognition(&s1)
        .expect("named once authority-grade at the 0.45 floor");
    assert_eq!(rec.name, "Gitlab Host");
}

#[test]
fn single_observation_names_immediately_but_stays_revisable_below_authority() {
    // LUM-0231, part 1 of the fix: the LUM-0073 shortcut still names a
    // confident 1-observation cluster immediately (no lag regression) — but
    // the name it attaches on that thin evidence must be flagged revisable,
    // not treated as settled the way a 2+-observation match already is.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-host".into(), voice_a())]);
    e.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a()); // ONE observation, cos ~1.0
    let rec = e
        .apply_acoustic_recognition(&s1)
        .expect("named on the first turn");
    assert_eq!(rec.name, "Gitlab Host");
    assert!(
        e.acoustic_match_is_below_authority(&s1),
        "a name attached at 1 observation must stay revisable until authority"
    );

    // A second observation of the SAME voice reaches authority and re-runs
    // the decision: it confirms the same profile and the flag clears — from
    // here the cluster behaves exactly like an ordinary confirmed match.
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    let rec = e
        .apply_acoustic_recognition(&s1)
        .expect("reconfirmed at authority");
    assert_eq!(rec.name, "Gitlab Host");
    assert!(
        !e.acoustic_match_is_below_authority(&s1),
        "once authority-grade the match is confirmed and no longer revisable"
    );
}

#[test]
fn thin_single_observation_match_survives_later_voice_reusing_vendor_label() {
    // A later voice under S1 is not evidence about the original audio. Keep
    // the original thin match revisable, but do not fold another person into
    // it. Exact original-source repair is covered by the worker crop tests.
    let e = engine();
    e.load_profile_embeddings(vec![
        ("vp-alice".into(), voice_a()),
        ("vp-bob".into(), voice_b()),
    ]);
    e.load_profile_names(vec![
        ("vp-alice".into(), "Alice".into()),
        ("vp-bob".into(), "Bob".into()),
    ]);
    let s1 = e.observe_final("S1").unwrap().cluster_id;

    // Thin first observation: 0.75 cosine to Alice, 0.30 to Bob — clears the
    // 0.60 single-obs bar with margin to spare, but is nowhere near the ~1.0
    // a genuine same-voice match sits at (see voice_a_take2 at ~0.99).
    let thin_first = vec![0.75f32, 0.3, 0.3, 0.507_444_6];
    let _ = e.observe_turn_embedding("S1", &thin_first);
    let rec = e
        .apply_acoustic_recognition(&s1)
        .expect("named on the thin first observation");
    assert_eq!(rec.name, "Alice", "thin match still names immediately");
    assert!(
        e.acoustic_match_is_below_authority(&s1),
        "named below authority — must stay revisable"
    );

    let original_embedding = e.embedding_for_cluster(&s1).unwrap();
    let conflict = e
        .observe_turn_embedding_with_conflict("S1", &voice_b())
        .unwrap()
        .unwrap_err();
    assert_eq!(conflict.cluster_id, s1);
    assert_eq!(e.embedding_for_cluster(&s1).unwrap(), original_embedding);
    assert_eq!(
        e.row_for_cluster(&s1).unwrap().name.as_deref(),
        Some("Alice")
    );
    assert!(e.acoustic_match_is_below_authority(&s1));

    // Sustained later Bob evidence can establish a new owner for S1. It still
    // cannot rename the earlier cluster or increase its observation count.
    let later = e
        .observe_turn_embedding_with_conflict("S1", &voice_b())
        .unwrap()
        .unwrap();
    assert!(later.forked);
    assert_ne!(later.cluster_id, s1);
    assert_eq!(
        e.apply_acoustic_recognition(&later.cluster_id)
            .unwrap()
            .name,
        "Bob"
    );
    assert_eq!(
        e.row_for_cluster(&s1).unwrap().name.as_deref(),
        Some("Alice")
    );
    assert_eq!(e.embedding_for_cluster(&s1).unwrap(), original_embedding);
    assert!(e.acoustic_match_is_below_authority(&s1));
}

#[test]
fn manual_identity_is_never_touched_by_acoustic_recognition() {
    // A user assertion is terminal (LUM-0231's revisability is for a
    // below-authority `Auto` name only). Even when a Manual cluster's
    // acoustic centroid confidently clears the match bar against an enrolled
    // profile it doesn't carry, apply_acoustic_recognition must refuse to
    // rename, revise, or clear it.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-host".into(), voice_a())]);
    e.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);
    assert!(e.register_manual_cluster("sp-x", "M1", Some("Someone Else"), None));
    assert!(e.route_label_to_cluster("S1", "sp-x"));
    let _ = e.observe_turn_embedding("S1", &voice_a()); // cos ~1.0 to vp-host
    assert!(
        e.apply_acoustic_recognition("sp-x").is_none(),
        "a Manual identity must never be touched by acoustic recognition"
    );
    assert!(
        !e.acoustic_match_is_below_authority("sp-x"),
        "the below-authority flag is meaningless (and must stay false) on a Manual cluster"
    );
    let row = e.row_for_cluster("sp-x").expect("manual row survives");
    assert_eq!(row.name.as_deref(), Some("Someone Else"));
    assert!(
        row.voice_profile_id.is_none(),
        "the enrolled profile must not have been attached to the manual cluster"
    );
}

#[test]
fn recognition_refuses_heal_when_user_separated_the_clusters() {
    // A per-line correction detached the cluster — the user asserted these
    // are different attributions. The heal must never override that.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-host".into(), voice_a())]);
    e.load_profile_names(vec![("vp-host".into(), "Gitlab Host".into())]);
    let s1 = e.observe_final("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    let _ = e.apply_acoustic_recognition(&s1).expect("named");

    let s2 = e.observe_final("S2").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S2", &voice_a());
    let _ = e.observe_turn_embedding("S2", &voice_a_take2());
    // User separates S2 (register a manual row + route S2's label to it —
    // the correction path marks the source cluster detached).
    assert!(e.register_manual_cluster("sp-x", "M1", Some("Someone Else"), None));
    assert!(e.route_label_to_cluster("S2", "sp-x"));
    // The detached remainder must not be healed into the profile holder.
    let rec = e.apply_acoustic_recognition(&s2);
    assert!(
        rec.is_none() || rec.as_ref().is_some_and(|r| r.merged.is_none()),
        "correction-detached clusters are never auto-merged"
    );
    assert!(e.contains_cluster(&s2));
}

#[test]
fn single_divergent_turn_never_steals_a_label() {
    // 2026-07-10 field regression: a real 2-speaker meeting produced 4
    // identities — one interjection sub-turn (or a noisy short sub-turn)
    // below the distinct floor forked the HOST's named label to "Speaker 3",
    // and every later turn followed the fork. The interjection shape is
    // divergent-then-same-voice: it must leave the label, the cluster, and
    // the centroid exactly as they were.
    let e = engine();
    let r = e.resolve_label("S1").expect("resolved");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());

    // Interjection: one confidently-different turn under the host's label.
    let o = e.observe_turn_embedding("S1", &voice_b()).expect("held");
    assert!(!o.forked);
    assert_eq!(o.cluster_id, r.cluster_id, "label stays on the host");
    assert_eq!(e.snapshot_rows().len(), 1, "no Speaker-N ghost row");
    let (_, count) = e.embedding_for_cluster(&r.cluster_id).expect("kept");
    assert_eq!(count, 2, "divergent turn must not pollute the centroid");

    // Host speaks again: folds normally AND resets the divergence streak.
    let o = e.observe_turn_embedding("S1", &voice_a()).expect("fold");
    assert!(!o.forked);
    let (_, count) = e.embedding_for_cluster(&r.cluster_id).expect("kept");
    assert_eq!(count, 3);

    // A later single divergent turn (streak was reset) is again withheld.
    let o = e.observe_turn_embedding("S1", &voice_b()).expect("held");
    assert!(!o.forked, "non-consecutive divergence never accumulates");
    assert_eq!(e.cluster_id_for_label("S1"), Some(r.cluster_id.clone()));
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn single_turn_centroid_has_no_fork_authority() {
    // One noisy turn (cough/cross-talk) must not fork on the next turn.
    let e = engine();
    let _ = e.resolve_label("S1");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let o = e.observe_turn_embedding("S1", &voice_b()).expect("no fork");
    assert!(!o.forked);
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn routed_labels_never_fork_acoustically() {
    // The user asserted where this label belongs; the acoustic layer folds
    // instead of forking (matches the print-fork rule for routed labels).
    let e = engine();
    let r1 = e.resolve_label("S1").expect("r1");
    let r2 = e.resolve_label("S2").expect("r2");
    let _ = e.observe_turn_embedding("S2", &voice_a());
    let _ = e.observe_turn_embedding("S2", &voice_a_take2());
    assert!(e.route_label_to_cluster("S2", &r1.cluster_id));
    let o = e.observe_turn_embedding("S2", &voice_b()).expect("routed");
    assert!(!o.forked);
    assert_eq!(o.cluster_id, r1.cluster_id);
    let _ = r2;
}

#[test]
fn d_spk_1_recognition_collision_merge_vetoed_by_acoustics() {
    // Alice enrolled; the vendor's biometric matcher (wire echo) claims S2 is
    // also Alice — but the audio says S1 and S2 are two different people.
    // Without acoustics this merged two humans; the veto must refuse.
    let e = engine();
    let r1 = e.resolve_label("S1").expect("r1");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert!(matches!(
        e.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho),
        RecognitionOutcome::Applied { .. }
    ));
    let r2 = e.resolve_label("S2").expect("r2");
    let _ = e.observe_turn_embedding("S2", &voice_b());
    let _ = e.observe_turn_embedding("S2", &[0.05, 0.97, 0.1, 0.0]);
    assert_eq!(
        e.recognize("S2", "vp-alice", "Alice", RecognitionSource::WireEcho),
        RecognitionOutcome::Refused
    );
    // Both clusters survive as two people.
    assert_eq!(e.snapshot_rows().len(), 2);
    assert!(e.contains_cluster(&r1.cluster_id));
    assert!(e.contains_cluster(&r2.cluster_id));
}

#[test]
fn collision_merge_still_allowed_when_acoustics_agree() {
    // Same person under a churned label: centroids close → merge proceeds.
    let e = engine();
    let r1 = e.resolve_label("S1").expect("r1");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert!(matches!(
        e.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho),
        RecognitionOutcome::Applied { .. }
    ));
    let _ = e.resolve_label("S4");
    let _ = e.observe_turn_embedding("S4", &voice_a_take2());
    let _ = e.observe_turn_embedding("S4", &voice_a());
    match e.recognize("S4", "vp-alice", "Alice", RecognitionSource::WireEcho) {
        RecognitionOutcome::Merged(effect) => {
            assert_eq!(effect.canonical_id, r1.cluster_id);
            // Acoustic evidence traveled with the merge (2 + 2 turns).
            let (_, count) = e.embedding_for_cluster(&r1.cluster_id).expect("fold");
            assert_eq!(count, 4);
        }
        other => panic!("expected merge, got {other:?}"),
    }
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn d_spk_1_consolidation_vetoed_when_centroids_distinct() {
    // Print containment (the label-churn shape) would consolidate these two,
    // but the audio says they are different people — must stay two.
    let e = engine();
    let _ = e.resolve_label("S1");
    let _ = e.observe_prints("S1", &prints(&["p1", "p2"]));
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    let _ = e.resolve_label("S2");
    let _ = e.observe_prints("S2", &prints(&["p1", "p2", "p3", "p4"]));
    let _ = e.observe_turn_embedding("S2", &voice_b());
    let _ = e.observe_turn_embedding("S2", &[0.05, 0.97, 0.1, 0.0]);
    assert!(e.consolidate().is_empty());
    assert_eq!(e.snapshot_rows().len(), 2);
}

#[test]
fn consolidation_proceeds_when_acoustics_agree_or_are_silent() {
    let e = engine();
    let _ = e.resolve_label("S1");
    let _ = e.observe_prints("S1", &prints(&["p1", "p2"]));
    let _ = e.resolve_label("S2");
    let _ = e.observe_prints("S2", &prints(&["p1", "p2", "p3", "p4"]));
    // No embeddings anywhere → acoustic layer silent → prints decide.
    assert_eq!(e.consolidate().len(), 1);
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn d_spk_2_library_match_confidence_gate() {
    let e = engine();
    let r = e.resolve_label("S1").expect("r");
    e.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    // No centroid yet → NoEvidence (never a guessed name).
    assert_eq!(
        e.seeded_acoustic_library_match(&r.cluster_id),
        LibraryMatchVerdict::NoEvidence
    );
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    e.load_profile_embeddings(vec![("vp-b".into(), voice_b())]);
    // Confident single match.
    match e.seeded_acoustic_library_match(&r.cluster_id) {
        LibraryMatchVerdict::Match {
            profile_id, cosine, ..
        } => {
            assert_eq!(profile_id, "vp-a");
            assert!(cosine > 0.9);
        }
        other => panic!("expected match, got {other:?}"),
    }

    // A different voice's library entry only → below threshold → Unknown.
    let unlike = engine();
    let unlike_cluster = unlike.resolve_label("S1").expect("r").cluster_id;
    let _ = unlike.observe_turn_embedding("S1", &voice_a());
    let _ = unlike.observe_turn_embedding("S1", &voice_a_take2());
    unlike.load_profile_embeddings(vec![("vp-b".into(), voice_b())]);
    assert_eq!(
        unlike.seeded_acoustic_library_match(&unlike_cluster),
        LibraryMatchVerdict::Unknown
    );

    // Two near-tied enrolled voices that are DIFFERENT people → ambiguous →
    // Unknown. This is what the runner-up margin is for: naming either one
    // would be a coin flip printed as a real person's name.
    let tied = engine();
    let tied_cluster = tied.resolve_label("S1").expect("r").cluster_id;
    let _ = tied.observe_turn_embedding("S1", &voice_a());
    let _ = tied.observe_turn_embedding("S1", &voice_a_take2());
    tied.load_profile_embeddings(vec![
        ("vp-rival-1".into(), rival_one()),
        ("vp-rival-2".into(), rival_two()),
    ]);
    assert_eq!(
        tied.seeded_acoustic_library_match(&tied_cluster),
        LibraryMatchVerdict::Unknown
    );

    // Two near-tied enrolled entries that are the SAME person enrolled twice →
    // NAME them (LUM-0245). There is no choice between two people to refuse
    // here, and refusing is how a real speaker becomes permanently unnameable:
    // Measured on a 32-voice field library, two profiles sit at cosine 0.972, and a
    // 472.9 s / 155-turn speaker was refused at margin 0.010 and had to be
    // named by hand. `voice_a_take2` is a second take of `voice_a` (≈ 0.99).
    let duplicated = engine();
    let duplicated_cluster = duplicated.resolve_label("S1").expect("r").cluster_id;
    let _ = duplicated.observe_turn_embedding("S1", &voice_a());
    let _ = duplicated.observe_turn_embedding("S1", &voice_a_take2());
    duplicated.load_profile_embeddings(vec![
        ("vp-a".into(), voice_a()),
        ("vp-a2".into(), voice_a_take2()),
    ]);
    match duplicated.seeded_acoustic_library_match(&duplicated_cluster) {
        LibraryMatchVerdict::Match { cosine, .. } => assert!(cosine > 0.9),
        other => panic!("a voice enrolled twice must still be nameable, got {other:?}"),
    }
}

#[test]
fn controlled_library_candidates_keep_canonical_duplicate_lookup() {
    let e = engine();
    let cluster = e.resolve_label("S1").unwrap().cluster_id;
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a());
    e.load_profile_embeddings(vec![
        ("candidate-a".into(), voice_a()),
        ("candidate-b".into(), voice_a()),
        ("excluded".into(), voice_a()),
    ]);
    assert!(e.register_manual_cluster("established", "M1", None, Some("candidate-b")));
    let candidates = vec![
        ("candidate-a".into(), rival_one()),
        ("candidate-b".into(), rival_two()),
    ];
    match e.acoustic_library_match(&cluster, &candidates) {
        LibraryMatchVerdict::Match {
            profile_id, cosine, ..
        } => {
            assert_eq!(profile_id, "candidate-b");
            assert!((cosine - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.00001);
        }
        other => panic!("canonical duplicate identity must remain established: {other:?}"),
    }
    e.load_profile_embeddings(vec![("candidate-b".into(), voice_b())]);
    assert_eq!(
        e.acoustic_library_match(&cluster, &candidates),
        LibraryMatchVerdict::Unknown
    );
}

#[test]
fn established_duplicate_must_respect_its_own_correction_negative() {
    for blocks in [false, true] {
        let e = engine();
        e.load_profile_embeddings(vec![
            ("best".into(), voice_a()),
            ("established".into(), voice_a_take2()),
        ]);
        assert!(e.register_manual_cluster("holder", "M1", None, Some("established")));
        let cluster = e.resolve_label("S1").unwrap().cluster_id;
        e.observe_turn_embedding("S1", &voice_a()).unwrap();
        let baseline = e.seeded_acoustic_library_match(&cluster);
        e.load_profile_negatives(vec![(
            "established".into(),
            if blocks { voice_a() } else { voice_b() },
        )]);
        let decision = e.seeded_acoustic_library_match(&cluster);
        if blocks {
            assert_eq!(decision, LibraryMatchVerdict::Unknown);
        } else {
            assert_eq!(decision, baseline);
            match decision {
                LibraryMatchVerdict::Match {
                    profile_id, cosine, ..
                } => {
                    assert_eq!(profile_id, "established");
                    assert!((cosine - 1.0).abs() < 0.00001);
                }
                other => {
                    panic!("unrelated negative must retain the established duplicate: {other:?}")
                }
            }
        }
    }
}

#[test]
fn stale_library_refresh_preserves_session_corrections_after_persist_drain() {
    for previously_loaded in [false, true] {
        let e = engine();
        let mut query = vec![0.0; 32];
        query[0] = 1.0;
        let cluster = e.resolve_label("S1").unwrap().cluster_id;
        e.observe_turn_embedding("S1", &query).unwrap();
        e.observe_turn_embedding("S1", &query).unwrap();
        e.load_profile_embeddings(vec![("profile".into(), query.clone())]);
        if previously_loaded {
            e.load_profile_negatives(vec![("profile".into(), query.clone())]);
        }
        assert!(e.record_correction_negative(&cluster, "profile"));
        let _ = e.drain_pending_negative_examples();
        e.load_profile_negatives(
            (1..=MAX_NEGATIVES_PER_PROFILE)
                .map(|index| {
                    let mut other = vec![0.0; 32];
                    other[index] = 1.0;
                    ("profile".into(), other)
                })
                .collect(),
        );
        assert_eq!(
            e.seeded_acoustic_library_match(&cluster),
            LibraryMatchVerdict::Unknown,
            "a stale refresh must preserve an explicit session correction"
        );
        assert_eq!(
            e.negative_count_for_test("profile"),
            MAX_NEGATIVES_PER_PROFILE
        );
        assert!(e.drain_pending_negative_examples().is_empty());
    }
}

/// LUM-0245. The duplicate exemption lets one voice enrolled twice be named at
/// all — but leaves which of the two names gets printed to whichever vector
/// scored a hair higher, and between profiles 0.97 alike that is noise. One
/// person could then appear under both names inside a single meeting, which is
/// the "same person, two speakers" shape the whole ticket exists to remove.
///
/// A duplicate already established in this meeting wins. The library keeps both
/// entries — merging them is the owner's call — but the meeting stays
/// internally consistent.
#[test]
fn a_duplicate_pair_keeps_one_name_within_a_meeting() {
    let e = engine();
    e.load_profile_embeddings(vec![
        ("vp-a".into(), voice_a()),
        ("vp-a2".into(), voice_a_take2()),
    ]);
    e.load_profile_names(vec![
        ("vp-a".into(), "Ada".into()),
        ("vp-a2".into(), "Ada (second enrolment)".into()),
    ]);

    // One cluster is already established under the SECOND entry.
    let first = e.resolve_label("S1").expect("r").cluster_id;
    assert!(e.attach_embedding_to_cluster(&first, &voice_a_take2(), true));
    assert!(e.link_profile(&first, "vp-a2"));

    // A new cluster of the same voice arrives. Whichever entry scores higher on
    // this turn, the meeting must not gain a second name for one person.
    let second = e.resolve_label("S2").expect("r").cluster_id;
    assert!(e.attach_embedding_to_cluster(&second, &voice_a(), true));
    assert!(e.attach_embedding_to_cluster(&second, &voice_a_take2(), true));

    match e.seeded_acoustic_library_match(&second) {
        LibraryMatchVerdict::Match { profile_id, .. } => assert_eq!(
            profile_id, "vp-a2",
            "the duplicate already in this meeting must win, or one voice gets two names"
        ),
        other => panic!("a voice enrolled twice must still be nameable, got {other:?}"),
    }
}

#[test]
fn voice_library_unknown_decisions_have_no_routine_log_path() {
    // Both routine Unknown branches can run after every eligible turn. Exercise
    // them repeatedly with identifier-shaped sentinels, then statically pin the
    // shared decision function to zero output macros. Zero is the privacy and
    // amplification bound: neither supplied id can enter logs, regardless of
    // how often the matcher is called.
    let ambiguous = engine();
    let ambiguous_cluster = "cluster-private-ambiguous";
    assert!(ambiguous.register_manual_cluster(ambiguous_cluster, "S1", None, None));
    assert!(ambiguous.attach_embedding_to_cluster(ambiguous_cluster, &voice_a(), true));
    assert!(ambiguous.attach_embedding_to_cluster(ambiguous_cluster, &voice_a_take2(), true));
    // Two DIFFERENT enrolled voices, near-tied against this centroid: the
    // genuinely ambiguous shape, which is the one that returns Unknown after
    // every eligible turn and so is the log-amplification risk. (Two takes of
    // ONE voice now resolve to a name — LUM-0245 — so they no longer exercise
    // this branch.)
    ambiguous.load_profile_embeddings(vec![
        ("profile-private-a".into(), rival_one()),
        ("profile-private-b".into(), rival_two()),
    ]);
    for _ in 0..32 {
        assert_eq!(
            ambiguous.seeded_acoustic_library_match(ambiguous_cluster),
            LibraryMatchVerdict::Unknown
        );
    }

    let blocked = engine();
    let blocked_cluster = "cluster-private-negative";
    assert!(blocked.register_manual_cluster(blocked_cluster, "S1", None, None));
    assert!(blocked.attach_embedding_to_cluster(blocked_cluster, &voice_a(), true));
    assert!(blocked.attach_embedding_to_cluster(blocked_cluster, &voice_a_take2(), true));
    blocked.load_profile_embeddings(vec![("profile-private-negative".into(), voice_a())]);
    blocked.load_profile_negatives(vec![("profile-private-negative".into(), voice_a())]);
    for _ in 0..32 {
        assert_eq!(
            blocked.seeded_acoustic_library_match(blocked_cluster),
            LibraryMatchVerdict::Unknown
        );
    }

    let source = include_str!("mod.rs");
    let decision_path = source
        .split_once("    fn acoustic_library_match_iter<'a>(")
        .and_then(|(_, rest)| {
            rest.split_once("    /// Seed the canonical voice-library embeddings")
        })
        .map(|(body, _)| body)
        .expect("shared voice-library decision function source");
    let implementation = include_str!("library_match.rs");
    for output_macro in ["log::", "println!", "eprintln!", "dbg!"] {
        assert!(
            !decision_path.contains(output_macro) && !implementation.contains(output_macro),
            "routine matcher decision path must remain silent; found {output_macro}"
        );
    }
}

#[test]
fn lum_0025_correction_negative_blocks_repeat_mistake() {
    // Session 1 shape: the engine wrongly matched this voice to vp-alice and
    // the user corrected it. The correction must teach: the same voice can
    // never re-match vp-alice, in this session or (via persistence) later.
    let e = engine();
    let r = e.resolve_label("S1").expect("r");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    e.load_profile_embeddings(vec![("vp-alice".into(), voice_a())]);
    assert!(e.record_correction_negative(&r.cluster_id, "vp-alice"));
    assert_eq!(
        e.seeded_acoustic_library_match(&r.cluster_id),
        LibraryMatchVerdict::Unknown
    );
    // The pending negative is queued for persistence exactly once.
    let drained = e.drain_pending_negative_examples();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].0, "vp-alice");
    assert!(e.drain_pending_negative_examples().is_empty());

    // Session 2 shape: negatives seeded from the DB block the same mistake.
    let e2 = engine();
    let r2 = e2.resolve_label("S1").expect("r2");
    let _ = e2.observe_turn_embedding("S1", &voice_a());
    let _ = e2.observe_turn_embedding("S1", &voice_a_take2());
    e2.load_profile_embeddings(vec![("vp-alice".into(), voice_a())]);
    e2.load_profile_negatives(drained.clone());
    assert_eq!(
        e2.seeded_acoustic_library_match(&r2.cluster_id),
        LibraryMatchVerdict::Unknown
    );
    // A genuinely different profile is unaffected by Alice's negatives.
    let e3 = engine();
    let r3 = e3.resolve_label("S1").expect("r3");
    let _ = e3.observe_turn_embedding("S1", &voice_a());
    let _ = e3.observe_turn_embedding("S1", &voice_a_take2());
    e3.load_profile_embeddings(vec![("vp-a-real".into(), voice_a())]);
    e3.load_profile_negatives(drained);
    assert_eq!(
        e3.seeded_acoustic_library_match(&r3.cluster_id),
        LibraryMatchVerdict::Match {
            profile_id: "vp-a-real".into(),
            cosine: e3
                .embedding_for_cluster(&r3.cluster_id)
                .map(|(c, _)| gates::cosine_similarity(&c, &voice_a()))
                .unwrap_or(0.0),
            // One profile is far too small a roster to estimate a noise floor,
            // so this is the absolute-cosine fallback, not a normalised match.
            normalised: false,
        }
    );
}

#[test]
fn d_spk_2_recognition_vetoed_when_audio_contradicts_enrollment() {
    // Speechmatics' wire echo claims S1 is Alice, but Alice's enrolled
    // acoustic embedding is a different voice than what we actually heard.
    // The name must not attach — unknown beats confidently wrong.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-alice".into(), voice_b())]);
    let _ = e.resolve_label("S1");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert_eq!(
        e.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho),
        RecognitionOutcome::Refused
    );
    // When the audio AGREES with the enrollment, recognition proceeds.
    let e2 = engine();
    e2.load_profile_embeddings(vec![("vp-alice".into(), voice_a())]);
    let _ = e2.resolve_label("S1");
    let _ = e2.observe_turn_embedding("S1", &voice_a());
    let _ = e2.observe_turn_embedding("S1", &voice_a_take2());
    assert!(matches!(
        e2.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho),
        RecognitionOutcome::Applied { .. }
    ));
    // A single-turn centroid has no veto authority — recognition proceeds.
    let e3 = engine();
    e3.load_profile_embeddings(vec![("vp-alice".into(), voice_b())]);
    let _ = e3.resolve_label("S1");
    let _ = e3.observe_turn_embedding("S1", &voice_a());
    assert!(matches!(
        e3.recognize("S1", "vp-alice", "Alice", RecognitionSource::WireEcho),
        RecognitionOutcome::Applied { .. }
    ));
}

#[test]
fn reseed_negatives_does_not_stack_duplicates() {
    // REKICK-NEG: a streamer reconnect / second kickoff re-runs the DB seed.
    // load_profile_negatives appends, so a naive re-seed would double the
    // bucket and silently over-bias the profile toward Unknown. Dedup must
    // collapse the identical re-seed to a no-op.
    let e = engine();
    let r = e.resolve_label("S1").expect("r");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert!(e.record_correction_negative(&r.cluster_id, "vp-alice"));
    let drained = e.drain_pending_negative_examples();
    assert_eq!(drained.len(), 1);

    let e2 = engine();
    e2.load_profile_negatives(drained.clone());
    // Re-seed the SAME negatives (reconnect) — must not stack.
    e2.load_profile_negatives(drained);
    let r2 = e2.resolve_label("S1").expect("r2");
    let _ = e2.observe_turn_embedding("S1", &voice_a());
    let _ = e2.observe_turn_embedding("S1", &voice_a_take2());
    e2.load_profile_embeddings(vec![("vp-alice".into(), voice_a())]);
    // Still blocked (the correction still teaches), and the bucket did not grow.
    assert_eq!(
        e2.seeded_acoustic_library_match(&r2.cluster_id),
        LibraryMatchVerdict::Unknown
    );
    assert_eq!(e2.negative_count_for_test("vp-alice"), 1);
}

#[test]
fn recording_same_correction_twice_is_idempotent() {
    // A repeated correction of the same voice/profile must not queue a second
    // persist nor grow the in-memory bucket.
    let e = engine();
    let r = e.resolve_label("S1").expect("r");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert!(e.record_correction_negative(&r.cluster_id, "vp-alice"));
    // Same cluster, same profile again — recorded as success but not re-queued.
    assert!(e.record_correction_negative(&r.cluster_id, "vp-alice"));
    assert_eq!(e.drain_pending_negative_examples().len(), 1);
    assert_eq!(e.negative_count_for_test("vp-alice"), 1);
}

#[test]
fn acoustic_first_clustering_separates_two_label_less_voices() {
    // LUM-0066: a vendor with NO diarization (ElevenLabs). The engine must
    // originate identity from embeddings alone — two voices become two stable
    // clusters, the same voice folds back, and a third voice makes a third.
    let e = engine();
    let a1 = e.assign_turn_acoustically(&voice_a()).expect("cluster a");
    // Same voice, second take → folds into the same cluster.
    let a1b = e
        .assign_turn_acoustically(&voice_a_take2())
        .expect("cluster a2");
    assert_eq!(a1, a1b);
    // Different voice → new cluster.
    let b1 = e.assign_turn_acoustically(&voice_b()).expect("cluster b");
    assert_ne!(a1, b1);
    // Back to the first voice → original cluster, no new one.
    let a1c = e.assign_turn_acoustically(&voice_a()).expect("cluster a3");
    assert_eq!(a1, a1c);
    assert_eq!(e.snapshot_rows().len(), 2, "exactly two acoustic speakers");
    // Labels are the acoustic `A{n}` series.
    let labels: std::collections::HashSet<String> =
        e.snapshot_rows().into_iter().map(|r| r.label).collect();
    assert!(labels.contains("A1") && labels.contains("A2"));
}

// ---------------------------------------------------------------------
// LUM-0244 — corroborated origination (the live path's gate)
// ---------------------------------------------------------------------

#[test]
fn a_first_sighting_of_a_new_voice_does_not_originate_when_gated() {
    // One odd window used to mint a phantom `A{n}` on the spot. Gated, the
    // first sighting is only remembered — no cluster, no roster entry.
    let e = engine();
    let verdict = e.assign_turn_acoustically_corroborated(&[1.0, 0.0, 0.0, 0.0]);
    assert!(matches!(
        verdict,
        crate::speaker_engine::AcousticAssignment::PendingFirstSighting
    ));
    assert!(
        e.snapshot_rows().is_empty(),
        "a first sighting must not create a cluster"
    );
}

#[test]
fn a_second_resembling_sighting_originates_the_voice() {
    // The second sighting is the corroboration a single window cannot fake:
    // the voice is born one sighting later, and from then on it matches.
    let e = engine();
    let v1 = vec![1.0f32, 0.0, 0.0, 0.0];
    // cosine(v1, v2) = 0.8 — inside the [0.40, 0.90) corroboration band.
    let v2 = vec![0.8f32, 0.6, 0.0, 0.0];
    assert!(matches!(
        e.assign_turn_acoustically_corroborated(&v1),
        crate::speaker_engine::AcousticAssignment::PendingFirstSighting
    ));
    let born = e.assign_turn_acoustically_corroborated(&v2);
    let crate::speaker_engine::AcousticAssignment::Originated(id) = born else {
        panic!("the second sighting must originate the voice, got {born:?}");
    };
    // cosine(close, v2) ≈ 1.0 → folds into the born cluster.
    let close = vec![0.85f32, 0.53, 0.0, 0.0];
    let folded = e.assign_turn_acoustically_corroborated(&close);
    assert!(
        matches!(
            folded,
            crate::speaker_engine::AcousticAssignment::Matched(ref matched) if *matched == id
        ),
        "a resembling turn must fold into the born cluster, got {folded:?}"
    );
    assert_eq!(e.snapshot_rows().len(), 1, "exactly one acoustic speaker");
}

#[test]
fn a_gray_zone_sighting_is_refused_and_never_remembered() {
    // 0.30–0.40 from a known voice is where same-voice drift lives: refused,
    // and NOT remembered as a pending voice — otherwise drift would
    // corroborate itself into a phantom on the next drifted window.
    let e = engine();
    // Establish the known voice through the legacy ungated path (test setup,
    // not the behaviour under test).
    let known = e.assign_turn_acoustically(&voice_a()).expect("known voice");
    let gray = vec![0.35f32, 0.937, 0.0, 0.0]; // cosine(gray, voice_a) ≈ 0.35
    let first = e.assign_turn_acoustically_corroborated(&gray);
    assert!(
        matches!(first, crate::speaker_engine::AcousticAssignment::Refused),
        "the gray zone must refuse outright, got {first:?}"
    );
    let second = e.assign_turn_acoustically_corroborated(&gray);
    assert!(
        matches!(second, crate::speaker_engine::AcousticAssignment::Refused),
        "a forgotten sighting can never corroborate itself, got {second:?}"
    );
    assert_eq!(
        e.snapshot_rows().len(),
        1,
        "only the established voice may exist"
    );
    assert_eq!(
        e.snapshot_rows()[0].id,
        known,
        "the established voice is untouched"
    );
}

#[test]
fn the_legacy_ungated_entry_still_originates_on_first_sighting() {
    // The offline sweep and the older engine tests are written against
    // first-sighting origination; the live gate must not change that
    // baseline.
    let e = engine();
    assert!(e.assign_turn_acoustically(&voice_a()).is_some());
    assert_eq!(e.snapshot_rows().len(), 1);
}

#[test]
fn originate_pending_voice_is_stop_time_origination_with_the_distinct_floor() {
    // LUM-0244's stop-time drain: a clearly-distinct one-shot voice gets its
    // cluster for the record; a gray-zone sighting still does not become a
    // person; a sighting that now matches an established voice folds there.
    let e = engine();
    let known = e.assign_turn_acoustically(&voice_a()).expect("known voice");

    // Distinct (cosine 0.0 vs the known voice): originates immediately,
    // bypassing the second-sighting requirement — the meeting is over.
    let one_shot = e
        .originate_pending_voice(&[0.0, 0.0, 1.0, 0.0])
        .expect("distinct one-shot voice originates at stop");
    assert_ne!(one_shot, known);

    // Gray zone (cosine ≈ 0.35 vs the known voice): refused even at stop.
    assert!(e
        .originate_pending_voice(&[0.35, 0.937, 0.0, 0.0])
        .is_none());

    // A sighting matching the known voice folds there instead of duplicating.
    let folded = e.originate_pending_voice(&voice_a_take2());
    assert_eq!(folded.as_deref(), Some(known.as_str()));
    assert_eq!(
        e.snapshot_rows().len(),
        2,
        "no duplicate of the known voice may appear"
    );
}

#[test]
fn the_gate_does_not_refuse_a_second_distinct_voice() {
    // Two voices alternating from the start: each originates on its own
    // second sighting, neither blocks the other.
    let e = engine();
    let a = vec![1.0f32, 0.0, 0.0, 0.0];
    let b = vec![0.0f32, 0.0, 1.0, 0.0];
    // Second sightings: cosine 0.85 against their own first sightings
    // (inside the band), 0.0 against each other's (stays distinct).
    let a2 = vec![0.85f32, 0.527, 0.0, 0.0];
    let b2 = vec![0.0f32, 0.0, 0.85, 0.527];
    assert!(matches!(
        e.assign_turn_acoustically_corroborated(&a),
        crate::speaker_engine::AcousticAssignment::PendingFirstSighting
    ));
    assert!(matches!(
        e.assign_turn_acoustically_corroborated(&b),
        crate::speaker_engine::AcousticAssignment::PendingFirstSighting
    ));
    let a2_verdict = e.assign_turn_acoustically_corroborated(&a2);
    let b2_verdict = e.assign_turn_acoustically_corroborated(&b2);
    let ida = match a2_verdict {
        crate::speaker_engine::AcousticAssignment::Originated(id) => id,
        other => panic!("voice a must originate on its second sighting: {other:?}"),
    };
    let idb = match b2_verdict {
        crate::speaker_engine::AcousticAssignment::Originated(id) => id,
        other => panic!("voice b must originate on its second sighting: {other:?}"),
    };
    assert_ne!(ida, idb);
    assert_eq!(e.snapshot_rows().len(), 2);
}

#[test]
fn configurable_match_threshold_controls_fold_vs_split() {
    // LUM-0056: the acoustic match cutoff is server/dashboard-tunable. Two
    // turns at cosine ~0.65 must FOLD into one cluster under a low threshold and
    // SPLIT into two under a high one — proving the managed value actually
    // reaches `assign_turn_acoustically` (not the compiled const).
    let a = vec![1.0f32, 0.0, 0.0, 0.0];
    let b = vec![0.65f32, 0.76, 0.0, 0.0]; // cosine(a,b) ≈ 0.65

    let low = SpeakerEngine::with_threshold("m-thr-low".into(), 0.50);
    let id_a = low.assign_turn_acoustically(&a).expect("a");
    let id_b = low.assign_turn_acoustically(&b).expect("b");
    assert_eq!(id_a, id_b, "0.65 >= 0.50 → same voice, one cluster");
    assert_eq!(low.snapshot_rows().len(), 1);

    let high = SpeakerEngine::with_threshold("m-thr-high".into(), 0.80);
    let id_a = high.assign_turn_acoustically(&a).expect("a");
    let id_b = high.assign_turn_acoustically(&b).expect("b");
    assert_ne!(id_a, id_b, "0.65 < 0.80 → distinct voices, two clusters");
    assert_eq!(high.snapshot_rows().len(), 2);
}

#[test]
fn match_threshold_is_clamped_to_sane_band() {
    // A bad managed value can't disable clustering. Below-floor and above-ceil
    // both clamp into [0.35, 0.90].
    let lo = SpeakerEngine::with_threshold("m-clamp-lo".into(), -1.0);
    let hi = SpeakerEngine::with_threshold("m-clamp-hi".into(), 9.0);
    // Two near-identical turns still fold even at the clamped ceiling.
    let a = vec![1.0f32, 0.0, 0.0, 0.0];
    let a2 = vec![0.99f32, 0.14, 0.0, 0.0]; // cosine ≈ 0.99
    assert_eq!(
        hi.assign_turn_acoustically(&a),
        hi.assign_turn_acoustically(&a2),
        "cosine 0.99 folds even at the 0.90 clamp ceiling",
    );
    // Orthogonal turns never fold even at the clamped floor.
    let x = vec![1.0f32, 0.0, 0.0, 0.0];
    let y = vec![0.0f32, 1.0, 0.0, 0.0];
    let ix = lo.assign_turn_acoustically(&x).expect("x");
    let iy = lo.assign_turn_acoustically(&y).expect("y");
    assert_ne!(
        ix, iy,
        "orthogonal turns stay distinct even at the 0.35 floor"
    );
}

#[test]
fn acoustic_first_clustering_rejects_empty_embeddings() {
    let e = engine();
    assert!(e.assign_turn_acoustically(&[]).is_none());
    assert!(e.assign_turn_acoustically(&[0.0, 0.0, 0.0, 0.0]).is_none());
}

#[test]
fn acoustic_first_cluster_can_be_named_by_the_library() {
    // A label-less acoustic cluster is still eligible for library naming.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    e.load_profile_names(vec![("vp-a".into(), "Alice".into())]);
    let a1 = e.assign_turn_acoustically(&voice_a()).expect("cluster");
    let _ = e.assign_turn_acoustically(&voice_a_take2()); // reach authority count
    let rec = e.apply_acoustic_recognition(&a1).expect("named");
    assert_eq!(rec.name, "Alice");
}

#[test]
fn acoustic_recognition_names_an_anonymous_cluster_vendor_agnostically() {
    // LUM-0064: on a vendor with no wire-echo (Soniox/EL), an anonymous cluster
    // whose centroid matches an enrolled voice is named from the acoustic model.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    e.load_profile_names(vec![("vp-a".into(), "Alice".into())]);
    let r = e.resolve_label("S1").expect("r");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());

    let rec = e
        .apply_acoustic_recognition(&r.cluster_id)
        .expect("recognized");
    assert_eq!(rec.name, "Alice");
    assert_eq!(rec.profile_id, "vp-a");
    let row = e.row_for_cluster(&r.cluster_id).expect("row");
    assert_eq!(row.name.as_deref(), Some("Alice"));
    assert_eq!(row.voice_profile_id.as_deref(), Some("vp-a"));
    assert_eq!(row.match_source, "voice_library");

    // Idempotent: a second attempt does not re-fire (already named).
    assert!(e.apply_acoustic_recognition(&r.cluster_id).is_none());
}

#[test]
fn acoustic_recognition_needs_a_seeded_name() {
    // A match with no display name can't be shown — stay anonymous.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    let r = e.resolve_label("S1").expect("r");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert!(e.apply_acoustic_recognition(&r.cluster_id).is_none());
}

#[test]
fn acoustic_recognition_stays_unknown_for_a_different_voice() {
    // A similar-but-different voice must NOT be given the enrolled name.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-a".into(), voice_b())]);
    e.load_profile_names(vec![("vp-a".into(), "Bob".into())]);
    let r = e.resolve_label("S1").expect("r");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert!(e.apply_acoustic_recognition(&r.cluster_id).is_none());
}

#[test]
fn acoustic_recognition_never_overrides_a_manual_cluster() {
    // The user renamed this speaker; acoustic recognition must not touch it.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    e.load_profile_names(vec![("vp-a".into(), "Alice".into())]);
    let r = e.resolve_label("S1").expect("r");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert!(e.rename(&r.cluster_id, "Carol"));
    assert!(e.apply_acoustic_recognition(&r.cluster_id).is_none());
    assert_eq!(
        e.row_for_cluster(&r.cluster_id).and_then(|r| r.name),
        Some("Carol".to_string())
    );
}

#[test]
fn acoustic_recognition_respects_one_profile_one_cluster() {
    // vp-a already lives on S1; S2 (also acoustically vp-a) must not become
    // a SECOND visible cluster for the same person. Originally this refused
    // the recognition — which froze vendor re-label splits (LUM-0070). Now
    // it heals: S2 merges into S1, and the invariant (one profile, one
    // cluster) still holds — via one cluster, not two.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    e.load_profile_names(vec![("vp-a".into(), "Alice".into())]);
    let r1 = e.resolve_label("S1").expect("r1");
    let _ = e.observe_turn_embedding("S1", &voice_a());
    let _ = e.observe_turn_embedding("S1", &voice_a_take2());
    assert!(e.apply_acoustic_recognition(&r1.cluster_id).is_some());

    let r2 = e.resolve_label("S2").expect("r2");
    let _ = e.observe_turn_embedding("S2", &voice_a());
    let _ = e.observe_turn_embedding("S2", &voice_a_take2());
    let rec = e.apply_acoustic_recognition(&r2.cluster_id).expect("heals");
    assert_eq!(rec.cluster_id, r1.cluster_id);
    assert!(rec.merged.is_some());
    // The invariant: exactly one cluster carries vp-a.
    assert_eq!(e.snapshot_rows().len(), 1);
    assert_eq!(
        e.row_for_cluster(&r1.cluster_id)
            .unwrap()
            .voice_profile_id
            .as_deref(),
        Some("vp-a")
    );
}

#[test]
fn acoustic_enrollment_claim_is_once_per_pair_per_session() {
    // DOUBLE-COUNT: rename then link (or repeat link) both call enrollment,
    // whose DB save is a count-weighted merge. Only the first claim per
    // (cluster, profile) may persist; repeats must be skipped.
    let e = engine();
    let r = e.resolve_label("S1").expect("r");
    assert!(e.claim_acoustic_enrollment(&r.cluster_id, "vp-alice"));
    // Repeat for the same pair — skipped.
    assert!(!e.claim_acoustic_enrollment(&r.cluster_id, "vp-alice"));
    // A DIFFERENT profile for the same cluster is a genuine new enrollment.
    assert!(e.claim_acoustic_enrollment(&r.cluster_id, "vp-bob"));
    // Empty ids never claim.
    assert!(!e.claim_acoustic_enrollment("", "vp-alice"));
    assert!(!e.claim_acoustic_enrollment(&r.cluster_id, "  "));
}

// ---------------------------------------------------------------------
// LUM-0193 — a brief participant must be discoverable from padded evidence
// ---------------------------------------------------------------------

/// A unit vector pointing mostly along `axis`, so two different axes give
/// embeddings with near-zero cosine — "clearly a different voice".
fn voice(axis: usize, jitter: f32) -> Vec<f32> {
    let mut v = vec![0.0f32; 8];
    v[axis] = 1.0;
    v[(axis + 1) % 8] = jitter;
    v
}

#[test]
fn padded_evidence_needs_a_second_sighting_before_it_becomes_a_person() {
    let e = engine();
    // An established voice, so the newcomer has something to be distinct from.
    assert!(e.assign_turn_acoustically(&voice(0, 0.05)).is_some());

    // First distinct padded turn is refused: one odd window is not a person.
    assert!(
        e.attribute_turn_to_known_voice(&voice(4, 0.05)).is_none(),
        "a single unmatched padded window must not invent a participant"
    );

    // The same voice again is corroboration no single window can fake.
    //
    // `voice(4, 0.9)` rather than `voice(4, 0.06)`: the latter sits at cosine
    // 0.99995 against the first sighting, which is not what a person saying two
    // different things looks like — measured, one reader against themselves
    // ranges 0.699..0.823, while stationary room tone ranges 0.968..0.984. A
    // second sighting that alike is a constant signal, and corroboration now
    // refuses it (LUM-0204). This pair sits at ~0.776, inside the human band.
    let created = e.attribute_turn_to_known_voice(&voice(4, 0.9));
    assert!(
        created.is_some(),
        "a distinct voice heard twice is a person, however briefly it spoke"
    );
    assert_eq!(e.snapshot_rows().len(), 2);
}

#[test]
fn padded_evidence_that_resembles_a_known_voice_never_originates() {
    let e = engine();
    let known = e
        .assign_turn_acoustically(&voice(0, 0.05))
        .expect("first voice");

    // Close to the established voice: ambiguous, not distinct. Repetition must
    // not launder it into a new participant.
    for _ in 0..4 {
        let assigned = e.attribute_turn_to_known_voice(&voice(0, 0.08));
        assert_eq!(
            assigned.as_deref(),
            Some(known.as_str()),
            "padded evidence resembling a known voice belongs to that voice"
        );
    }
    assert_eq!(
        e.snapshot_rows().len(),
        1,
        "no phantom participant appeared"
    );
}

// ---------------------------------------------------------------------
// Binding a turn to a cluster the segmentation model already chose
// (LUM-0206). Each of these was raised by an independent review of the
// change that introduced `attach_embedding_to_cluster`, and each failed
// against the first version of it.
// ---------------------------------------------------------------------

/// A vector pointing mostly along `axis`, with a little of `other` mixed in.
fn leaning(axis: usize, other: usize, mix: f32) -> Vec<f32> {
    let mut v = vec![0.0f32; 256];
    v[axis] = 1.0;
    v[other] = mix;
    v
}

#[test]
fn a_padded_turn_may_take_the_group_identity_but_never_teaches_it() {
    // LUM-0192's safety argument is that a padded window "costs at most one
    // mislabelled row and can never invent a participant" — it never
    // contemplated that window being folded into somebody's centroid. At
    // embedding_count = 1, which is a cluster's whole first window, the next
    // fold lands at weight one half and drags the voice half-way to a stranger
    // for the rest of the meeting.
    let e = engine();
    let owner = e
        .assign_turn_acoustically(&leaning(0, 1, 0.0))
        .expect("cluster");
    let before = e.embedding_for_cluster(&owner).expect("centroid");

    // The padded member is mostly the neighbour's voice.
    let bound = e.attach_embedding_to_cluster(&owner, &leaning(1, 0, 0.2), false);

    assert!(bound, "the row is still attributed to the group's speaker");
    let after = e.embedding_for_cluster(&owner).expect("centroid");
    assert_eq!(
        after.0, before.0,
        "a padded window must not move the centroid"
    );
    assert_eq!(
        after.1, before.1,
        "nor count as an observation — that alone would grant the cluster \
         authority and lower the bar for naming it from the voice library"
    );
}

#[test]
fn a_padded_turn_that_recognises_a_voice_does_not_teach_it_either() {
    // The hole the sibling test above left open. `attach_embedding_to_cluster`
    // has refused to fold borrowed audio since LUM-0206, but the *recognised*
    // side of the same decision went through `attribute_turn_to_known_voice`,
    // which folded every match. So a padded fragment was protected exactly when
    // the engine had no idea who it was, and folded the moment it resembled
    // somebody — the case where a wrong fold does real damage, because the voice
    // it resembles is the one it is about to be printed under.
    //
    // Measured here twice, with the guard mutated out and then restored, on the
    // fixture below (match cosine 0.7809): the fold moved centroid[0] 1.0000 ->
    // 0.9436 and centroid[1] 0.0000 -> 0.3310, cosine(before, after) 0.943628,
    // and pushed embedding_count 1 -> 2. With the guard in place all four are
    // unchanged and the cosine is 1.000000. That count of 2 is
    // `MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`, so one borrowed window also
    // bought the cluster the authority to be named from the voice library and to
    // veto a merge.
    let e = engine();
    let owner = e
        .assign_turn_acoustically(&leaning(0, 1, 0.0))
        .expect("cluster");
    let (before, count_before) = e.embedding_for_cluster(&owner).expect("centroid");

    // Above MIN_ACOUSTIC_COSINE_FOR_MATCH (0.40) so it recognises, but leaning
    // hard into a second axis — a window that is partly the neighbour.
    let padded = leaning(0, 1, 0.8);
    assert!(
        super::gates::cosine_similarity(&before, &padded)
            >= super::gates::MIN_ACOUSTIC_COSINE_FOR_MATCH,
        "fixture no longer matches, so it would prove nothing about teaching"
    );
    assert_eq!(
        e.attribute_turn_to_known_voice(&padded).as_deref(),
        Some(owner.as_str()),
        "recognition is the half that must keep working"
    );

    let (after, count_after) = e.embedding_for_cluster(&owner).expect("centroid");
    assert_eq!(after, before, "a padded window must not move the centroid");
    assert_eq!(count_after, count_before, "nor count as an observation");
}

#[test]
fn unpadded_acoustic_evidence_still_teaches_the_voice_it_matched() {
    // The other direction of the same change, because the cheap way to satisfy
    // the test above is to stop folding everywhere — which would leave every
    // centroid frozen at its first window and is how a voice stops being
    // recognised as it warms up. `assign_turn_acoustically` is the unpadded
    // caller and must still learn.
    let e = engine();
    let owner = e
        .assign_turn_acoustically(&leaning(0, 1, 0.0))
        .expect("cluster");
    let (before, count_before) = e.embedding_for_cluster(&owner).expect("centroid");

    assert_eq!(
        e.assign_turn_acoustically(&leaning(0, 1, 0.8)).as_deref(),
        Some(owner.as_str())
    );

    let (after, count_after) = e.embedding_for_cluster(&owner).expect("centroid");
    assert_eq!(
        count_after,
        count_before + 1,
        "the observation was recorded"
    );
    assert_ne!(after, before, "and it moved the centroid");
}

#[test]
fn an_unpadded_group_member_does_teach_the_cluster() {
    let e = engine();
    let owner = e
        .assign_turn_acoustically(&leaning(0, 1, 0.0))
        .expect("cluster");
    let (_, count_before) = e.embedding_for_cluster(&owner).expect("centroid");

    assert!(e.attach_embedding_to_cluster(&owner, &leaning(0, 1, 0.1), true));

    let (_, count_after) = e.embedding_for_cluster(&owner).expect("centroid");
    assert_eq!(
        count_after,
        count_before + 1,
        "the observation was recorded"
    );
}

#[test]
fn binding_refuses_what_the_caller_must_not_attribute() {
    let e = engine();
    let owner = e
        .assign_turn_acoustically(&leaning(0, 1, 0.0))
        .expect("cluster");

    // A cluster merged away on another thread between the group's decision and
    // this call. Returning true here would have the worker record a timeline
    // span pointing at a dead identity.
    assert!(
        !e.attach_embedding_to_cluster("no-such-cluster", &leaning(0, 1, 0.0), true),
        "an unknown cluster is not something to attribute a row to"
    );

    // `embed_turn_16k` rejects only a non-positive norm, so a NaN component
    // reaches here; before this path existed such a turn produced no span at
    // all, because `assign_turn_acoustically` returned None.
    assert!(
        !e.attach_embedding_to_cluster(&owner, &vec![f32::NAN; 256], true),
        "an unusable embedding is not an observation"
    );
    assert!(!e.attach_embedding_to_cluster(&owner, &[], false));
}

#[test]
fn a_mid_session_embedder_change_does_not_erase_what_a_cluster_learned() {
    // `observe_turn_embedding` already refuses this and keeps the centroid.
    // The first version of `attach_embedding_to_cluster` replaced it instead,
    // silently resetting the count to 1.
    let e = engine();
    let owner = e
        .assign_turn_acoustically(&leaning(0, 1, 0.0))
        .expect("cluster");
    assert!(e.attach_embedding_to_cluster(&owner, &leaning(0, 1, 0.1), true));
    let (kept, count) = e.embedding_for_cluster(&owner).expect("centroid");

    assert!(
        !e.attach_embedding_to_cluster(&owner, &vec![0.5f32; 128], true),
        "a different-width embedding wins nothing"
    );

    let (after, after_count) = e.embedding_for_cluster(&owner).expect("centroid");
    assert_eq!(after, kept, "the established centroid survives");
    assert_eq!(after_count, count, "and so does its evidence count");
}

fn synthetic_voice_embedding(mut seed: u64) -> Vec<f32> {
    let mut embedding = Vec::with_capacity(256);
    for _ in 0..256 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let unit = (seed as u32) as f32 / u32::MAX as f32;
        embedding.push(unit * 2.0 - 1.0);
    }
    l2_normalize(&mut embedding);
    embedding
}

/// Manual, deterministic microbenchmark for LUM-0055's exact matcher. Kept
/// ignored so normal unit-test latency is unaffected; run in release mode with
/// `--ignored --nocapture` to compare the same synthetic inputs across changes.
#[test]
#[ignore = "manual synthetic scale benchmark"]
fn voice_library_match_synthetic_scale() {
    for (library_size, decisions) in [(10, 20_000), (100, 2_000), (1_000, 200), (10_000, 20)] {
        let e = engine();
        let query = synthetic_voice_embedding(1);
        let cluster_id = e.resolve_label("S1").expect("cluster").cluster_id;
        let _ = e.observe_turn_embedding("S1", &query);
        let _ = e.observe_turn_embedding("S1", &query);

        let mut profiles = Vec::with_capacity(library_size);
        profiles.push(("profile-best".to_string(), query));
        profiles.extend((1..library_size).map(|index| {
            (
                format!("profile-{index}"),
                synthetic_voice_embedding(index as u64 + 1),
            )
        }));
        e.load_profile_embeddings(profiles);

        let clone_candidates = || {
            let st = e.read();
            st.profile_embeddings
                .iter()
                .map(|(profile_id, embedding)| (profile_id.clone(), embedding.clone()))
                .collect::<Vec<_>>()
        };
        let control_candidates = clone_candidates();
        assert_eq!(
            e.acoustic_library_match(&cluster_id, &control_candidates),
            e.seeded_acoustic_library_match(&cluster_id),
            "borrowed scan changed the exact verdict at {library_size} profiles"
        );
        for _ in 0..3 {
            let candidates = clone_candidates();
            std::hint::black_box(e.acoustic_library_match(&cluster_id, &candidates));
            std::hint::black_box(e.seeded_acoustic_library_match(&cluster_id));
        }
        let legacy_started = std::time::Instant::now();
        for _ in 0..decisions {
            let candidates = clone_candidates();
            std::hint::black_box(e.acoustic_library_match(&cluster_id, &candidates));
        }
        let legacy_elapsed = legacy_started.elapsed();

        let borrowed_started = std::time::Instant::now();
        for _ in 0..decisions {
            std::hint::black_box(e.seeded_acoustic_library_match(&cluster_id));
        }
        let borrowed_elapsed = borrowed_started.elapsed();
        println!(
            "voice_library_match profiles={library_size} decisions={decisions} legacy_clone_ns={} borrowed_ns={}",
            legacy_elapsed.as_nanos() / decisions as u128,
            borrowed_elapsed.as_nanos() / decisions as u128,
        );
    }
}

// ---------------------------------------------------------------------
// A settled automatic name is re-checked against later audio (LUM-0245)
// ---------------------------------------------------------------------

/// Drive one cluster the way the acoustic worker does: fold a turn embedding,
/// then give recognition a chance to act on the new centroid.
fn feed_turn(e: &SpeakerEngine, cluster_id: &str, emb: &[f32]) {
    assert!(e.attach_embedding_to_cluster(cluster_id, emb, true));
    let _ = e.apply_acoustic_recognition(cluster_id);
}

/// Reconstruct a historical mixed centroid saved before incoming guards existed.
/// Naming still runs normally; current attachment refusal is tested separately.
fn feed_historical_contaminated_turn(e: &SpeakerEngine, cluster_id: &str, emb: &[f32]) {
    {
        let mut st = e.write_assignment().unwrap();
        let c = st.clusters.get_mut(cluster_id).unwrap();
        if let Some(centroid) = c.embedding.as_mut() {
            count_weighted_fold(centroid, c.embedding_count, emb, 1);
            c.embedding_count += 1;
        } else {
            let mut embedding = emb.to_vec();
            l2_normalize(&mut embedding);
            c.embedding = Some(embedding);
            c.embedding_count = 1;
        }
    }
    let _ = e.apply_acoustic_recognition(cluster_id);
}

fn profile_of(e: &SpeakerEngine, cluster_id: &str) -> Option<String> {
    e.snapshot_rows()
        .into_iter()
        .find(|r| r.id == cluster_id)
        .and_then(|r| r.voice_profile_id)
}

#[test]
fn a_distinct_enrolled_voice_cannot_teach_the_previous_named_cluster() {
    let e = engine();
    let a = vec![1.0, 0.0, 0.0, 0.0];
    let c = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![
        ("profile-a".into(), a.clone()),
        ("profile-c".into(), c.clone()),
    ]);
    e.load_profile_names(vec![
        ("profile-a".into(), "Synthetic A".into()),
        ("profile-c".into(), "Synthetic C".into()),
    ]);
    let old = e.resolve_label("S1").unwrap().cluster_id;
    feed_turn(&e, &old, &a);
    feed_turn(&e, &old, &a);
    let before = e.read().clusters[&old].embedding.clone();
    let assigned = e.assign_turn_acoustically_corroborated(&c);
    assert_eq!(
        e.read().clusters[&old].embedding,
        before,
        "a different known voice must not contaminate the old centroid"
    );
    let AcousticAssignment::Originated(new) = assigned else {
        panic!("known distinct voice needs its own cluster: {assigned:?}")
    };
    assert_ne!(new, old);
    e.apply_acoustic_recognition(&new).unwrap();
    assert_eq!(profile_of(&e, &new).as_deref(), Some("profile-c"));
    assert_eq!(profile_of(&e, &old).as_deref(), Some("profile-a"));
}

#[test]
fn a_confident_enrolled_first_sighting_does_not_wait_for_another_utterance() {
    let e = engine();
    let voice = vec![1.0, 0.0, 0.0, 0.0];
    e.load_profile_embeddings(vec![("profile-a".into(), voice.clone())]);
    e.load_profile_names(vec![("profile-a".into(), "Synthetic A".into())]);
    let assigned = e.assign_turn_acoustically_corroborated(&voice);
    assert!(
        matches!(assigned, AcousticAssignment::Originated(_)),
        "a confident separate enrollment supplies corroboration: {assigned:?}"
    );
}

#[test]
fn incoming_library_evidence_preserves_ambiguity_negatives_and_padding_guards() {
    let voice = vec![1.0, 0.0, 0.0, 0.0];
    let ambiguous = engine();
    ambiguous.load_profile_embeddings(vec![
        ("a".into(), vec![0.8, 0.6, 0.0, 0.0]),
        ("b".into(), vec![0.8, -0.6, 0.0, 0.0]),
    ]);
    ambiguous.load_profile_names(vec![
        ("a".into(), "Synthetic A".into()),
        ("b".into(), "Synthetic B".into()),
    ]);
    assert!(matches!(
        ambiguous.assign_turn_acoustically_corroborated(&voice),
        AcousticAssignment::PendingFirstSighting
    ));
    let negative = engine();
    negative.load_profile_embeddings(vec![("a".into(), voice.clone())]);
    negative.load_profile_names(vec![("a".into(), "Synthetic A".into())]);
    negative.load_profile_negatives(vec![("a".into(), voice.clone())]);
    assert!(matches!(
        negative.assign_turn_acoustically_corroborated(&voice),
        AcousticAssignment::PendingFirstSighting
    ));
    let padded = engine();
    padded.load_profile_embeddings(vec![("a".into(), voice.clone())]);
    padded.load_profile_names(vec![("a".into(), "Synthetic A".into())]);
    assert_eq!(padded.attribute_turn_to_known_voice(&voice), None);
    assert_eq!(padded.snapshot_rows().len(), 0);
}

#[test]
fn conflicting_library_evidence_refuses_direct_binding_even_without_teaching() {
    let e = engine();
    let a = vec![1.0, 0.0, 0.0, 0.0];
    let c = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![("a".into(), a.clone()), ("c".into(), c.clone())]);
    e.load_profile_names(vec![
        ("a".into(), "Synthetic A".into()),
        ("c".into(), "Synthetic C".into()),
    ]);
    let old = e.resolve_label("S1").unwrap().cluster_id;
    feed_turn(&e, &old, &a);
    feed_turn(&e, &old, &a);
    let before = e.read().clusters[&old].embedding.clone();
    assert!(!e.attach_embedding_to_cluster(&old, &c, false));
    assert!(!e.attach_embedding_to_cluster(&old, &c, true));
    assert!(!e.attach_embedding_to_cluster(&old, &[0.0, 0.0, 1.0, 0.0], false));
    assert_eq!(e.read().clusters[&old].embedding, before);
    assert_eq!(profile_of(&e, &old).as_deref(), Some("a"));
}

#[test]
fn settled_auto_name_yields_to_a_decisive_library_challenger() {
    let e = engine();
    let first_voice = vec![1.0, 0.0, 0.0, 0.0];
    let later_voice = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![
        ("profile-a".into(), first_voice.clone()),
        ("profile-b".into(), later_voice.clone()),
    ]);
    e.load_profile_names(vec![
        ("profile-a".into(), "Test voice A".into()),
        ("profile-b".into(), "Test voice B".into()),
    ]);
    let cluster = e.resolve_label("S1").expect("resolved").cluster_id;
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    assert_eq!(profile_of(&e, &cluster).as_deref(), Some("profile-a"));
    assert!(!e.acoustic_match_is_below_authority(&cluster));

    for _ in 0..30 {
        feed_historical_contaminated_turn(&e, &cluster, &later_voice);
    }
    assert!(matches!(
        e.seeded_acoustic_library_match(&cluster),
        LibraryMatchVerdict::Match { profile_id, .. } if profile_id == "profile-b"
    ));
    assert_eq!(
        profile_of(&e, &cluster).as_deref(),
        Some("profile-b"),
        "a decisive later match must correct an automatic name even when the old profile remains moderately similar"
    );
}

#[test]
fn settled_auto_name_keeps_supported_identity_when_library_is_ambiguous() {
    let e = engine();
    let first_voice = vec![1.0, 0.0, 0.0, 0.0];
    let rival = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![
        ("profile-a".into(), first_voice.clone()),
        ("profile-b".into(), rival),
    ]);
    e.load_profile_names(vec![
        ("profile-a".into(), "Test voice A".into()),
        ("profile-b".into(), "Test voice B".into()),
    ]);
    let cluster = e.resolve_label("S1").expect("resolved").cluster_id;
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    for _ in 0..30 {
        feed_historical_contaminated_turn(&e, &cluster, &[0.88, 0.475, 0.0, 0.0]);
    }
    assert!(matches!(
        e.seeded_acoustic_library_match(&cluster),
        LibraryMatchVerdict::Unknown
    ));
    assert_eq!(profile_of(&e, &cluster).as_deref(), Some("profile-a"));
}

#[test]
fn settled_manual_identity_ignores_a_decisive_library_challenger() {
    let e = engine();
    let first_voice = vec![1.0, 0.0, 0.0, 0.0];
    let rival = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![
        ("profile-a".into(), first_voice.clone()),
        ("profile-b".into(), rival.clone()),
    ]);
    e.load_profile_names(vec![
        ("profile-a".into(), "Test voice A".into()),
        ("profile-b".into(), "Test voice B".into()),
    ]);
    let cluster = e.resolve_label("S1").expect("resolved").cluster_id;
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    assert!(e.link_profile(&cluster, "profile-a"));
    assert!(e.rename(&cluster, "Manually chosen voice"));
    for _ in 0..30 {
        feed_historical_contaminated_turn(&e, &cluster, &rival);
    }
    assert!(
        matches!(e.seeded_acoustic_library_match(&cluster), LibraryMatchVerdict::Match { profile_id, .. } if profile_id == "profile-b")
    );
    assert_eq!(profile_of(&e, &cluster).as_deref(), Some("profile-a"));
}

#[test]
fn settled_auto_name_does_not_accept_a_negatively_corrected_challenger() {
    let e = engine();
    let first_voice = vec![1.0, 0.0, 0.0, 0.0];
    let rival = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![
        ("profile-a".into(), first_voice.clone()),
        ("profile-b".into(), rival.clone()),
    ]);
    e.load_profile_names(vec![
        ("profile-a".into(), "Test voice A".into()),
        ("profile-b".into(), "Test voice B".into()),
    ]);
    let cluster = e.resolve_label("S1").expect("resolved").cluster_id;
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    e.load_profile_negatives(vec![("profile-b".into(), rival.clone())]);
    for _ in 0..30 {
        feed_historical_contaminated_turn(&e, &cluster, &rival);
    }
    assert!(matches!(
        e.seeded_acoustic_library_match(&cluster),
        LibraryMatchVerdict::Unknown
    ));
    assert_eq!(profile_of(&e, &cluster).as_deref(), Some("profile-a"));
}

#[test]
fn settled_auto_name_stays_on_the_existing_duplicate_profile() {
    let e = engine();
    let first_voice = vec![1.0, 0.0, 0.0, 0.0];
    let duplicate = vec![0.99, 0.141, 0.0, 0.0];
    e.load_profile_embeddings(vec![
        ("profile-a".into(), first_voice.clone()),
        ("profile-copy".into(), duplicate.clone()),
    ]);
    e.load_profile_names(vec![
        ("profile-a".into(), "Test voice A".into()),
        ("profile-copy".into(), "Duplicate test voice".into()),
    ]);
    let cluster = e.resolve_label("S1").expect("resolved").cluster_id;
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    assert_eq!(profile_of(&e, &cluster).as_deref(), Some("profile-a"));
    for _ in 0..30 {
        feed_historical_contaminated_turn(&e, &cluster, &duplicate);
    }
    assert_eq!(profile_of(&e, &cluster).as_deref(), Some("profile-a"));
}

#[test]
fn settled_challenger_abstains_when_a_manual_partition_forbids_the_merge() {
    let e = engine();
    let first_voice = vec![1.0, 0.0, 0.0, 0.0];
    let rival = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![
        ("profile-a".into(), first_voice.clone()),
        ("profile-b".into(), rival.clone()),
    ]);
    e.load_profile_names(vec![
        ("profile-a".into(), "Test voice A".into()),
        ("profile-b".into(), "Test voice B".into()),
    ]);
    let cluster = e.resolve_label("S1").expect("resolved").cluster_id;
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    feed_historical_contaminated_turn(&e, &cluster, &first_voice);
    assert!(e.register_manual_cluster("held-b", "M1", Some("Test voice B"), Some("profile-b")));
    assert!(e.route_label_to_cluster("S1", "held-b"));
    for _ in 0..30 {
        feed_historical_contaminated_turn(&e, &cluster, &rival);
    }
    assert_eq!(
        profile_of(&e, &cluster),
        None,
        "reject a refuted name without overriding a manual partition"
    );
    assert_eq!(profile_of(&e, "held-b").as_deref(), Some("profile-b"));
    assert!(e.contains_cluster(&cluster));
    assert!(e.contains_cluster("held-b"));
}

#[test]
fn a_settled_auto_name_is_withdrawn_once_the_audio_refutes_it() {
    // The defect this pins, measured across a five-meeting field replay: three
    // automatic names survived to the end of a meeting while their cluster's
    // own centroid scored 0.361, 0.158 and 0.043 against the profile they
    // carried. `eligible_for_acoustic_naming` re-checks only Anonymous and
    // still-thin Auto clusters, so once a name reached authority no amount of
    // contradicting audio could move it.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    e.load_profile_names(vec![("vp-a".into(), "Ada".into())]);
    let cluster = e.resolve_label("S1").expect("resolved").cluster_id;

    // Two agreeing turns of voice A: named at authority, so it is settled —
    // NOT the still-thin below-authority case LUM-0231 already handled.
    feed_historical_contaminated_turn(&e, &cluster, &voice_a());
    feed_historical_contaminated_turn(&e, &cluster, &voice_a_take2());
    assert_eq!(profile_of(&e, &cluster).as_deref(), Some("vp-a"));
    assert!(
        !e.acoustic_match_is_below_authority(&cluster),
        "the name must be settled for this test to mean anything"
    );

    // Now the cluster keeps collecting a DIFFERENT voice. The centroid walks
    // away from voice A; the name must not walk with it.
    for _ in 0..8 {
        feed_historical_contaminated_turn(&e, &cluster, &voice_b());
    }
    assert_eq!(
        profile_of(&e, &cluster),
        None,
        "a name its own audio no longer supports must be withdrawn"
    );
}

#[test]
fn a_supported_name_survives_and_a_manual_one_is_never_touched() {
    // Retention: more of the SAME voice must never cost a cluster its name.
    let steady = engine();
    steady.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    steady.load_profile_names(vec![("vp-a".into(), "Ada".into())]);
    let c = steady.resolve_label("S1").expect("r").cluster_id;
    feed_historical_contaminated_turn(&steady, &c, &voice_a());
    feed_historical_contaminated_turn(&steady, &c, &voice_a_take2());
    for _ in 0..12 {
        feed_historical_contaminated_turn(&steady, &c, &voice_a());
    }
    assert_eq!(profile_of(&steady, &c).as_deref(), Some("vp-a"));

    // A user assertion is terminal: even audio that flatly contradicts it is
    // not grounds for the engine to overrule the person who typed the name.
    let manual = engine();
    manual.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    manual.load_profile_names(vec![("vp-a".into(), "Ada".into())]);
    let m = manual.resolve_label("S1").expect("r").cluster_id;
    feed_historical_contaminated_turn(&manual, &m, &voice_a());
    assert!(manual.link_profile(&m, "vp-a"));
    assert!(manual.rename(&m, "Ada"));
    for _ in 0..12 {
        feed_historical_contaminated_turn(&manual, &m, &voice_b());
    }
    assert_eq!(
        profile_of(&manual, &m).as_deref(),
        Some("vp-a"),
        "a manual identity must survive any acoustic disagreement"
    );
}

#[test]
fn re_checking_waits_for_materially_new_evidence() {
    // Without a growth milestone the check would run on every single turn, and
    // a centroid wobbling near the retention floor would flip the name back
    // and forth in front of the reader. One turn after the name settles is not
    // enough new evidence to overturn it.
    let e = engine();
    e.load_profile_embeddings(vec![("vp-a".into(), voice_a())]);
    e.load_profile_names(vec![("vp-a".into(), "Ada".into())]);
    let c = e.resolve_label("S1").expect("r").cluster_id;
    feed_historical_contaminated_turn(&e, &c, &voice_a());
    feed_historical_contaminated_turn(&e, &c, &voice_a_take2());
    assert_eq!(profile_of(&e, &c).as_deref(), Some("vp-a"));
    // One contradicting turn: the centroid is still overwhelmingly voice A,
    // and the name stays.
    feed_historical_contaminated_turn(&e, &c, &voice_b());
    assert_eq!(profile_of(&e, &c).as_deref(), Some("vp-a"));
}

// ---------------------------------------------------------------------
// A thin fragment rejoins the voice it belongs to (LUM-0245)
// ---------------------------------------------------------------------

/// Near-voice-A: cosine ≈ 0.97 to A, ≈ 0.22 to B.
fn fragment_of_a() -> Vec<f32> {
    vec![0.9, 0.2, 0.1, 0.0]
}
/// Exactly between A and B: cosine ≈ 0.71 to each, so no decisive preference.
fn fragment_between_a_and_b() -> Vec<f32> {
    vec![
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        0.0,
    ]
}

fn established(e: &SpeakerEngine, label: &str, voice: &[f32]) -> String {
    let id = e.resolve_label(label).expect("resolved").cluster_id;
    for _ in 0..gates::MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z {
        assert!(e.attach_embedding_to_cluster(&id, voice, true));
    }
    id
}

fn thin(e: &SpeakerEngine, label: &str, voice: &[f32]) -> String {
    let id = e.resolve_label(label).expect("resolved").cluster_id;
    assert!(e.attach_embedding_to_cluster(&id, voice, true));
    id
}

fn cluster_ids(e: &SpeakerEngine) -> Vec<String> {
    e.snapshot_rows().into_iter().map(|r| r.id).collect()
}

#[test]
fn a_thin_fragment_rejoins_the_room_voice_it_decisively_resembles() {
    // The defect: a fragment belonging to somebody NOT in the voice library
    // had no path back to them, so it lived out the meeting as its own
    // "Speaker N". Measured on one field recording, 23 of 32 speaker
    // rows were fragments carrying between 1 and 8 rows each.
    let e = engine();
    let a = established(&e, "S1", &voice_a());
    let b = established(&e, "S2", &voice_b());
    let fragment = thin(&e, "S3", &fragment_of_a());

    assert!(
        !e.consolidate_local_first().is_empty(),
        "expected an absorption"
    );
    let ids = cluster_ids(&e);
    assert!(
        !ids.contains(&fragment),
        "the fragment must no longer be its own speaker"
    );
    assert!(
        ids.contains(&a) && ids.contains(&b),
        "both real voices survive"
    );
}

#[test]
fn a_fragment_that_prefers_nobody_decisively_is_left_alone() {
    // Unknown-over-wrong-name (LUM-0230): a fragment sitting between two
    // voices must stay unattributed rather than be assigned by coin flip.
    let e = engine();
    let _a = established(&e, "S1", &voice_a());
    let _b = established(&e, "S2", &voice_b());
    let fragment = thin(&e, "S3", &fragment_between_a_and_b());

    assert!(e.consolidate_local_first().is_empty());
    assert!(cluster_ids(&e).contains(&fragment));
}

#[test]
fn a_well_evidenced_voice_is_never_absorbed() {
    // The exact failure that made symmetric consolidation a no-op: on a
    // labelled reader replay, 15 readers collapsed into 13. Every one of them
    // was well-evidenced, and this pass can only ever absorb a thin cluster —
    // so however alike two established voices are, neither disappears.
    let e = engine();
    let a = established(&e, "S1", &voice_a());
    let b = established(&e, "S2", &voice_b());
    // A third established voice that looks a great deal like A.
    let lookalike = established(&e, "S3", &fragment_of_a());

    assert!(e.consolidate_local_first().is_empty());
    let ids = cluster_ids(&e);
    for id in [&a, &b, &lookalike] {
        assert!(ids.contains(id), "every established voice survives");
    }
}

#[test]
fn absorption_needs_a_runner_up_and_never_overrules_a_person() {
    // One established voice means there is no runner-up, so "decisively
    // prefers this one" cannot be evidenced — everything would simply fold
    // into whoever spoke most.
    let lonely = engine();
    let _a = established(&lonely, "S1", &voice_a());
    let fragment = thin(&lonely, "S2", &fragment_of_a());
    assert!(lonely.consolidate_local_first().is_empty());
    assert!(cluster_ids(&lonely).contains(&fragment));

    // A fragment somebody has already named is theirs, however it scores.
    let named = engine();
    let _a = established(&named, "S1", &voice_a());
    let _b = established(&named, "S2", &voice_b());
    let mine = thin(&named, "S3", &fragment_of_a());
    assert!(named.rename(&mine, "Ada"));
    assert!(named.consolidate_local_first().is_empty());
    assert!(cluster_ids(&named).contains(&mine));
}

#[test]
fn incoming_guard_rejects_negative_for_the_incumbent_without_a_library_winner() {
    let e = engine();
    let a = vec![1.0, 0.0, 0.0, 0.0];
    let rejected = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![("a".into(), a.clone())]);
    let id = e.resolve_label("S1").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&id, &a, true));
    assert!(e.link_profile(&id, "a"));
    e.load_profile_negatives(vec![("a".into(), rejected.clone())]);
    let before = e.embedding_for_cluster(&id);
    assert!(!e.attach_embedding_to_cluster(&id, &rejected, true));
    assert_eq!(e.embedding_for_cluster(&id), before);
    assert!(e.bind_borrowed_sibling(&id));
    assert_eq!(e.embedding_for_cluster(&id), before);
}

#[test]
fn incoming_guard_protects_unnamed_enrolled_centroids() {
    let e = engine();
    let a = vec![1.0, 0.0, 0.0, 0.0];
    let c = vec![0.6, 0.8, 0.0, 0.0];
    e.load_profile_embeddings(vec![("a".into(), a.clone()), ("c".into(), c.clone())]);
    let id = e.resolve_label("S1").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&id, &a, true));
    assert_eq!(profile_of(&e, &id), None);
    let before = e.embedding_for_cluster(&id);
    let assigned = e.assign_turn_acoustically_corroborated(&c);
    assert!(matches!(assigned, AcousticAssignment::Originated(new) if new != id));
    assert_eq!(e.embedding_for_cluster(&id), before);
}

#[test]
fn incoming_cannot_link_exclusion_precedes_centroid_mutation_without_library() {
    let e = engine();
    let a = vec![1.0, 0.0, 0.0, 0.0];
    let c = vec![0.6, 0.8, 0.0, 0.0];
    let id = e.resolve_label("S1").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&id, &a, true));
    let before = e.embedding_for_cluster(&id);
    assert!(matches!(
        e.assign_corroborated_excluding(&c, &[id.as_str()]),
        AcousticAssignment::PendingFirstSighting
    ));
    assert_eq!(e.embedding_for_cluster(&id), before);
}

fn boundary_voice(x: f32, y: f32) -> Vec<f32> {
    let mut v = vec![0.0; 256];
    v[0] = x;
    v[1] = y;
    l2_normalize(&mut v);
    v
}

fn boundary_input(v: &[f32]) -> Option<BoundaryEmbeddingInput> {
    Some(BoundaryEmbeddingInput {
        embedding: FixedBoundaryEmbedding::from_slice(v).unwrap(),
        padded: false,
    })
}

fn seed_boundary_library(e: &SpeakerEngine) -> (Vec<f32>, Vec<f32>) {
    let a = boundary_voice(1.0, 0.0);
    let c = boundary_voice(0.6, 0.8);
    e.load_profile_embeddings(vec![("a".into(), a.clone()), ("c".into(), c.clone())]);
    e.load_profile_names(vec![
        ("a".into(), "Synthetic A".into()),
        ("c".into(), "Synthetic C".into()),
    ]);
    (a, c)
}

#[test]
fn incoming_boundary_guards_unnamed_centroids_and_new_first_input_candidates() {
    for established in [false, true] {
        let e = engine();
        let (a, c) = seed_boundary_library(&e);
        let id = established.then(|| {
            let id = e.resolve_label("S1").unwrap().cluster_id;
            assert!(e.attach_embedding_to_cluster(&id, &a, true));
            id
        });
        let plan = e
            .plan_local_boundary_assignments(
                [boundary_input(&a), boundary_input(&c)],
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap();
        let ids = plan.result_cluster_ids();
        assert_ne!(ids[0], ids[1]);
        if let Some(id) = id {
            assert_eq!(ids[0].unwrap().as_str(), id);
        }
        let mut sealed = e.prepare_local_boundary_commit(plan).unwrap();
        sealed.apply_prevalidated();
        drop(sealed);
        assert_eq!(e.snapshot_rows().len(), 2);
    }
}

#[test]
fn incoming_boundary_second_input_rechecks_the_first_inputs_folded_centroid() {
    let e = engine();
    let (a, c) = seed_boundary_library(&e);
    let midpoint = boundary_voice(0.8944272, 0.4472136);
    let id = e.resolve_label("S1").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&id, &midpoint, true));
    let plan = e
        .plan_local_boundary_assignments(
            [boundary_input(&a), boundary_input(&c)],
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
    let ids = plan.result_cluster_ids();
    assert_eq!(ids[0].unwrap().as_str(), id);
    assert_ne!(
        ids[0], ids[1],
        "input two must see the decisive A centroid produced by input one"
    );
}

#[test]
fn incoming_boundary_same_new_voice_updates_its_insert_instead_of_missing_replacement() {
    let e = engine();
    let (a, _) = seed_boundary_library(&e);
    let plan = e
        .plan_local_boundary_assignments(
            [boundary_input(&a), boundary_input(&a)],
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
    let ids = plan.result_cluster_ids();
    assert_eq!(ids[0], ids[1]);
    let mut sealed = e.prepare_local_boundary_commit(plan).unwrap();
    sealed.apply_prevalidated();
    drop(sealed);
    assert_eq!(
        e.embedding_for_cluster(ids[0].unwrap().as_str()).unwrap().1,
        2
    );
}

#[test]
fn incoming_boundary_uses_next_eligible_candidate_without_mutating_rejected_nearest() {
    let e = engine();
    let (a, c) = seed_boundary_library(&e);
    let wrong = e.resolve_label("S1").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&wrong, &c, true));
    assert!(e.link_profile(&wrong, "a"));
    let right = e.resolve_label("S2").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&right, &boundary_voice(0.5, 0.866), true));
    let before = e.embedding_for_cluster(&wrong);
    let plan = e
        .plan_local_boundary_assignments(
            [boundary_input(&c), None],
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(plan.result_cluster_ids()[0].unwrap().as_str(), right);
    let mut sealed = e.prepare_local_boundary_commit(plan).unwrap();
    sealed.apply_prevalidated();
    drop(sealed);
    assert_eq!(e.embedding_for_cluster(&wrong), before);
    assert!(!e.attach_embedding_to_cluster(&wrong, &c, true));
    let _ = a;
}

#[test]
fn incoming_boundary_library_and_identity_changes_stale_but_names_do_not() {
    for change in 0..6 {
        let e = engine();
        let (a, c) = seed_boundary_library(&e);
        let id = e.resolve_label("S1").unwrap().cluster_id;
        assert!(e.attach_embedding_to_cluster(&id, &a, true));
        let plan = e
            .plan_local_boundary_assignments(
                [boundary_input(&a), None],
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap();
        match change {
            0 => e.load_profile_embeddings(vec![("a".into(), c.clone())]),
            1 => e.load_profile_negatives(vec![("a".into(), a.clone())]),
            2 => {
                assert!(e.link_profile(&id, "a"));
            }
            3 => {
                e.apply_acoustic_recognition(&id).unwrap();
            }
            4 => {
                assert!(e.rename(&id, "Chosen display name"));
            }
            _ => e.load_profile_names(vec![("a".into(), "Renamed profile".into())]),
        }
        let result = e.prepare_local_boundary_commit(plan);
        if change < 4 {
            assert!(
                matches!(result, Err(BoundaryCommitError::Stale)),
                "change {change}"
            );
        } else {
            assert!(
                result.is_ok(),
                "names are not acoustic dependencies: {change}"
            );
        }
    }
    let e = engine();
    let (a, _) = seed_boundary_library(&e);
    let id = e.resolve_label("S1").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&id, &a, true));
    assert!(e.link_profile(&id, "a"));
    let plan = e
        .plan_local_boundary_assignments(
            [boundary_input(&a), None],
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
    assert!(e.link_profile(&id, "a"));
    assert!(e.prepare_local_boundary_commit(plan).is_ok());
}

#[test]
fn incoming_boundary_nonempty_library_has_zero_read_lock_allocations_and_bounded_work() {
    let e = engine();
    let (a, c) = seed_boundary_library(&e);
    let id = e.resolve_label("S1").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&id, &a, true));
    let (result, metrics) =
        crate::live_transcript_buffer::boundary_planner_test_metrics::measure(|| {
            e.plan_local_boundary_assignments(
                [boundary_input(&a), boundary_input(&c)],
                &std::sync::atomic::AtomicBool::new(false),
            )
        });
    let plan = result.unwrap();
    assert!(plan.primitive_visits <= 800_000);
    assert_eq!(metrics.engine_lock_allocations, 0);
    assert_eq!(metrics.engine_lock_deallocations, 0);
    assert!(plan.owned_bytes >= MAX_BOUNDARY_LIBRARY_SCRATCH_BYTES);
}

#[test]
fn incoming_boundary_sparse_library_refuses_before_unbounded_traversal() {
    let e = engine();
    let (a, _) = seed_boundary_library(&e);
    {
        let mut st = e.write_library().unwrap();
        st.profile_embeddings.reserve(1_000_000);
    }
    let before = e.snapshot_rows();
    assert!(matches!(
        e.plan_local_boundary_assignments(
            [boundary_input(&a), None],
            &std::sync::atomic::AtomicBool::new(false)
        ),
        Err(BoundaryPlanError::OverCapacity)
    ));
    assert_eq!(e.snapshot_rows().len(), before.len());
}

#[test]
fn incoming_boundary_revision_exhaustion_refuses_without_library_or_cluster_mutation() {
    let e = engine();
    let (a, _) = seed_boundary_library(&e);
    let plan = e
        .plan_local_boundary_assignments(
            [boundary_input(&a), None],
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
    {
        let mut st = e.state_write_lock();
        st.library_identity_epoch = u64::MAX;
    }
    let before = e.profile_count();
    e.load_profile_embeddings(vec![("new".into(), a)]);
    assert_eq!(e.profile_count(), before);
    assert!(matches!(
        e.prepare_local_boundary_commit(plan),
        Err(BoundaryCommitError::Stale) | Err(BoundaryCommitError::Exhausted)
    ));
    assert!(e.snapshot_rows().is_empty());
}

#[test]
fn incoming_label_fallback_withholds_conflicting_audio_then_forks_without_teaching() {
    let e = engine();
    let (a, c) = seed_boundary_library(&e);
    let id = e.resolve_label("S1").unwrap().cluster_id;
    e.observe_turn_embedding("S1", &a).unwrap();
    let before = e.embedding_for_cluster(&id);
    assert!(e.observe_turn_embedding("S1", &c).is_none());
    assert_eq!(e.embedding_for_cluster(&id), before);
    let new = e.observe_turn_embedding("S1", &c).unwrap();
    assert!(new.forked);
    assert_ne!(new.cluster_id, id);
    assert_eq!(e.embedding_for_cluster(&id), before);
    assert!(e.link_profile(&id, "a"));
    assert!(e.route_label_to_cluster("S1", &id));
    assert!(e.observe_turn_embedding("S1", &c).is_none());
    assert_eq!(e.embedding_for_cluster(&id), before);
}

#[test]
fn incoming_library_boundary_distinctness_preserves_duplicates_manual_and_negative_controls() {
    let e = engine();
    let (a, c) = seed_boundary_library(&e);
    let first = e.resolve_label("S1").unwrap().cluster_id;
    let second = e.resolve_label("S2").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&first, &a, true));
    assert!(e.attach_embedding_to_cluster(&second, &c, true));
    let mut visits = 0;
    assert!(e.trusted_distinct_library_profiles(&first, &second, &mut visits));
    assert!(visits > 0);
    e.load_profile_negatives(vec![("c".into(), c.clone())]);
    assert!(!e.trusted_distinct_library_profiles(&first, &second, &mut visits));
    let e = engine();
    let (a, c) = seed_boundary_library(&e);
    let first = e.resolve_label("S1").unwrap().cluster_id;
    let second = e.resolve_label("S2").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&first, &a, true));
    assert!(e.attach_embedding_to_cluster(&second, &c, true));
    assert!(e.link_profile(&first, "a"));
    assert!(!e.trusted_distinct_library_profiles(&first, &second, &mut visits));
    let duplicate = boundary_voice(0.99, 0.141);
    let e = engine();
    e.load_profile_embeddings(vec![
        ("a".into(), a.clone()),
        ("copy".into(), duplicate.clone()),
    ]);
    let first = e.resolve_label("S1").unwrap().cluster_id;
    let second = e.resolve_label("S2").unwrap().cluster_id;
    assert!(e.attach_embedding_to_cluster(&first, &a, true));
    assert!(e.attach_embedding_to_cluster(&second, &duplicate, true));
    assert!(!e.trusted_distinct_library_profiles(&first, &second, &mut visits));
}

#[test]
fn incoming_boundary_cancellation_or_library_change_between_guard_phases_is_atomic() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for invalidate_library in [false, true] {
        let e = engine();
        let (a, c) = seed_boundary_library(&e);
        let id = e.resolve_label("S1").unwrap().cluster_id;
        assert!(e.attach_embedding_to_cluster(&id, &a, true));
        let before = e.embedding_for_cluster(&id);
        let projection = e.snapshot_local_boundary_candidates().unwrap();
        let cancelled = AtomicBool::new(false);
        let mut calls = 0;
        let result = SpeakerEngine::plan_local_boundary_assignments_from_projection(
            projection,
            e.match_threshold,
            [boundary_input(&a), boundary_input(&c)],
            &cancelled,
            &mut |assignment, library, candidates, input, visits| {
                let result = e.boundary_library_eligibility(
                    assignment, library, candidates, input, visits, &cancelled,
                );
                calls += 1;
                if calls == 1 {
                    if invalidate_library {
                        e.load_profile_negatives(vec![("c".into(), c.clone())]);
                    } else {
                        cancelled.store(true, Ordering::Release);
                    }
                }
                result
            },
        );
        assert!(matches!(
            result,
            Err(BoundaryPlanError::Cancelled) | Err(BoundaryPlanError::RevisionExhausted)
        ));
        assert_eq!(e.embedding_for_cluster(&id), before);
        assert_eq!(e.snapshot_rows().len(), 1);
    }
}

#[test]
fn incoming_boundary_rejects_oversized_borrowed_library_and_link_keys_without_truncation() {
    for linked in [false, true] {
        let e = engine();
        let (a, _) = seed_boundary_library(&e);
        let long = "x".repeat(MAX_ENGINE_KEY_BYTES + 1);
        let id = e.resolve_label("S1").unwrap().cluster_id;
        assert!(e.attach_embedding_to_cluster(&id, &a, true));
        if linked {
            assert!(e.link_profile(&id, &long));
        } else {
            e.load_profile_embeddings(vec![(long.clone(), a.clone())]);
        }
        let count = e.profile_count();
        let before = e.embedding_for_cluster(&id);
        assert!(matches!(
            e.plan_local_boundary_assignments(
                [boundary_input(&a), None],
                &std::sync::atomic::AtomicBool::new(false)
            ),
            Err(BoundaryPlanError::OverCapacity)
        ));
        assert_eq!(e.profile_count(), count);
        assert_eq!(e.embedding_for_cluster(&id), before);
        if linked {
            assert_eq!(profile_of(&e, &id).as_deref(), Some(long.as_str()));
        }
    }
}
