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

// ── Acoustic speaker matching (LUM-0055) ─────────────────────────────────────
//
// The gates above match on opaque vendor identifier STRINGS (Jaccard set
// overlap), which caps speaker quality at the vendor's label quality and is the
// root cause of the merge (D-SPK-1) and wrong-library-label (D-SPK-2) defects.
// These functions add a real acoustic authority: a local speaker embedding
// (open pyannote.audio / ECAPA, computed in the Python sidecar) compared by
// cosine similarity, with a precision-first confidence gate. The vendor-string
// Jaccard match becomes a cheap prior; a below-threshold or thin-margin
// acoustic match resolves to `Unknown` — never a guessed name.

/// Minimum cosine similarity for two embeddings to be the same physical voice.
/// Calibrated for the shipped **WeSpeaker ResNet34-LM** embedder (LUM-0067):
/// its same-speaker cosine sits ~0.45–0.55 and drifts lower on short turns, so
/// the DER bakeoff (`docs/audits/speaker-diarization-der-findings-2026-07-10.md`,
/// LUM-0056) measured the label-free optimum at ~0.45–0.50 and recommended 0.45
/// as the default. The prior 0.70 was tuned for the old CAM++ model and, after
/// the ResNet34 swap, gated the ENTIRE acoustic layer off — assignment,
/// recognition, consolidation, and the vendor-relabel heal all silently no-op'd
/// on real audio (field regressions LUM-0069/0070: one voice never re-matched
/// itself, so every vendor re-label became a permanent new "Speaker N").
/// Server/dashboard-tunable per plan via `acousticMatchThreshold`; this is the
/// fallback when managed config is unset.
///
/// **0.45 → 0.40, 2026-08-07 (LUM-0209).** 0.45 was below the project's own
/// accuracy floor on meeting audio and nobody knew, because the release gate
/// asserted the best score anywhere in a threshold sweep rather than the score
/// here. Measured on the real harness, four real participants in AMI ES2004a:
///
/// | thresh | clusters | B³-F1 | DER%  |
/// |--------|----------|-------|-------|
/// | 0.40   | 6        | 0.905 | 27.65 |
/// | 0.45   | 7        | 0.876 | 28.79 |
/// | 0.50   | 8        | 0.894 | 29.16 |
/// | 0.55   | 9        | 0.864 | 30.06 |
///
/// The floor is 0.90. **0.40 is the only value in the sweep that clears both
/// published floors** (LibriSpeech-20 wants ≥0.93 / ≤20% DER and gets
/// 0.944 / 17.94%).
///
/// It costs the reader control nothing: on LibriSpeech-20, 0.40 and 0.45 score
/// *identically* — 18 clusters, F1 0.944, DER 17.94% — so this move is free
/// there and buys one fewer phantom participant on meeting audio.
///
/// Two things it is honest to write down. 0.50 is better on clean read speech
/// (exactly 20 clusters for 20 readers, F1 0.967) and fails AMI at 0.894, so
/// this is a choice to optimise the condition the product actually records —
/// a meeting — over the control. And the plan value was 0.55, chosen because a
/// labelled reader replay showed merging at 0.50; that measurement could see
/// merging ("15 became 13") but not over-splitting, since an over-split cluster
/// stays provisional and was assumed invisible. It is not invisible: it renders
/// as an "Unknown speaker" row, which is the defect the owner reported for
/// weeks (LUM-0206).
pub const MIN_ACOUSTIC_COSINE_FOR_MATCH: f32 = 0.40;

/// The best candidate must beat the runner-up by at least this cosine margin,
/// else the match is ambiguous and resolves to `Unknown` (kills the "confidently
/// wrong name" case where two enrolled voices are both plausible).
pub const MIN_ACOUSTIC_RUNNER_UP_MARGIN: f32 = 0.05;

/// Confident-single-observation recognition floor (LUM-0073). Normally a live
/// cluster must reach [`MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`] (2 turns)
/// before it may be NAMED against the enrolled library — that costs ~2 turns of
/// latency (~5-6 s in the field) before a known voice's name appears. But a
/// single turn that matches an enrolled voiceprint THIS strongly is already
/// unambiguous (a genuine same-voice match sits ~0.97, well clear of the ~0.45
/// same/different boundary), so the second-turn wait buys no precision. When a
/// 1-observation cluster clears this higher bar, name it immediately; borderline
/// 1-obs clusters still wait for the second turn to average out a noisy embed.
/// Recognition-only — fork/merge/consolidation authority is unchanged.
pub const MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH: f32 = 0.60;

/// Cosine similarity of two equal-length embeddings: -1.0 ..= 1.0.
/// Returns 0.0 for a length mismatch or a zero-magnitude vector (no signal),
/// which the confidence gate treats as "no match".
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut norm_a = 0.0f32;
    let mut norm_b = 0.0f32;
    for i in 0..a.len() {
        dot += a[i] * b[i];
        norm_a += a[i] * a[i];
        norm_b += b[i] * b[i];
    }
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    let cosine = dot / (norm_a.sqrt() * norm_b.sqrt());
    // A non-finite similarity is worse than a wrong one. Callers pick the
    // nearest voice with `cos > best`, and every comparison against NaN is
    // false — so one NaN seeded into `best` freezes the search there and the
    // speaker stops matching the cluster they already own. The next turn
    // originates another cluster, and the meeting fills with one-row strangers
    // (LUM-0199). Two vectors that cannot be compared are not similar.
    if cosine.is_finite() {
        cosine
    } else {
        0.0
    }
}

/// Verdict from the acoustic confidence gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcousticVerdict {
    /// Confident single match — safe to attach the enrolled identity.
    Match,
    /// Below threshold or too close to the runner-up — stay `Unknown` rather
    /// than guess a name. This is the D-SPK-2 defense.
    Unknown,
}

/// Precision-first acoustic match, pure core. The caller computes the best and
/// runner-up cosine similarity of the candidate turn against enrolled voices;
/// this decides whether that is trustworthy. Match iff the best clears the
/// threshold AND beats the runner-up by the margin.
pub fn acoustic_match(
    best_cosine: f32,
    second_cosine: f32,
    threshold: f32,
    margin: f32,
) -> AcousticVerdict {
    if best_cosine < threshold {
        return AcousticVerdict::Unknown;
    }
    if best_cosine - second_cosine < margin {
        return AcousticVerdict::Unknown;
    }
    AcousticVerdict::Match
}

/// Cohort-normalised acoustic match. `others` are the candidate's similarities
/// to every enrolled voice EXCEPT the best one and except any near-duplicate of
/// the best — an impostor cohort must contain only impostors, and a duplicate
/// enrollment of the same person is not an impostor.
///
/// `runner_up_is_same_identity` releases the runner-up margin: that margin
/// exists to refuse a choice between two DIFFERENT people, and when both
/// candidates are the same person there is no such choice. Without it a voice
/// enrolled twice is unnameable forever (measured: two profiles in a 32-voice field library
/// sit at cosine 0.972, and a 472.9 s speaker was refused at margin 0.010).
///
/// Returns `None` when the cohort cannot support a normalised decision, so the
/// caller falls back to the absolute-cosine gate rather than guessing.
pub fn cohort_normalised_match(
    best_cosine: f32,
    second_cosine: f32,
    others: &[f32],
    observations: u32,
    sanity_floor: f32,
    runner_up_is_same_identity: bool,
) -> Option<AcousticVerdict> {
    let z = cohort_z_score(best_cosine, others)?;
    // Never name on a similarity the engine itself calls confidently different.
    // A tight cohort can make a meaningless cosine look like a large z.
    if best_cosine < sanity_floor {
        return Some(AcousticVerdict::Unknown);
    }
    if !runner_up_is_same_identity && best_cosine - second_cosine < MIN_ACOUSTIC_RUNNER_UP_MARGIN {
        return Some(AcousticVerdict::Unknown);
    }
    let bar = if observations >= MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z {
        MIN_COHORT_Z_FOR_WELL_EVIDENCED_MATCH
    } else {
        MIN_COHORT_Z_FOR_MATCH
    };
    Some(if z >= bar {
        AcousticVerdict::Match
    } else {
        AcousticVerdict::Unknown
    })
}

/// Smallest impostor cohort that can estimate a trustworthy noise floor.
///
/// The cohort-normalised score below divides by the standard deviation of the
/// candidate's similarity to every OTHER enrolled voice. With only a handful of
/// profiles that estimate is itself noise, so a library smaller than this keeps
/// the absolute-cosine decision.
pub const MIN_COHORT_FOR_NORMALISED_MATCH: usize = 5;

/// How far above the roster's own noise floor a match must sit to be trusted,
/// in standard deviations.
///
/// **Why a normalised score at all.** The absolute-cosine floors
/// ([`MIN_ACOUSTIC_COSINE_FOR_MATCH`], [`MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH`])
/// assume a fixed cosine scale — the comment on the latter states a genuine
/// same-voice match "sits ~0.97". Measured on real field recordings
/// (`field_replay.rs`, 2026-08-27) that assumption does not hold: their most
/// prolific speaker, with **22 minutes** of speech folded into one centroid —
/// the best evidence this engine can ever hold — scores **0.647** against their
/// own enrolled profile. Same-voice scores across that meeting ran 0.647–0.926.
/// A single short turn scores lower still, so a 0.60 single-observation floor
/// asks a 2-second utterance to beat what 22 minutes achieves. That is why an
/// enrolled person renders as "Speaker N".
///
/// The cosine SCALE does not transfer between the enrollment condition and the
/// meeting room (different microphone, distance, noise, codec). The cosine
/// ORDERING transfers fine. So the decision is made on where the best score
/// sits relative to the same candidate's scores against every other enrolled
/// voice — a per-candidate, per-condition noise floor that costs nothing extra
/// to compute, because those similarities are already being calculated.
///
/// **Why 3.5 and not 4.0.** The bar shipped at 4.0 and was swept against both
/// datasets rather than reasoned about. On held-out LibriSpeech at the shortest
/// chunk the engine will attempt (1.3 s), lowering it recovers refusals and
/// costs nothing: 91.7% correct at 4.0, 96.7% at 3.5, 98.3% at 3.0, 100% at
/// 2.5 — with **zero wrong names at every level**. Those refusals were buying
/// no precision on that data.
///
/// They do on harder data, which is what stops this going lower. Replayed over
/// real field recordings, two names the audio flatly refutes sit at z = 3.12
/// and z = 2.06; anything at or below 3.0 admits them. 3.5 clears both, keeps
/// every correct name, and additionally CORRECTS a third — a cluster carrying a
/// name its own audio scored 0.043 against is re-matched to the voice it scores
/// 0.540 against, instead of merely being withdrawn.
pub const MIN_COHORT_Z_FOR_MATCH: f32 = 3.5;

/// Cohort-z bar for deciding which cluster a turn joins (LUM-0276).
///
/// Separate from [`MIN_COHORT_Z_FOR_MATCH`] because it is a different question
/// with a different cost. Naming a cluster against the enrolled library is a
/// claim that outlives the meeting, so it is held to 3.5. Choosing among the
/// voices already in this room is cheaper to refuse — an unnamed row, which the
/// stop-time passes can still resolve — and much more expensive to get wrong,
/// because a bad match welds two people into one cluster for the rest of the
/// session and every later row inherits it.
///
/// Swept on the conference fixture at 8 kbit/s narrowband, whose whole point is
/// that raw cosines compress upward there and the absolute floor stops
/// discriminating. Reusing 3.5 refused 60% of rows.
pub const MIN_COHORT_Z_FOR_CLUSTER_MATCH: f32 = 2.0;

/// See [`MIN_COHORT_Z_TO_RESCUE_FROM_DEMOTION`]'s own doc.
pub const MIN_COHORT_Z_TO_RESCUE_FROM_DEMOTION: f32 = 3.0;

/// Absolute floor a settled span must still clear to keep its name, underneath
/// the normalised lead (LUM-0276).
///
/// The stop-time demotion used a bare 0.60 and nothing else. That is a constant
/// doing a job a constant cannot do — on a degraded leg the whole scale
/// compresses and 9 of 37 spans fall under it while sitting clear of every
/// rival — but removing it entirely goes too far the other way: a span can be
/// relatively decisive and still too weak in absolute terms to hang a visible
/// name on.
///
/// Both bars, then. Swept on the conference fixture against the number that
/// matters most here — how many rows end up carrying somebody else's name:
///
/// | floor | correct | wrong | unnamed |
/// |---|---:|---:|---:|
/// | 0.40 | 18 | **1** | 11 |
/// | 0.50 | 18 | 0 | 12 |
/// | 0.55 | 18 | 0 | 12 |
/// | 0.60 (the old constant, alone) | 17 | 0 | 13 |
///
/// 0.50 and 0.55 measure identically, so the exact value inside that band is
/// arbitrary and is recorded as such rather than presented as tuned. Below it,
/// a span too weak to hang a visible name on survives and takes a row off the
/// right speaker. The old 0.60 costs a correct row and an unnamed one for no
/// accuracy in return, which is what makes this a strict improvement rather
/// than a trade.
pub const MIN_ACOUSTIC_COSINE_TO_SURVIVE_DEMOTION: f32 = 0.50;

/// How decisive a span under [`MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH`] must
/// be against its own noise floor to keep its name anyway (LUM-0276).
///
/// Higher than [`MIN_COHORT_Z_FOR_CLUSTER_MATCH`] on purpose. Assignment is
/// choosing among the voices in the room and can afford to be wrong cheaply —
/// a refusal there costs an unnamed row. This rescues a span the confident path
/// has already rejected, so it has to clear a taller bar than the decision that
/// let it in.
///
/// Swept on both legs at once, which is the only way this could be chosen —
/// the degraded fixture wants the rescue and the clean one must not notice it:
///
/// | z | conference (degraded) | live (clean) |
/// |---|---|---|
/// | 2.5 | 18 / 0 wrong / 12 | 23 / **2 wrong** / 5 |
/// | **3.0** | **18 / 0 wrong / 12** | **22 / 1 wrong / 7 — baseline exactly** |
/// | 3.5 | 18 / 0 wrong / 12 | 22 / 1 wrong / 7 |
/// | 4.0 | 18 / 0 wrong / 12 | 22 / 1 wrong / 7 |
///
/// Below 3.0 the rescue reaches the clean fixture's contested spans and puts
/// back the wrong row LUM-0267 removed. At 3.0 and above the clean leg does not
/// move at all, and the degraded leg keeps its gain either way — so 3.0 is the
/// most permissive value that costs nothing, which is the right place to sit
/// for a rule whose whole purpose is recovering rows.

/// Observations after which a cluster's centroid is well enough evidenced to
/// be trusted at the relaxed bar below. Far above
/// [`MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`] on purpose: authority decides
/// whether a centroid may veto a merge, this decides whether a moderate
/// separation from the roster is believable.
pub const MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z: u32 = 10;

/// Relaxed bar for a cluster carrying [`MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z`]
/// observations or more.
///
/// Chosen from a five-meeting field replay, not from a sweep on public
/// audio. Every name whose own audio supports it scored at or above **3.44**
/// (the weakest was a 188.9 s / 53-turn speaker at 3.44); every name the audio
/// refutes scored at or below **3.12** (a 15.7 s / 4-turn cluster; the worst
/// mislabel, 1.5 s, scored 2.06). Placing the relaxed bar at 3.3 keeps every
/// true name and drops every false one, and the bar only relaxes for clusters
/// with enough observations that a moderate separation is not noise — the two
/// refuted names both sat far below the observation floor.
pub const MIN_COHORT_Z_FOR_WELL_EVIDENCED_MATCH: f32 = 3.3;

/// Two enrolled profiles this alike are the same person enrolled twice.
///
/// The runner-up margin exists to refuse a choice between two DIFFERENT people.
/// When the best and the runner-up are each other's near-duplicate, there is no
/// such choice to refuse — both names point at one voice. Without this, a
/// duplicate enrollment makes BOTH profiles permanently unnameable: measured on
/// a 32-voice field library, two profiles sit at cosine 0.972, so even a perfect
/// 1.000 self-match leaves a 0.028 margin and fails the 0.05 gate forever.
pub const MIN_COSINE_FOR_DUPLICATE_PROFILES: f32 = 0.90;

/// Below this, a cluster's own centroid no longer supports the automatic name
/// it carries, and that name is withdrawn (LUM-0245).
///
/// A deliberately generous floor, and deliberately NOT the operator-configurable
/// match threshold: withdrawing is a correction, so it must fire only when the
/// audio actively refutes the name, never merely because a centroid drifted near
/// a decision boundary. Measured across a five-meeting field replay, every name its
/// own audio supports scored **0.610 or better**, while the three names that
/// survived to the end of a meeting wrongly scored **0.361, 0.158 and 0.043** —
/// a quarter-of-a-unit gap with nothing in it.
pub const MIN_ACOUSTIC_COSINE_TO_RETAIN_AUTO_NAME: f32 = 0.40;

/// How decisively a thin, unnamed cluster must prefer ONE established voice in
/// the room before it is absorbed into it (LUM-0245).
///
/// The absolute similarity between two clusters recorded in the same room does
/// not transfer any better than the library one does — measured across a
/// five-meeting field replay, a fragment that genuinely belongs to an established voice scores
/// anywhere from 0.42 to 0.81 against it, which is why the 0.60 fold bar in the
/// stop-time drain catches almost none of them. The MARGIN does transfer, and
/// cleanly: across five meetings every fragment that belonged to an established
/// voice preferred it by **0.251 or more**, and every fragment that belonged to
/// nobody preferred its nearest by **0.127 or less**. Nothing landed in between.
pub const MIN_IN_ROOM_MARGIN_FOR_ABSORPTION: f32 = 0.20;

/// Where the best score sits relative to the candidate's own similarity
/// distribution against the rest of the roster, in standard deviations.
///
/// `other_cosines` must EXCLUDE the best score itself. Returns `None` when the
/// cohort is too small, or degenerate (zero spread), to say anything — callers
/// then fall back to the absolute-cosine decision rather than guessing.
pub fn cohort_z_score(best_cosine: f32, other_cosines: &[f32]) -> Option<f32> {
    if other_cosines.len() < MIN_COHORT_FOR_NORMALISED_MATCH {
        return None;
    }
    let n = other_cosines.len() as f32;
    let mean = other_cosines.iter().sum::<f32>() / n;
    let var = other_cosines
        .iter()
        .map(|s| (s - mean) * (s - mean))
        .sum::<f32>()
        / n;
    let sd = var.sqrt();
    // A degenerate spread would divide a real difference by ~0 and report
    // certainty from no evidence. Non-finite inputs must never become a match.
    if !sd.is_finite() || sd <= 1e-6 || !mean.is_finite() || !best_cosine.is_finite() {
        return None;
    }
    let z = (best_cosine - mean) / sd;
    z.is_finite().then_some(z)
}

/// True when two embeddings are the same physical voice at the given threshold.
/// The D-SPK-1 acoustic-over-string invariant; kept as a named helper for the
/// gate tests that pin it (production inlines the same comparison).
#[cfg(test)]
pub fn same_voice_acoustic(a: &[f32], b: &[f32], threshold: f32) -> bool {
    cosine_similarity(a, b) >= threshold
}

/// Minimum turn embeddings folded into a cluster centroid before that centroid
/// carries AUTHORITY (may veto a merge or fork a label). One turn can be
/// noisy (cough, cross-talk, far-field); two agreeing turns are already a
/// strong voice signature. Below this the centroid is advisory only.
pub const MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY: u32 = 2;

/// Below this cosine two authority-grade centroids are confidently DIFFERENT
/// physical voices. Deliberately below [`MIN_ACOUSTIC_COSINE_FOR_MATCH`]: the
/// band between them (0.30–0.45 for ResNet34) is the "unsure" zone where the
/// acoustic layer stays silent and the string prior may still act. Recalibrated
/// from 0.45 alongside the match-floor drop to 0.45 (LUM-0071) so a real unsure
/// band survives — otherwise the veto/fork boundary would collapse onto the
/// match boundary and a same-voice turn dipping to ~0.44 could read as distinct.
pub const MAX_ACOUSTIC_COSINE_FOR_DISTINCT: f32 = 0.30;

/// The same bar for a cluster that has **one** embedding behind it (LUM-0267).
///
/// [`MAX_ACOUSTIC_COSINE_FOR_DISTINCT`] is calibrated for authority-grade
/// centroids — two or more turns averaged together. A single embedding is not
/// that, and a single embedding from a turn near the embedder's 1.2 s floor is
/// the least reliable vector this system produces: measured on committed audio,
/// a 600 ms turn padded to the floor matches its own enrolled speaker only 31%
/// of the time. A vector that resembles nobody is the *expected* output of too
/// little audio, not evidence of somebody new.
///
/// Measured on the meeting-shaped live replay, four pinned readers: the session
/// minted a fifth participant from one 1.0 s turn whose centroid sat at most
/// 0.204 from every real cluster — comfortably "distinct" at 0.30, and simply
/// noise. Requiring a 1-observation cluster to be markedly further from the
/// roster than an authority-grade one keeps the LUM-0193 case (a person who
/// only ever says short things, whose turns really do cluster away from
/// everyone) while dropping the vector that resembles nothing because it is
/// nothing.
///
/// Deliberately not a duration rule. Duration is the wrong proxy for somebody
/// brief, which is the whole point of LUM-0193; this asks the direct question
/// instead, and only asks it more firmly when the answer rests on one sample.
pub const MAX_ACOUSTIC_COSINE_FOR_DISTINCT_SINGLE_OBS: f32 = 0.15;

/// Upper bound on how alike two sightings may be and still corroborate a new
/// voice (LUM-0204).
///
/// Corroboration exists because one padded window can be odd for reasons that
/// have nothing to do with a new person, while a person who is really there
/// speaks more than once. Stationary room tone satisfies that perfectly and is
/// the one input that can: two windows of the same noise process embed to
/// almost the same vector, so noise corroborates itself and mints a
/// participant out of a silent stretch of a meeting.
///
/// Measured on this project's own models rather than chosen — two disjoint
/// windows of the same source:
///
/// | source | n | min | mean | max |
/// | --- | --- | --- | --- | --- |
/// | stationary dither | 5 | 0.968 | 0.977 | 0.984 |
/// | one reader, different words | 5 | 0.699 | 0.770 | 0.823 |
///
/// The gap is the whole basis for this constant: a real person saying two
/// different things cannot resemble themselves as closely as a constant signal
/// does. 0.90 sits in the middle of an empty band, roughly 0.08 clear of the
/// most self-similar human measured and 0.07 clear of the least self-similar
/// noise. Small samples, so the margin matters more than the midpoint.
pub const MAX_ACOUSTIC_COSINE_FOR_CORROBORATION: f32 = 0.90;

/// Consecutive confidently-divergent turn embeddings required before a label
/// FORKS away from its cluster. One divergent turn can be noise: a short
/// sub-turn, far-field audio, or an interjection the segmenter attributed to
/// the label (field regression 2026-07-10: a single sub-turn below the
/// distinct floor permanently re-pointed a named speaker to "Speaker N" —
/// one real voice became three identities). Two consecutive divergent turns
/// are a persistent voice change — the true live D-SPK-1 shape — so the
/// vendor-mislabel defense still fires, at most one turn later.
pub const MIN_CONSECUTIVE_DIVERGENT_TURNS_FOR_FORK: u32 = 2;

/// Acoustic authority state of a cluster centroid, as seen by the gates.
/// `count` is how many turn embeddings were folded into `centroid`.
#[derive(Debug, Clone, Copy)]
pub struct CentroidEvidence<'a> {
    pub centroid: &'a [f32],
    pub count: u32,
}

impl CentroidEvidence<'_> {
    fn authoritative(&self) -> bool {
        self.count >= MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY && !self.centroid.is_empty()
    }
}

/// D-SPK-1 merge veto: true when BOTH clusters carry authority-grade acoustic
/// centroids and those centroids are confidently distinct voices. An
/// automatic merge (recognition collision, print consolidation, wire echo)
/// must be refused in that case — vendor identifier strings can lie, the
/// audio cannot. Returns false when either side lacks acoustic evidence
/// (the acoustic layer stays silent; string gates decide).
pub fn acoustic_veto_on_merge(
    a: Option<CentroidEvidence<'_>>,
    b: Option<CentroidEvidence<'_>>,
) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    if !a.authoritative() || !b.authoritative() {
        return false;
    }
    cosine_similarity(a.centroid, b.centroid) < MAX_ACOUSTIC_COSINE_FOR_DISTINCT
}

/// Should an incoming turn embedding FORK the label away from its current
/// cluster? True when the cluster's centroid is authority-grade and the turn
/// is confidently a different voice — the vendor is writing two people under
/// one label (the live D-SPK-1 shape). Precision-first: an unsure cosine
/// (between distinct-floor and match-threshold) never forks.
pub fn should_fork_on_embedding(cluster: CentroidEvidence<'_>, incoming: &[f32]) -> bool {
    if !cluster.authoritative() || incoming.is_empty() {
        return false;
    }
    cosine_similarity(cluster.centroid, incoming) < MAX_ACOUSTIC_COSINE_FOR_DISTINCT
}

/// Sparse-observation consolidation heal (LUM-0103): should two clusters that
/// each carry only a SINGLE turn embedding be treated as one physical voice?
///
/// This is the exact shape produced when turns arrive sparsely or late — the
/// caption-lag regime the owner is hitting (a handful of finals over minutes)
/// — so neither side ever reaches [`MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY`].
/// The ordinary consolidation paths then can't merge them: `both_authority`
/// needs 2 obs on EACH side, and the 1-vs-authority `confident_single_obs`
/// heal (LUM-0089/0091) needs one side already authoritative. That leaves a
/// dead zone where a vendor writing one voice under two fresh labels (Soniox /
/// relay over-diarization, Speechmatics label churn) shows as several phantom
/// "Speaker N" rows for the whole meeting — the owner's "multiple speakers
/// detected where there weren't that many".
///
/// Precision-first: heal ONLY at `floor`, which the caller sets to
/// `match_threshold.max(`[`MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH`]`)` — the
/// SAME effective single-observation floor `acoustic_library_match` uses, so a
/// high managed threshold (an admin deliberately splitting more) is never
/// undone by this heal, and the default 0.45 floor lifts to the 0.60 single-obs
/// bar. Two noisy single embeddings need more agreement than two averaged
/// centroids, and the [`acoustic_veto_on_merge`] D-SPK-1 defense cannot fire
/// here (it requires authority on both sides), so this bar IS the sole
/// over-merge defense — deliberately set well clear of the ~0.17 different-voice
/// cosine and above the ~0.45–0.55 same-voice cosine, so it fires only on a
/// confident same-voice pair. The unsure band below `floor` stays split and
/// waits for a second observation, after which the 2-obs / veto paths decide.
/// Strictly reduces over-splitting; never risks collapsing two real people.
pub fn sparse_single_obs_same_voice(cosine: f32, count_a: u32, count_b: u32, floor: f32) -> bool {
    count_a == 1 && count_b == 1 && cosine >= floor
}

/// Negative-learning gate (LUM-0025, acoustic form): the user has previously
/// asserted "this profile is NOT this voice" and we stored that turn's
/// embedding as a negative example. A library match for that profile is
/// blocked when the candidate sits as close to a negative example as a
/// genuine match would — the correction must actually teach.
pub fn negative_evidence_blocks_match(
    candidate: &[f32],
    negatives: &[Vec<f32>],
    threshold: f32,
) -> bool {
    negatives
        .iter()
        .any(|n| cosine_similarity(candidate, n) >= threshold)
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

    // ── Acoustic matching (LUM-0055) ─────────────────────────────────────────

    #[test]
    fn cosine_identical_orthogonal_opposite() {
        let a = vec![1.0, 2.0, 3.0];
        assert!((cosine_similarity(&a, &a) - 1.0).abs() < 1e-6);
        // orthogonal → 0
        assert!(cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
        // opposite → -1
        assert!((cosine_similarity(&[1.0, 1.0], &[-1.0, -1.0]) + 1.0).abs() < 1e-6);
    }

    #[test]
    fn cosine_guards_bad_input() {
        // length mismatch → 0 (no match), never a panic
        assert_eq!(cosine_similarity(&[1.0, 2.0], &[1.0]), 0.0);
        // zero vector → 0
        assert_eq!(cosine_similarity(&[0.0, 0.0], &[1.0, 1.0]), 0.0);
        assert_eq!(cosine_similarity(&[], &[]), 0.0);
    }

    #[test]
    fn d_spk_2_weak_match_stays_unknown() {
        // A similar-but-different voice scores below the threshold → Unknown,
        // never the enrolled name. This is the wrong-library-label defense.
        //
        // Expressed relative to the floor rather than as a literal. It was
        // written as 0.40 against a 0.45 floor, so moving the floor to 0.40
        // (LUM-0209) turned "just below" into "exactly at" and the test failed
        // for a reason that had nothing to do with what it guards.
        assert_eq!(
            acoustic_match(
                MIN_ACOUSTIC_COSINE_FOR_MATCH - 0.05,
                0.05,
                MIN_ACOUSTIC_COSINE_FOR_MATCH,
                MIN_ACOUSTIC_RUNNER_UP_MARGIN
            ),
            AcousticVerdict::Unknown
        );
    }

    #[test]
    fn d_spk_2_ambiguous_between_two_enrolled_stays_unknown() {
        // Best clears the threshold but two enrolled voices are near-tied →
        // ambiguous → Unknown rather than confidently pick the wrong one.
        assert_eq!(
            acoustic_match(
                0.74,
                0.72,
                MIN_ACOUSTIC_COSINE_FOR_MATCH,
                MIN_ACOUSTIC_RUNNER_UP_MARGIN
            ),
            AcousticVerdict::Unknown
        );
    }

    #[test]
    fn acoustic_confident_single_match() {
        // Clears threshold and clearly beats the runner-up → Match.
        assert_eq!(
            acoustic_match(
                0.88,
                0.30,
                MIN_ACOUSTIC_COSINE_FOR_MATCH,
                MIN_ACOUSTIC_RUNNER_UP_MARGIN
            ),
            AcousticVerdict::Match
        );
    }

    #[test]
    fn d_spk_1_distinct_voices_never_same() {
        // Two distinct speakers' embeddings are far apart → not same voice,
        // so fork/merge must not collapse them even if vendor strings overlap.
        let alice = vec![0.9, 0.1, 0.0, 0.2];
        let bob = vec![0.0, 0.2, 0.9, 0.1];
        assert!(!same_voice_acoustic(
            &alice,
            &bob,
            MIN_ACOUSTIC_COSINE_FOR_MATCH
        ));
    }

    #[test]
    fn same_voice_high_cosine_matches() {
        // Two takes of the same voice sit close → same voice.
        let take1 = vec![0.90, 0.10, 0.05, 0.20];
        let take2 = vec![0.88, 0.12, 0.06, 0.19];
        assert!(same_voice_acoustic(
            &take1,
            &take2,
            MIN_ACOUSTIC_COSINE_FOR_MATCH
        ));
    }

    // ── Acoustic authority: merge veto / embedding fork / negative learning ──

    fn ev(centroid: &[f32], count: u32) -> CentroidEvidence<'_> {
        CentroidEvidence { centroid, count }
    }

    #[test]
    fn merge_veto_fires_only_with_authority_on_both_sides() {
        let alice = vec![1.0, 0.0, 0.0, 0.1];
        let bob = vec![0.0, 1.0, 0.1, 0.0];
        // Distinct voices, both authoritative → veto.
        assert!(acoustic_veto_on_merge(
            Some(ev(&alice, 3)),
            Some(ev(&bob, 2))
        ));
        // One side thin (single observation) → acoustic layer stays silent.
        assert!(!acoustic_veto_on_merge(
            Some(ev(&alice, 1)),
            Some(ev(&bob, 5))
        ));
        // Missing evidence on either side → no veto.
        assert!(!acoustic_veto_on_merge(None, Some(ev(&bob, 5))));
        assert!(!acoustic_veto_on_merge(Some(ev(&alice, 5)), None));
    }

    #[test]
    fn merge_veto_never_fires_for_same_voice() {
        let take1 = vec![0.90, 0.10, 0.05, 0.20];
        let take2 = vec![0.88, 0.12, 0.06, 0.19];
        assert!(!acoustic_veto_on_merge(
            Some(ev(&take1, 4)),
            Some(ev(&take2, 4))
        ));
    }

    #[test]
    fn merge_veto_silent_in_the_unsure_band() {
        // Cosine between DISTINCT floor (0.30) and MATCH threshold (0.45):
        // neither a veto nor a match — the string prior decides. Construct
        // ~0.38 cosine.
        let a = vec![1.0, 0.0];
        let b = vec![0.38, 0.92496]; // cos = 0.38 (b is unit-norm)
        let c = cosine_similarity(&a, &b);
        assert!(c > MAX_ACOUSTIC_COSINE_FOR_DISTINCT && c < MIN_ACOUSTIC_COSINE_FOR_MATCH);
        assert!(!acoustic_veto_on_merge(Some(ev(&a, 3)), Some(ev(&b, 3))));
    }

    #[test]
    fn embedding_fork_requires_authority_and_confident_distinctness() {
        let cluster = vec![1.0, 0.0, 0.0, 0.1];
        let other_voice = vec![0.0, 1.0, 0.1, 0.0];
        let same_voice = vec![0.95, 0.05, 0.02, 0.12];
        assert!(should_fork_on_embedding(ev(&cluster, 2), &other_voice));
        assert!(!should_fork_on_embedding(ev(&cluster, 1), &other_voice));
        assert!(!should_fork_on_embedding(ev(&cluster, 5), &same_voice));
        assert!(!should_fork_on_embedding(ev(&cluster, 5), &[]));
    }

    #[test]
    fn sparse_single_obs_heal_is_precision_first() {
        // LUM-0103: the sparse-turn dead zone. Both sides are 1-observation
        // (no authority possible), so this bar is the SOLE over-merge guard.
        // A confident same-voice pair (>= 0.60) heals; anything in the unsure
        // 0.30-0.60 band waits for a second observation; a different voice
        // (~0.17) never merges.
        assert!(
            sparse_single_obs_same_voice(0.99, 1, 1, MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH),
            "same voice heals"
        );
        assert!(
            sparse_single_obs_same_voice(
                MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH,
                1,
                1,
                MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH
            ),
            "exactly at the single-obs bar heals"
        );
        assert!(
            !sparse_single_obs_same_voice(0.55, 1, 1, MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH),
            "unsure band (< 0.60) must wait for a second observation"
        );
        assert!(
            !sparse_single_obs_same_voice(0.70, 1, 1, 0.80),
            "a high managed floor must be honored"
        );
        assert!(
            !sparse_single_obs_same_voice(0.17, 1, 1, MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH),
            "different voices never merge"
        );
        // Only the both-1-observation shape uses this path; anything with more
        // evidence goes through the authority / confident-single-obs paths.
        assert!(!sparse_single_obs_same_voice(
            0.99,
            1,
            2,
            MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH
        ));
        assert!(!sparse_single_obs_same_voice(
            0.99,
            2,
            1,
            MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH
        ));
        assert!(!sparse_single_obs_same_voice(
            0.99,
            2,
            2,
            MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH
        ));
    }

    #[test]
    fn negative_example_blocks_lookalike_match() {
        // The user said "that voice is NOT Alice"; a new candidate nearly
        // identical to the corrected turn must not match Alice again.
        let corrected_turn = vec![0.9, 0.1, 0.0, 0.2];
        let negatives = vec![corrected_turn.clone()];
        let lookalike = vec![0.88, 0.12, 0.01, 0.21];
        assert!(negative_evidence_blocks_match(
            &lookalike,
            &negatives,
            MIN_ACOUSTIC_COSINE_FOR_MATCH
        ));
        // A genuinely different candidate is unaffected.
        let different = vec![0.0, 0.2, 0.9, 0.1];
        assert!(!negative_evidence_blocks_match(
            &different,
            &negatives,
            MIN_ACOUSTIC_COSINE_FOR_MATCH
        ));
        assert!(!negative_evidence_blocks_match(
            &lookalike,
            &[],
            MIN_ACOUSTIC_COSINE_FOR_MATCH
        ));
    }

    // -----------------------------------------------------------------
    // Cohort-normalised matching (LUM-0245)
    // -----------------------------------------------------------------

    /// A cohort of impostor scores with the given mean and spread.
    fn cohort(mean: f32, spread: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| {
                let s = if i % 2 == 0 { 1.0 } else { -1.0 };
                mean + s * spread
            })
            .collect()
    }

    #[test]
    fn a_cohort_too_small_or_too_flat_refuses_to_normalise() {
        // Fewer impostors than the floor: no trustworthy noise estimate.
        assert!(cohort_z_score(0.9, &[0.1, 0.2, 0.3, 0.4]).is_none());
        // Zero spread would divide a real difference by ~0 and manufacture
        // certainty out of nothing.
        assert!(cohort_z_score(0.9, &[0.1; 12]).is_none());
        // Non-finite inputs must never become a match.
        assert!(cohort_z_score(f32::NAN, &cohort(0.1, 0.05, 12)).is_none());
        assert!(cohort_z_score(0.9, &[0.1, f32::NAN, 0.2, 0.3, 0.4, 0.5]).is_none());
    }

    #[test]
    fn the_score_is_where_the_best_sits_above_the_rosters_own_noise() {
        // mean 0.10, sd 0.05 → 0.60 is ten standard deviations clear.
        let z = cohort_z_score(0.60, &cohort(0.10, 0.05, 20)).expect("z");
        assert!((z - 10.0).abs() < 0.01, "z = {z}");
        // The SAME separation at a different absolute scale scores the same.
        // This is the whole point: real rooms depress every cosine, and
        // a fixed floor reads that as "no match" while the ordering is intact.
        let z_low = cohort_z_score(0.30, &cohort(0.05, 0.025, 20)).expect("z");
        assert!((z_low - 10.0).abs() < 0.01, "z = {z_low}");
    }

    #[test]
    fn a_meaningless_cosine_cannot_be_rescued_by_a_tight_cohort() {
        // A very tight impostor cohort makes a tiny absolute similarity look
        // like a huge z. Below the confidently-different bound it is still not
        // a person, whatever the normalised score says.
        let others = cohort(0.001, 0.0005, 20);
        let z = cohort_z_score(0.20, &others).expect("z");
        assert!(z > 100.0, "the cohort really is that tight: {z}");
        assert_eq!(
            cohort_normalised_match(
                0.20,
                0.05,
                &others,
                50,
                MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
                false
            ),
            Some(AcousticVerdict::Unknown)
        );
    }

    #[test]
    fn the_bar_relaxes_only_for_a_well_evidenced_centroid() {
        // Construct a candidate sitting at z ≈ 3.5: above the relaxed bar,
        // below the thin one.
        // z ~ 3.4: above the relaxed bar, below the thin one.
        let others = cohort(0.10, 0.10, 20);
        let best = 0.10 + 3.4 * 0.10;
        let z = cohort_z_score(best, &others).expect("z");
        assert!((z - 3.4).abs() < 0.01, "z = {z}");
        assert_eq!(
            cohort_normalised_match(
                best,
                0.20,
                &others,
                MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z,
                MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
                false
            ),
            Some(AcousticVerdict::Match)
        );
        // One observation short of the relaxed tier, the same candidate is
        // refused: z 3.5 is below the thin bar.
        assert!(
            MIN_COHORT_Z_FOR_MATCH > z,
            "the thin bar must sit above this z"
        );
        assert_eq!(
            cohort_normalised_match(
                best,
                0.20,
                &others,
                MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z - 1,
                MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
                false
            ),
            Some(AcousticVerdict::Unknown)
        );
    }

    #[test]
    fn a_voice_enrolled_twice_is_still_nameable() {
        // The exact shape Measured on a 32-voice field library: two profiles at
        // cosine 0.972, so a real speaker scores 0.948 against one and 0.938
        // against the other — a 0.010 margin. Without the exemption the margin
        // gate refuses forever and a 472.9 s speaker never gets their name.
        let others = cohort(0.15, 0.08, 20);
        assert_eq!(
            cohort_normalised_match(
                0.948,
                0.938,
                &others,
                150,
                MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
                false
            ),
            Some(AcousticVerdict::Unknown),
            "two different people this close must stay ambiguous"
        );
        assert_eq!(
            cohort_normalised_match(
                0.948,
                0.938,
                &others,
                150,
                MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
                true
            ),
            Some(AcousticVerdict::Match),
            "one person enrolled twice must be named"
        );
    }

    #[test]
    fn without_a_cohort_the_caller_is_told_to_fall_back() {
        assert!(cohort_normalised_match(
            0.99,
            0.10,
            &[0.1, 0.2],
            50,
            MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
            false
        )
        .is_none());
    }
    // ── LUM-0276: the cluster-assignment bar ────────────────────────────────
    //
    // These describe the decision that merged two people in the field: not
    // "which enrolled name is this" but "which of the voices already in this
    // room does this turn belong to", asked before origination is ever reached.

    #[test]
    fn the_cluster_bar_is_lower_than_the_naming_bar_on_purpose() {
        // Refusing to assign costs one unnamed row, which the stop-time passes
        // can still resolve. Assigning wrongly welds two people together for
        // the rest of the meeting and every later row inherits it. The two
        // decisions are not equally expensive and do not share a bar.
        assert!(
            MIN_COHORT_Z_FOR_CLUSTER_MATCH < MIN_COHORT_Z_FOR_MATCH,
            "the within-meeting bar must be the cheaper one"
        );
        assert!(
            MIN_COHORT_Z_FOR_CLUSTER_MATCH > 0.0,
            "a bar at or below zero would accept anything the floor let through"
        );
    }

    #[test]
    fn a_decisive_winner_clears_the_cluster_bar() {
        // The healthy case, and the one that must not regress: the right
        // cluster stands well clear of every rival, so the turn joins it.
        let others = cohort(0.20, 0.05, 10);
        let z = cohort_z_score(0.75, &others).expect("z");
        assert!(
            z >= MIN_COHORT_Z_FOR_CLUSTER_MATCH,
            "0.75 against rivals near 0.20 is not a close call: z = {z}"
        );
    }

    #[test]
    fn a_winner_lost_in_the_spread_does_not_clear_the_cluster_bar() {
        // The actual numbers from the conference fixture at 8 kbit/s
        // narrowband, which is an ordinary VoIP leg: best 0.568, nearest rival
        // 0.525. Both clear the 0.40 absolute floor comfortably, so the floor
        // matched whichever happened to be nearer — one cluster took thirteen
        // turns and a fourth speaker never appeared at all.
        //
        // A normalised score is the only thing that can tell this apart from
        // the decisive case above, because the *gap* is what differs, not the
        // magnitude.
        // The magnitudes are taken from that run; the cohort spread here is
        // illustrative, because what the rule keys on is the winner's lead
        // relative to the spread rather than either number alone. That is also
        // why this cannot be restated as a cosine threshold — the same 0.568 is
        // decisive in `a_decisive_winner_clears_the_cluster_bar` and a coin
        // flip here.
        let others = cohort(0.525, 0.06, 10);
        let z = cohort_z_score(0.568, &others).expect("z");
        assert!(
            z < MIN_COHORT_Z_FOR_CLUSTER_MATCH,
            "a 0.043 lead over rivals spread twice that wide is not a decision: z = {z}"
        );
    }

    #[test]
    fn compression_alone_does_not_decide_it() {
        // Guard against reading this as "high cosines are suspicious". A
        // compressed scale with a real winner still assigns: it is the spread
        // relative to the winner that matters, not the absolute level.
        let others = cohort(0.52, 0.02, 10);
        let z = cohort_z_score(0.80, &others).expect("z");
        assert!(
            z >= MIN_COHORT_Z_FOR_CLUSTER_MATCH,
            "a genuine winner on a compressed scale must still be assigned: z = {z}"
        );
    }

    #[test]
    fn too_few_rivals_leaves_the_absolute_gate_in_charge() {
        // With fewer than MIN_COHORT_FOR_NORMALISED_MATCH rivals the spread is
        // itself noise. The caller must fall back rather than guess, which is
        // what `None` tells it to do.
        assert!(cohort_z_score(0.60, &cohort(0.2, 0.05, 3)).is_none());
    }
    #[test]
    fn the_rescue_bar_is_taller_than_the_bar_that_admitted_the_span() {
        // Assignment chooses among voices already in the room and a refusal
        // there costs one unnamed row. This rescues a span the confident path
        // has already rejected, so it must clear more than the decision that
        // let the span in — otherwise "rejected" would mean nothing.
        assert!(
            MIN_COHORT_Z_TO_RESCUE_FROM_DEMOTION > MIN_COHORT_Z_FOR_CLUSTER_MATCH,
            "a rescue must be harder to earn than an assignment"
        );
    }

    #[test]
    fn the_rescue_lives_strictly_below_the_constant_it_supplements() {
        // The floor and the constant bracket the band the rescue operates in.
        // If they crossed, the rescue would either be unreachable or would be
        // deciding spans the confident path had already accepted.
        assert!(
            MIN_ACOUSTIC_COSINE_TO_SURVIVE_DEMOTION < MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH,
            "the rescue band must sit under the confident path, not overlap it"
        );
        assert!(
            MIN_ACOUSTIC_COSINE_TO_SURVIVE_DEMOTION > MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
            "a span the engine calls confidently different must never be rescued"
        );
    }

    #[test]
    fn a_weak_but_unambiguous_span_clears_the_rescue() {
        // What a compressed scale produces in bulk: everything is lower, and
        // the winner still stands well clear of its rivals. This is the case
        // the old constant threw away nine times out of thirty-seven.
        let others = cohort(0.20, 0.05, 10);
        let z = cohort_z_score(0.55, &others).expect("z");
        assert!(
            z >= MIN_COHORT_Z_TO_RESCUE_FROM_DEMOTION,
            "0.55 against rivals near 0.20 is weak but not contested: z = {z}"
        );
    }

    #[test]
    fn a_weak_and_contested_span_does_not() {
        // The case the constant was drawn to catch, and must still catch:
        // LUM-0267 measured two spans at 0.556 and 0.584 that were the entire
        // evidence for a 4 500 ms row named after the wrong reader. Weak *and*
        // close to their rivals is the shape that must keep losing its name.
        let others = cohort(0.50, 0.06, 10);
        let z = cohort_z_score(0.556, &others).expect("z");
        assert!(
            z < MIN_COHORT_Z_TO_RESCUE_FROM_DEMOTION,
            "a span barely ahead of its rivals must stay demoted: z = {z}"
        );
    }
}
