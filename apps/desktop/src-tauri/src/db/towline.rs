//! Local-only integration metadata. Never queued for cloud transcript sync.
use super::{Connection as SqlConnection, DbError, DbHandle};
use crate::towline::{Connection, Error, Transfer};
use rusqlite::{params, OptionalExtension};

pub(super) fn init(conn: &SqlConnection) -> Result<(), DbError> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS towline_connection (owner TEXT PRIMARY KEY, body TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS towline_transfer (owner TEXT NOT NULL, origin TEXT NOT NULL, account_id TEXT NOT NULL,
        transfer_key TEXT NOT NULL, meeting_id TEXT NOT NULL, body TEXT NOT NULL,
        PRIMARY KEY(owner,origin,account_id,transfer_key),
        FOREIGN KEY(meeting_id) REFERENCES meeting(id) ON DELETE CASCADE);")?;
    Ok(())
}
impl DbHandle {
    pub(crate) fn towline_connection(&self, owner: &str) -> Result<Option<Connection>, Error> {
        let conn = self.conn.lock().map_err(|_| Error::Storage)?;
        let body: Option<String> = conn
            .query_row(
                "SELECT body FROM towline_connection WHERE owner=?1",
                [owner],
                |r| r.get(0),
            )
            .optional()?;
        body.map(|b| serde_json::from_str(&b).map_err(Error::from))
            .transpose()
    }
    pub(crate) fn towline_save_connection(&self, owner: &str, c: &Connection) -> Result<(), Error> {
        let conn = self.conn.lock().map_err(|_| Error::Storage)?;
        conn.execute(
            "INSERT INTO towline_connection(owner,body) VALUES(?1,?2)",
            params![owner, serde_json::to_string(c)?],
        )?;
        Ok(())
    }
    pub(crate) fn towline_verify_connection(
        &self,
        owner: &str,
        c: &Connection,
    ) -> Result<(), Error> {
        let count = self.conn.lock().map_err(|_| Error::Storage)?.execute(
            "UPDATE towline_connection SET body=?2 WHERE owner=?1",
            params![owner, serde_json::to_string(c)?],
        )?;
        if count == 1 {
            Ok(())
        } else {
            Err(Error::Storage)
        }
    }
    pub(crate) fn towline_delete_connection(&self, owner: &str) -> Result<(), Error> {
        self.conn
            .lock()
            .map_err(|_| Error::Storage)?
            .execute("DELETE FROM towline_connection WHERE owner=?1", [owner])?;
        Ok(())
    }
    pub(crate) fn towline_check_meeting(&self, owner: &str, id: &str) -> Result<(), Error> {
        let found: bool = self.conn.lock().map_err(|_| Error::Storage)?.query_row(
            "SELECT EXISTS(SELECT 1 FROM meeting WHERE id=?1 AND deleted_at IS NULL AND (COALESCE(user_id,'')='' OR user_id=?2))", params![id,owner], |r| r.get(0))?;
        if found {
            Ok(())
        } else {
            Err(Error::Meeting)
        }
    }
    pub(crate) fn towline_prepare(
        &self,
        owner: &str,
        proposal: Transfer,
    ) -> Result<Transfer, Error> {
        let conn = self.conn.lock().map_err(|_| Error::Storage)?;
        let old: Option<String> = conn.query_row("SELECT body FROM towline_transfer WHERE owner=?1 AND origin=?2 AND account_id=?3 AND transfer_key=?4",
            params![owner,proposal.origin,proposal.account_id,proposal.key], |r| r.get(0)).optional()?;
        if let Some(body) = old {
            let row: Transfer = serde_json::from_str(&body)?;
            if row.title != proposal.title
                || row.notes != proposal.notes
                || row.due != proposal.due
                || row.source_uri != proposal.source_uri
            {
                return Err(Error::Conflict);
            }
            return Ok(row);
        }
        conn.execute("INSERT INTO towline_transfer(owner,origin,account_id,transfer_key,meeting_id,body) VALUES(?1,?2,?3,?4,?5,?6)",
            params![owner,proposal.origin,proposal.account_id,proposal.key,proposal.meeting_id,serde_json::to_string(&proposal)?])?;
        Ok(proposal)
    }
    pub(crate) fn towline_get_transfer(
        &self,
        owner: &str,
        c: &Connection,
        key: &str,
    ) -> Result<Option<Transfer>, Error> {
        let conn = self.conn.lock().map_err(|_| Error::Storage)?;
        let body: Option<String> = conn.query_row("SELECT body FROM towline_transfer WHERE owner=?1 AND origin=?2 AND account_id=?3 AND transfer_key=?4",
            params![owner,c.origin,c.account_id,key], |r| r.get(0)).optional()?;
        body.map(|b| serde_json::from_str(&b).map_err(Error::from))
            .transpose()
    }
    pub(crate) fn towline_update_transfer(&self, owner: &str, row: &Transfer) -> Result<(), Error> {
        let count = self.conn.lock().map_err(|_| Error::Storage)?.execute(
            "UPDATE towline_transfer SET body=?5 WHERE owner=?1 AND origin=?2 AND account_id=?3 AND transfer_key=?4",
            params![owner,row.origin,row.account_id,row.key,serde_json::to_string(row)?])?;
        if count == 1 {
            Ok(())
        } else {
            Err(Error::Storage)
        }
    }
    pub fn towline_transfers(&self, owner: &str, meeting_id: &str) -> Result<Vec<Transfer>, Error> {
        self.towline_check_meeting(owner, meeting_id)?;
        let conn = self.conn.lock().map_err(|_| Error::Storage)?;
        let mut query = conn.prepare("SELECT body FROM towline_transfer WHERE owner=?1 AND meeting_id=?2 ORDER BY rowid DESC LIMIT 1000")?;
        let bodies = query.query_map(params![owner, meeting_id], |r| r.get::<_, String>(0))?;
        bodies
            .map(|body| Ok(serde_json::from_str(&body?)?))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::towline::TransferState;
    fn prepare_deleted_meeting_fixture(db: &DbHandle, meeting_id: &str) {
        db.insert_meeting(meeting_id).unwrap();
        for (owner, account, origin, state) in [
            (
                "owner",
                "account-a",
                "https://api.example.test",
                TransferState::Pending,
            ),
            (
                "owner",
                "account-b",
                "https://other.example.test",
                TransferState::Completed,
            ),
            (
                "other-owner",
                "account-a",
                "https://api.example.test",
                TransferState::Unavailable,
            ),
        ] {
            db.towline_prepare(
                owner,
                Transfer {
                    key: format!("synthetic-{meeting_id}"),
                    meeting_id: meeting_id.into(),
                    title: "Synthetic selected action".into(),
                    notes: "Synthetic reviewed details".into(),
                    due: None,
                    source_uri: format!("lumen://meeting/{meeting_id}"),
                    origin: origin.into(),
                    app_origin: "https://app.example.test".into(),
                    account_id: account.into(),
                    task_id: None,
                    state,
                    checked_at: None,
                    error: None,
                },
            )
            .unwrap();
        }
    }

    fn stored_transfer_count(db: &DbHandle, meeting_id: &str) -> i64 {
        let mut count = 0;
        db.with_test_conn(|conn| {
            count = conn
                .query_row(
                    "SELECT count(*) FROM towline_transfer WHERE meeting_id=?1",
                    [meeting_id],
                    |row| row.get(0),
                )
                .unwrap();
        });
        count
    }

    #[test]
    fn permanent_delete_removes_towline_payloads_in_every_destination_and_owner() {
        let db = DbHandle::open_in_memory().unwrap();
        let removed = "22222222-2222-4222-8222-222222222222";
        let retained = "33333333-3333-4333-8333-333333333333";
        prepare_deleted_meeting_fixture(&db, removed);
        prepare_deleted_meeting_fixture(&db, retained);
        db.delete_meeting(removed).unwrap();
        assert_eq!(
            stored_transfer_count(&db, removed),
            3,
            "trash remains restorable"
        );
        db.permanently_delete_meeting(removed).unwrap();
        assert_eq!(
            stored_transfer_count(&db, removed),
            0,
            "permanent deletion must erase selected action content"
        );
        assert_eq!(stored_transfer_count(&db, retained), 3);
    }

    #[test]
    fn empty_trash_batch_removes_towline_payloads_only_for_selected_meetings() {
        let db = DbHandle::open_in_memory().unwrap();
        let first = "22222222-2222-4222-8222-222222222222";
        let second = "33333333-3333-4333-8333-333333333333";
        let retained = "44444444-4444-4444-8444-444444444444";
        for id in [first, second, retained] {
            prepare_deleted_meeting_fixture(&db, id);
        }
        db.delete_meeting(first).unwrap();
        db.delete_meeting(second).unwrap();
        db.permanently_delete_meetings_by_id(&[first.into(), second.into()])
            .unwrap();
        assert_eq!(stored_transfer_count(&db, first), 0);
        assert_eq!(stored_transfer_count(&db, second), 0);
        assert_eq!(stored_transfer_count(&db, retained), 3);
        db.with_test_conn(|conn| {
            assert_eq!(
                conn.query_row("PRAGMA foreign_keys", [], |row| row.get::<_, i64>(0))
                    .unwrap(),
                1
            );
        });
    }

    #[test]
    fn saved_transfer_reopens_after_database_restart_and_concurrent_prepare_reuses_it() {
        let dir = std::env::temp_dir().join(format!("lumen-towline-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("synthetic.sqlite");
        let open = || {
            let conn = SqlConnection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE IF NOT EXISTS meeting(id TEXT PRIMARY KEY); INSERT OR IGNORE INTO meeting(id) VALUES('synthetic');").unwrap();
            init(&conn).unwrap();
            DbHandle {
                conn: std::sync::Mutex::new(conn),
            }
        };
        let row = Transfer {
            key: "action-one".into(),
            meeting_id: "synthetic".into(),
            title: "Reviewed".into(),
            notes: String::new(),
            due: None,
            source_uri: "lumen://meeting/22222222-2222-4222-8222-222222222222".into(),
            origin: "https://api.example.test".into(),
            app_origin: "https://app.example.test".into(),
            account_id: "account".into(),
            task_id: None,
            state: TransferState::Pending,
            checked_at: None,
            error: None,
        };
        {
            let db = open();
            db.towline_prepare("owner", row.clone()).unwrap();
        }
        let db = std::sync::Arc::new(open());
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let db = db.clone();
                let row = row.clone();
                std::thread::spawn(move || db.towline_prepare("owner", row).unwrap())
            })
            .collect();
        for handle in handles {
            assert_eq!(handle.join().unwrap().key, row.key);
        }
        db.with_test_conn(|c| {
            assert_eq!(
                c.query_row("SELECT count(*) FROM towline_transfer", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                1
            );
        });
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
