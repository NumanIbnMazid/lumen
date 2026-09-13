use crate::db::DbHandle;
use crate::sync::{supabase_auth, turso, TranscriptDocumentPushRow};

fn document(text: &str) -> Vec<u8> {
    crate::db::document_codec::gzip_json_bytes(
        &serde_json::to_vec(&serde_json::json!({
            "schema":1, "speakers":[],
            "segments":[{"id":"synthetic-segment","start_ms":0,"end_ms":1000,"text":text}],
            "metadata":{"source":"synthetic"}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn remote_legacy(body: Vec<u8>) -> turso::FetchedTranscriptDocument {
    let actor = supabase_auth::TranscriptActorSnapshot::capture().unwrap();
    turso::open_fetched_transcript_document(
        TranscriptDocumentPushRow {
            meeting_id: "synthetic-meeting".into(),
            content_size: body.len() as i64,
            content: body.into(),
            segment_count: 1,
            doc_schema: 1,
            row_version: 10,
            user_id: Some("synthetic-account".into()),
            updated_at: 100,
            deleted_at: None,
            created_at: 100,
            model: None,
        },
        actor,
    )
    .unwrap()
    .unwrap()
}

fn assert_legacy_reconciliation(local: Option<&str>, remote_text: &str) {
    let _session = supabase_auth::test_session_guard();
    supabase_auth::test_reset_session_and_disk();
    let db = DbHandle::open_in_memory().unwrap();
    db.insert_meeting("synthetic-meeting").unwrap();
    supabase_auth::test_seed_session_for_user_with_access_token(
        "synthetic-account",
        "synthetic-token",
    );
    if let Some(text) = local {
        let body = document(text);
        let row = TranscriptDocumentPushRow {
            meeting_id: "synthetic-meeting".into(),
            content_size: body.len() as i64,
            content: body.into(),
            segment_count: 1,
            doc_schema: 1,
            row_version: 1,
            user_id: Some("synthetic-account".into()),
            updated_at: 1,
            deleted_at: None,
            created_at: 1,
            model: None,
        };
        db.run_pull_apply_transaction(|tx| {
            crate::db::transcript_document::apply_transcript_document_from_remote_pull_tx(tx, &row)
        })
        .unwrap();
    }
    let fetched = remote_legacy(document(remote_text));
    assert!(
        fetched.was_legacy,
        "single-document fetch must retain wire provenance"
    );
    db.reconcile_legacy_transcript_push_conflict(&fetched.actor, &fetched.row)
        .unwrap();
    assert_eq!(
        db.get_transcript_segments("synthetic-meeting").unwrap()[0].text,
        local.unwrap_or(remote_text)
    );
    let saved = db
        .transcript_document_row_for_cloud_push("synthetic-meeting")
        .unwrap()
        .unwrap();
    let different = local.is_some_and(|text| text != remote_text);
    assert_eq!(saved.row_version, if different { 1 } else { 11 });
    assert_eq!(
        db.list_meeting_conflicts("synthetic-meeting")
            .unwrap()
            .len(),
        usize::from(different)
    );
    db.with_test_conn(|conn| {
        let state: String = conn.query_row("SELECT state FROM sync_state WHERE table_name='transcript_document' AND row_id='synthetic-meeting'", [], |r| r.get(0)).unwrap();
        assert_eq!(state, crate::sync::STATE_PENDING_PUSH);
    });
    supabase_auth::test_reset_session_and_disk();
}

#[test]
fn legacy_conflict_cannot_overwrite_newer_local_text_at_a_lower_version() {
    assert_legacy_reconciliation(Some("Synthetic current text"), "Synthetic old text");
}

#[test]
fn legacy_conflict_recovers_an_empty_device_and_schedules_sealed_upload() {
    assert_legacy_reconciliation(None, "Synthetic old text");
}

#[test]
fn legacy_semantic_match_is_requeued_for_sealing_instead_of_acknowledged_plaintext() {
    assert_legacy_reconciliation(Some("Synthetic same text"), "Synthetic same text");
}
