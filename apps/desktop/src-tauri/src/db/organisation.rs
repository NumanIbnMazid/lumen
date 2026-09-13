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
    /// Keep canonical sync names separate from deterministic display suffixes.
    /// The caller's pull transaction owns both the temporary name and reconciliation.
    pub(super) fn prepare_organisation_pull_conn(
        conn: &rusqlite::Connection,
        table: &str,
        id: &str,
        requested: &str,
        owner: Option<&str>,
        updated_at: i64,
    ) -> Result<Option<String>, DbError> {
        let existing: Option<(Option<String>, i64)> = conn
            .query_row(
                &format!("SELECT user_id, COALESCE(updated_at,0) FROM {table} WHERE id=?1"),
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((ref existing_owner, timestamp)) = existing {
            if existing_owner.as_deref().unwrap_or("") != owner.unwrap_or("") {
                return Err(DbError::PullApply(
                    "organisation row belongs to a different or unclaimed account".into(),
                ));
            }
            if timestamp > updated_at {
                return Ok(None);
            }
        }
        if owner.is_none_or(|value| value.trim().is_empty()) {
            // Unowned rows are not an account namespace we can reconcile or claim.
            let collision: bool = conn.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id<>?1 AND COALESCE(user_id,'')=COALESCE(?2,'') AND deleted_at IS NULL AND name=?3 COLLATE NOCASE)"),params![id,owner,requested],|r| r.get(0))?;
            if collision {
                return Err(DbError::PullApply(
                    "unowned organisation name collision".into(),
                ));
            }
            return Ok(Some(requested.to_owned()));
        }
        conn.execute(
            &format!("UPDATE {table} SET sync_name=name WHERE user_id=?1 AND sync_name IS NULL"),
            params![owner],
        )?;
        Ok(Some(Self::available_organisation_name_conn(
            conn, table, id, owner,
        )?))
    }

    fn available_organisation_name_conn(
        conn: &rusqlite::Connection,
        table: &str,
        id: &str,
        owner: Option<&str>,
    ) -> Result<String, DbError> {
        // Staging names are internal to the caller's transaction.
        for n in 0u64.. {
            let candidate = format!("__sync_pending_{id}_{n}");
            let taken: bool = conn.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE COALESCE(user_id,'')=COALESCE(?1,'') AND deleted_at IS NULL AND name=?2 COLLATE NOCASE)"),params![owner,candidate],|r|r.get(0))?;
            if !taken {
                return Ok(candidate);
            }
        }
        unreachable!()
    }

    pub(super) fn reconcile_organisation_names_conn(
        conn: &rusqlite::Connection,
        table: &str,
        owner: Option<&str>,
    ) -> Result<(), DbError> {
        let Some(owner) = owner.filter(|value| !value.trim().is_empty()) else {
            return Ok(());
        };
        conn.execute(
            &format!("UPDATE {table} SET sync_name=name WHERE user_id=?1 AND sync_name IS NULL"),
            params![owner],
        )?;
        let rows: Vec<(String, String, String)> = {
            let mut stmt = conn.prepare(&format!("SELECT id,COALESCE(sync_name,name),name FROM {table} WHERE user_id=?1 AND deleted_at IS NULL ORDER BY id"))?;
            let result = stmt
                .query_map(params![owner], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?;
            result
        };
        let mut reserved: std::collections::HashSet<String> = rows
            .iter()
            .map(|(_, name, _)| name.to_ascii_lowercase())
            .collect();
        let mut winners = std::collections::HashSet::new();
        let mut final_names = Vec::new();
        for (id, canonical, _) in &rows {
            let name = if winners.insert(canonical.to_ascii_lowercase()) {
                canonical.clone()
            } else {
                use sha2::Digest;
                let digest = format!("{:x}", sha2::Sha256::digest(id.as_bytes()));
                let mut index = 0u64;
                loop {
                    let suffix = if index == 0 {
                        format!(" ({})", &digest[..12])
                    } else {
                        format!(" ({}-{index})", &digest[..12])
                    };
                    let prefix: String = canonical
                        .chars()
                        .take(MAX_ORGANISATION_NAME_CHARS.saturating_sub(suffix.len()))
                        .collect();
                    let candidate = format!("{prefix}{suffix}");
                    if reserved.insert(candidate.to_ascii_lowercase()) {
                        break candidate;
                    }
                    index += 1;
                }
            };
            final_names.push((id, name));
        }
        // Reserve current and final names before staging: even user-typed names
        // that resemble a generated suffix or temporary name remain distinct.
        reserved.extend(rows.iter().map(|(_, _, name)| name.to_ascii_lowercase()));
        for (id, _) in &final_names {
            let mut n = 0u64;
            let temporary = loop {
                let candidate = format!("__sync_reconcile_{id}_{n}");
                if reserved.insert(candidate.to_ascii_lowercase()) {
                    break candidate;
                }
                n += 1;
            };
            conn.execute(
                &format!("UPDATE {table} SET name=?2 WHERE id=?1"),
                params![id, temporary],
            )?;
        }
        for (id, name) in final_names {
            conn.execute(
                &format!("UPDATE {table} SET name=?2 WHERE id=?1"),
                params![id, name],
            )?;
        }
        Ok(())
    }

    /// Backfill the newly replicated organisation tables without claiming rows
    /// whose references prove a different owner. Runs inside sign-in's transaction.
    pub(super) fn backfill_organisation_for_account_conn(
        conn: &rusqlite::Connection,
        uid: &str,
    ) -> Result<(), DbError> {
        use crate::sync::SyncPushTable as T;
        let marker = format!("organisation_sync_v1:{uid}");
        let first = conn
            .query_row(
                "SELECT 1 FROM app_meta WHERE key = ?1",
                params![marker],
                |_| Ok(()),
            )
            .optional()?
            .is_none();
        for (table, kind, foreign_references, owned_references) in [
            ("folder", T::Folder, "EXISTS (SELECT 1 FROM meeting m WHERE m.folder_id = source.id AND TRIM(COALESCE(m.user_id, '')) NOT IN ('', ?1))", "EXISTS (SELECT 1 FROM meeting m WHERE m.folder_id=source.id AND m.user_id=?1)"),
            ("tag", T::Tag, "EXISTS (SELECT 1 FROM meeting_tag mt JOIN meeting m ON m.id = mt.meeting_id WHERE mt.tag_id = source.id AND (TRIM(COALESCE(m.user_id, '')) NOT IN ('', ?1) OR TRIM(COALESCE(mt.user_id, '')) NOT IN ('', ?1)))", "EXISTS (SELECT 1 FROM meeting_tag mt JOIN meeting m ON m.id=mt.meeting_id WHERE mt.tag_id=source.id AND m.user_id=?1)"),
        ] {
            let adopt: Vec<String> = {
                let mut stmt = conn.prepare(&format!(
                    "SELECT source.id FROM {table} source WHERE TRIM(COALESCE(source.user_id, '')) = ''
                       AND NOT ({foreign_references})
                       AND (source.deleted_at IS NOT NULL OR NOT EXISTS (
                         SELECT 1 FROM {table} owned WHERE owned.user_id = ?1 AND owned.deleted_at IS NULL
                           AND owned.name = source.name COLLATE NOCASE) OR ({owned_references}))"
                ))?;
                let rows = stmt.query_map(params![uid], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for id in &adopt {
                let temporary = Self::available_organisation_name_conn(conn, table, id, Some(uid))?;
                conn.execute(&format!("UPDATE {table} SET user_id=?1, sync_name=COALESCE(sync_name,name), name=CASE WHEN deleted_at IS NULL THEN ?3 ELSE name END WHERE id=?2"),params![uid,id,temporary])?;
            }
            Self::reconcile_organisation_names_conn(conn, table, Some(uid))?;
            let ids = if first {
                let mut stmt = conn.prepare(&format!("SELECT id FROM {table} WHERE user_id = ?1"))?;
                let rows = stmt.query_map(params![uid], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
                rows
            } else { adopt };
            for id in ids {
                conn.execute(&format!("UPDATE {table} SET row_version = row_version + 1 WHERE id = ?1"), params![id])?;
                Self::sync_enqueue_row_push_conn(conn, kind, &id)?;
            }
        }
        let joins: Vec<(String, String)> = {
            let mut stmt = conn.prepare(
                "SELECT mt.meeting_id, mt.tag_id FROM meeting_tag mt
                   JOIN meeting m ON m.id = mt.meeting_id JOIN tag t ON t.id = mt.tag_id
                 WHERE m.user_id = ?1 AND t.user_id = ?1
                   AND (TRIM(COALESCE(mt.user_id, '')) = '' OR (?2 AND mt.user_id = ?1))",
            )?;
            let rows = stmt
                .query_map(params![uid, first], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        for (meeting_id, tag_id) in joins {
            conn.execute(
                "UPDATE meeting_tag SET user_id = ?3,
                row_version = row_version + 1
                WHERE meeting_id = ?1 AND tag_id = ?2",
                params![meeting_id, tag_id, uid],
            )?;
            Self::sync_enqueue_row_push_conn(
                conn,
                T::MeetingTag,
                &crate::sync::meeting_tag_row_id(&meeting_id, &tag_id),
            )?;
        }
        if first {
            let meetings: Vec<String> = {
                let mut stmt = conn.prepare("SELECT id FROM meeting WHERE user_id = ?1 AND
                    (calendar_attendees IS NOT NULL OR folder_id IN (SELECT id FROM folder WHERE user_id = ?1))")?;
                let rows = stmt
                    .query_map(params![uid], |r| r.get(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for id in meetings {
                conn.execute(
                    "UPDATE meeting SET row_version = row_version + 1 WHERE id = ?1",
                    params![id],
                )?;
                Self::sync_enqueue_row_push_conn(conn, T::Meeting, &id)?;
            }
            conn.execute(
                "INSERT INTO app_meta (key, value) VALUES (?1, '1')",
                params![marker],
            )?;
        }
        Ok(())
    }

    fn scope_user() -> Option<String> {
        crate::sync::supabase_auth::session_user_id()
    }

    /// Create a folder, or return the one that already has this name.
    pub fn create_folder(&self, name: &str, now_ms: i64) -> Result<FolderRow, DbError> {
        let name = normalize_organisation_name(name).ok_or(DbError::NotFound)?;
        let uid = Self::scope_user();
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        if let Some(existing) = tx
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
        tx.execute(
            "INSERT INTO folder (id, name, user_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![id, name, uid, now_ms],
        )?;
        Self::sync_enqueue_row_push_conn(&tx, crate::sync::SyncPushTable::Folder, &id)?;
        tx.commit()?;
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
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        // Every meeting this unfiles changed too, so each has to travel or the
        // other device keeps showing them inside a folder that is gone.
        let unfiled: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM meeting WHERE folder_id = ?1")?;
            let rows = stmt.query_map(params![folder_id], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        tx.execute(
            "UPDATE meeting SET folder_id = NULL,
                    folder_updated_at = MAX(COALESCE(folder_updated_at, updated_at, started_at, created_at, 0) + 1, ?2),
                    row_version = row_version + 1
             WHERE folder_id = ?1",
            params![folder_id, now_ms],
        )?;
        tx.execute(
            "UPDATE folder SET deleted_at = ?2, updated_at = MAX(updated_at + 1, ?2), row_version = row_version + 1
             WHERE id = ?1",
            params![folder_id, now_ms],
        )?;
        Self::sync_enqueue_row_push_conn(&tx, crate::sync::SyncPushTable::Folder, folder_id)?;
        for meeting_id in &unfiled {
            Self::sync_enqueue_row_push_conn(&tx, crate::sync::SyncPushTable::Meeting, meeting_id)?;
        }
        let owner: Option<String> = tx
            .query_row(
                "SELECT user_id FROM folder WHERE id=?1",
                params![folder_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Self::reconcile_organisation_names_conn(&tx, "folder", owner.as_deref())?;
        tx.commit()?;
        Ok(())
    }

    /// Move a meeting into a folder, or out of every folder with `None`.
    pub fn set_meeting_folder(
        &self,
        meeting_id: &str,
        folder_id: Option<&str>,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE meeting SET folder_id = ?2,
                    folder_updated_at = MAX(COALESCE(folder_updated_at, updated_at, started_at, created_at, 0) + 1, ?3),
                    row_version = row_version + 1
             WHERE id = ?1",
            params![meeting_id, folder_id, super::now_ms()],
        )?;
        Self::sync_enqueue_row_push_conn(&tx, crate::sync::SyncPushTable::Meeting, meeting_id)?;
        tx.commit()?;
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
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        if let Some(existing) = tx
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
        tx.execute(
            "INSERT INTO tag (id, name, color, user_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, name, color, uid, now_ms],
        )?;
        Self::sync_enqueue_row_push_conn(&tx, crate::sync::SyncPushTable::Tag, &id)?;
        tx.commit()?;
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
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        // Tombstone the joins instead of dropping them (LUM-0264). A dropped
        // row is indistinguishable from one that never existed, so the other
        // device would keep every meeting tagged with a tag this one deleted.
        let detached: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT meeting_id FROM meeting_tag WHERE tag_id = ?1 AND deleted_at IS NULL",
            )?;
            let rows = stmt.query_map(params![tag_id], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        tx.execute(
            "UPDATE meeting_tag SET deleted_at = ?2, updated_at = MAX(updated_at + 1, ?2),
                                    row_version = row_version + 1
             WHERE tag_id = ?1 AND deleted_at IS NULL",
            params![tag_id, now_ms],
        )?;
        tx.execute(
            "UPDATE tag SET deleted_at = ?2, updated_at = MAX(updated_at + 1, ?2), row_version = row_version + 1
             WHERE id = ?1",
            params![tag_id, now_ms],
        )?;
        Self::sync_enqueue_row_push_conn(&tx, crate::sync::SyncPushTable::Tag, tag_id)?;
        for meeting_id in &detached {
            Self::sync_enqueue_row_push_conn(
                &tx,
                crate::sync::SyncPushTable::MeetingTag,
                &crate::sync::meeting_tag_row_id(meeting_id, tag_id),
            )?;
        }
        let owner: Option<String> = tx
            .query_row(
                "SELECT user_id FROM tag WHERE id=?1",
                params![tag_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Self::reconcile_organisation_names_conn(&tx, "tag", owner.as_deref())?;
        tx.commit()?;
        Ok(())
    }

    /// Attach a tag. Attaching one twice is a no-op, not an error — the caller
    /// asked for a state that already holds.
    pub fn attach_tag(&self, meeting_id: &str, tag_id: &str, now_ms: i64) -> Result<(), DbError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        let uid = Self::scope_user();
        // Re-attaching a tag that was removed has to clear the tombstone and
        // bump the version, or the removal keeps winning on the other device.
        tx.execute(
            "INSERT INTO meeting_tag (meeting_id, tag_id, created_at, user_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?3)
             ON CONFLICT(meeting_id, tag_id) DO UPDATE SET
               deleted_at = NULL,
               updated_at = MAX(meeting_tag.updated_at + 1, ?3),
               user_id = COALESCE(meeting_tag.user_id, excluded.user_id),
               row_version = meeting_tag.row_version + 1
             WHERE meeting_tag.deleted_at IS NOT NULL",
            params![meeting_id, tag_id, now_ms, uid],
        )?;
        Self::sync_enqueue_row_push_conn(
            &tx,
            crate::sync::SyncPushTable::MeetingTag,
            &crate::sync::meeting_tag_row_id(meeting_id, tag_id),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn detach_tag(&self, meeting_id: &str, tag_id: &str) -> Result<(), DbError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        let now_ms = super::now_ms();
        tx.execute(
            "UPDATE meeting_tag SET deleted_at = ?3, updated_at = MAX(updated_at + 1, ?3),
                                    row_version = row_version + 1
             WHERE meeting_id = ?1 AND tag_id = ?2 AND deleted_at IS NULL",
            params![meeting_id, tag_id, now_ms],
        )?;
        Self::sync_enqueue_row_push_conn(
            &tx,
            crate::sync::SyncPushTable::MeetingTag,
            &crate::sync::meeting_tag_row_id(meeting_id, tag_id),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn tags_for_meeting(&self, meeting_id: &str) -> Result<Vec<TagRow>, DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT t.id, t.name, t.color, t.created_at
             FROM meeting_tag mt JOIN tag t ON t.id = mt.tag_id
             WHERE mt.meeting_id = ?1 AND mt.deleted_at IS NULL AND t.deleted_at IS NULL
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
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE meeting SET calendar_attendees = ?2,
                    updated_at = MAX(COALESCE(updated_at, started_at, created_at, 0) + 1, ?3),
                    row_version = row_version + 1
             WHERE id = ?1",
            params![meeting_id, json, super::now_ms()],
        )?;
        Self::sync_enqueue_row_push_conn(&tx, crate::sync::SyncPushTable::Meeting, meeting_id)?;
        tx.commit()?;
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

/// LUM-0264 — folders and tags leaving the device.
///
/// The failure this guards is not a crash. An incompletely wired sync table
/// diverges quietly: one device shows a tag, the other does not, and nobody
/// finds out until it matters. So these test the parts that are silent when
/// they are wrong — that a removal is a tombstone rather than a disappearance,
/// that a tombstone stops the row being read, and that every write leaves
/// something in the push queue.
#[cfg(test)]
mod sync_tests {
    use super::*;
    use crate::sync::SyncPushTable;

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

    fn queued(db: &DbHandle, table: SyncPushTable) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT row_id FROM sync_state WHERE table_name = ?1 ORDER BY row_id")
            .unwrap();
        let rows = stmt
            .query_map(params![table.as_str()], |r| r.get::<_, String>(0))
            .unwrap();
        rows.collect::<Result<Vec<_>, _>>().unwrap()
    }

    #[test]
    fn a_composite_key_round_trips_and_rejects_a_half() {
        let id = crate::sync::meeting_tag_row_id("m-1", "t-1");
        assert_eq!(
            crate::sync::split_meeting_tag_row_id(&id),
            Some(("m-1", "t-1"))
        );
        for bad in ["", "m-1", "|t-1", "m-1|"] {
            assert_eq!(
                crate::sync::split_meeting_tag_row_id(bad),
                None,
                "{bad:?} is not a pair and must not be guessed at"
            );
        }
    }

    #[test]
    fn creating_a_folder_or_tag_queues_it_for_push() {
        let db = db();
        let folder = db.create_folder("Clients", 100).unwrap();
        let tag = db.create_tag("urgent", None, 100).unwrap();
        assert_eq!(queued(&db, SyncPushTable::Folder), vec![folder.id]);
        assert_eq!(queued(&db, SyncPushTable::Tag), vec![tag.id]);
    }

    #[test]
    fn filing_a_meeting_queues_the_meeting_because_the_folder_is_its_column() {
        let db = db();
        seed_meeting(&db, "m-1");
        let folder = db.create_folder("Clients", 100).unwrap();
        db.set_meeting_folder("m-1", Some(&folder.id)).unwrap();
        assert!(
            queued(&db, SyncPushTable::Meeting).contains(&"m-1".to_string()),
            "folder_id lives on the meeting, so the meeting is what has to travel"
        );
    }

    #[test]
    fn removing_a_tag_leaves_a_tombstone_rather_than_nothing() {
        // The whole reason meeting_tag grew sync columns. A hard delete is
        // indistinguishable from a row that never existed, so the other device
        // would keep the tag forever.
        let db = db();
        seed_meeting(&db, "m-1");
        let tag = db.create_tag("urgent", None, 100).unwrap();
        db.attach_tag("m-1", &tag.id, 100).unwrap();
        assert_eq!(db.tags_for_meeting("m-1").unwrap().len(), 1);

        db.detach_tag("m-1", &tag.id).unwrap();
        assert!(
            db.tags_for_meeting("m-1").unwrap().is_empty(),
            "a detached tag must not read back"
        );
        let (rows, deleted): (i64, i64) = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*), COUNT(deleted_at) FROM meeting_tag
                 WHERE meeting_id = 'm-1' AND tag_id = ?1",
                params![tag.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!((rows, deleted), (1, 1), "the row stays, tombstoned");
        assert!(queued(&db, SyncPushTable::MeetingTag)
            .contains(&crate::sync::meeting_tag_row_id("m-1", &tag.id)));
    }

    #[test]
    fn re_attaching_clears_the_tombstone_and_moves_the_version_on() {
        // Otherwise the removal keeps winning last-write-wins on the other
        // device and the tag will not stay put.
        let db = db();
        seed_meeting(&db, "m-1");
        let tag = db.create_tag("urgent", None, 100).unwrap();
        db.attach_tag("m-1", &tag.id, 100).unwrap();
        db.detach_tag("m-1", &tag.id).unwrap();
        db.attach_tag("m-1", &tag.id, 300).unwrap();

        assert_eq!(db.tags_for_meeting("m-1").unwrap().len(), 1);
        let (deleted_at, version): (Option<i64>, i64) = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT deleted_at, row_version FROM meeting_tag
                 WHERE meeting_id = 'm-1' AND tag_id = ?1",
                params![tag.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(deleted_at, None);
        assert!(
            version >= 3,
            "each edit must move the version, got {version}"
        );
    }

    #[test]
    fn deleting_a_tag_tombstones_every_join_it_had() {
        let db = db();
        seed_meeting(&db, "m-1");
        seed_meeting(&db, "m-2");
        let tag = db.create_tag("urgent", None, 100).unwrap();
        db.attach_tag("m-1", &tag.id, 100).unwrap();
        db.attach_tag("m-2", &tag.id, 100).unwrap();

        db.delete_tag(&tag.id, 200).unwrap();

        assert!(db.tags_for_meeting("m-1").unwrap().is_empty());
        assert!(db.tags_for_meeting("m-2").unwrap().is_empty());
        let live: i64 = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM meeting_tag WHERE tag_id = ?1 AND deleted_at IS NULL",
                params![tag.id],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(live, 0);
        let queued_joins = queued(&db, SyncPushTable::MeetingTag);
        assert_eq!(
            queued_joins.len(),
            2,
            "both joins must travel: {queued_joins:?}"
        );
    }

    #[test]
    fn deleting_a_folder_queues_every_meeting_it_unfiled() {
        let db = db();
        seed_meeting(&db, "m-1");
        seed_meeting(&db, "m-2");
        let folder = db.create_folder("Clients", 100).unwrap();
        db.set_meeting_folder("m-1", Some(&folder.id)).unwrap();
        db.set_meeting_folder("m-2", Some(&folder.id)).unwrap();

        db.delete_folder(&folder.id, 200).unwrap();

        let meetings = queued(&db, SyncPushTable::Meeting);
        assert!(
            meetings.contains(&"m-1".to_string()) && meetings.contains(&"m-2".to_string()),
            "both meetings changed folder, so both must travel: {meetings:?}"
        );
        assert!(queued(&db, SyncPushTable::Folder).contains(&folder.id));
    }

    #[test]
    fn a_pulled_meeting_tag_needs_both_ends_present_first() {
        let db = db();
        seed_meeting(&db, "m-1");
        let row = crate::sync::MeetingTagPushRow {
            meeting_id: "m-1".into(),
            tag_id: "t-missing".into(),
            user_id: None,
            created_at: 1,
            updated_at: 1,
            deleted_at: None,
            row_version: 1,
        };
        db.run_pull_apply_transaction(|tx| {
            DbHandle::apply_meeting_tag_from_remote_pull_conn(tx, &row)
        })
        .expect_err("missing tag must defer the pull batch");
        let n: i64 = {
            let conn = db.conn.lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM meeting_tag", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(
            n, 0,
            "a join to a tag this device does not have is not a tag it can show"
        );
    }

    #[test]
    fn a_pulled_folder_tag_and_join_rebuild_the_filing() {
        let db = db();
        seed_meeting(&db, "m-1");
        let folder = crate::sync::FolderPushRow {
            id: "f-1".into(),
            name: "Clients".into(),
            user_id: None,
            created_at: 1,
            updated_at: 1,
            deleted_at: None,
            row_version: 1,
        };
        let tag = crate::sync::TagPushRow {
            id: "t-1".into(),
            name: "urgent".into(),
            color: None,
            user_id: None,
            created_at: 1,
            updated_at: 1,
            deleted_at: None,
            row_version: 1,
        };
        let join = crate::sync::MeetingTagPushRow {
            meeting_id: "m-1".into(),
            tag_id: "t-1".into(),
            user_id: None,
            created_at: 1,
            updated_at: 1,
            deleted_at: None,
            row_version: 1,
        };
        db.run_pull_apply_transaction(|tx| {
            DbHandle::apply_folder_from_remote_pull_conn(tx, &folder)?;
            DbHandle::apply_tag_from_remote_pull_conn(tx, &tag)?;
            DbHandle::apply_meeting_tag_from_remote_pull_conn(tx, &join)
        })
        .unwrap();

        assert_eq!(db.list_folders().unwrap().len(), 1);
        assert_eq!(db.list_tags().unwrap().len(), 1);
        let tags = db.tags_for_meeting("m-1").unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].name, "urgent");
    }

    #[test]
    fn a_pulled_tombstone_removes_the_tag_here_too() {
        let db = db();
        seed_meeting(&db, "m-1");
        let tag = db.create_tag("urgent", None, 100).unwrap();
        db.attach_tag("m-1", &tag.id, 100).unwrap();
        assert_eq!(db.tags_for_meeting("m-1").unwrap().len(), 1);

        let removal = crate::sync::MeetingTagPushRow {
            meeting_id: "m-1".into(),
            tag_id: tag.id.clone(),
            user_id: None,
            created_at: 100,
            updated_at: 500,
            deleted_at: Some(500),
            row_version: 2,
        };
        db.run_pull_apply_transaction(|tx| {
            DbHandle::apply_meeting_tag_from_remote_pull_conn(tx, &removal)
        })
        .unwrap();
        assert!(
            db.tags_for_meeting("m-1").unwrap().is_empty(),
            "an untag done on another device has to arrive here"
        );
    }

    #[test]
    fn an_older_remote_edit_does_not_overwrite_a_newer_local_one() {
        let db = db();
        let tag = db.create_tag("urgent", None, 500).unwrap();
        let stale = crate::sync::TagPushRow {
            id: tag.id.clone(),
            name: "stale name".into(),
            color: None,
            user_id: None,
            created_at: 1,
            updated_at: 100, // older than the local 500
            deleted_at: None,
            row_version: 1,
        };
        db.run_pull_apply_transaction(|tx| DbHandle::apply_tag_from_remote_pull_conn(tx, &stale))
            .unwrap();
        assert_eq!(db.list_tags().unwrap()[0].name, "urgent");
    }
}

#[cfg(test)]
mod sync_reliability_tests {
    use super::*;

    fn setup() -> DbHandle {
        let db = DbHandle::open_in_memory().unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute_batch("INSERT INTO meeting(id, status, created_at, updated_at, user_id) VALUES ('m', 'done', 1, 9000000000000, 'a');
            INSERT INTO folder(id,name,created_at,updated_at,user_id) VALUES ('f','Folder',1,100,'a');
            DELETE FROM sync_state;").unwrap();
        drop(conn);
        db
    }

    fn meeting(db: &DbHandle) -> (Option<String>, Option<String>, i64, i64, Option<i64>) {
        db.conn.lock().unwrap().query_row("SELECT folder_id,calendar_attendees,updated_at,row_version,folder_updated_at FROM meeting WHERE id='m'", [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap()
    }

    #[test]
    fn filing_attendees_and_unfiling_advance_an_already_consumed_meeting() {
        let db = setup();
        let original = meeting(&db);
        db.set_meeting_folder("m", Some("f")).unwrap();
        let filed = meeting(&db);
        assert_eq!(filed.0.as_deref(), Some("f"));
        assert!(filed.4 > original.4 && filed.3 > original.3);
        assert_eq!(
            filed.2, original.2,
            "filing leaves metadata authority unchanged"
        );
        db.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM sync_state", [])
            .unwrap();
        db.set_meeting_attendees("m", &["Synthetic invitee".into()])
            .unwrap();
        let attended = meeting(&db);
        assert!(attended.2 > filed.2 && attended.3 > filed.3);
        assert_eq!(
            db.conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT state FROM sync_state WHERE table_name='meeting' AND row_id='m'",
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            crate::sync::STATE_PENDING_PUSH
        );
        db.delete_folder("f", 50).unwrap();
        let unfiled = meeting(&db);
        assert_eq!(unfiled.0, None);
        assert!(unfiled.4 > attended.4 && unfiled.3 > attended.3);
        assert_eq!(
            unfiled.2, attended.2,
            "unfiling leaves metadata authority unchanged"
        );
    }

    #[test]
    fn a_queue_failure_rolls_back_filing_attendees_and_folder_deletion() {
        let db = setup();
        db.set_meeting_folder("m", Some("f")).unwrap();
        let before = meeting(&db);
        db.conn.lock().unwrap().execute_batch("DELETE FROM sync_state;
            CREATE TRIGGER fail_meeting_queue BEFORE INSERT ON sync_state WHEN NEW.table_name='meeting'
            BEGIN SELECT RAISE(ABORT, 'synthetic queue failure'); END;").unwrap();
        assert!(db.set_meeting_folder("m", None).is_err());
        assert_eq!(meeting(&db), before);
        assert!(db
            .set_meeting_attendees("m", &["Synthetic invitee".into()])
            .is_err());
        assert_eq!(meeting(&db), before);
        assert!(db.delete_folder("f", 200).is_err());
        assert_eq!(meeting(&db), before);
        assert_eq!(
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT deleted_at FROM folder WHERE id='f'", [], |r| r
                    .get::<_, Option<
                    i64,
                >>(
                    0
                ))
                .unwrap(),
            None
        );
        assert_eq!(
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM sync_state", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn legacy_organisation_backfill_is_account_scoped_and_repeatable() {
        let db = setup();
        db.conn.lock().unwrap().execute_batch("INSERT INTO meeting(id,status,created_at,user_id,folder_id) VALUES ('b-m','done',1,'b','foreign');
            INSERT INTO folder(id,name,user_id,created_at) VALUES ('legacy','Legacy',NULL,1),('foreign','Foreign',NULL,1),('collision','Folder',NULL,1),('owned-b','Other account','b',1);
            UPDATE meeting SET folder_id='legacy' WHERE id='m';
            INSERT INTO tag(id,name,user_id,created_at) VALUES ('legacy-tag','Legacy tag',NULL,1),('foreign-tag','Foreign tag',NULL,1);
            INSERT INTO meeting_tag(meeting_id,tag_id) VALUES ('m','legacy-tag'),('b-m','foreign-tag');
            DELETE FROM sync_state;").unwrap();
        db.stamp_cloud_actor_user_id_if_missing("a").unwrap();
        {
            let conn = db.conn.lock().unwrap();
            for (table, id, owner) in [
                ("folder", "legacy", Some("a")),
                ("folder", "foreign", None),
                ("folder", "collision", None),
                ("folder", "owned-b", Some("b")),
                ("tag", "legacy-tag", Some("a")),
                ("tag", "foreign-tag", None),
            ] {
                assert_eq!(
                    conn.query_row(
                        &format!("SELECT user_id FROM {table} WHERE id=?1"),
                        params![id],
                        |r| r.get::<_, Option<String>>(0)
                    )
                    .unwrap()
                    .as_deref(),
                    owner
                );
            }
            assert_eq!(
                conn.query_row(
                    "SELECT user_id FROM meeting_tag WHERE meeting_id='m'",
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                "a"
            );
            assert_eq!(
                conn.query_row(
                    "SELECT updated_at FROM meeting_tag WHERE meeting_id='m'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0,
                "queueing a legacy join preserves its original edit clock"
            );
            for (table, id) in [
                ("folder", "legacy"),
                ("folder", "f"),
                ("tag", "legacy-tag"),
                ("meeting_tag", "m|legacy-tag"),
            ] {
                assert_eq!(
                    conn.query_row(
                        "SELECT COUNT(*) FROM sync_state WHERE table_name=?1 AND row_id=?2",
                        params![table, id],
                        |r| r.get::<_, i64>(0)
                    )
                    .unwrap(),
                    1
                );
            }
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM sync_state WHERE row_id IN ('foreign','owned-b','foreign-tag','b-m|foreign-tag','collision')", [],|r|r.get::<_,i64>(0)).unwrap(),0);
            conn.execute(
                "DELETE FROM sync_state WHERE table_name IN ('folder','tag','meeting_tag')",
                [],
            )
            .unwrap();
        }
        db.stamp_cloud_actor_user_id_if_missing("a").unwrap();
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM sync_state WHERE table_name IN ('folder','tag','meeting_tag')", [],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
}

#[cfg(test)]
mod convergence_tests {
    use super::*;

    fn folder(id: &str, name: &str, owner: Option<&str>) -> crate::sync::FolderPushRow {
        crate::sync::FolderPushRow {
            id: id.into(),
            name: name.into(),
            user_id: owner.map(str::to_string),
            created_at: 1,
            updated_at: 100,
            deleted_at: None,
            row_version: 1,
        }
    }

    fn names(db: &DbHandle) -> Vec<(String, String)> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id,name FROM folder ORDER BY id")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn collision_names_converge_in_opposite_orders_and_replays_preserve_filing() {
        let a = DbHandle::open_in_memory().unwrap();
        let b = DbHandle::open_in_memory().unwrap();
        let rows = [
            folder("a", "Work", Some("owner")),
            folder("b", "work", Some("owner")),
            folder("c", "work (b)", Some("owner")),
        ];
        for (db, order) in [(&a, vec![0, 1, 2]), (&b, vec![2, 1, 0])] {
            for i in order {
                db.run_pull_apply_transaction(|tx| {
                    DbHandle::apply_folder_from_remote_pull_conn(tx, &rows[i])
                })
                .unwrap();
            }
            db.conn.lock().unwrap().execute("INSERT INTO meeting(id,status,created_at,user_id,folder_id) VALUES ('m','done',1,'owner','b')", []).unwrap();
            for row in &rows {
                db.run_pull_apply_transaction(|tx| {
                    DbHandle::apply_folder_from_remote_pull_conn(tx, row)
                })
                .unwrap();
            }
            assert_eq!(
                db.meeting_row_for_cloud_push("m")
                    .unwrap()
                    .unwrap()
                    .folder_id
                    .as_deref(),
                Some("b")
            );
            assert_eq!(names(db).len(), 3);
        }
        assert_eq!(names(&a), names(&b));
        assert_eq!(
            a.folder_row_for_cloud_push("b").unwrap().unwrap().name,
            "work"
        );
        assert_eq!(names(&a)[0].1, "Work");
        assert_ne!(names(&a)[1].1.to_ascii_lowercase(), "work");
        let before = names(&a);
        let mut stale = rows[1].clone();
        stale.name = "Stale".into();
        stale.updated_at = 50;
        a.run_pull_apply_transaction(|tx| DbHandle::apply_folder_from_remote_pull_conn(tx, &stale))
            .unwrap();
        assert_eq!(names(&a), before);
    }

    #[test]
    fn owned_legacy_collisions_adopt_without_moving_joins_and_unknown_ones_stay_unclaimed() {
        let db = DbHandle::open_in_memory().unwrap();
        db.conn.lock().unwrap().execute_batch("INSERT INTO folder(id,name,user_id,created_at) VALUES ('owned','Work','owner',1),('legacy','work',NULL,1),('unknown','WORK',' ',1);
            INSERT INTO tag(id,name,user_id,created_at) VALUES ('owned','Urgent','owner',1),('legacy','urgent',NULL,1);
            INSERT INTO meeting(id,status,created_at,user_id,folder_id) VALUES ('m','done',1,'owner','legacy');
            INSERT INTO meeting_tag(meeting_id,tag_id) VALUES ('m','legacy');").unwrap();
        db.stamp_cloud_actor_user_id_if_missing("owner").unwrap();
        for table in ["folder", "tag"] {
            let conn = db.conn.lock().unwrap();
            assert_eq!(
                conn.query_row(
                    &format!("SELECT user_id FROM {table} WHERE id='legacy'"),
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                "owner"
            );
            assert_eq!(
                conn.query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE user_id='owner'"),
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                2
            );
        }
        assert_eq!(
            db.folder_row_for_cloud_push("unknown")
                .unwrap()
                .unwrap()
                .user_id
                .as_deref(),
            Some(" ")
        );
        assert_eq!(
            db.meeting_row_for_cloud_push("m")
                .unwrap()
                .unwrap()
                .folder_id
                .as_deref(),
            Some("legacy")
        );
        assert_eq!(db.tags_for_meeting("m").unwrap()[0].id, "legacy");
        assert_eq!(
            db.tag_row_for_cloud_push("legacy").unwrap().unwrap().name,
            "urgent"
        );
        let before = names(&db);
        db.stamp_cloud_actor_user_id_if_missing("owner").unwrap();
        assert_eq!(names(&db), before);
    }

    #[test]
    fn staged_name_failure_rolls_back_without_changing_a_filing_or_cursor() {
        let db = DbHandle::open_in_memory().unwrap();
        let a = folder("a", "Work", Some("owner"));
        db.run_pull_apply_transaction(|tx| DbHandle::apply_folder_from_remote_pull_conn(tx, &a))
            .unwrap();
        db.conn.lock().unwrap().execute_batch("INSERT INTO meeting(id,status,created_at,user_id,folder_id) VALUES ('m','done',1,'owner','a');
            CREATE TRIGGER synthetic_name_failure BEFORE UPDATE OF name ON folder WHEN NEW.id='b' AND NEW.name NOT LIKE '__sync_%' BEGIN SELECT RAISE(ABORT,'synthetic name failure'); END;").unwrap();
        let b = folder("b", "work", Some("owner"));
        assert!(db
            .run_pull_apply_transaction(|tx| DbHandle::apply_folder_from_remote_pull_conn(tx, &b))
            .is_err());
        assert_eq!(names(&db), vec![("a".into(), "Work".into())]);
        assert_eq!(
            db.meeting_row_for_cloud_push("m")
                .unwrap()
                .unwrap()
                .folder_id
                .as_deref(),
            Some("a")
        );
    }

    #[test]
    fn deleting_a_colliding_winner_restores_the_remaining_name_without_reparenting() {
        let db = DbHandle::open_in_memory().unwrap();
        for row in [
            folder("a", "Work", Some("owner")),
            folder("b", "work", Some("owner")),
        ] {
            db.run_pull_apply_transaction(|tx| {
                DbHandle::apply_folder_from_remote_pull_conn(tx, &row)
            })
            .unwrap();
        }
        db.conn.lock().unwrap().execute("INSERT INTO meeting(id,status,created_at,user_id,folder_id) VALUES ('m','done',1,'owner','b')",[]).unwrap();
        db.delete_folder("a", 200).unwrap();
        assert_eq!(names(&db)[1].1, "work");
        assert_eq!(
            db.meeting_row_for_cloud_push("m")
                .unwrap()
                .unwrap()
                .folder_id
                .as_deref(),
            Some("b")
        );
    }

    #[test]
    fn tag_collisions_preserve_both_join_states_and_colors_in_opposite_orders() {
        let mut snapshots = Vec::new();
        for order in [["a", "b"], ["b", "a"]] {
            let db = DbHandle::open_in_memory().unwrap();
            db.conn.lock().unwrap().execute("INSERT INTO meeting(id,status,created_at,user_id) VALUES ('m','done',1,'owner')",[]).unwrap();
            for id in order {
                let row = crate::sync::TagPushRow {
                    id: id.into(),
                    name: if id == "a" { "Urgent" } else { "urgent" }.into(),
                    color: Some(id.into()),
                    user_id: Some("owner".into()),
                    created_at: 1,
                    updated_at: 100,
                    deleted_at: None,
                    row_version: 1,
                };
                db.run_pull_apply_transaction(|tx| {
                    DbHandle::apply_tag_from_remote_pull_conn(tx, &row)
                })
                .unwrap();
                let join = crate::sync::MeetingTagPushRow {
                    meeting_id: "m".into(),
                    tag_id: id.into(),
                    user_id: Some("owner".into()),
                    created_at: 1,
                    updated_at: 100,
                    deleted_at: if id == "b" { Some(100) } else { None },
                    row_version: 1,
                };
                db.run_pull_apply_transaction(|tx| {
                    DbHandle::apply_meeting_tag_from_remote_pull_conn(tx, &join)
                })
                .unwrap();
            }
            assert_eq!(db.tags_for_meeting("m").unwrap()[0].id, "a");
            assert_eq!(db.tags_for_meeting("m").unwrap().len(), 1);
            assert_eq!(
                db.tag_row_for_cloud_push("b")
                    .unwrap()
                    .unwrap()
                    .color
                    .as_deref(),
                Some("b")
            );
            let conn = db.conn.lock().unwrap();
            let mut stmt=conn.prepare("SELECT t.id,t.name,mt.deleted_at FROM tag t JOIN meeting_tag mt ON mt.tag_id=t.id ORDER BY t.id").unwrap();
            snapshots.push(
                stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
            );
        }
        assert_eq!(snapshots[0], snapshots[1]);
        assert_eq!(snapshots[0][1].2, Some(100));
    }

    #[test]
    fn remote_joins_cannot_attach_another_accounts_parent() {
        let db = DbHandle::open_in_memory().unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute_batch(
                "INSERT INTO meeting(id,status,created_at,user_id) VALUES ('m','done',1,'owner');
            INSERT INTO tag(id,name,user_id,created_at) VALUES ('foreign','Other','other',1);",
            )
            .unwrap();
        let row = crate::sync::MeetingTagPushRow {
            meeting_id: "m".into(),
            tag_id: "foreign".into(),
            user_id: Some("owner".into()),
            created_at: 1,
            updated_at: 100,
            deleted_at: None,
            row_version: 1,
        };
        assert!(db
            .run_pull_apply_transaction(|tx| DbHandle::apply_meeting_tag_from_remote_pull_conn(
                tx, &row
            ))
            .is_err());
        assert!(db.tags_for_meeting("m").unwrap().is_empty());
    }

    #[test]
    fn collisions_do_not_claim_unowned_or_other_account_rows_or_change_tombstones() {
        let db = DbHandle::open_in_memory().unwrap();
        let mut deleted = folder("deleted", "Work", Some("owner"));
        deleted.deleted_at = Some(100);
        for row in [
            folder("unowned", "Work", None),
            folder("other", "Work", Some("other")),
            deleted.clone(),
            folder("a", "Work", Some("owner")),
            folder("b", "WORK", Some("owner")),
        ] {
            db.run_pull_apply_transaction(|tx| {
                DbHandle::apply_folder_from_remote_pull_conn(tx, &row)
            })
            .unwrap();
        }
        assert_eq!(names(&db).len(), 5);
        assert_eq!(
            db.folder_row_for_cloud_push("unowned")
                .unwrap()
                .unwrap()
                .user_id,
            None
        );
        assert_eq!(
            db.folder_row_for_cloud_push("other")
                .unwrap()
                .unwrap()
                .user_id
                .as_deref(),
            Some("other")
        );
        assert_eq!(
            db.folder_row_for_cloud_push("deleted")
                .unwrap()
                .unwrap()
                .deleted_at,
            Some(100)
        );
        let mut hijack = folder("other", "Hijacked", Some("owner"));
        hijack.updated_at = 200;
        assert!(db
            .run_pull_apply_transaction(|tx| DbHandle::apply_folder_from_remote_pull_conn(
                tx, &hijack
            ))
            .is_err());
        assert_eq!(
            db.folder_row_for_cloud_push("other")
                .unwrap()
                .unwrap()
                .user_id
                .as_deref(),
            Some("other")
        );
    }
}
