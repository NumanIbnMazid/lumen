//! Borrowed voice-library decisions with reusable matching scratch.
use std::collections::HashMap;

use super::{embedder, gates, reference_cohort};

pub(super) enum BorrowedLibraryMatch<'a> {
    Match {
        profile_id: &'a str,
        cosine: f32,
        normalised: bool,
    },
    Unknown,
    NoEvidence,
}

pub(super) struct LibraryMatchScratch {
    scores: Vec<f32>,
    cohort: Vec<f32>,
}

impl LibraryMatchScratch {
    pub(super) fn new(profiles: usize) -> Self {
        let references =
            reference_cohort::reference_cohort_for(embedder::EMBEDDING_MODEL_TAG).len();
        Self {
            scores: Vec::with_capacity(profiles),
            cohort: Vec::with_capacity(profiles + references),
        }
    }
}

pub(super) struct LibraryMatchContext<'s> {
    pub(super) positives: &'s HashMap<String, Vec<f32>>,
    pub(super) negatives: &'s HashMap<String, Vec<Vec<f32>>>,
    pub(super) match_threshold: f32,
}

impl LibraryMatchContext<'_> {
    pub(super) fn match_embedding<'a>(
        &self,
        centroid: &[f32],
        observations: u32,
        candidates: impl Iterator<Item = (&'a str, &'a [f32])> + Clone,
        candidate_count: usize,
        scratch: &mut LibraryMatchScratch,
        profile_already_in_meeting: impl Fn(&str) -> bool,
    ) -> BorrowedLibraryMatch<'a> {
        if candidate_count == 0 {
            return BorrowedLibraryMatch::NoEvidence;
        }
        // A cluster below authority (1 turn) may still be NAMED immediately when
        // its single embedding matches an enrolled voice with high confidence
        // (LUM-0073) — this removes the ~2-turn "why isn't the name showing yet"
        // lag for known voices. Below the confident bar it waits for the second
        // turn. Callers supply the number of independent acoustic observations.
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
        if let Some(negatives) = self.negatives.get(best_profile) {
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
        let runner_up_is_same_identity = second_profile.is_some_and(|sp| {
            match (self.positives.get(best_profile), self.positives.get(sp)) {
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
                self.positives.get(best_profile),
                self.positives.get(profile_id),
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
            let best_vector = self.positives.get(best_profile);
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
                if chosen != best_profile
                    && self.negatives.get(chosen).is_some_and(|negatives| {
                        gates::negative_evidence_blocks_match(
                            centroid,
                            negatives,
                            self.match_threshold,
                        )
                    })
                {
                    return BorrowedLibraryMatch::Unknown;
                }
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
}
