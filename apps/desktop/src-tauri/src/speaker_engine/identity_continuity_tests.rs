//! Provider labels describe turns within one socket, never durable identity.

use crate::live_transcript_buffer::{
    LiveTranscriptBuffer, LocalRangeEvidence, TurnEvidence, VendorEpoch,
};

fn commit(
    buffer: &LiveTranscriptBuffer,
    epoch: &VendorEpoch,
    start_ms: i64,
    label: &str,
) -> crate::db::TranscriptSegmentRow {
    let evidence = TurnEvidence {
        epoch: epoch.clone(),
        provider_token: Some(label.into()),
        local_evidence: LocalRangeEvidence::None,
        continues_previous_word: false,
    };
    buffer
        .push_final_segment_with_turn_evidence(
            start_ms,
            start_ms + 500,
            "synthetic words".into(),
            None,
            None,
            Some(label),
            Vec::new(),
            Some(&evidence),
        )
        .0
}

fn assert_recycled_label_is_not_identity(first_vendor: &str, second_vendor: &str) {
    let buffer = LiveTranscriptBuffer::new("synthetic-provider-continuity".into());
    buffer.set_local_first(false);
    let first_epoch = buffer.begin_vendor_epoch(first_vendor);
    let first = commit(&buffer, &first_epoch, 0, "1");
    let first_id = first.speaker_id.expect("first vendor speaker");
    assert!(buffer
        .apply_speaker_name_if_in_buffer(&first_id, "Synthetic voice A")
        .is_some());
    assert!(buffer.apply_voice_profile_link_in_buffer(&first_id, "synthetic-profile-a"));

    let same_socket = commit(&buffer, &first_epoch, 1_000, "1");
    assert_eq!(same_socket.speaker_id.as_deref(), Some(first_id.as_str()));

    // The second socket can use the same token for a different person. There
    // is deliberately no acoustic evidence that could justify joining them.
    let second_epoch = buffer.begin_vendor_epoch(second_vendor);
    let next = commit(&buffer, &second_epoch, 2_000, "1");
    assert_ne!(same_socket.turn_key, next.turn_key);
    assert_ne!(
        next.speaker_id.as_deref(),
        Some(first_id.as_str()),
        "a recycled provider token must not inherit a previous socket's manually confirmed person"
    );
    let original = buffer
        .snapshot_speakers()
        .into_iter()
        .find(|speaker| speaker.id == first_id)
        .expect("manual identity retained");
    assert_eq!(
        original.voice_profile_id.as_deref(),
        Some("synthetic-profile-a")
    );
    assert_eq!(original.name.as_deref(), Some("Synthetic voice A"));
}

#[test]
fn vendor_reconnect_does_not_reuse_a_manual_identity_for_a_recycled_token() {
    assert_recycled_label_is_not_identity("soniox", "soniox");
}

#[test]
fn vendor_switch_does_not_reuse_a_manual_identity_for_a_recycled_token() {
    assert_recycled_label_is_not_identity("soniox", "assemblyai");
}

#[test]
fn queued_vendor_embeddings_keep_their_original_epoch_after_reconnect() {
    let buffer = LiveTranscriptBuffer::new("synthetic-queued-identity".into());
    let (sender, jobs) = super::embedding_worker::test_job_channel();
    buffer.attach_embedding_pipeline(sender);
    let mut owners = Vec::new();
    for start in [0, 3_000] {
        let epoch = buffer.begin_vendor_epoch("soniox");
        let evidence = TurnEvidence {
            epoch,
            provider_token: Some("1".into()),
            local_evidence: LocalRangeEvidence::None,
            continues_previous_word: false,
        };
        let row = buffer
            .push_final_segment_with_turn_evidence(
                start,
                start + 2_000,
                "synthetic queued words".into(),
                None,
                None,
                Some("1"),
                Vec::new(),
                Some(&evidence),
            )
            .0;
        owners.push(row.speaker_id.unwrap());
    }
    let jobs = jobs.drain();
    assert_eq!(jobs.len(), 2);
    assert_ne!(jobs[0].label, jobs[1].label);
    let observed = buffer
        .observe_turn_embedding_for_label(&jobs[0].label, &[1.0, 0.0, 0.0, 0.0])
        .unwrap();
    assert_eq!(observed.cluster_id, owners[0]);
    assert!(buffer.embedding_for_speaker(&owners[1]).is_none());
}

#[test]
fn persisted_acoustic_profile_is_recognized_in_both_diarization_modes() {
    let db = crate::db::DbHandle::open_in_memory().unwrap();
    let profile = db
        .upsert_voice_profile_by_name("Synthetic enrolled voice")
        .unwrap();
    let tag = super::embedder::EMBEDDING_MODEL_TAG;
    db.save_voice_profile_acoustic_embedding(&profile, &[1.0, 0.0, 0.0, 0.0], tag, 2)
        .unwrap();
    let stored_before = db.get_voice_profile_acoustic_blob(&profile).unwrap();

    // Session-local clusters and provider aliases may change. The library
    // profile id and canonical acoustic model/vector must not change with them.
    for local in [false, true, false] {
        let buffer = LiveTranscriptBuffer::new(format!("synthetic-mode-{local}"));
        buffer.set_local_first(local);
        assert!(buffer.load_voice_library(db.get_voice_library_snapshot(tag).unwrap()));
        let owner = if local {
            buffer
                .assign_turn_acoustically(&[1.0, 0.0, 0.0, 0.0])
                .unwrap()
        } else {
            let epoch = buffer.begin_vendor_epoch("soniox");
            commit(&buffer, &epoch, 0, "1").speaker_id.unwrap()
        };
        assert!(buffer.attach_embedding_to_cluster(&owner, &[1.0, 0.0, 0.0, 0.0], true));
        assert!(buffer.attach_embedding_to_cluster(&owner, &[0.98, 0.05, 0.1, 0.05], true));
        let recognized = buffer.try_acoustic_recognition_for_cluster(&owner).unwrap();
        assert_eq!(recognized.profile_id, profile);
        assert_eq!(recognized.name, "Synthetic enrolled voice");
    }
    assert_eq!(
        db.get_voice_profile_acoustic_blob(&profile).unwrap(),
        stored_before
    );
}

#[test]
fn aliases_are_bounded_validated_and_legacy_calls_stay_compatible() {
    let buffer = LiveTranscriptBuffer::new("synthetic-alias-format".into());
    let epoch = buffer.begin_vendor_epoch("speechmatics");
    let wire = format!("lumen-{}", "a".repeat(58));
    let alias = LiveTranscriptBuffer::vendor_identity_label(Some(&epoch), Some(&wire)).unwrap();
    assert_eq!(alias.len(), super::MAX_ENGINE_KEY_BYTES);
    assert!(alias.is_ascii());
    assert_eq!(
        Some(alias),
        LiveTranscriptBuffer::vendor_identity_label(Some(&epoch), Some(&wire))
    );
    assert_eq!(
        LiveTranscriptBuffer::vendor_identity_label(None, Some("S1")),
        Some("S1".into())
    );
    assert!(
        LiveTranscriptBuffer::vendor_identity_label(Some(&epoch), Some("../invalid")).is_none()
    );
}
