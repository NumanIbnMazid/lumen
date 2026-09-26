use super::{now_ms, DbError, DbHandle, SyncPushTable};
use rusqlite::{params, OptionalExtension};

impl DbHandle {
    /// Store the terminal audio failure before notifying webviews. Recap errors
    /// use the meeting status independently and must not imply lost audio.
    pub fn fail_recording_finalization(
        &self,
        recording_id: &str,
        duration_ms: i64,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let meeting_id: Option<String> = tx
            .query_row(
                "SELECT meeting_id FROM recording WHERE id = ?1 AND status != 'done'",
                params![recording_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(meeting_id) = meeting_id else {
            return Ok(());
        };
        tx.execute(
            "UPDATE recording SET status = 'failed', duration_ms = ?2 WHERE id = ?1",
            params![recording_id, duration_ms],
        )?;
        tx.execute(
            "UPDATE meeting SET status = 'failed', ended_at = ?2, duration_ms = ?3 WHERE id = ?1",
            params![meeting_id, now_ms(), duration_ms],
        )?;
        Self::sync_enqueue_row_push_conn(&tx, SyncPushTable::Recording, recording_id)?;
        Self::sync_enqueue_row_push_conn(&tx, SyncPushTable::Meeting, &meeting_id)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(db: &DbHandle, id: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO meeting(id, status, created_at) VALUES (?1, 'recording', 1)",
            [id],
        )
        .unwrap();
        conn.execute("INSERT INTO recording(id, meeting_id, status, created_at) VALUES (?1, ?1, 'recording', 1)", [id]).unwrap();
    }

    #[test]
    fn reopening_the_database_recovers_failure_without_a_webview_event() {
        let path =
            std::env::temp_dir().join(format!("lumen-save-state-{}.sqlite", uuid::Uuid::new_v4()));
        let open = || {
            let conn = rusqlite::Connection::open(&path).unwrap();
            super::super::register_runtime_sql_functions(&conn).unwrap();
            conn.execute_batch(super::super::SCHEMA).unwrap();
            DbHandle {
                conn: std::sync::Mutex::new(conn),
            }
        };
        {
            let db = open();
            seed(&db, "reopened-capture");
            db.fail_recording_finalization("reopened-capture", 48_000)
                .unwrap();
        }
        let db = open();
        let row = db.get_meeting("reopened-capture").unwrap().unwrap();
        assert_eq!(row.recording_status.as_deref(), Some("failed"));
        assert_eq!(row.duration_ms, Some(48_000));
        assert!(row.ended_at.is_some());
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn failure_is_durable_and_does_not_change_another_recording() {
        let db = DbHandle::open_in_memory().unwrap();
        seed(&db, "failed-capture");
        seed(&db, "other-capture");
        db.fail_recording_finalization("failed-capture", 48_000)
            .unwrap();
        let row = db.get_meeting("failed-capture").unwrap().unwrap();
        assert_eq!(row.recording_status.as_deref(), Some("failed"));
        assert_eq!(row.duration_ms, Some(48_000));
        assert!(row.ended_at.is_some());
        let other = db.get_meeting("other-capture").unwrap().unwrap();
        assert_eq!(other.recording_status.as_deref(), Some("recording"));
        assert_eq!(other.duration_ms, None);
    }

    #[test]
    fn saved_audio_and_duration_commit_together_and_late_failure_is_ignored() {
        let db = DbHandle::open_in_memory().unwrap();
        seed(&db, "saved-capture");
        db.finish_recording("saved-capture", "synthetic-encrypted-audio", 48_000)
            .unwrap();
        db.fail_recording_finalization("saved-capture", 1).unwrap();
        let row = db.get_meeting("saved-capture").unwrap().unwrap();
        assert_eq!(row.recording_status.as_deref(), Some("done"));
        assert_eq!(row.status, "done");
        assert_eq!(row.duration_ms, Some(48_000));
        assert!(row.ended_at.is_some());
    }

    #[test]
    fn failed_metadata_commit_cannot_leave_recording_saved() {
        let db = DbHandle::open_in_memory().unwrap();
        seed(&db, "rollback-capture");
        db.conn.lock().unwrap().execute_batch("CREATE TRIGGER reject_meeting_finish BEFORE UPDATE ON meeting WHEN NEW.status = 'done' BEGIN SELECT RAISE(ABORT, 'synthetic write failure'); END;").unwrap();
        assert!(db
            .finish_recording("rollback-capture", "synthetic-encrypted-audio", 48_000)
            .is_err());
        let row = db.get_meeting("rollback-capture").unwrap().unwrap();
        assert_eq!(row.status, "recording");
        assert_eq!(row.recording_status.as_deref(), Some("recording"));
        assert_eq!(row.duration_ms, None);
        db.fail_recording_finalization("rollback-capture", 48_000)
            .unwrap();
        assert_eq!(
            db.get_meeting("rollback-capture")
                .unwrap()
                .unwrap()
                .recording_status
                .as_deref(),
            Some("failed")
        );
    }
}
