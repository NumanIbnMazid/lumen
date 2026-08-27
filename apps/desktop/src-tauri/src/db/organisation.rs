//! Folders and tags for the meeting library (LUM-0258).
//!
//! # Why two shapes rather than one
//!
//! A meeting sits in at most one folder, the way a file sits in one directory,
//! so the folder is a column on the meeting. A meeting carries any number of
//! tags, so tags are a join table. Modelling folders as just another tag would
//! have made "which folder is this in?" a question with no single answer, and
//! every consumer would have had to invent a tie-break.
//!
//! # Names are unique per library, case-insensitively
//!
//! `Client` and `client` being two different tags is a filing system that fights
//! the person using it. Creating a name that already exists returns the existing
//! row rather than failing, so the common path — typing a tag you have used
//! before — does the obvious thing.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{DbError, DbHandle};

/// Long enough for a real label, short enough that a pasted paragraph cannot
/// become one.
pub const MAX_ORGANISATION_NAME_CHARS: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRow {
    pub id: String,
    pub name: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub created_at: i64,
}

/// Fold a typed name into the one form stored, or reject it.
///
/// Rejects rather than silently repairing: a folder the user cannot find
/// because it was renamed underneath them is worse than being told the name was
/// unusable.
pub fn normalize_organisation_name(raw: &str) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || collapsed.chars().any(char::is_control) {
        return None;
    }
    if collapsed.chars().count() > MAX_ORGANISATION_NAME_CHARS {
        return None;
    }
    Some(collapsed)
}

impl DbHandle {
    fn scope_user() -> Option<String> {
        crate::sync::supabase_auth::session_user_id()
    }

    /// Create a folder, or return the one that already has this name.
    pub fn create_folder(&self, name: &str, now_ms: i64) -> Result<FolderRow, DbError> {
        let name = normalize_organisation_name(name).ok_or(DbError::NotFound)?;
        let uid = Self::scope_user();
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = conn
            .query_row(
                "SELECT id, name, created_at FROM folder
                 WHERE deleted_at IS NULL AND COALESCE(user_id,'') = COALESCE(?1,'')
                   AND name = ?2 COLLATE NOCASE",
                params![uid, name],
                |r| {
                    Ok(FolderRow {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        created_at: r.get(2)?,
                    })
                },
            )
            .optional()?
        {
            return Ok(existing);
        }
        let id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO folder (id, name, user_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![id, name, uid, now_ms],
        )?;
        Ok(FolderRow {
            id,
            name,
            created_at: now_ms,
        })
    }

    pub fn list_folders(&self) -> Result<Vec<FolderRow>, DbError> {
        let uid = Self::scope_user();
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT id, name, created_at FROM folder
             WHERE deleted_at IS NULL AND COALESCE(user_id,'') = COALESCE(?1,'')
             ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map(params![uid], |r| {
            Ok(FolderRow {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    /// Soft-delete a folder. Meetings inside it are **not** deleted — they
    /// return to the unfiled library, because deleting a folder is a filing
    /// decision and deleting recordings is not.
    pub fn delete_folder(&self, folder_id: &str, now_ms: i64) -> Result<(), DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "UPDATE meeting SET folder_id = NULL WHERE folder_id = ?1",
            params![folder_id],
        )?;
        conn.execute(
            "UPDATE folder SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![folder_id, now_ms],
        )?;
        Ok(())
    }

    /// Move a meeting into a folder, or out of every folder with `None`.
    pub fn set_meeting_folder(
        &self,
        meeting_id: &str,
        folder_id: Option<&str>,
    ) -> Result<(), DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "UPDATE meeting SET folder_id = ?2 WHERE id = ?1",
            params![meeting_id, folder_id],
        )?;
        Ok(())
    }

    /// Create a tag, or return the one that already has this name.
    pub fn create_tag(
        &self,
        name: &str,
        color: Option<&str>,
        now_ms: i64,
    ) -> Result<TagRow, DbError> {
        let name = normalize_organisation_name(name).ok_or(DbError::NotFound)?;
        let uid = Self::scope_user();
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = conn
            .query_row(
                "SELECT id, name, color, created_at FROM tag
                 WHERE deleted_at IS NULL AND COALESCE(user_id,'') = COALESCE(?1,'')
                   AND name = ?2 COLLATE NOCASE",
                params![uid, name],
                |r| {
                    Ok(TagRow {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        color: r.get(2)?,
                        created_at: r.get(3)?,
                    })
                },
            )
            .optional()?
        {
            return Ok(existing);
        }
        let id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO tag (id, name, color, user_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, name, color, uid, now_ms],
        )?;
        Ok(TagRow {
            id,
            name,
            color: color.map(str::to_string),
            created_at: now_ms,
        })
    }

    pub fn list_tags(&self) -> Result<Vec<TagRow>, DbError> {
        let uid = Self::scope_user();
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT id, name, color, created_at FROM tag
             WHERE deleted_at IS NULL AND COALESCE(user_id,'') = COALESCE(?1,'')
             ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map(params![uid], |r| {
            Ok(TagRow {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    /// Soft-delete a tag and detach it from every meeting.
    pub fn delete_tag(&self, tag_id: &str, now_ms: i64) -> Result<(), DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute("DELETE FROM meeting_tag WHERE tag_id = ?1", params![tag_id])?;
        conn.execute(
            "UPDATE tag SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![tag_id, now_ms],
        )?;
        Ok(())
    }

    /// Attach a tag. Attaching one twice is a no-op, not an error — the caller
    /// asked for a state that already holds.
    pub fn attach_tag(&self, meeting_id: &str, tag_id: &str, now_ms: i64) -> Result<(), DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT INTO meeting_tag (meeting_id, tag_id, created_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(meeting_id, tag_id) DO NOTHING",
            params![meeting_id, tag_id, now_ms],
        )?;
        Ok(())
    }

    pub fn detach_tag(&self, meeting_id: &str, tag_id: &str) -> Result<(), DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "DELETE FROM meeting_tag WHERE meeting_id = ?1 AND tag_id = ?2",
            params![meeting_id, tag_id],
        )?;
        Ok(())
    }

    pub fn tags_for_meeting(&self, meeting_id: &str) -> Result<Vec<TagRow>, DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT t.id, t.name, t.color, t.created_at
             FROM meeting_tag mt JOIN tag t ON t.id = mt.tag_id
             WHERE mt.meeting_id = ?1 AND t.deleted_at IS NULL
             ORDER BY t.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map(params![meeting_id], |r| {
            Ok(TagRow {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> DbHandle {
        DbHandle::open_in_memory().expect("open in-memory DB")
    }

    fn seed_meeting(db: &DbHandle, id: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO meeting (id, title, status, created_at) VALUES (?1, ?1, 'done', 0)",
            params![id],
        )
        .expect("seed meeting");
    }

    #[test]
    fn a_name_that_cannot_be_filed_under_is_rejected() {
        assert_eq!(normalize_organisation_name(""), None);
        assert_eq!(normalize_organisation_name("   "), None);
        assert_eq!(normalize_organisation_name("bad\u{0}name"), None);
        assert_eq!(normalize_organisation_name(&"x".repeat(200)), None);
        assert_eq!(
            normalize_organisation_name("  Client   Calls \n"),
            Some("Client Calls".to_string())
        );
    }

    /// Typing a name you have used before should file under it, not create a
    /// near-duplicate you then have to notice.
    #[test]
    fn creating_a_name_that_exists_returns_the_existing_one() {
        let db = db();
        let first = db.create_folder("Clients", 100).unwrap();
        let again = db.create_folder("clients", 200).unwrap();
        assert_eq!(first.id, again.id);
        assert_eq!(again.name, "Clients", "the first spelling is kept");
        assert_eq!(db.list_folders().unwrap().len(), 1);

        let tag = db.create_tag("Urgent", None, 100).unwrap();
        assert_eq!(db.create_tag("URGENT", None, 200).unwrap().id, tag.id);
        assert_eq!(db.list_tags().unwrap().len(), 1);
    }

    #[test]
    fn a_meeting_sits_in_one_folder_and_moving_it_replaces_rather_than_adds() {
        let db = db();
        seed_meeting(&db, "m-1");
        let a = db.create_folder("A", 0).unwrap();
        let b = db.create_folder("B", 0).unwrap();
        db.set_meeting_folder("m-1", Some(&a.id)).unwrap();
        db.set_meeting_folder("m-1", Some(&b.id)).unwrap();

        let conn = db.conn.lock().unwrap();
        let folder: Option<String> = conn
            .query_row("SELECT folder_id FROM meeting WHERE id = 'm-1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(folder, Some(b.id));
    }

    /// Deleting a folder is a filing decision. Deleting recordings is not.
    #[test]
    fn deleting_a_folder_unfiles_its_meetings_and_keeps_them() {
        let db = db();
        seed_meeting(&db, "m-1");
        let folder = db.create_folder("Temp", 0).unwrap();
        db.set_meeting_folder("m-1", Some(&folder.id)).unwrap();
        db.delete_folder(&folder.id, 500).unwrap();

        assert!(db.list_folders().unwrap().is_empty());
        let conn = db.conn.lock().unwrap();
        let (exists, folder_id): (i64, Option<String>) = conn
            .query_row(
                "SELECT COUNT(*), MAX(folder_id) FROM meeting WHERE id = 'm-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(exists, 1, "the meeting must survive its folder");
        assert_eq!(folder_id, None, "and return to the unfiled library");
    }

    #[test]
    fn a_meeting_carries_many_tags_and_attaching_twice_is_not_an_error() {
        let db = db();
        seed_meeting(&db, "m-1");
        let urgent = db.create_tag("Urgent", Some("#f00"), 0).unwrap();
        let client = db.create_tag("Client", None, 0).unwrap();
        db.attach_tag("m-1", &urgent.id, 0).unwrap();
        db.attach_tag("m-1", &client.id, 0).unwrap();
        db.attach_tag("m-1", &urgent.id, 0).unwrap();

        let tags = db.tags_for_meeting("m-1").unwrap();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].name, "Client", "sorted by name");
        assert_eq!(tags[1].color.as_deref(), Some("#f00"));
    }

    #[test]
    fn detaching_a_tag_leaves_the_tag_itself_alone() {
        let db = db();
        seed_meeting(&db, "m-1");
        let tag = db.create_tag("Urgent", None, 0).unwrap();
        db.attach_tag("m-1", &tag.id, 0).unwrap();
        db.detach_tag("m-1", &tag.id).unwrap();
        assert!(db.tags_for_meeting("m-1").unwrap().is_empty());
        assert_eq!(db.list_tags().unwrap().len(), 1, "the tag still exists");
    }

    #[test]
    fn deleting_a_tag_removes_it_from_every_meeting() {
        let db = db();
        seed_meeting(&db, "m-1");
        seed_meeting(&db, "m-2");
        let tag = db.create_tag("Urgent", None, 0).unwrap();
        db.attach_tag("m-1", &tag.id, 0).unwrap();
        db.attach_tag("m-2", &tag.id, 0).unwrap();
        db.delete_tag(&tag.id, 500).unwrap();
        assert!(db.tags_for_meeting("m-1").unwrap().is_empty());
        assert!(db.tags_for_meeting("m-2").unwrap().is_empty());
        assert!(db.list_tags().unwrap().is_empty());
    }

    /// A tag nobody can filter by is decoration. These prove the page query
    /// actually narrows, including that the count and the rows agree — a filter
    /// that narrows the rows but not the total produces a pager to nowhere.
    #[test]
    fn the_library_page_narrows_to_one_tag_and_the_count_agrees() {
        let db = db();
        seed_meeting(&db, "m-1");
        seed_meeting(&db, "m-2");
        seed_meeting(&db, "m-3");
        let urgent = db.create_tag("Urgent", None, 0).unwrap();
        db.attach_tag("m-1", &urgent.id, 0).unwrap();
        db.attach_tag("m-3", &urgent.id, 0).unwrap();

        let all = db
            .search_meetings_page(None, None, None, None, "newest", 1, 50)
            .unwrap();
        assert_eq!(all.total, 3);

        let tagged = db
            .search_meetings_page_filtered(
                None,
                None,
                None,
                None,
                "newest",
                1,
                50,
                None,
                Some(&urgent.id),
            )
            .unwrap();
        assert_eq!(tagged.total, 2, "the count must narrow, not just the rows");
        assert_eq!(tagged.items.len(), 2);
        let ids: Vec<&str> = tagged.items.iter().map(|m| m.id.as_str()).collect();
        assert!(ids.contains(&"m-1") && ids.contains(&"m-3"));
        assert!(!ids.contains(&"m-2"));
    }

    #[test]
    fn the_library_page_narrows_to_one_folder() {
        let db = db();
        seed_meeting(&db, "m-1");
        seed_meeting(&db, "m-2");
        let clients = db.create_folder("Clients", 0).unwrap();
        db.set_meeting_folder("m-1", Some(&clients.id)).unwrap();

        let filed = db
            .search_meetings_page_filtered(
                None,
                None,
                None,
                None,
                "newest",
                1,
                50,
                Some(&clients.id),
                None,
            )
            .unwrap();
        assert_eq!(filed.total, 1);
        assert_eq!(filed.items[0].id, "m-1");
    }

    /// Both at once must intersect rather than union, or "Clients tagged Urgent"
    /// silently returns everything in either.
    #[test]
    fn a_folder_and_a_tag_together_intersect() {
        let db = db();
        for id in ["m-1", "m-2", "m-3"] {
            seed_meeting(&db, id);
        }
        let clients = db.create_folder("Clients", 0).unwrap();
        let urgent = db.create_tag("Urgent", None, 0).unwrap();
        db.set_meeting_folder("m-1", Some(&clients.id)).unwrap();
        db.set_meeting_folder("m-2", Some(&clients.id)).unwrap();
        db.attach_tag("m-1", &urgent.id, 0).unwrap();
        db.attach_tag("m-3", &urgent.id, 0).unwrap();

        let both = db
            .search_meetings_page_filtered(
                None,
                None,
                None,
                None,
                "newest",
                1,
                50,
                Some(&clients.id),
                Some(&urgent.id),
            )
            .unwrap();
        assert_eq!(both.total, 1, "only the meeting in both");
        assert_eq!(both.items[0].id, "m-1");
    }

    /// The unfiltered call is the one every existing caller makes, and it must
    /// keep meaning "everything".
    #[test]
    fn no_filter_still_means_the_whole_library() {
        let db = db();
        seed_meeting(&db, "m-1");
        seed_meeting(&db, "m-2");
        let tag = db.create_tag("Urgent", None, 0).unwrap();
        db.attach_tag("m-1", &tag.id, 0).unwrap();
        let page = db
            .search_meetings_page_filtered(None, None, None, None, "newest", 1, 50, None, None)
            .unwrap();
        assert_eq!(page.total, 2);
    }

    /// The reason these are new tables rather than a schema-version bump: a
    /// bump takes the backup-and-recreate path and destroys every local-only
    /// library. Opening an existing database must simply gain the tables.
    #[test]
    fn organisation_appears_on_an_existing_library_without_touching_it() {
        let db = db();
        seed_meeting(&db, "m-existing");
        // A second open of the same schema is what an upgrade looks like here.
        let conn = db.conn.lock().unwrap();
        conn.execute_batch(super::super::SCHEMA)
            .expect("re-running SCHEMA on a populated database must be safe");
        let meetings: i64 = conn
            .query_row("SELECT COUNT(*) FROM meeting", [], |r| r.get(0))
            .unwrap();
        assert_eq!(meetings, 1, "the library must survive gaining the tables");
    }
}

impl DbHandle {
    /// Remember who the invite said would be in the room (LUM-0261).
    ///
    /// Stored on the meeting rather than looked up later, because a calendar
    /// entry can be edited or deleted after the meeting has happened and the
    /// recap would then be built from a roster that no longer matches what was
    /// recorded.
    pub fn set_meeting_attendees(
        &self,
        meeting_id: &str,
        attendees: &[String],
    ) -> Result<(), DbError> {
        let json = serde_json::to_string(attendees).unwrap_or_else(|_| "[]".to_string());
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "UPDATE meeting SET calendar_attendees = ?2 WHERE id = ?1",
            params![meeting_id, json],
        )?;
        Ok(())
    }

    /// The invite's roster, or empty when the meeting did not come from one.
    pub fn meeting_attendees(&self, meeting_id: &str) -> Result<Vec<String>, DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let raw: Option<String> = conn
            .query_row(
                "SELECT calendar_attendees FROM meeting WHERE id = ?1",
                params![meeting_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        // A corrupt value reads as no roster. Losing a roster must never be why
        // a recap fails to generate.
        Ok(raw
            .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
            .unwrap_or_default())
    }
}
