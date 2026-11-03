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
    assert!(db.personal_backup_batch(None, 25).unwrap().is_empty());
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
fn failed_optional_audio_publishes_text_and_preserves_older_revision() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let older = bundle(&destination);
    let source = scratch.0.join("synthetic.enc");
    fs::write(&source, b"synthetic").unwrap();
    let partial = write_bundle(
        &destination,
        "synthetic-original-id",
        &fixture(),
        Some(&source),
        true,
        &RejectAudio,
    )
    .unwrap();
    assert!(verify_bundle(&older).is_ok());
    let restored = verify_bundle(&partial).unwrap();
    assert_eq!(restored.preview.audio_status, "unavailable");
    assert_eq!(restored.data, fixture());
    assert!(!partial.join("audio.wav").exists());
    assert_eq!(fs::read_dir(older.parent().unwrap()).unwrap().count(), 2);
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
    let config = BackupDestination {
        destination: destination.to_string_lossy().into(),
        automatic: true,
        readable_content_acknowledged: false,
        include_audio: false,
        enabled: true,
        ..BackupDestination::default()
    };
    assert!(service.save_local_config(config.clone()).is_err());
    service
        .save_local_config(BackupDestination {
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
        .save_local_config(BackupDestination {
            automatic: false,
            ..current.config.local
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
        .save_local_config(BackupDestination {
            destination: destination.to_string_lossy().into(),
            automatic: true,
            readable_content_acknowledged: true,
            include_audio: false,
            enabled: true,
            ..BackupDestination::default()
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
    assert!(db.personal_backup_batch(None, 25).unwrap().is_empty());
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
        .save_local_config(BackupDestination {
            destination: destination.to_string_lossy().into(),
            automatic: true,
            readable_content_acknowledged: true,
            include_audio: false,
            enabled: true,
            ..BackupDestination::default()
        })
        .unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    for index in 0..11 {
        let id = uuid::Uuid::from_u128(index as u128 + 1).to_string();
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
        .save_local_config(BackupDestination {
            destination: destination.to_string_lossy().into(),
            automatic: false,
            readable_content_acknowledged: true,
            include_audio: false,
            enabled: true,
            ..BackupDestination::default()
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
        .save_local_config(BackupDestination {
            destination: destination.to_string_lossy().into(),
            automatic: true,
            readable_content_acknowledged: true,
            include_audio: false,
            enabled: true,
            ..BackupDestination::default()
        })
        .unwrap();
    fs::remove_dir(destination).unwrap();
    service
        .save_local_config(BackupDestination {
            automatic: false,
            ..service.status().unwrap().config.local
        })
        .unwrap();
    assert!(!new_service(root).status().unwrap().config.local.automatic);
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
            .save_local_config(BackupDestination {
                destination: destination.to_string_lossy().into(),
                automatic: true,
                readable_content_acknowledged: true,
                include_audio: false,
                enabled: true,
                ..BackupDestination::default()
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
        .save_local_config(BackupDestination {
            destination: destination.to_string_lossy().into(),
            automatic: true,
            readable_content_acknowledged: true,
            include_audio: false,
            enabled: true,
            ..BackupDestination::default()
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

fn enabled_destination(path: &Path) -> BackupDestination {
    BackupDestination {
        destination: path.to_string_lossy().into(),
        enabled: true,
        automatic: true,
        readable_content_acknowledged: true,
        ..Default::default()
    }
}
#[test]
fn defaults_and_legacy_migration_never_enable_cloud_or_expand_consent() {
    let defaults = BackupConfig::default();
    for config in [&defaults.local, &defaults.cloud] {
        assert!(
            !config.enabled
                && !config.automatic
                && !config.include_audio
                && !config.readable_content_acknowledged
        );
        assert_eq!(config.max_bytes, Some(5 * 1024 * 1024 * 1024));
    }
    for consent in [false, true] {
        let bytes=serde_json::to_vec(&serde_json::json!({"config":{"destination":"synthetic-folder","automatic":true,"includeAudio":false,"readableContentAcknowledged":consent},"jobs":{},"lastError":null})).unwrap();
        let state = decode_state(&bytes).unwrap();
        assert_eq!(state.config.local.enabled, consent);
        assert!(state.config.local.automatic);
        assert!(!state.config.local.include_audio);
        assert_eq!(state.config.local.max_bytes, None);
        assert!(
            state.config.local.include_transcript
                && state.config.local.include_summary
                && state.config.local.include_notes
        );
        assert!(!state.config.cloud.enabled);
    }
}
#[test]
fn content_selection_projects_json_speakers_and_every_sidecar() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let data = fixture();
    for mask in 1..8 {
        let selection = ContentSelection {
            transcript: mask & 1 != 0,
            summary: mask & 2 != 0,
            notes: mask & 4 != 0,
            audio: false,
        };
        let result = write_selected_bundle(
            &destination,
            "synthetic-id",
            &data,
            None,
            selection,
            &RejectAudio,
            None,
        )
        .unwrap();
        let bundle = verify_bundle(&result.path).unwrap();
        assert_eq!(bundle.data, selection.project(&data));
        let json = fs::read_to_string(result.path.join("recording.json")).unwrap();
        if !selection.transcript {
            assert!(!json.contains("A synthetic decision") && !json.contains("Synthetic speaker"));
            assert!(
                !result.path.join("transcript.md").exists()
                    && !result.path.join("transcript.srt").exists()
            );
        }
        if !selection.summary {
            assert!(
                !json.contains("Choose the test option") && !json.contains("Synthetic summary")
            );
            assert!(!result.path.join("summary.md").exists());
        }
        if !selection.notes {
            assert!(!json.contains("Synthetic note"));
            assert!(!result.path.join("notes.md").exists());
        }
        let db = DbHandle::open_in_memory().unwrap();
        let id = restore_bundle(
            &result.path,
            &bundle.preview.token,
            &db,
            &scratch.0.join("local"),
            &RejectAudio,
        )
        .unwrap();
        assert_eq!(
            db.personal_backup_snapshot(&id).unwrap().recording,
            selection.project(&data)
        );
    }
}
#[test]
fn schema_one_bundles_remain_restorable() {
    let scratch = Scratch::new();
    let path = bundle(&scratch.dir("destination"));
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("manifest.json")).unwrap()).unwrap();
    manifest["schema"] = serde_json::json!(1);
    for key in ["selection", "sourceKey", "exportedAt"] {
        manifest.as_object_mut().unwrap().remove(key);
    }
    fs::write(
        path.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert_eq!(verify_bundle(&path).unwrap().data, fixture());
}
#[test]
fn manifest_selection_cannot_hide_excluded_json_content() {
    let scratch = Scratch::new();
    let path = bundle(&scratch.dir("destination"));
    let mut manifest: Manifest =
        serde_json::from_slice(&fs::read(path.join("manifest.json")).unwrap()).unwrap();
    manifest.selection.as_mut().unwrap().notes = false;
    manifest.files.remove("notes.md");
    fs::remove_file(path.join("notes.md")).unwrap();
    fs::write(
        path.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(verify_bundle(&path).is_err());
}
#[test]
fn repeated_missing_audio_reuses_partial_text_until_audio_recovers() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let source = scratch.0.join("missing.enc");
    let selection = ContentSelection {
        transcript: true,
        summary: false,
        notes: true,
        audio: true,
    };
    let first = write_selected_bundle(
        &destination,
        "synthetic-id",
        &fixture(),
        Some(&source),
        selection,
        &RejectAudio,
        None,
    )
    .unwrap();
    assert!(first.partial);
    let second = write_selected_bundle(
        &destination,
        "synthetic-id",
        &fixture(),
        Some(&source),
        selection,
        &RejectAudio,
        Some(&first.path),
    )
    .unwrap();
    assert_eq!(second.path, first.path);
    assert_eq!(
        fs::read_dir(first.path.parent().unwrap()).unwrap().count(),
        1
    );
    let original = scratch.0.join("synthetic.wav");
    wav(&original);
    let codec = TestAudio([2; 32]);
    let encrypted = codec.encrypt(&original).unwrap();
    let third = write_selected_bundle(
        &destination,
        "synthetic-id",
        &fixture(),
        Some(&encrypted),
        selection,
        &codec,
        Some(&first.path),
    )
    .unwrap();
    assert!(!third.partial);
    assert_ne!(third.path, first.path);
    assert_eq!(
        verify_bundle(&third.path).unwrap().preview.audio_status,
        "included"
    );
    assert!(verify_bundle(&first.path).is_ok());
}
#[test]
fn readable_paths_are_safe_bounded_and_distinct() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let mut data = fixture();
    data.title = "../CON\\bad:*?<>|\u{202e} name ".repeat(10);
    data.title.truncate(500);
    let a = write_bundle(
        &destination,
        "synthetic-one",
        &data,
        None,
        false,
        &RejectAudio,
    )
    .unwrap();
    let b = write_bundle(
        &destination,
        "synthetic-two",
        &data,
        None,
        false,
        &RejectAudio,
    )
    .unwrap();
    assert_ne!(a.parent(), b.parent());
    let name = a.parent().unwrap().file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("2027-01-01"));
    assert!(name.len() < 260);
    assert!(!name
        .chars()
        .any(|c| matches!(c, ':' | '*' | '?' | '<' | '>' | '|' | '\\' | '\u{202e}')));
    assert!(a.starts_with(&destination));
    assert_eq!(verify_bundle(&a).unwrap().data, data);
}
#[test]
fn capacity_limits_pause_before_publication_and_retry_after_raise() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let service = new_service(scratch.dir("app"));
    let mut config = enabled_destination(&destination);
    config.max_bytes = Some(1);
    service.save_local_config(config).unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    seed(&db, &uuid::Uuid::new_v4().to_string());
    assert!(service.run(&db, true, None, &RejectAudio).is_err());
    assert_eq!(
        service.status().unwrap().destinations[0]
            .pause_reason
            .as_deref(),
        Some("limit")
    );
    assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
    let mut config = service.status().unwrap().config;
    config.local.max_bytes = Some(1024 * 1024);
    service.save_config(config).unwrap();
    service.run(&db, true, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().saved_count, 1);
    let usage = storage::Usage {
        bytes: 100,
        complete: true,
        error: None,
    };
    assert_eq!(
        storage::capacity(&usage, Some(storage::FREE_HEADROOM), None, 1),
        Err("free-space")
    );
    assert_eq!(storage::capacity(&usage, None, None, 1), Err("measurement"));
    assert_eq!(
        storage::capacity(
            &storage::Usage {
                complete: false,
                ..usage
            },
            Some(u64::MAX),
            None,
            1
        ),
        Err("measurement")
    );
}
#[test]
fn destinations_fail_independently_and_partial_status_remains_retryable() {
    let scratch = Scratch::new();
    let local = scratch.dir("local");
    let cloud = scratch.dir("cloud");
    let service = new_service(scratch.dir("app"));
    let mut cloud_config = enabled_destination(&cloud);
    cloud_config.include_audio = true;
    service
        .save_config(BackupConfig {
            local: enabled_destination(&local),
            cloud: cloud_config,
        })
        .unwrap();
    fs::remove_dir(&local).unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    seed(&db, &uuid::Uuid::new_v4().to_string());
    service.run(&db, true, None, &RejectAudio).unwrap();
    let status = service.status().unwrap();
    assert!(status.destinations[0].paused);
    assert_eq!(status.destinations[1].saved_count, 1);
    assert_eq!(status.destinations[1].partial_count, 1);
    let path = status.destinations[1].last_saved_path.clone();
    service.run(&db, true, None, &RejectAudio).unwrap();
    assert_eq!(
        service.status().unwrap().destinations[1].last_saved_path,
        path
    );
}
#[test]
fn batches_bound_scanned_unchanged_records_and_make_fair_progress() {
    let scratch = Scratch::new();
    let service = new_service(scratch.dir("app"));
    service
        .save_local_config(enabled_destination(&scratch.dir("destination")))
        .unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    for index in 1..=40 {
        seed(&db, &uuid::Uuid::from_u128(index).to_string());
    }
    service.run(&db, true, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().saved_count, 25);
    service.run(&db, false, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().saved_count, 35);
    service.run(&db, false, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().saved_count, 40);
    // Five unchanged rows were scanned after wrap, rather than scanning the entire library.
    assert_eq!(
        service.state.lock().unwrap().destinations["local"].cursor,
        Some(uuid::Uuid::from_u128(5).to_string())
    );
}
#[test]
fn operations_serialize_with_config_and_another_service_instance() {
    let scratch = Scratch::new();
    let root = scratch.dir("app");
    let a = new_service(root.clone());
    let b = new_service(root);
    let guard = a.begin().unwrap();
    assert!(a.save_config(BackupConfig::default()).is_err());
    assert!(b.begin().is_err());
    drop(guard);
    assert!(b.begin().is_ok());
}
#[cfg(unix)]
#[test]
fn accounting_never_follows_links_and_marks_partial_measurements() {
    let scratch = Scratch::new();
    let owned = scratch.dir("owned");
    let other = scratch.dir("other");
    fs::write(other.join("sentinel"), vec![1; 100]).unwrap();
    std::os::unix::fs::symlink(&other, owned.join("link")).unwrap();
    let usage = storage::measure(&owned);
    assert!(!usage.complete);
    assert_eq!(usage.bytes, 0);
    assert_eq!(fs::read(other.join("sentinel")).unwrap().len(), 100);
}
#[test]
fn cleanup_preview_is_read_only_and_excludes_newest_unknown_and_changed_files() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let old = bundle(&destination);
    std::thread::sleep(Duration::from_millis(3));
    let new = bundle(&destination);
    let preview = storage::preview_cleanup("local", &destination).unwrap();
    assert!(preview.complete);
    assert!(!preview.deletion_available);
    assert_eq!(preview.revisions.len(), 1);
    assert_eq!(preview.revisions[0].path, old.to_string_lossy());
    assert!(old.exists() && new.exists());
    fs::write(old.join("unowned.txt"), b"synthetic sentinel").unwrap();
    let preview = storage::preview_cleanup("local", &destination).unwrap();
    assert!(!preview.complete && preview.revisions.is_empty());
    assert!(old.join("unowned.txt").exists());
}

#[test]
fn missing_optional_audio_retains_selected_text_regression() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let path = write_bundle(
        &destination,
        "synthetic-id",
        &fixture(),
        Some(&scratch.0.join("missing.enc")),
        true,
        &RejectAudio,
    )
    .expect("missing optional audio must preserve a usable text backup");
    assert_eq!(verify_bundle(&path).unwrap().data, fixture());
    assert_eq!(
        verify_bundle(&path).unwrap().preview.audio_status,
        "unavailable"
    );
}
#[test]
fn recap_only_keeps_capture_warning_without_transcript_or_speaker_content() {
    let scratch = Scratch::new();
    let mut data = fixture();
    data.completion_state = Some("incomplete".into());
    let selection = ContentSelection {
        transcript: false,
        summary: true,
        notes: false,
        audio: false,
    };
    let result = write_selected_bundle(
        &scratch.dir("destination"),
        "synthetic-id",
        &data,
        None,
        selection,
        &RejectAudio,
        None,
    )
    .unwrap();
    let bundle = verify_bundle(&result.path).unwrap();
    assert_eq!(
        bundle.preview.completion_state.as_deref(),
        Some("incomplete")
    );
    assert!(fs::read_to_string(result.path.join("summary.md"))
        .unwrap()
        .contains("Capture incomplete"));
    assert!(bundle.data.segments.is_empty() && bundle.data.speakers.is_empty());
}
#[test]
fn multibyte_titles_fit_filesystem_component_limits() {
    let scratch = Scratch::new();
    let mut data = fixture();
    data.title = "😀".repeat(100);
    let result = write_bundle(
        &scratch.dir("destination"),
        "synthetic-id",
        &data,
        None,
        false,
        &RejectAudio,
    )
    .unwrap();
    assert!(
        result
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .len()
            <= 255
    );
    assert_eq!(verify_bundle(&result).unwrap().data.title, data.title);
}
#[test]
fn corrupted_persisted_consent_blocks_cached_enabled_backup_until_explicit_save() {
    let scratch = Scratch::new();
    let root = scratch.dir("app");
    let destination = scratch.dir("destination");
    let service = new_service(root.clone());
    service
        .save_local_config(enabled_destination(&destination))
        .unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    seed(&db, &uuid::Uuid::new_v4().to_string());
    fs::write(
        root.join("personal-backup.json"),
        b"corrupt synthetic state",
    )
    .unwrap();
    assert!(service.run(&db, true, None, &RejectAudio).is_err());
    assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
    service
        .save_local_config(enabled_destination(&destination))
        .unwrap();
    service.run(&db, true, None, &RejectAudio).unwrap();
    assert_eq!(service.status().unwrap().saved_count, 1);
}
#[test]
fn cleanup_preserves_last_audio_when_newest_revision_is_partial_or_text_only() {
    let scratch = Scratch::new();
    let destination = scratch.dir("destination");
    let original = scratch.0.join("synthetic.wav");
    wav(&original);
    let codec = TestAudio([4; 32]);
    let encrypted = codec.encrypt(&original).unwrap();
    let full = write_bundle(
        &destination,
        "synthetic-id",
        &fixture(),
        Some(&encrypted),
        true,
        &codec,
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(3));
    let partial = write_bundle(
        &destination,
        "synthetic-id",
        &fixture(),
        None,
        true,
        &RejectAudio,
    )
    .unwrap();
    let preview = storage::preview_cleanup("local", &destination).unwrap();
    assert!(!preview
        .revisions
        .iter()
        .any(|item| Path::new(&item.path) == full));
    assert!(full.exists() && partial.exists());
    let mut manifest: Manifest =
        serde_json::from_slice(&fs::read(full.join("manifest.json")).unwrap()).unwrap();
    for entry in manifest.files.values_mut() {
        entry.bytes = u64::MAX;
    }
    fs::write(
        full.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    let preview = storage::preview_cleanup("local", &destination).unwrap();
    assert!(!preview.complete && preview.revisions.is_empty());
}

fn cleanup_fixture(scratch: &Scratch) -> (PersonalBackup, DbHandle, PathBuf, PathBuf) {
    let service = new_service(scratch.dir("app"));
    let destination = scratch.dir("destination");
    service
        .save_local_config(enabled_destination(&destination))
        .unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    seed(&db, &id);
    service.run(&db, true, None, &RejectAudio).unwrap();
    let old = PathBuf::from(service.status().unwrap().last_saved_path.unwrap());
    std::thread::sleep(Duration::from_millis(3));
    db.with_test_conn(|conn| {
        conn.execute(
            "UPDATE meeting SET title='Synthetic revised title' WHERE id=?1",
            [id],
        )
        .unwrap()
    });
    service.run(&db, true, None, &RejectAudio).unwrap();
    let new = PathBuf::from(service.status().unwrap().last_saved_path.unwrap());
    (service, db, old, new)
}
fn cleanup_preview(service: &PersonalBackup) -> storage::CleanupPreview {
    let _operation = service.begin().unwrap();
    let status = service.status().unwrap();
    let config = &status.config.local;
    cleanup::preview(service, "local", Path::new(&config.destination), config).unwrap()
}
#[cfg(unix)]
#[test]
fn cleanup_requires_explicit_selection_confirmation_and_keeps_original_library_and_latest() {
    let scratch = Scratch::new();
    let (service, db, old, new) = cleanup_fixture(&scratch);
    let preview = cleanup_preview(&service);
    assert!(preview.deletion_available);
    assert_eq!(preview.revisions.len(), 1);
    let token = preview.token.unwrap();
    let selected = vec![preview.revisions[0].token.clone()];
    assert!(cleanup::execute(&service, "local", &token, &selected, false, false).is_err());
    assert!(old.exists());
    let result = cleanup::execute(&service, "local", &token, &selected, true, false).unwrap();
    assert_eq!(result.removed_count, 1);
    assert_eq!(result.remaining_count, 0);
    assert_eq!(result.freed_bytes, preview.revisions[0].bytes);
    assert!(!old.exists());
    assert!(verify_bundle(&new).is_ok());
    assert_eq!(db.list_meetings().unwrap().len(), 1);
    assert!(!service.state.lock().unwrap().destinations["local"]
        .owned_revisions
        .contains_key(old.to_str().unwrap()));
    assert!(cleanup::execute(&service, "local", &token, &selected, true, false).is_err());
}
#[cfg(unix)]
#[test]
fn cleanup_refuses_changed_extra_files_and_stale_configuration_without_deletion() {
    let scratch = Scratch::new();
    let (service, _, old, new) = cleanup_fixture(&scratch);
    let preview = cleanup_preview(&service);
    let token = preview.token.unwrap();
    let selected = vec![preview.revisions[0].token.clone()];
    fs::write(old.join("unowned.txt"), b"synthetic user file").unwrap();
    assert!(cleanup::execute(&service, "local", &token, &selected, true, false).is_err());
    assert!(old.join("unowned.txt").exists() && new.exists());
    fs::remove_file(old.join("unowned.txt")).unwrap();
    let preview = cleanup_preview(&service);
    let mut config = service.status().unwrap().config;
    config.local.max_bytes = Some(6 * 1024 * 1024 * 1024);
    service.save_config(config).unwrap();
    assert!(cleanup::execute(
        &service,
        "local",
        &preview.token.unwrap(),
        &[preview.revisions[0].token.clone()],
        true,
        false
    )
    .is_err());
    assert!(old.exists() && new.exists());
}
#[test]
fn cleanup_never_adopts_copied_or_unregistered_backups() {
    let scratch = Scratch::new();
    let (service, _, old, _) = cleanup_fixture(&scratch);
    service
        .state
        .lock()
        .unwrap()
        .destinations
        .get_mut("local")
        .unwrap()
        .owned_revisions
        .clear();
    {
        let state = service.state.lock().unwrap();
        service.persist(&state).unwrap();
    }
    let preview = cleanup_preview(&service);
    assert!(!preview.deletion_available && preview.token.is_none() && preview.revisions.is_empty());
    assert!(old.exists());
}
#[cfg(unix)]
#[test]
fn cleanup_never_unlinks_hardlinked_or_symlinked_user_files() {
    let scratch = Scratch::new();
    let (service, _, old, new) = cleanup_fixture(&scratch);
    let notes = old.join("notes.md");
    let outside = scratch.0.join("user-notes");
    fs::hard_link(&notes, &outside).unwrap();
    let preview = cleanup_preview(&service);
    assert!(!preview.deletion_available);
    assert!(old.exists() && new.exists() && outside.exists());
    fs::remove_file(&outside).unwrap();
    let preview = cleanup_preview(&service);
    assert!(preview.deletion_available);
    let token = preview.token.unwrap();
    let selected = vec![preview.revisions[0].token.clone()];
    fs::rename(&notes, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &notes).unwrap();
    assert!(cleanup::execute(&service, "local", &token, &selected, true, false).is_err());
    assert!(outside.exists() && old.exists());
}
#[cfg(unix)]
#[test]
fn cleanup_cloud_requires_separate_propagation_acknowledgment() {
    let scratch = Scratch::new();
    let (service, _, old, _) = cleanup_fixture(&scratch);
    let mut state = service.state.lock().unwrap();
    state.config.cloud = state.config.local.clone();
    state.config.local = BackupDestination::default();
    let data = state.destinations.remove("local").unwrap();
    state.destinations.insert("cloud".into(), data);
    service.persist(&state).unwrap();
    drop(state);
    let preview = {
        let _operation = service.begin().unwrap();
        let status = service.status().unwrap();
        cleanup::preview(
            &service,
            "cloud",
            Path::new(&status.config.cloud.destination),
            &status.config.cloud,
        )
        .unwrap()
    };
    let token = preview.token.unwrap();
    let selected = vec![preview.revisions[0].token.clone()];
    assert!(cleanup::execute(&service, "cloud", &token, &selected, true, false).is_err());
    assert!(old.exists());
    let result = cleanup::execute(&service, "cloud", &token, &selected, true, true).unwrap();
    assert_eq!(result.removed_count, 1);
    assert!(!old.exists());
}
#[test]
fn removed_persisted_consent_does_not_use_cached_configuration() {
    let scratch = Scratch::new();
    let root = scratch.dir("app");
    let destination = scratch.dir("destination");
    let service = new_service(root.clone());
    service
        .save_local_config(enabled_destination(&destination))
        .unwrap();
    fs::remove_file(root.join("personal-backup.json")).unwrap();
    assert!(service
        .run(
            &DbHandle::open_in_memory().unwrap(),
            true,
            None,
            &RejectAudio
        )
        .is_err());
    assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
}

#[test]
fn unregistered_newer_copy_cannot_authorize_deleting_last_owned_copy() {
    let scratch = Scratch::new();
    let (service, _, old, new) = cleanup_fixture(&scratch);
    {
        let mut state = service.state.lock().unwrap();
        state
            .destinations
            .get_mut("local")
            .unwrap()
            .owned_revisions
            .remove(new.to_str().unwrap());
        service.persist(&state).unwrap();
    }
    let preview = cleanup_preview(&service);
    assert!(preview.revisions.is_empty() && !preview.deletion_available);
    assert!(old.exists() && new.exists());
}

#[cfg(unix)]
#[test]
fn cleanup_held_directory_cannot_follow_replaced_ancestor() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new();
    let (_, _, old, new) = cleanup_fixture(&scratch);
    let old_token = read_manifest(&old).unwrap().0;
    let new_token = read_manifest(&new).unwrap().0;
    let parent = old.parent().unwrap().to_path_buf();
    let detached = parent.with_extension("detached");
    let outside = scratch.dir("outside");
    let trap = outside.join(old.file_name().unwrap());
    fs::create_dir(&trap).unwrap();
    fs::write(trap.join("recording.json"), b"synthetic user file").unwrap();
    let result = cleanup::unix::remove_revision_with_hook(
        &old,
        &hash(&old_token),
        &new,
        &hash(&new_token),
        || {
            fs::rename(&parent, &detached).unwrap();
            symlink(&outside, &parent).unwrap();
        },
    )
    .unwrap();
    assert!(result.0);
    assert_eq!(
        fs::read(trap.join("recording.json")).unwrap(),
        b"synthetic user file"
    );
    assert!(verify_bundle(&new).is_ok());
    fs::remove_file(parent).unwrap();
}

#[cfg(unix)]
#[test]
fn cleanup_lost_cover_preserves_untouched_quarantine() {
    let scratch = Scratch::new();
    let (_, _, old, new) = cleanup_fixture(&scratch);
    let old_token = hash(&read_manifest(&old).unwrap().0);
    let new_token = hash(&read_manifest(&new).unwrap().0);
    let result =
        cleanup::unix::remove_revision_with_hook(&old, &old_token, &new, &new_token, || {
            fs::remove_file(new.join("manifest.json")).unwrap();
        });
    assert!(result.is_err());
    let retained = fs::read_dir(old.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("Cleanup pending")
        })
        .unwrap();
    assert_eq!(verify_bundle(&retained).unwrap().preview.token, old_token);
}

#[cfg(unix)]
#[test]
fn cleanup_fifo_substitution_is_rejected_without_waiting_for_writer() {
    use std::os::unix::ffi::OsStrExt;
    let scratch = Scratch::new();
    let (_, _, old, new) = cleanup_fixture(&scratch);
    let old_token = hash(&read_manifest(&old).unwrap().0);
    let new_token = hash(&read_manifest(&new).unwrap().0);
    let started = std::time::Instant::now();
    let result =
        cleanup::unix::remove_revision_with_hook(&old, &old_token, &new, &new_token, || {
            let file = old.join("recording.json");
            fs::remove_file(&file).unwrap();
            let name = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
            assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        });
    assert!(result.is_err());
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(verify_bundle(&new).is_ok());
}

#[test]
fn cleanup_preview_matches_platform_execution_support() {
    let scratch = Scratch::new();
    let (service, _, old, new) = cleanup_fixture(&scratch);
    let preview = cleanup_preview(&service);
    assert_eq!(preview.revisions.len(), 1);
    assert_eq!(preview.deletion_available, cfg!(unix));
    assert_eq!(preview.token.is_some(), cfg!(unix));
    #[cfg(not(unix))]
    assert!(cleanup::execute(
        &service,
        "local",
        "unavailable",
        &[preview.revisions[0].token.clone()],
        true,
        false
    )
    .is_err());
    assert!(old.exists() && new.exists());
}

#[test]
fn unchanged_legacy_backup_gets_readable_revision_without_renaming_old_copy() {
    for manual in [false, true] {
        let scratch = Scratch::new();
        let root = scratch.dir("app");
        let destination = scratch.dir("destination");
        let db = DbHandle::open_in_memory().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        seed(&db, &id);
        let data = db.personal_backup_snapshot(&id).unwrap().recording;
        let written = write_bundle(&destination, &id, &data, None, false, &RejectAudio).unwrap();
        let old = destination
            .join("Lumen")
            .join("Recordings")
            .join("legacy-hashed-copy");
        fs::rename(&written, &old).unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(old.join("manifest.json")).unwrap()).unwrap();
        manifest["schema"] = serde_json::json!(1);
        for key in ["selection", "sourceKey", "exportedAt"] {
            manifest.as_object_mut().unwrap().remove(key);
        }
        fs::write(
            old.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let old_bytes = fs::read(old.join("manifest.json")).unwrap();
        let mut fingerprint = serde_json::to_vec(&data).unwrap();
        fingerprint.push(0);
        fs::write(root.join("personal-backup.json"), serde_json::to_vec(&serde_json::json!({
            "config": {"destination":destination,"automatic":true,"includeAudio":false,"readableContentAcknowledged":true},
            "jobs": {id.clone(): {"fingerprint":hash(&fingerprint),"savedAt":1,"path":old,"error":null}},
            "lastError":null
        })).unwrap()).unwrap();
        let service = new_service(root);
        service.run(&db, manual, None, &RejectAudio).unwrap();
        let next = PathBuf::from(service.status().unwrap().last_saved_path.unwrap());
        assert_ne!(next, old);
        assert_eq!(read_manifest(&next).unwrap().1.schema, MANIFEST_SCHEMA);
        assert!(next
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("Synthetic"));
        assert_eq!(fs::read(old.join("manifest.json")).unwrap(), old_bytes);
        assert!(verify_bundle(&old).is_ok());
    }
}
