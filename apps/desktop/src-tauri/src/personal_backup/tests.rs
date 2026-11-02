use super::{files::*, model::*, *};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "lumen-personal-backup-test-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir(&path).unwrap();
        path
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn new_service(root: PathBuf) -> PersonalBackup {
    let recordings = root.join("recordings");
    PersonalBackup::new(root, move || recordings.clone())
}
fn fixture() -> PortableRecording {
    PortableRecording {
        schema: SCHEMA,
        title: "Synthetic planning".into(),
        created_at: 1_798_761_600_000,
        duration_ms: 2_000,
        completion_state: None,
        speakers: vec![PortableSpeaker {
            label: "Speaker 1".into(),
            name: Some("Synthetic speaker".into()),
        }],
        segments: vec![PortableSegment {
            start_ms: 100,
            end_ms: 1_900,
            text: "A synthetic decision.".into(),
            speaker: Some(0),
            language: Some("en".into()),
        }],
        summary: Some(PortableSummary {
            title: "Synthetic summary".into(),
            fallback_notice: None,
            sections: vec![PortableSection {
                title: "Decisions".into(),
                content: "Choose the test option.".into(),
            }],
            action_items: vec!["Run the synthetic check.".into()],
            timestamps: vec![PortableTimestamp {
                label: "Decision".into(),
                time_s: 0.1,
            }],
        }),
        notes: vec![PortableNote {
            timestamp_ms: 400,
            text: "Synthetic note".into(),
        }],
    }
}
struct TestAudio([u8; 32]);
impl AudioCodec for TestAudio {
    fn decrypt(&self, source: &Path, destination: &Path) -> Result<(), String> {
        let dek = crate::crypto::voiceprint::Dek::from_bytes(self.0);
        let data = crate::crypto::voiceprint::open(
            &dek.cipher().unwrap(),
            b"synthetic-backup-audio",
            &fs::read(source).unwrap(),
        )
        .map_err(|e| e.to_string())?;
        crate::crypto::write_private_file(destination, &data).map_err(|e| e.to_string())
    }
    fn encrypt(&self, source: &Path) -> Result<PathBuf, String> {
        let dek = crate::crypto::voiceprint::Dek::from_bytes(self.0);
        let data = crate::crypto::voiceprint::seal(
            &dek.cipher().unwrap(),
            b"synthetic-backup-audio",
            &fs::read(source).unwrap(),
        )
        .unwrap();
        let path = source.with_extension("wav.enc");
        crate::crypto::write_private_file(&path, &data).unwrap();
        Ok(path)
    }
}
struct RejectAudio;
impl AudioCodec for RejectAudio {
    fn decrypt(&self, _: &Path, _: &Path) -> Result<(), String> {
        Err("Synthetic decryption failure".into())
    }
    fn encrypt(&self, _: &Path) -> Result<PathBuf, String> {
        Err("Synthetic encryption failure".into())
    }
}
fn wav(path: &Path) {
    let mut writer = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 16000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for sample in 0..320 {
        writer.write_sample(sample as i16).unwrap();
    }
    writer.finalize().unwrap();
}
fn bundle(root: &Path) -> PathBuf {
    write_bundle(
        root,
        "synthetic-original-id",
        &fixture(),
        None,
        false,
        &RejectAudio,
    )
    .unwrap()
}
fn sync_rows(db: &DbHandle) -> i64 {
    db.with_test_conn(|conn| {
        conn.query_row("SELECT COUNT(*) FROM sync_state", [], |r| r.get(0))
            .unwrap()
    })
}
fn seed(db: &DbHandle, id: &str) {
    db.import_personal_backup(&fixture(), id, None).unwrap();
    db.with_test_conn(|conn| {
        conn.execute(
            "DELETE FROM app_meta WHERE key=?1",
            [format!("personal_backup_restored:{id}")],
        )
        .unwrap();
    });
}
fn change_recording(path: &Path, change: impl FnOnce(&mut serde_json::Value)) {
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("recording.json")).unwrap()).unwrap();
    change(&mut value);
    let bytes = serde_json::to_vec(&value).unwrap();
    fs::write(path.join("recording.json"), &bytes).unwrap();
    let mut manifest: Manifest =
        serde_json::from_slice(&fs::read(path.join("manifest.json")).unwrap()).unwrap();
    manifest.files.insert(
        "recording.json".into(),
        FileEntry {
            bytes: bytes.len() as u64,
            sha256: hash(&bytes),
        },
    );
    fs::write(
        path.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
}

#[test]
fn portable_roundtrip_restores_new_ids_without_biometrics_accounts_or_sync() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let path = bundle(&destination);
    let verified = verify_bundle(&path).unwrap();
    assert_eq!(verified.data, fixture());
    let source_bytes = fs::read_to_string(path.join("recording.json")).unwrap();
    for excluded in [
        "embedding",
        "voiceProfile",
        "apiKey",
        "userId",
        "originDevice",
        "encryptedPath",
        "synthetic-original-id",
    ] {
        assert!(!source_bytes.contains(excluded));
    }
    let db = DbHandle::open_in_memory().unwrap();
    let baseline = sync_rows(&db);
    let id = restore_bundle(
        &path,
        &verified.preview.token,
        &db,
        &scratch.dir("recordings"),
        &RejectAudio,
    )
    .unwrap();
    assert_eq!(
        db.personal_backup_snapshot(&id).unwrap().recording,
        fixture()
    );
    let second = restore_bundle(
        &path,
        &verified.preview.token,
        &db,
        &scratch.0.join("recordings"),
        &RejectAudio,
    )
    .unwrap();
    assert_ne!(id, second);
    assert_eq!(db.list_meetings().unwrap().len(), 2);
    assert_eq!(sync_rows(&db), baseline);
    assert!(db.personal_backup_candidates().unwrap().is_empty());
    db.with_test_conn(|conn| {
        for table in [
            "voice_profile",
            "voice_profile_identifier",
            "voice_profile_negative_embedding",
        ] {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table}");
        }
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM speaker WHERE voice_profile_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
    });
}
#[test]
fn audio_is_portable_then_encrypted_under_the_destination_key() {
    let scratch = Scratch::new();
    let original = scratch.0.join("original.wav");
    wav(&original);
    let first = TestAudio([7; 32]);
    let second = TestAudio([9; 32]);
    let encrypted = first.encrypt(&original).unwrap();
    let destination = scratch.dir("destination");
    let path = write_bundle(
        &destination,
        "original",
        &fixture(),
        Some(&encrypted),
        true,
        &first,
    )
    .unwrap();
    let verified = verify_bundle(&path).unwrap();
    assert_eq!(verified.preview.audio_status, "included");
    let db = DbHandle::open_in_memory().unwrap();
    let root = scratch.dir("local");
    let id = restore_bundle(&path, &verified.preview.token, &db, &root, &second).unwrap();
    let saved = db
        .personal_backup_snapshot(&id)
        .unwrap()
        .audio_path
        .unwrap();
    assert!(saved.starts_with(root.canonicalize().unwrap()));
    assert!(!saved.with_extension("wav").exists());
    assert_ne!(fs::read(&saved).unwrap(), fs::read(&encrypted).unwrap());
    let decoded = scratch.0.join("restored.wav");
    second.decrypt(&saved, &decoded).unwrap();
    assert_eq!(fs::read(decoded).unwrap(), fs::read(original).unwrap());
}
#[test]
fn import_rolls_back_every_row_and_audio_when_a_late_write_fails() {
    let scratch = Scratch::new();
    let original = scratch.0.join("original.wav");
    wav(&original);
    let codec = TestAudio([6; 32]);
    let encrypted = codec.encrypt(&original).unwrap();
    let destination = scratch.dir("destination");
    let path = write_bundle(
        &destination,
        "original",
        &fixture(),
        Some(&encrypted),
        true,
        &codec,
    )
    .unwrap();
    let preview = verify_bundle(&path).unwrap().preview;
    let db = DbHandle::open_in_memory().unwrap();
    let baseline = sync_rows(&db);
    db.with_test_conn(|conn|conn.execute_batch("CREATE TRIGGER reject_test_summary BEFORE INSERT ON summary_section BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").unwrap());
    let root = scratch.dir("local");
    assert!(restore_bundle(&path, &preview.token, &db, &root, &codec).is_err());
    assert!(db.list_meetings().unwrap().is_empty());
    assert_eq!(sync_rows(&db), baseline);
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    db.with_test_conn(|conn| {
        for table in [
            "speaker",
            "transcript_segment",
            "private_note",
            "summary",
            "recording",
        ] {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table}");
        }
    });
}
#[test]
fn incomplete_or_corrupted_revisions_cannot_be_restored() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let path = bundle(&destination);
    fs::write(path.join("notes.md"), "tampered").unwrap();
    assert!(verify_bundle(&path).is_err());
    fs::remove_file(path.join("manifest.json")).unwrap();
    assert!(verify_bundle(&path).is_err());
    let db = DbHandle::open_in_memory().unwrap();
    assert!(restore_bundle(&path, "anything", &db, &scratch.dir("local"), &RejectAudio).is_err());
    assert!(db.list_meetings().unwrap().is_empty());
}
#[test]
fn strict_documents_reject_unknown_fields_versions_indices_and_resource_abuse() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    for mutation in ["embedding", "version", "speaker", "time"] {
        let path = bundle(&destination);
        change_recording(&path, |v| match mutation {
            "embedding" => v["speakers"][0]["embedding_b64"] = serde_json::json!("private"),
            "version" => v["schema"] = serde_json::json!(99),
            "speaker" => v["segments"][0]["speaker"] = serde_json::json!(999),
            _ => v["segments"][0]["endMs"] = serde_json::json!(-1),
        });
        assert!(verify_bundle(&path).is_err(), "{mutation}");
    }
    let path = bundle(&destination);
    let file = fs::OpenOptions::new()
        .write(true)
        .open(path.join("recording.json"))
        .unwrap();
    file.set_len(MAX_JSON + 1).unwrap();
    assert!(verify_bundle(&path).is_err());
}
#[test]
fn manifest_cannot_request_paths_outside_the_revision() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let path = bundle(&destination);
    let mut manifest: Manifest =
        serde_json::from_slice(&fs::read(path.join("manifest.json")).unwrap()).unwrap();
    let entry = manifest.files.remove("notes.md").unwrap();
    manifest.files.insert("../private.key".into(), entry);
    fs::write(
        path.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(verify_bundle(&path).is_err());
}
#[cfg(unix)]
#[test]
fn symlinks_are_never_followed_from_a_backup() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let path = bundle(&destination);
    let outside = scratch.0.join("outside.md");
    fs::rename(path.join("notes.md"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, path.join("notes.md")).unwrap();
    assert!(verify_bundle(&path).is_err());
    let linked = scratch.0.join("linked");
    std::os::unix::fs::symlink(&path, &linked).unwrap();
    assert!(verify_bundle(&linked).is_err());
}
#[test]
fn changed_preview_requires_another_confirmation() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let path = bundle(&destination);
    let preview = verify_bundle(&path).unwrap().preview;
    change_recording(&path, |v| {
        v["title"] = serde_json::json!("Changed synthetic title")
    });
    let db = DbHandle::open_in_memory().unwrap();
    let err = restore_bundle(
        &path,
        &preview.token,
        &db,
        &scratch.dir("local"),
        &RejectAudio,
    )
    .unwrap_err();
    assert!(err.contains("changed after preview"));
    assert!(db.list_meetings().unwrap().is_empty());
}
#[test]
fn failed_export_never_publishes_a_manifest_or_removes_an_older_revision() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let older = bundle(&destination);
    let source = scratch.0.join("synthetic.enc");
    fs::write(&source, b"synthetic").unwrap();
    assert!(write_bundle(
        &destination,
        "synthetic-original-id",
        &fixture(),
        Some(&source),
        true,
        &RejectAudio
    )
    .is_err());
    assert!(verify_bundle(&older).is_ok());
    assert_eq!(fs::read_dir(older.parent().unwrap()).unwrap().count(), 1);
}
#[test]
fn automatic_backup_is_opt_in_durable_and_tracks_edits_without_duplicate_revisions() {
    let scratch = Scratch::new();
    let root = scratch.dir("app");
    let destination = scratch.dir("destination");
    let service = new_service(root.clone());
    let db = DbHandle::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    seed(&db, &id);
    service.run(&db, false, None, &RejectAudio).unwrap();
    assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
    let config = BackupConfig {
        destination: destination.to_string_lossy().into(),
        automatic: true,
        readable_content_acknowledged: false,
        include_audio: false,
    };
    assert!(service.save_config(config.clone()).is_err());
    service
        .save_config(BackupConfig {
            readable_content_acknowledged: true,
            ..config
        })
        .unwrap();
    service.run(&db, false, None, &RejectAudio).unwrap();
    let first = service.status().unwrap();
    assert_eq!(first.saved_count, 1);
    let reopened = new_service(root);
    reopened.run(&db, false, None, &RejectAudio).unwrap();
    assert_eq!(
        reopened.status().unwrap().last_saved_path,
        first.last_saved_path
    );
    db.with_test_conn(|conn| {
        conn.execute(
            "UPDATE meeting SET title='Synthetic edited title' WHERE id=?1",
            [&id],
        )
        .unwrap();
    });
    reopened.run(&db, false, None, &RejectAudio).unwrap();
    assert_ne!(
        reopened.status().unwrap().last_saved_path,
        first.last_saved_path
    );
    let current = reopened.status().unwrap();
    reopened
        .save_config(BackupConfig {
            automatic: false,
            ..current.config
        })
        .unwrap();
    db.with_test_conn(|conn| {
        conn.execute("UPDATE meeting SET title='Another edit' WHERE id=?1", [&id])
            .unwrap();
    });
    reopened.run(&db, false, None, &RejectAudio).unwrap();
    assert_eq!(
        reopened.status().unwrap().last_saved_path,
        current.last_saved_path
    );
}
#[test]
fn failed_destination_is_reported_and_retry_recovers() {
    let scratch = Scratch::new();
    let service = new_service(scratch.dir("app"));
    let destination = scratch.dir("destination");
    service
        .save_config(BackupConfig {
            destination: destination.to_string_lossy().into(),
            automatic: true,
            readable_content_acknowledged: true,
            include_audio: false,
        })
        .unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    seed(&db, &uuid::Uuid::new_v4().to_string());
    fs::remove_dir(&destination).unwrap();
    assert!(service.run(&db, false, None, &RejectAudio).is_err());
    assert!(service.status().unwrap().last_error.is_some());
    fs::create_dir(destination).unwrap();
    service.run(&db, true, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().saved_count, 1);
    assert!(service.status().unwrap().last_error.is_none());
}
#[test]
fn active_recordings_are_not_automatic_backup_candidates() {
    let db = DbHandle::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    seed(&db, &id);
    db.with_test_conn(|conn| {
        conn.execute("UPDATE meeting SET status='recording' WHERE id=?1", [id])
            .unwrap();
    });
    assert!(db.personal_backup_candidates().unwrap().is_empty());
}
#[test]
fn dates_keep_expected_year_and_month() {
    assert_eq!(year_month(0), (1970, 1));
    assert_eq!(year_month(1_798_761_600_000), (2027, 1));
}

#[test]
fn automatic_retry_batches_do_not_starve_later_recordings() {
    let scratch = Scratch::new();
    let service = new_service(scratch.dir("app"));
    let destination = scratch.dir("destination");
    service
        .save_config(BackupConfig {
            destination: destination.to_string_lossy().into(),
            automatic: true,
            readable_content_acknowledged: true,
            include_audio: false,
        })
        .unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    for index in 0..11 {
        let id = uuid::Uuid::new_v4().to_string();
        seed(&db, &id);
        db.with_test_conn(|conn| {
            conn.execute(
                "UPDATE meeting SET created_at=?1,title=?2 WHERE id=?3",
                rusqlite::params![
                    index,
                    if index < 10 {
                        "x".repeat(700)
                    } else {
                        "Synthetic valid recording".into()
                    },
                    id
                ],
            )
            .unwrap();
        });
    }
    service.run(&db, false, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().failed_count, 10);
    service.run(&db, false, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().saved_count, 1);
}
#[test]
fn manual_backup_saves_the_full_library_and_reports_missing_recordings() {
    let scratch = Scratch::new();
    let service = new_service(scratch.dir("app"));
    let destination = scratch.dir("destination");
    service
        .save_config(BackupConfig {
            destination: destination.to_string_lossy().into(),
            automatic: false,
            readable_content_acknowledged: true,
            include_audio: false,
        })
        .unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    for _ in 0..12 {
        seed(&db, &uuid::Uuid::new_v4().to_string());
    }
    service.run(&db, true, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().saved_count, 12);
    service
        .run(&db, true, Some("missing-synthetic-recording"), &RejectAudio)
        .unwrap();
    assert_eq!(service.status().unwrap().failed_count, 1);
    assert!(service.status().unwrap().last_error.is_some());
}
#[test]
fn truncated_audio_cannot_be_published_as_a_complete_backup() {
    let scratch = Scratch::new();
    let audio = scratch.0.join("audio.wav");
    wav(&audio);
    let file = fs::OpenOptions::new().write(true).open(&audio).unwrap();
    file.set_len(44).unwrap();
    assert!(validate_wav(&audio).is_err());
}

#[test]
fn automatic_backup_can_be_disabled_with_a_disconnected_destination() {
    let scratch = Scratch::new();
    let root = scratch.dir("app");
    let service = new_service(root.clone());
    let destination = scratch.dir("destination");
    service
        .save_config(BackupConfig {
            destination: destination.to_string_lossy().into(),
            automatic: true,
            readable_content_acknowledged: true,
            include_audio: false,
        })
        .unwrap();
    fs::remove_dir(destination).unwrap();
    service
        .save_config(BackupConfig {
            automatic: false,
            ..service.status().unwrap().config
        })
        .unwrap();
    assert!(!new_service(root).status().unwrap().config.automatic);
}

#[test]
fn snapshot_allowlist_excludes_source_biometrics_account_and_device_metadata() {
    let db = DbHandle::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    seed(&db, &id);
    db.with_test_conn(|conn| {
        conn.execute("INSERT INTO voice_profile(id,name,created_at,acoustic_embedding) VALUES ('synthetic-profile','Synthetic voice',0,?1)",[b"synthetic-biometric-vector".as_slice()]).unwrap();
        conn.execute("UPDATE speaker SET voice_profile_id='synthetic-profile',pending_speechmatics_identifiers='[\"synthetic-vendor-identifier\"]',aliases='[\"synthetic-private-alias\"]',origin_device_id='synthetic-device' WHERE meeting_id=?1",[&id]).unwrap();
        conn.execute("UPDATE meeting SET origin_device_id='synthetic-device' WHERE id=?1",[&id]).unwrap();
    });
    let snapshot = db.personal_backup_snapshot(&id).unwrap();
    let json = serde_json::to_string(&snapshot.recording).unwrap();
    for forbidden in [
        "synthetic-biometric-vector",
        "synthetic-profile",
        "synthetic-vendor-identifier",
        "synthetic-private-alias",
        "synthetic-device",
        "userId",
        "voiceProfile",
    ] {
        assert!(!json.contains(forbidden), "{forbidden}");
    }
    assert_eq!(snapshot.recording, fixture());
}

#[test]
fn backup_destination_cannot_overlap_local_data_or_recordings() {
    let scratch = Scratch::new();
    let root = scratch.dir("app");
    let recordings = scratch.dir("recordings");
    let protected = recordings.clone();
    let service = PersonalBackup::new(root.clone(), move || protected.clone());
    let nested = recordings.join("nested");
    fs::create_dir(&nested).unwrap();
    for destination in [&root, &recordings, &nested, &scratch.0] {
        assert!(service
            .save_config(BackupConfig {
                destination: destination.to_string_lossy().into(),
                automatic: true,
                readable_content_acknowledged: true,
                include_audio: false
            })
            .is_err());
    }
}
#[cfg(unix)]
#[test]
fn backup_destination_rejects_an_ancestor_symbolic_link() {
    let scratch = Scratch::new();
    let actual = scratch.dir("actual");
    fs::create_dir(actual.join("nested")).unwrap();
    let alias = scratch.0.join("alias");
    std::os::unix::fs::symlink(&actual, &alias).unwrap();
    assert!(existing_directory(&alias.join("nested")).is_err());
}

#[test]
fn restore_preserves_speaker_mapping_and_equal_timestamp_text_order() {
    let mut data = fixture();
    data.speakers.push(PortableSpeaker {
        label: "Speaker 2".into(),
        name: Some("Second synthetic speaker".into()),
    });
    data.segments.push(PortableSegment {
        speaker: Some(1),
        text: "Second simultaneous segment".into(),
        ..data.segments[0].clone()
    });
    data.notes.push(PortableNote {
        text: "Second simultaneous note".into(),
        ..data.notes[0].clone()
    });
    let db = DbHandle::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    db.import_personal_backup(&data, &id, None).unwrap();
    assert_eq!(db.personal_backup_snapshot(&id).unwrap().recording, data);
}

#[test]
fn missing_or_corrupt_saved_revision_is_rebuilt_without_overwriting_it() {
    let scratch = Scratch::new();
    let service = new_service(scratch.dir("app"));
    let destination = scratch.dir("destination");
    service
        .save_config(BackupConfig {
            destination: destination.to_string_lossy().into(),
            automatic: true,
            readable_content_acknowledged: true,
            include_audio: false,
        })
        .unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    seed(&db, &uuid::Uuid::new_v4().to_string());
    service.run(&db, false, None, &RejectAudio).unwrap();
    let old = PathBuf::from(service.status().unwrap().last_saved_path.unwrap());
    fs::remove_file(old.join("manifest.json")).unwrap();
    service.run(&db, false, None, &RejectAudio).unwrap();
    let replacement = PathBuf::from(service.status().unwrap().last_saved_path.unwrap());
    assert_ne!(old, replacement);
    assert!(verify_bundle(&replacement).is_ok());
    let note = replacement.join("notes.md");
    let bytes = fs::read(&note).unwrap();
    fs::write(&note, vec![b'x'; bytes.len()]).unwrap();
    service.run(&db, true, None, &RejectAudio).unwrap();
    let repaired = PathBuf::from(service.status().unwrap().last_saved_path.unwrap());
    assert_ne!(replacement, repaired);
    assert!(verify_bundle(&repaired).is_ok());
    assert!(replacement.exists());
    fs::remove_dir_all(&repaired).unwrap();
    service.run(&db, true, None, &RejectAudio).unwrap();
    assert!(verify_bundle(Path::new(
        &service.status().unwrap().last_saved_path.unwrap()
    ))
    .is_ok());
}

#[test]
fn capture_and_summary_warnings_survive_portable_roundtrip() {
    let source = DbHandle::open_in_memory().unwrap();
    let source_id = uuid::Uuid::new_v4().to_string();
    seed(&source, &source_id);
    let mut doc = source
        .test_read_transcript_document_json(&source_id)
        .unwrap()
        .unwrap();
    doc.metadata.stream_evidence = Some(crate::live_transcript_buffer::TranscriptStreamEvidence {
        completion_state: "incomplete".into(),
        degradation_signals: vec!["synthetic-private-diagnostic".into()],
        ..Default::default()
    });
    source
        .test_write_unscrubbed_transcript_document(&source_id, &doc)
        .unwrap();
    source.with_test_conn(|conn|{conn.execute("UPDATE summary SET fallback_notice='Synthetic degraded recap warning' WHERE meeting_id=?1",[&source_id]).unwrap();});
    let snapshot = source.personal_backup_snapshot(&source_id).unwrap();
    assert!(snapshot
        .recording
        .transcript_text()
        .contains("Capture incomplete"));
    assert!(snapshot
        .recording
        .summary_text()
        .contains("Synthetic degraded recap warning"));
    assert!(!serde_json::to_string(&snapshot.recording)
        .unwrap()
        .contains("synthetic-private-diagnostic"));
    let restored = DbHandle::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    restored
        .import_personal_backup(&snapshot.recording, &id, None)
        .unwrap();
    let evidence = restored.transcript_document_stream_evidence(&id).unwrap();
    assert_eq!(
        crate::transcript_reliability::TranscriptCoverage::from_stream_evidence(evidence.as_ref()),
        crate::transcript_reliability::TranscriptCoverage::KnownIncomplete
    );
    assert_eq!(
        restored.personal_backup_snapshot(&id).unwrap().recording,
        snapshot.recording
    );
}
#[test]
fn provisional_speaker_names_never_export_or_become_confirmed_on_restore() {
    let source = DbHandle::open_in_memory().unwrap();
    let source_id = uuid::Uuid::new_v4().to_string();
    seed(&source, &source_id);
    source.with_test_conn(|conn|{conn.execute("UPDATE speaker SET match_source='provisional',name='Synthetic uncertain identity' WHERE meeting_id=?1",[&source_id]).unwrap();});
    let snapshot = source.personal_backup_snapshot(&source_id).unwrap();
    assert!(snapshot.recording.speakers.is_empty());
    assert_eq!(snapshot.recording.segments[0].speaker, None);
    assert!(!snapshot
        .recording
        .transcript_text()
        .contains("Synthetic uncertain identity"));
    assert!(!snapshot
        .recording
        .transcript_srt()
        .contains("Synthetic uncertain identity"));
    let restored = DbHandle::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    restored
        .import_personal_backup(&snapshot.recording, &id, None)
        .unwrap();
    assert!(restored
        .personal_backup_snapshot(&id)
        .unwrap()
        .recording
        .speakers
        .is_empty());
}

#[test]
fn unspoken_roster_rows_do_not_shift_portable_speaker_numbers() {
    let source = DbHandle::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    seed(&source, &id);
    source.with_test_conn(|conn| {
        conn.execute("UPDATE speaker SET name=NULL,label='synthetic-raw-label' WHERE meeting_id=?1",[&id]).unwrap();
        conn.execute("INSERT INTO speaker(id,meeting_id,label,name,match_source,created_at) VALUES ('synthetic-unspoken',?1,'synthetic-unspoken-label','Unheard synthetic profile','voice_library',0)",[&id]).unwrap();
    });
    let data = source.personal_backup_snapshot(&id).unwrap().recording;
    assert_eq!(data.speakers.len(), 1);
    assert_eq!(data.speakers[0].label, "Speaker 1");
    assert!(data.transcript_text().contains("Speaker 1:"));
    assert!(!data.transcript_text().contains("synthetic-raw-label"));
    assert!(!data.transcript_text().contains("Unheard synthetic profile"));
}
