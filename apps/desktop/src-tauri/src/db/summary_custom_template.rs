//! Persist recap custom templates in SQLite (brief: separate from `user_preferences` JSON).

use rusqlite::{params, Connection, OptionalExtension};

use crate::ipc::settings::{sanitize_summary_custom_templates, SummaryCustomTemplate};

use super::{DbError, DbHandle};

const SUMMARY_TEMPLATE_PREFS_KEY: &str = "summary_template_prefs";

#[derive(Debug, Clone, Default)]
pub struct SummaryTemplatePrefs {
    pub active_template_id: String,
    pub store_version: Option<i64>,
}

impl DbHandle {
    /// Replaces all custom templates for `user_id` (or local scope when `None`).
    pub fn replace_summary_custom_templates(
        &self,
        user_id: Option<&str>,
        templates: &[SummaryCustomTemplate],
        updated_at: i64,
    ) -> Result<(), DbError> {
        let sanitized = sanitize_summary_custom_templates(templates.to_vec());
        let uid = user_id.unwrap_or(crate::ipc::settings::LOCAL_PREFS_USER_ID);
        let conn = self.conn.lock().unwrap();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE summary_custom_template SET deleted_at = ?1
             WHERE user_id = ?2 AND deleted_at IS NULL",
            params![updated_at, uid],
        )?;
        for (position, t) in sanitized.iter().enumerate() {
            let sections_json = serde_json::to_string(&t.sections).map_err(|e| {
                DbError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    e.to_string(),
                ))
            })?;
            tx.execute(
                "INSERT INTO summary_custom_template (
                    id, user_id, name, icon, created_by, session_context, instructions,
                    sections_json, position, updated_at, deleted_at, row_version
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, 1)
                 ON CONFLICT(id) DO UPDATE SET
                   user_id = excluded.user_id,
                   name = excluded.name,
                   icon = excluded.icon,
                   created_by = excluded.created_by,
                   session_context = excluded.session_context,
                   instructions = excluded.instructions,
                   sections_json = excluded.sections_json,
                   position = excluded.position,
                   updated_at = excluded.updated_at,
                   deleted_at = NULL,
                   row_version = summary_custom_template.row_version + 1",
                params![
                    t.id,
                    uid,
                    t.name,
                    t.icon,
                    t.created_by,
                    t.session_context,
                    t.instructions,
                    sections_json,
                    position as i64,
                    updated_at,
                ],
            )?;
            if !crate::sync::cloud_sync_actor_user_id().trim().is_empty() {
                super::DbHandle::sync_enqueue_row_push_conn(
                    &tx,
                    crate::sync::SyncPushTable::SummaryCustomTemplate,
                    &t.id,
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_summary_custom_templates(
        &self,
        user_id: Option<&str>,
    ) -> Result<Vec<SummaryCustomTemplate>, DbError> {
        let uid = user_id.unwrap_or(crate::ipc::settings::LOCAL_PREFS_USER_ID);
        let conn = self.conn.lock().unwrap();
        list_summary_custom_templates_conn(&conn, uid)
    }

    pub fn upsert_summary_template_prefs(
        &self,
        user_id: Option<&str>,
        prefs: &SummaryTemplatePrefs,
        updated_at: i64,
    ) -> Result<(), DbError> {
        let uid = user_id.unwrap_or(crate::ipc::settings::LOCAL_PREFS_USER_ID);
        let payload = serde_json::json!({
            "activeTemplateId": prefs.active_template_id,
            "storeVersion": prefs.store_version,
        });
        let json = payload.to_string();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![format!("{SUMMARY_TEMPLATE_PREFS_KEY}:{uid}"), json],
        )?;
        let _ = updated_at;
        Ok(())
    }

    pub fn load_summary_template_prefs(
        &self,
        user_id: Option<&str>,
    ) -> Result<Option<SummaryTemplatePrefs>, DbError> {
        let uid = user_id.unwrap_or(crate::ipc::settings::LOCAL_PREFS_USER_ID);
        let conn = self.conn.lock().unwrap();
        let key = format!("{SUMMARY_TEMPLATE_PREFS_KEY}:{uid}");
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        let Some(raw) = raw else {
            return Ok(None);
        };
        let v: serde_json::Value = serde_json::from_str(&raw).map_err(|e| {
            DbError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                e.to_string(),
            ))
        })?;
        Ok(Some(SummaryTemplatePrefs {
            active_template_id: v
                .get("activeTemplateId")
                .and_then(|x| x.as_str())
                .unwrap_or("meeting")
                .to_string(),
            store_version: v.get("storeVersion").and_then(|x| x.as_i64()),
        }))
    }

    /// One-time migration: copy templates from `config.json` into SQLite when the table is empty.
    pub fn migrate_summary_templates_from_settings_if_empty(
        &self,
        settings: &crate::ipc::settings::Settings,
    ) -> Result<bool, DbError> {
        let existing = self.list_summary_custom_templates(None)?;
        if !existing.is_empty() {
            return Ok(false);
        }
        if settings.summary_custom_templates.is_empty()
            && settings.summary_template_store_version.is_none()
        {
            return Ok(false);
        }
        let now = super::now_ms();
        self.replace_summary_custom_templates(None, &settings.summary_custom_templates, now)?;
        self.upsert_summary_template_prefs(
            None,
            &SummaryTemplatePrefs {
                active_template_id: settings.summary_template.clone(),
                store_version: settings.summary_template_store_version,
            },
            now,
        )?;
        Ok(true)
    }

    pub fn summary_custom_template_row_for_cloud_push(
        &self,
        template_id: &str,
    ) -> Result<Option<crate::sync::SummaryCustomTemplatePushRow>, DbError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, user_id, name, icon, created_by, session_context, instructions,
                    sections_json, position, updated_at, deleted_at
             FROM summary_custom_template WHERE id = ?1",
        )?;
        let row = stmt
            .query_row(params![template_id], |r| {
                Ok(crate::sync::SummaryCustomTemplatePushRow {
                    id: r.get(0)?,
                    user_id: r.get(1)?,
                    name: r.get(2)?,
                    icon: r.get(3)?,
                    created_by: r.get(4)?,
                    session_context: r.get(5)?,
                    instructions: r.get(6)?,
                    sections_json: r.get(7)?,
                    position: r.get(8)?,
                    updated_at: r.get(9)?,
                    deleted_at: r.get(10)?,
                })
            })
            .optional()?;
        Ok(row)
    }

    pub(crate) fn apply_summary_custom_template_from_remote_pull_conn(
        tx: &rusqlite::Transaction<'_>,
        row: &crate::sync::SummaryCustomTemplatePushRow,
    ) -> Result<(), DbError> {
        tx.execute(
            "INSERT INTO summary_custom_template (
                id, user_id, name, icon, created_by, session_context, instructions,
                sections_json, position, updated_at, deleted_at, row_version
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1)
             ON CONFLICT(id) DO UPDATE SET
               user_id = excluded.user_id,
               name = excluded.name,
               icon = excluded.icon,
               created_by = excluded.created_by,
               session_context = excluded.session_context,
               instructions = excluded.instructions,
               sections_json = excluded.sections_json,
               position = excluded.position,
               updated_at = excluded.updated_at,
               deleted_at = excluded.deleted_at,
               row_version = summary_custom_template.row_version + 1",
            params![
                row.id,
                row.user_id,
                row.name,
                row.icon,
                row.created_by,
                row.session_context,
                row.instructions,
                row.sections_json,
                row.position,
                row.updated_at,
                row.deleted_at,
            ],
        )?;
        Ok(())
    }
}

fn list_summary_custom_templates_conn(
    conn: &Connection,
    user_id: &str,
) -> Result<Vec<SummaryCustomTemplate>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, icon, created_by, session_context, instructions, sections_json
         FROM summary_custom_template
         WHERE user_id = ?1 AND deleted_at IS NULL
         ORDER BY position ASC, updated_at ASC",
    )?;
    let rows = stmt.query_map(params![user_id], |r| {
        let sections_raw: String = r.get(6)?;
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            sections_raw,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, icon, created_by, session_context, instructions, sections_raw) = row?;
        let sections: Vec<crate::ipc::settings::SummaryCustomTemplateSection> =
            serde_json::from_str(&sections_raw).unwrap_or_default();
        out.push(SummaryCustomTemplate {
            id,
            name,
            icon,
            created_by,
            session_context,
            sections,
            instructions,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::settings::SummaryCustomTemplateSection;

    #[test]
    fn replace_and_list_round_trip() {
        let db = DbHandle::open_in_memory().unwrap();
        let now = super::super::now_ms();
        let templates = vec![SummaryCustomTemplate {
            id: "t1".into(),
            name: "Weekly".into(),
            icon: "calendar".into(),
            created_by: "you".into(),
            session_context: "Standup".into(),
            sections: vec![SummaryCustomTemplateSection {
                id: "s1".into(),
                title: "Updates".into(),
                details: "What changed".into(),
                group: String::new(),
            }],
            instructions: "Be concise".into(),
        }];
        db.replace_summary_custom_templates(None, &templates, now)
            .unwrap();
        let loaded = db.list_summary_custom_templates(None).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Weekly");
    }
}
