//! Publish complete persisted library evidence under one engine revision.
use super::*;
use crate::db::VoiceLibrarySnapshot;

impl SpeakerEngine {
    pub(crate) fn load_voice_library(&self, library: VoiceLibrarySnapshot) -> bool {
        let Some(mut st) = self.write_library() else {
            return false;
        };
        let names = library
            .profiles
            .iter()
            .map(|(id, name, _)| (id.clone(), name.clone()))
            .collect();
        let embeddings = library
            .profiles
            .into_iter()
            .map(|(id, _, vector)| (id, vector))
            .collect();
        seed_embeddings(&mut st, embeddings);
        seed_names(&mut st, names);
        seed_negatives(&mut st, library.negatives);
        true
    }
}

pub(super) fn seed_embeddings(st: &mut EngineState, embeddings: Vec<(String, Vec<f32>)>) {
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

pub(super) fn seed_names(st: &mut EngineState, names: Vec<(String, String)>) {
    for (profile_id, name) in names {
        let name = name.trim();
        if profile_id.trim().is_empty() || name.is_empty() {
            continue;
        }
        st.profile_names
            .insert(profile_id.trim().to_string(), name.to_string());
    }
}

pub(super) fn seed_negatives(st: &mut EngineState, negatives: Vec<(String, Vec<f32>)>) {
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
    // Session corrections outrank an older DB snapshot, including after
    // their persistence queue has drained. Keep the active bucket bounded.
    for (profile, local) in &st.session_profile_negatives {
        let active = st.profile_negatives.entry(profile.clone()).or_default();
        for embedding in local {
            active.retain(|stored| {
                gates::cosine_similarity(stored, embedding) < NEGATIVE_DEDUP_COSINE
            });
            push_negative_dedup(active, embedding.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> VoiceLibrarySnapshot {
        VoiceLibrarySnapshot {
            profiles: vec![("profile".into(), "Synthetic A".into(), vec![1.0, 0.0])],
            negatives: vec![("profile".into(), vec![1.0, 0.0])],
        }
    }

    #[test]
    fn atomic_library_seed_publishes_one_revision_with_negative_authority() {
        let engine = SpeakerEngine::new("atomic-library".into());
        let cluster = engine.resolve_label("S1").unwrap().cluster_id;
        engine.observe_turn_embedding("S1", &[1.0, 0.0]).unwrap();
        engine.observe_turn_embedding("S1", &[1.0, 0.0]).unwrap();
        assert!(engine.register_manual_cluster("manual", "M1", Some("Manual name"), None));
        let before = engine.acoustic_assignment_epoch();
        assert!(engine.load_voice_library(snapshot()));
        assert_eq!(engine.acoustic_assignment_epoch(), (before.0, before.1 + 1));
        assert_eq!(
            engine.seeded_acoustic_library_match(&cluster),
            LibraryMatchVerdict::Unknown
        );
        assert_eq!(
            engine
                .read()
                .profile_names
                .get("profile")
                .map(String::as_str),
            Some("Synthetic A")
        );
        assert_eq!(
            engine.row_for_cluster("manual").unwrap().name.as_deref(),
            Some("Manual name")
        );
    }

    #[test]
    fn atomic_library_seed_exhaustion_has_no_partial_publication() {
        let engine = SpeakerEngine::new("exhausted-library".into());
        engine.state_write_lock().library_identity_epoch = u64::MAX;
        assert!(!engine.load_voice_library(snapshot()));
        let state = engine.read();
        assert!(state.profile_embeddings.is_empty());
        assert!(state.profile_names.is_empty());
        assert!(state.profile_negatives.is_empty());
        assert_eq!(state.library_identity_epoch, u64::MAX);
    }

    #[test]
    fn session_negative_provenance_keeps_the_existing_newest_cap() {
        let engine = SpeakerEngine::new("bounded-session-negatives".into());
        for index in 0..=MAX_NEGATIVES_PER_PROFILE {
            let mut vector = vec![0.0; 32];
            vector[index] = 1.0;
            let id = format!("source-{index}");
            assert!(engine.register_manual_cluster(&id, &format!("M{index}"), None, None));
            assert!(engine.attach_embedding_to_cluster(&id, &vector, true));
            assert!(engine.record_correction_negative(&id, "profile"));
        }
        let _ = engine.drain_pending_negative_examples();
        assert!(engine.load_voice_library(VoiceLibrarySnapshot::default()));
        let state = engine.read();
        let local = &state.session_profile_negatives["profile"];
        assert_eq!(local.len(), MAX_NEGATIVES_PER_PROFILE);
        assert_eq!(state.profile_negatives["profile"], *local);
        assert_eq!(local.first().unwrap()[1], 1.0);
        assert_eq!(local.last().unwrap()[MAX_NEGATIVES_PER_PROFILE], 1.0);
        assert!(state.pending_negative_persist.is_empty());
    }
}
