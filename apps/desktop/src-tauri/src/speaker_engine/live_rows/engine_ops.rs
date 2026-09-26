//! The speaker engine operations the live row attributor needs.
//!
//! They live beside the attributor rather than in the engine's own file
//! because only it calls them, and they are deliberately narrow: an automatic
//! speaker is created, given evidence, named or unnamed from the library, and
//! absorbed into another automatic speaker — never anything a reader decided.

use super::super::{
    EngineState, Identity, MergeEffect, SpeakerEngine, MAX_AUTOMATIC_SESSION_CLUSTERS,
};
use crate::speaker_engine::row_attribution::LibraryProfile;

/// The library as the live pass sees it: enrolled voices, and the examples a
/// reader has rejected for each.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LiveRowLibrary {
    pub profiles: Vec<LibraryProfile>,
    pub negatives: Vec<LibraryProfile>,
}

impl SpeakerEngine {
    /// Snapshot of the voice library loaded into this session. Only profiles
    /// with a display name can name anybody, so only those are offered.
    pub(crate) fn live_row_library(&self) -> LiveRowLibrary {
        let st = self.read();
        // A stored vector that is not a voice (LUM-0199) names nobody and
        // rejects nobody.
        let mut profiles: Vec<LibraryProfile> = st
            .profile_embeddings
            .iter()
            .filter(|(id, v)| {
                st.profile_names.contains_key(id.as_str()) && super::super::is_usable_embedding(v)
            })
            .map(|(id, v)| (id.clone(), v.clone()))
            .collect();
        profiles.sort_by(|a, b| a.0.cmp(&b.0));
        let mut negatives: Vec<LibraryProfile> = st
            .profile_negatives
            .iter()
            .chain(st.session_profile_negatives.iter())
            .flat_map(|(id, vs)| vs.iter().map(move |v| (id.clone(), v.clone())))
            .filter(|(_, v)| super::super::is_usable_embedding(v))
            .collect();
        negatives.sort_by(|a, b| a.0.cmp(&b.0));
        LiveRowLibrary {
            profiles,
            negatives,
        }
    }

    /// A new anonymous speaker for the attributor. `None` when the session is
    /// at its speaker cap.
    pub(crate) fn create_live_row_cluster(&self) -> Option<String> {
        let mut st = self.write_assignment()?;
        if st.clusters.len() >= MAX_AUTOMATIC_SESSION_CLUSTERS {
            return None;
        }
        let ordinal = st.next_acoustic_ordinal.checked_add(1)?;
        st.next_acoustic_ordinal = ordinal;
        let label = format!("A{ordinal}");
        Self::insert_automatic_cluster(&mut st, &label, Identity::Anonymous)
    }

    /// Record the centroid the attributor's pass computed for one of its
    /// speakers, so the roster's promotion rule and a reader's later
    /// enrolment see the same voice the rows were judged by.
    pub(crate) fn set_live_row_evidence(
        &self,
        cluster_id: &str,
        centroid: &[f32],
        observations: u32,
    ) {
        if observations == 0 || !super::super::is_usable_embedding(centroid) {
            return;
        }
        let Some(mut st) = self.write_metadata() else {
            return;
        };
        if let Some(c) = st.clusters.get_mut(cluster_id) {
            if c.identity.is_manual() {
                return;
            }
            c.embedding = Some(centroid.to_vec());
            c.embedding_count = observations;
        }
    }

    /// Name an automatic speaker after a library profile, or withdraw an
    /// automatic name with `None`. A reader's name is never touched. Returns
    /// whether anything changed.
    pub(crate) fn set_live_row_name(&self, cluster_id: &str, profile_id: Option<&str>) -> bool {
        let Some(mut st) = self.write_library() else {
            return false;
        };
        let name = match profile_id {
            Some(profile) => match st.profile_names.get(profile) {
                Some(name) => Some((profile.to_string(), name.clone())),
                None => return false,
            },
            None => None,
        };
        let Some(c) = st.clusters.get_mut(cluster_id) else {
            return false;
        };
        let next = match (&c.identity, name) {
            (Identity::Manual { .. }, _) => return false,
            (Identity::Auto { profile_id, .. }, Some((profile, _))) if *profile_id == profile => {
                return false
            }
            (_, Some((profile, name))) => Identity::Auto {
                profile_id: profile,
                name,
            },
            (Identity::Anonymous, None) => return false,
            (Identity::Auto { .. }, None) => Identity::Anonymous,
        };
        c.identity = next;
        c.auto_named_below_authority = false;
        c.auto_name_cohort_normalised = true;
        c.auto_name_verified_at = c.embedding_count;
        c.updated_at = Some(super::super::now_ms());
        true
    }

    /// Fold one automatic speaker into another: the attributor found every
    /// row of `from` belongs with `into`. Refused when either carries a
    /// reader's decision.
    pub(crate) fn absorb_live_row_cluster(&self, from: &str, into: &str) -> Option<MergeEffect> {
        let mut st = self.write_assignment()?;
        let manual =
            |st: &EngineState, id: &str| st.clusters.get(id).is_none_or(|c| c.identity.is_manual());
        if from == into || manual(&st, from) || manual(&st, into) {
            return None;
        }
        Self::merge_inner(
            &mut st,
            from,
            into,
            crate::live_transcript_buffer::LOCAL_ROW_MERGE,
            false,
        )
    }

    /// Speakers a reader named (renamed, merged, assigned a voice or a line
    /// to), with the library profile each was linked to, if any.
    pub(crate) fn live_row_manual_ids(&self) -> std::collections::HashMap<String, Option<String>> {
        self.read()
            .clusters
            .iter()
            .filter_map(|(id, c)| match &c.identity {
                Identity::Manual { profile_id, .. } => Some((id.clone(), profile_id.clone())),
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_with_profile() -> SpeakerEngine {
        let e = SpeakerEngine::new("m".into());
        e.load_profile_embeddings(vec![("p1".into(), vec![1.0, 0.0])]);
        e.load_profile_names(vec![("p1".into(), "Ada".into())]);
        e
    }

    #[test]
    fn created_speakers_are_anonymous_and_distinct() {
        let e = SpeakerEngine::new("m".into());
        let a = e.create_live_row_cluster().unwrap();
        let b = e.create_live_row_cluster().unwrap();
        assert_ne!(a, b);
        assert!(e.contains_cluster(&a));
        let row = e.row_for_cluster(&a).unwrap();
        assert_eq!(row.name, None);
        assert_eq!(row.voice_profile_id, None);
    }

    #[test]
    fn naming_follows_the_library_and_withdraws_cleanly() {
        let e = engine_with_profile();
        let a = e.create_live_row_cluster().unwrap();
        assert!(!e.set_live_row_name(&a, Some("missing")));
        assert!(e.set_live_row_name(&a, Some("p1")));
        let named = e.row_for_cluster(&a).unwrap();
        assert_eq!(named.name.as_deref(), Some("Ada"));
        assert_eq!(named.voice_profile_id.as_deref(), Some("p1"));
        assert!(!e.set_live_row_name(&a, Some("p1")));
        assert!(e.set_live_row_name(&a, None));
        assert_eq!(e.row_for_cluster(&a).unwrap().name, None);
    }

    #[test]
    fn a_readers_name_and_merge_are_never_overridden() {
        let e = engine_with_profile();
        let a = e.create_live_row_cluster().unwrap();
        let b = e.create_live_row_cluster().unwrap();
        assert!(e.rename(&a, "Grace"));
        assert!(!e.set_live_row_name(&a, Some("p1")));
        assert!(!e.set_live_row_name(&a, None));
        assert_eq!(
            e.row_for_cluster(&a).unwrap().name.as_deref(),
            Some("Grace")
        );
        assert!(e.absorb_live_row_cluster(&a, &b).is_none());
        assert!(e.absorb_live_row_cluster(&b, &a).is_none());
    }

    #[test]
    fn a_readers_named_speakers_are_listed_with_their_linked_profile() {
        let e = engine_with_profile();
        let a = e.create_live_row_cluster().unwrap();
        let b = e.create_live_row_cluster().unwrap();
        assert!(e.set_live_row_name(&b, Some("p1")));
        assert!(e.rename(&a, "Grace"));
        let manual = e.live_row_manual_ids();
        assert_eq!(manual.len(), 1, "an automatic name is not a reader's");
        assert!(manual.contains_key(&a));
    }

    #[test]
    fn absorption_retires_the_absorbed_speaker() {
        let e = SpeakerEngine::new("m".into());
        let a = e.create_live_row_cluster().unwrap();
        let b = e.create_live_row_cluster().unwrap();
        let effect = e.absorb_live_row_cluster(&b, &a).unwrap();
        assert_eq!(effect.canonical_id, a);
        assert!(!e.contains_cluster(&b));
    }

    #[test]
    fn evidence_is_recorded_for_the_promotion_rule() {
        let e = SpeakerEngine::new("m".into());
        let a = e.create_live_row_cluster().unwrap();
        e.set_live_row_evidence(&a, &[0.6, 0.8], 3);
        assert_eq!(e.embedding_count_for_cluster(&a), 3);
        let (centroid, _) = e.embedding_for_cluster(&a).unwrap();
        assert!(crate::speaker_engine::gates::cosine_similarity(&centroid, &[0.6, 0.8]) > 0.99);
    }

    #[test]
    fn a_vector_that_is_not_a_voice_never_reaches_the_pass_or_the_engine() {
        let e = engine_with_profile();
        e.load_profile_embeddings(vec![
            ("p1".into(), vec![1.0, 0.0]),
            ("p2".into(), vec![f32::NAN, 1.0]),
        ]);
        e.load_profile_names(vec![
            ("p1".into(), "Ada".into()),
            ("p2".into(), "Bo".into()),
        ]);
        e.load_profile_negatives(vec![("p1".into(), vec![f32::INFINITY, 0.0])]);
        let lib = e.live_row_library();
        assert_eq!(
            lib.profiles
                .iter()
                .map(|p| p.0.as_str())
                .collect::<Vec<_>>(),
            ["p1"]
        );
        assert!(lib.negatives.is_empty());
        let a = e.create_live_row_cluster().unwrap();
        e.set_live_row_evidence(&a, &[0.6, 0.8], 3);
        e.set_live_row_evidence(&a, &[f32::NAN, 0.8], 9);
        assert_eq!(
            e.embedding_count_for_cluster(&a),
            3,
            "the bad centroid is ignored"
        );
    }

    #[test]
    fn the_library_snapshot_offers_only_named_profiles() {
        let e = engine_with_profile();
        e.load_profile_embeddings(vec![
            ("p1".into(), vec![1.0, 0.0]),
            ("nameless".into(), vec![0.0, 1.0]),
        ]);
        e.load_profile_negatives(vec![("p1".into(), vec![0.0, 1.0])]);
        let lib = e.live_row_library();
        assert_eq!(
            lib.profiles
                .iter()
                .map(|p| p.0.as_str())
                .collect::<Vec<_>>(),
            ["p1"]
        );
        assert_eq!(lib.negatives.len(), 1);
    }
}
