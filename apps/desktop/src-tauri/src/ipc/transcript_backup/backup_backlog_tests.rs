use super::*;
use crate::sync::supabase_auth;

fn stored_document(db: &DbHandle, id: &str, document_owner: &str, meeting_owner: &str) {
    db.insert_meeting(id).unwrap();
    let body = crate::db::document_codec::gzip_json_bytes(
        b"{\"schema\":1,\"speakers\":[],\"segments\":[],\"metadata\":{\"source\":\"synthetic\"}}",
    )
    .unwrap();
    db.with_test_conn(|conn| {
        conn.execute("UPDATE meeting SET user_id=?1 WHERE id=?2", rusqlite::params![meeting_owner, id]).unwrap();
        conn.execute("INSERT INTO transcript_document(meeting_id,content,content_size,segment_count,user_id,updated_at,created_at) VALUES(?1,?2,100,0,?3,1,1)", rusqlite::params![id, body, document_owner]).unwrap();
        conn.execute("DELETE FROM sync_state WHERE row_id=?1", [id]).unwrap();
    });
}
fn queue(db: &DbHandle, id: &str) -> Option<String> {
    use rusqlite::OptionalExtension;
    db.with_test_conn(|conn| {
        conn.query_row(
            "SELECT state FROM sync_state WHERE table_name='transcript_document' AND row_id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .unwrap()
    })
}

#[test]
fn successful_recovery_requeues_existing_owned_transcripts_without_an_empty_remote_check() {
    let _session = supabase_auth::test_session_guard();
    supabase_auth::test_seed_session_for_user_with_access_token("synthetic-a", "synthetic-token");
    let actor = TranscriptActorSnapshot::capture().unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    stored_document(&db, "synthetic-owned", "synthetic-a", "synthetic-a");
    stored_document(&db, "synthetic-foreign", "synthetic-b", "synthetic-b");
    assert!(queue(&db, "synthetic-owned").is_none());
    finish_recovery(&db, &actor, "synthetic-key", |_| Ok(())).unwrap();
    assert_eq!(
        queue(&db, "synthetic-owned").as_deref(),
        Some(crate::sync::STATE_PENDING_PUSH)
    );
    assert!(queue(&db, "synthetic-foreign").is_none());
    supabase_auth::test_reset_session_and_disk();
}

#[test]
fn backlog_migration_is_account_scoped_idempotent_and_preserves_active_work() {
    let _session = supabase_auth::test_session_guard();
    supabase_auth::test_seed_session_for_user_with_access_token("synthetic-a", "synthetic-token");
    let actor = TranscriptActorSnapshot::capture().unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    for id in [
        "new", "clean", "pending", "inflight", "conflict", "deleted", "purged",
    ] {
        stored_document(&db, id, "synthetic-a", "synthetic-a");
    }
    stored_document(&db, "foreign", "synthetic-b", "synthetic-b");
    stored_document(&db, "mismatch", "synthetic-a", "synthetic-b");
    db.with_test_conn(|conn| {
        for (id, state) in [("clean", "clean"), ("pending", "pending_push"), ("inflight", "in_flight")] {
            conn.execute("INSERT INTO sync_state(table_name,row_id,state,last_error,server_version,attempts) VALUES('transcript_document',?1,?2,'synthetic retry',7,4)", rusqlite::params![id,state]).unwrap();
        }
        conn.execute("INSERT INTO sync_conflict(meeting_id,table_name,row_key,local_version,remote_version,local_blob,remote_blob,observed_at) VALUES('conflict','transcript_document','conflict',1,2,X'00',X'01',100)", []).unwrap();
        conn.execute("UPDATE transcript_document SET deleted_at=10 WHERE meeting_id='deleted'", []).unwrap();
        conn.execute("INSERT INTO locally_purged_meeting(id,purged_at) VALUES('purged',10)", []).unwrap();
    });
    assert_eq!(
        db.reconcile_transcript_backup_backlog(&actor, "key-one")
            .unwrap(),
        2
    );
    for id in ["new", "clean", "pending"] {
        assert_eq!(queue(&db, id).as_deref(), Some("pending_push"));
    }
    assert_eq!(queue(&db, "inflight").as_deref(), Some("in_flight"));
    for id in ["conflict", "deleted", "purged", "foreign", "mismatch"] {
        assert!(queue(&db, id).is_none());
    }
    db.with_test_conn(|conn| {
        for id in ["pending", "inflight"] {
            let details: (String,i64,i64) = conn.query_row("SELECT last_error,server_version,attempts FROM sync_state WHERE table_name='transcript_document' AND row_id=?1", [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
            assert_eq!(details, ("synthetic retry".into(),7,4));
        }
        conn.execute("DELETE FROM sync_state WHERE table_name='transcript_document' AND row_id='new'", []).unwrap();
    });
    assert_eq!(
        db.reconcile_transcript_backup_backlog(&actor, "key-one")
            .unwrap(),
        0
    );
    assert!(
        queue(&db, "new").is_none(),
        "drained uploads are not requeued on every sync tick"
    );
    assert_eq!(
        db.reconcile_transcript_backup_backlog(&actor, "key-two")
            .unwrap(),
        1
    );
    assert_eq!(queue(&db, "new").as_deref(), Some("pending_push"));
    assert_eq!(db.list_meeting_conflicts("conflict").unwrap().len(), 1);
    supabase_auth::test_reset_session_and_disk();
}

#[test]
fn backlog_marker_and_queue_rollback_together_and_retry_on_an_already_unlocked_device() {
    let _session = supabase_auth::test_session_guard();
    supabase_auth::test_seed_session_for_user_with_access_token("synthetic-a", "synthetic-token");
    let actor = TranscriptActorSnapshot::capture().unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    stored_document(&db, "synthetic-owned", "synthetic-a", "synthetic-a");
    db.with_test_conn(|conn| conn.execute_batch("CREATE TRIGGER reject_backlog_marker BEFORE INSERT ON app_meta WHEN NEW.key LIKE 'transcript_backup_backfill_v1:%' BEGIN SELECT RAISE(ABORT,'synthetic marker failure'); END").unwrap());
    let mut installed = false;
    assert!(finish_recovery(&db, &actor, "key-one", |_| {
        installed = true;
        Ok(())
    })
    .is_err());
    assert!(installed);
    assert!(queue(&db, "synthetic-owned").is_none());
    assert!(db
        .app_meta_text("transcript_backup_backfill_v1:synthetic-a")
        .unwrap()
        .is_none());
    db.with_test_conn(|conn| {
        conn.execute_batch("DROP TRIGGER reject_backlog_marker")
            .unwrap()
    });
    assert_eq!(
        db.reconcile_transcript_backup_backlog(&actor, "key-one")
            .unwrap(),
        1
    );
    assert_eq!(
        queue(&db, "synthetic-owned").as_deref(),
        Some("pending_push")
    );
    assert_eq!(
        db.app_meta_text("transcript_backup_backfill_v1:synthetic-a")
            .unwrap()
            .as_deref(),
        Some("key-one")
    );
    supabase_auth::test_reset_session_and_disk();
}

#[test]
fn stale_backup_actor_cannot_schedule_another_accounts_documents() {
    let _session = supabase_auth::test_session_guard();
    supabase_auth::test_seed_session_for_user_with_access_token("synthetic-a", "synthetic-token");
    let actor = TranscriptActorSnapshot::capture().unwrap();
    let db = DbHandle::open_in_memory().unwrap();
    stored_document(&db, "synthetic-owned", "synthetic-a", "synthetic-a");
    supabase_auth::test_seed_session_for_user_with_access_token("synthetic-b", "other-token");
    assert!(db
        .reconcile_transcript_backup_backlog(&actor, "key-one")
        .is_err());
    assert!(queue(&db, "synthetic-owned").is_none());
    assert!(db
        .app_meta_text("transcript_backup_backfill_v1:synthetic-a")
        .unwrap()
        .is_none());
    supabase_auth::test_reset_session_and_disk();
}
