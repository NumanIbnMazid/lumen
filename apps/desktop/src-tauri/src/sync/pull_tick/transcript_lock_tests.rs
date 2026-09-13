use super::apply_transcript_pull_batch;
use crate::db::DbHandle;
use crate::sync::{supabase_auth, turso::TranscriptPullBatch, TranscriptDocumentPushRow};

// Isolate a deadlock regression so a failing child cannot strand the shared
// session mutex and hang every other test in the test runner.
fn in_bounded_child(test_name: &str) -> bool {
    const CHILD: &str = "LUMEN_TRANSCRIPT_LOCK_TEST_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(test_name) {
        return true;
    }
    let filter = test_name.strip_prefix("lumen::").unwrap_or(test_name);
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", filter, "--nocapture"])
        .env(CHILD, test_name)
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(
                status.success(),
                "isolated transcript lock regression failed"
            );
            return false;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("guarded transcript operation deadlocked");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn batch(meeting: &str, legacy: bool, empty: bool) -> TranscriptPullBatch {
    let segments = if empty {
        serde_json::json!([])
    } else {
        serde_json::json!([{"id":format!("{meeting}-segment"),"start_ms":0,"end_ms":1000,"text":"Synthetic recovery"}])
    };
    let body = serde_json::to_vec(&serde_json::json!({
        "schema":1,"speakers":[],"segments":segments,"metadata":{"source":"synthetic"}
    }))
    .unwrap();
    let content = crate::db::document_codec::gzip_json_bytes(&body).unwrap();
    TranscriptPullBatch {
        rows: vec![TranscriptDocumentPushRow {
            meeting_id: meeting.into(),
            content_size: body.len() as i64,
            content: content.into(),
            segment_count: i64::from(!empty),
            doc_schema: 1,
            row_version: 1,
            user_id: None,
            updated_at: 100,
            deleted_at: None,
            created_at: 100,
            model: None,
        }],
        legacy_meeting_ids: if legacy {
            [meeting.into()].into_iter().collect()
        } else {
            Default::default()
        },
        locked: 0,
        max_watermark: Some((100, meeting.into())),
    }
}

#[test]
fn guarded_transcript_pull_materialises_ownerless_meetings_without_deadlock() {
    if !in_bounded_child(concat!(
        module_path!(),
        "::guarded_transcript_pull_materialises_ownerless_meetings_without_deadlock"
    )) {
        return;
    }
    let _session = supabase_auth::test_session_guard();
    supabase_auth::test_reset_session_and_disk();
    let db = DbHandle::open_in_memory().unwrap();
    supabase_auth::test_seed_session_for_user_with_access_token(
        "synthetic-account",
        "synthetic-token",
    );
    let actor = supabase_auth::TranscriptActorSnapshot::capture().unwrap();
    let _operation = crate::ipc::transcript_backup::TRANSCRIPT_KEY_OPERATION.blocking_lock();
    db.sync_pull_cursor_ensure_row(&actor.user_id, "transcript_document")
        .unwrap();
    for (case, owner) in [None, Some(""), Some("  ")].iter().enumerate() {
        for legacy in [false, true] {
            for empty in [false, true] {
                let meeting = format!("synthetic-{case}-{legacy}-{empty}");
                db.insert_meeting(&meeting).unwrap();
                db.with_test_conn(|conn| {
                    conn.execute(
                        "UPDATE meeting SET user_id=?1 WHERE id=?2",
                        rusqlite::params![owner, meeting],
                    )
                    .unwrap()
                });
                apply_transcript_pull_batch(&db, &actor, &batch(&meeting, legacy, empty)).unwrap();
                assert_eq!(
                    db.get_transcript_segments(&meeting).unwrap().len(),
                    usize::from(!empty)
                );
                db.with_test_conn(|conn| {
                    let owner: String = conn
                        .query_row(
                            "SELECT user_id FROM transcript_document WHERE meeting_id=?1",
                            [&meeting],
                            |r| r.get(0),
                        )
                        .unwrap();
                    assert_eq!(owner, actor.user_id);
                });
                assert_eq!(
                    db.sync_pull_cursor_read(&actor.user_id, "transcript_document")
                        .unwrap(),
                    (100, meeting)
                );
            }
        }
    }
    supabase_auth::test_reset_session_and_disk();
}

#[test]
fn guarded_transcript_pull_rejects_foreign_owners_and_rolls_back_the_batch() {
    let _session = supabase_auth::test_session_guard();
    supabase_auth::test_reset_session_and_disk();
    let db = DbHandle::open_in_memory().unwrap();
    supabase_auth::test_seed_session_for_user_with_access_token(
        "synthetic-account",
        "synthetic-token",
    );
    let actor = supabase_auth::TranscriptActorSnapshot::capture().unwrap();
    db.sync_pull_cursor_ensure_row(&actor.user_id, "transcript_document")
        .unwrap();
    for foreign in ["meeting", "document", "remote"] {
        let first = format!("synthetic-first-{foreign}");
        let second = format!("synthetic-second-{foreign}");
        for meeting in [&first, &second] {
            db.insert_meeting(meeting).unwrap();
            db.with_test_conn(|conn| {
                conn.execute("UPDATE meeting SET user_id=NULL WHERE id=?1", [meeting])
                    .unwrap()
            });
        }
        let mut incoming = batch(&first, false, false);
        incoming.rows.extend(batch(&second, false, false).rows);
        incoming.max_watermark = Some((100, second.clone()));
        match foreign {
            "meeting" => db.with_test_conn(|conn| {
                conn.execute("UPDATE meeting SET user_id='foreign-account' WHERE id=?1", [&second]).unwrap();
            }),
            "document" => db.with_test_conn(|conn| {
                conn.execute("INSERT INTO transcript_document(meeting_id, content, content_size, segment_count, user_id, created_at, updated_at) VALUES(?1, X'00', 1, 0, 'foreign-account', 1, 1)", [&second]).unwrap();
            }),
            _ => incoming.rows[1].user_id = Some("foreign-account".into()),
        }
        assert!(apply_transcript_pull_batch(&db, &actor, &incoming).is_err());
        assert!(db.get_transcript_segments(&first).unwrap().is_empty());
        db.with_test_conn(|conn| {
            let owner: Option<String> = conn
                .query_row("SELECT user_id FROM meeting WHERE id=?1", [&first], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(
                owner, None,
                "earlier ownership binding rolled back with the rejected row"
            );
        });
        assert_eq!(
            db.sync_pull_cursor_read(&actor.user_id, "transcript_document")
                .unwrap(),
            (0, String::new())
        );
    }
    supabase_auth::test_reset_session_and_disk();
}

#[test]
fn guarded_transcript_pull_checks_generation_after_waiting_for_database() {
    if !in_bounded_child(concat!(
        module_path!(),
        "::guarded_transcript_pull_checks_generation_after_waiting_for_database"
    )) {
        return;
    }
    let _session = supabase_auth::test_session_guard();
    supabase_auth::test_reset_session_and_disk();
    let db = std::sync::Arc::new(DbHandle::open_in_memory().unwrap());
    db.insert_meeting("synthetic-stale").unwrap();
    db.sync_pull_cursor_ensure_row("synthetic-account", "transcript_document")
        .unwrap();
    supabase_auth::test_seed_session_for_user_with_access_token(
        "synthetic-account",
        "synthetic-token",
    );
    let actor = supabase_auth::TranscriptActorSnapshot::capture().unwrap();
    let held = db.test_conn();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let worker_db = db.clone();
    let worker_barrier = barrier.clone();
    let worker = std::thread::spawn(move || {
        worker_barrier.wait();
        apply_transcript_pull_batch(&worker_db, &actor, &batch("synthetic-stale", false, false))
    });
    barrier.wait();
    // An ordinary local writer already holds DB. Account access must remain
    // possible while the guarded pull waits, and even A -> B -> A invalidates it.
    supabase_auth::test_seed_session_for_user_with_access_token("other-account", "other-token");
    supabase_auth::test_seed_session_for_user_with_access_token(
        "synthetic-account",
        "synthetic-token",
    );
    drop(held);
    assert!(worker.join().unwrap().is_err());
    assert!(db
        .get_transcript_segments("synthetic-stale")
        .unwrap()
        .is_empty());
    assert_eq!(
        db.sync_pull_cursor_read("synthetic-account", "transcript_document")
            .unwrap(),
        (0, String::new())
    );
    supabase_auth::test_reset_session_and_disk();
}
