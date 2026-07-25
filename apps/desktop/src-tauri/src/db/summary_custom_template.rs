//! Persist recap custom templates in SQLite (brief: separate from `user_preferences` JSON).

use std::collections::HashMap;
use std::sync::OnceLock;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

use crate::ipc::recap_summary::{
    build_instructions_from_custom_template, is_builtin_recap_template_id,
};
use crate::ipc::settings::{
    sanitize_summary_custom_templates, SummaryCustomTemplate, SummaryCustomTemplateSection,
};

use super::{DbError, DbHandle};

const SUMMARY_TEMPLATE_PREFS_KEY: &str = "summary_template_prefs";
/// When set in `app_meta`, custom recap templates are read only from SQLite (even when empty).
pub const SUMMARY_TEMPLATES_DB_AUTHORITY_KEY: &str = "summary_templates_db_authority_v1";
const SUMMARY_TEMPLATES_PURGED_NON_PERSONAL_KEY: &str = "summary_templates_purged_non_personal_v1";
const SUMMARY_TEMPLATES_PURGED_BUILTIN_CLONES_KEY: &str =
    "summary_templates_purged_builtin_clones_v1";
const DEFAULT_EDIT_TEMPLATE_PREFIX: &str = "default-edit:";

/// Stable catalog order for seeding built-in recap templates per user.
const BUILTIN_SEED_ORDER: &[&str] = &[
    "smart_recap",
    "meeting_minutes",
    "one_on_one",
    "team_sync",
    "project_review",
    "retrospective",
    "brainstorm_workshop",
    "customer_discovery",
    "user_research",
    "design_engineering_review",
    "sales_discovery",
    "client_call",
    "candidate_interview",
    "training_lecture",
    "incident_postmortem",
    "executive_review",
];

#[derive(Debug, Deserialize)]
struct CatalogSeedEntry {
    name: String,
    icon: String,
    #[serde(rename = "sessionContext")]
    session_context: String,
}

#[derive(Debug, Deserialize)]
struct ManifestSectionRow {
    group: String,
    title: String,
    #[serde(default)]
    details: String,
}

static RECAP_CATALOG_SEED: OnceLock<HashMap<String, CatalogSeedEntry>> = OnceLock::new();
static RECAP_BUILTIN_MANIFEST: OnceLock<HashMap<String, Vec<ManifestSectionRow>>> = OnceLock::new();

fn recap_catalog_seed() -> &'static HashMap<String, CatalogSeedEntry> {
    RECAP_CATALOG_SEED.get_or_init(|| {
        const RAW: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/prompts/recap_template_catalog_seed.json"
        ));
        serde_json::from_str(RAW).expect("parse recap_template_catalog_seed.json")
    })
}

fn recap_builtin_manifest_sections() -> &'static HashMap<String, Vec<ManifestSectionRow>> {
    RECAP_BUILTIN_MANIFEST.get_or_init(|| {
        const RAW: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../meeting-intelligence/recap_builtin_manifest.json"
        ));
        serde_json::from_str(RAW).expect("parse recap_builtin_manifest.json")
    })
}

/// Built-in recap template rows for per-user SQLite/Turso seeding.
pub fn default_recap_template_seed_rows() -> Vec<SummaryCustomTemplate> {
    let catalog = recap_catalog_seed();
    let manifest = recap_builtin_manifest_sections();
    let mut out = Vec::new();
    for &id in BUILTIN_SEED_ORDER {
        let Some(meta) = catalog.get(id) else {
            continue;
        };
        let sections: Vec<SummaryCustomTemplateSection> = manifest
            .get(id)
            .map(|rows| {
                rows.iter()
                    .enumerate()
                    .map(|(i, r)| SummaryCustomTemplateSection {
                        id: format!("{id}-s{}", i + 1),
                        title: r.title.clone(),
                        details: r.details.clone(),
                        group: r.group.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let session_context = meta.session_context.trim().to_string();
        let instructions = build_instructions_from_custom_template(&SummaryCustomTemplate {
            id: id.to_string(),
            name: meta.name.clone(),
            icon: meta.icon.clone(),
            created_by: "lumen".to_string(),
            session_context: session_context.clone(),
            sections: sections.clone(),
            instructions: String::new(),
        });
        out.push(SummaryCustomTemplate {
            id: id.to_string(),
            name: meta.name.clone(),
            icon: meta.icon.clone(),
            created_by: "lumen".to_string(),
            session_context,
            sections,
            instructions,
        });
    }
    out
}

pub fn seed_default_recap_templates_for_user_conn(
    conn: &Connection,
    user_id: &str,
    enqueue_cloud: bool,
) -> Result<usize, DbError> {
    let uid = user_id.trim();
    if uid.is_empty() {
        return Ok(0);
    }
    let now = super::now_ms();
    let seeds = default_recap_template_seed_rows();
    let mut inserted = 0_usize;
    for (position, t) in seeds.iter().enumerate() {
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM summary_custom_template
                 WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL LIMIT 1",
                params![t.id, uid],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            continue;
        }
        let sections_json = serde_json::to_string(&t.sections).map_err(|e| {
            DbError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                e.to_string(),
            ))
        })?;
        conn.execute(
            "INSERT INTO summary_custom_template (
                id, user_id, name, icon, created_by, session_context, instructions,
                sections_json, position, updated_at, deleted_at, row_version
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, 1)",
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
                now,
            ],
        )?;
        if enqueue_cloud && !crate::sync::cloud_sync_actor_user_id().trim().is_empty() {
            DbHandle::sync_enqueue_row_push_conn(
                conn,
                crate::sync::SyncPushTable::SummaryCustomTemplate,
                &t.id,
            )?;
        }
        inserted += 1;
    }
    Ok(inserted)
}

pub fn migrate_default_edit_overrides_to_bare_ids_conn(
    conn: &Connection,
) -> Result<usize, DbError> {
    let now = super::now_ms();
    let mut stmt = conn.prepare(
        "SELECT id, user_id, name, icon, created_by, session_context, instructions, sections_json
         FROM summary_custom_template
         WHERE deleted_at IS NULL AND id LIKE ?1",
    )?;
    let prefix = format!("{DEFAULT_EDIT_TEMPLATE_PREFIX}%");
    let overrides: Vec<(String, String, SummaryCustomTemplate)> = stmt
        .query_map(params![prefix], |r| {
            let id: String = r.get(0)?;
            let bare = id
                .strip_prefix(DEFAULT_EDIT_TEMPLATE_PREFIX)
                .unwrap_or("")
                .trim()
                .to_string();
            let sections_raw: String = r.get(7)?;
            let sections: Vec<SummaryCustomTemplateSection> =
                serde_json::from_str(&sections_raw).unwrap_or_default();
            Ok((
                bare,
                r.get::<_, String>(1)?,
                SummaryCustomTemplate {
                    id: id.clone(),
                    name: r.get(2)?,
                    icon: r.get(3)?,
                    created_by: r.get(4)?,
                    session_context: r.get(5)?,
                    instructions: r.get(6)?,
                    sections,
                },
            ))
        })?
        .filter_map(|row| row.ok())
        .filter(|(bare, _, _)| {
            is_builtin_recap_template_id(&super::sanitize_recap_template_id(bare))
        })
        .collect();

    let mut migrated = 0_usize;
    for (legacy_bare_id, user_id, ov) in overrides {
        // An edited built-in is user-authored content. Keep it as a personal
        // template instead of overwriting the immutable canonical catalog row.
        let canonical_id = super::sanitize_recap_template_id(&legacy_bare_id);
        let personal_id = format!("personal-legacy-{canonical_id}");
        let personal_exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM summary_custom_template
                 WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL LIMIT 1",
                params![personal_id, user_id],
                |r| r.get(0),
            )
            .optional()?;
        if personal_exists.is_none() {
            let sections_json = serde_json::to_string(&ov.sections).map_err(|e| {
                DbError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    e.to_string(),
                ))
            })?;
            conn.execute(
                "INSERT INTO summary_custom_template (
                    id, user_id, name, icon, created_by, session_context, instructions,
                    sections_json, position, updated_at, deleted_at, row_version
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                    COALESCE((SELECT position FROM summary_custom_template WHERE id = ?1 LIMIT 1), 0),
                    ?9, NULL, 1)",
                params![
                    personal_id,
                    user_id,
                    ov.name,
                    ov.icon,
                    "you",
                    ov.session_context,
                    ov.instructions,
                    sections_json,
                    now,
                ],
            )?;
            migrated += 1;
        }
        conn.execute(
            "UPDATE summary_custom_template SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, ov.id],
        )?;
        if !crate::sync::cloud_sync_actor_user_id().trim().is_empty() {
            DbHandle::sync_enqueue_row_push_conn(
                conn,
                crate::sync::SyncPushTable::SummaryCustomTemplate,
                &personal_id,
            )?;
            DbHandle::sync_enqueue_row_push_conn(
                conn,
                crate::sync::SyncPushTable::SummaryCustomTemplate,
                &ov.id,
            )?;
        }
    }
    // Older manager builds stored an edited built-in under the canonical bare
    // id with `created_by = lumen`. Detect semantic differences from the
    // current seed, preserve the edited row as a personal copy, then restore
    // the immutable built-in contract in place.
    let canonical_by_id: HashMap<String, SummaryCustomTemplate> =
        default_recap_template_seed_rows()
            .into_iter()
            .map(|template| (template.id.clone(), template))
            .collect();
    let mut bare_stmt = conn.prepare(
        "SELECT id, user_id, name, icon, created_by, session_context, instructions, sections_json
         FROM summary_custom_template
         WHERE deleted_at IS NULL",
    )?;
    let bare_rows: Vec<(String, SummaryCustomTemplate)> = bare_stmt
        .query_map([], |row| {
            let sections_raw: String = row.get(7)?;
            Ok((
                row.get::<_, String>(1)?,
                SummaryCustomTemplate {
                    id: row.get(0)?,
                    name: row.get(2)?,
                    icon: row.get(3)?,
                    created_by: row.get(4)?,
                    session_context: row.get(5)?,
                    instructions: row.get(6)?,
                    sections: serde_json::from_str(&sections_raw).unwrap_or_default(),
                },
            ))
        })?
        .filter_map(Result::ok)
        .collect();
    drop(bare_stmt);

    for (user_id, stored) in bare_rows {
        let canonical_id = super::sanitize_recap_template_id(&stored.id);
        let Some(canonical) = canonical_by_id.get(&canonical_id) else {
            continue;
        };
        let same_sections = stored.sections.len() == canonical.sections.len()
            && stored
                .sections
                .iter()
                .zip(&canonical.sections)
                .all(|(left, right)| {
                    left.title.trim() == right.title.trim()
                        && left.details.trim() == right.details.trim()
                        && left.group.trim() == right.group.trim()
                });
        let unchanged = stored.name.trim() == canonical.name.trim()
            && stored.icon.trim() == canonical.icon.trim()
            && stored.session_context.trim() == canonical.session_context.trim()
            && stored.instructions.trim() == canonical.instructions.trim()
            && same_sections;
        if unchanged {
            continue;
        }

        let personal_id = format!("personal-legacy-bare-{}", canonical.id);
        let personal_exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM summary_custom_template
                 WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL LIMIT 1",
                params![personal_id, user_id],
                |row| row.get(0),
            )
            .optional()?;
        if personal_exists.is_none() {
            let stored_sections = serde_json::to_string(&stored.sections)?;
            conn.execute(
                "INSERT INTO summary_custom_template
                    (id, user_id, name, icon, created_by, session_context, instructions,
                     sections_json, position, updated_at, deleted_at, row_version)
                 SELECT ?1, user_id, name, icon, 'you', session_context, instructions,
                        ?2, position, ?3, NULL, 1
                 FROM summary_custom_template WHERE id = ?4 AND user_id = ?5",
                params![personal_id, stored_sections, now, stored.id, user_id],
            )?;
            migrated += 1;
        }

        let canonical_sections = serde_json::to_string(&canonical.sections)?;
        if stored.id != canonical.id {
            conn.execute(
                "UPDATE summary_custom_template
                 SET deleted_at = ?1, updated_at = ?1, row_version = row_version + 1
                 WHERE id = ?2 AND user_id = ?3 AND deleted_at IS NULL",
                params![now, stored.id, user_id],
            )?;
        }
        conn.execute(
            "INSERT INTO summary_custom_template
                (id, user_id, name, icon, created_by, session_context, instructions,
                 sections_json, position, updated_at, deleted_at, row_version)
             VALUES (?1, ?2, ?3, ?4, 'lumen', ?5, ?6, ?7, 0, ?8, NULL, 1)
             ON CONFLICT(id) DO UPDATE SET
                user_id = excluded.user_id, name = excluded.name, icon = excluded.icon,
                created_by = 'lumen', session_context = excluded.session_context,
                instructions = excluded.instructions, sections_json = excluded.sections_json,
                updated_at = excluded.updated_at, deleted_at = NULL,
                row_version = summary_custom_template.row_version + 1",
            params![
                canonical.id,
                user_id,
                canonical.name,
                canonical.icon,
                canonical.session_context,
                canonical.instructions,
                canonical_sections,
                now,
            ],
        )?;
        if !crate::sync::cloud_sync_actor_user_id().trim().is_empty() {
            DbHandle::sync_enqueue_row_push_conn(
                conn,
                crate::sync::SyncPushTable::SummaryCustomTemplate,
                &personal_id,
            )?;
            DbHandle::sync_enqueue_row_push_conn(
                conn,
                crate::sync::SyncPushTable::SummaryCustomTemplate,
                &canonical.id,
            )?;
        }
    }
    Ok(migrated)
}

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
        let previous_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM summary_custom_template
                 WHERE user_id = ?1 AND deleted_at IS NULL",
            )?;
            let rows = stmt
                .query_map(params![uid], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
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
        let survivor_ids: std::collections::HashSet<String> =
            sanitized.iter().map(|t| t.id.clone()).collect();
        for id in previous_ids {
            if !survivor_ids.contains(&id) {
                super::DbHandle::sync_enqueue_row_push_conn(
                    &tx,
                    crate::sync::SyncPushTable::SummaryCustomTemplate,
                    &id,
                )?;
            }
        }
        tx.commit()?;
        Self::set_summary_templates_db_authority_conn(&conn)?;
        Ok(())
    }

    pub fn summary_templates_db_authority(&self) -> Result<bool, DbError> {
        let conn = self.conn.lock().unwrap();
        let hit: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM app_meta WHERE key = ?1 LIMIT 1",
                params![SUMMARY_TEMPLATES_DB_AUTHORITY_KEY],
                |r| r.get(0),
            )
            .optional()?;
        Ok(hit.is_some())
    }

    fn set_summary_templates_db_authority_conn(conn: &Connection) -> Result<(), DbError> {
        conn.execute(
            "INSERT INTO app_meta (key, value) VALUES (?1, '1')
             ON CONFLICT(key) DO NOTHING",
            params![SUMMARY_TEMPLATES_DB_AUTHORITY_KEY],
        )?;
        Ok(())
    }

    /// Soft-delete legacy `sys-*` and `default-edit:*` rows migrated from old config.json.
    pub fn purge_non_personal_summary_templates_once(&self) -> Result<bool, DbError> {
        let conn = self.conn.lock().unwrap();
        let done: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM app_meta WHERE key = ?1 LIMIT 1",
                params![SUMMARY_TEMPLATES_PURGED_NON_PERSONAL_KEY],
                |r| r.get(0),
            )
            .optional()?;
        if done.is_some() {
            return Ok(false);
        }
        let now = super::now_ms();
        conn.execute(
            "UPDATE summary_custom_template SET deleted_at = ?1
             WHERE deleted_at IS NULL
               AND (id LIKE 'sys-%' OR id LIKE 'default-edit:%')",
            params![now],
        )?;
        conn.execute(
            "INSERT INTO app_meta (key, value) VALUES (?1, '1')
             ON CONFLICT(key) DO NOTHING",
            params![SUMMARY_TEMPLATES_PURGED_NON_PERSONAL_KEY],
        )?;
        Ok(true)
    }

    /// Legacy no-op — built-in templates are now stored per user in SQLite/Turso.
    #[allow(dead_code)]
    pub fn purge_builtin_summary_template_clones_once(&self) -> Result<bool, DbError> {
        let _ = SUMMARY_TEMPLATES_PURGED_BUILTIN_CLONES_KEY;
        Ok(false)
    }

    pub fn seed_default_recap_templates_for_user(
        &self,
        user_id: &str,
        enqueue_cloud: bool,
    ) -> Result<usize, DbError> {
        let conn = self.conn.lock().unwrap();
        seed_default_recap_templates_for_user_conn(&conn, user_id, enqueue_cloud)
    }

    pub fn migrate_default_edit_overrides_to_bare_ids(&self) -> Result<usize, DbError> {
        let conn = self.conn.lock().unwrap();
        migrate_default_edit_overrides_to_bare_ids_conn(&conn)
    }

    /// Reassign `__local__` template rows to the signed-in cloud user when they have none yet.
    pub fn migrate_local_summary_templates_to_user(
        &self,
        cloud_user_id: &str,
    ) -> Result<bool, DbError> {
        let cloud = cloud_user_id.trim();
        if cloud.is_empty() || cloud == crate::ipc::settings::LOCAL_PREFS_USER_ID {
            return Ok(false);
        }
        let local = crate::ipc::settings::LOCAL_PREFS_USER_ID;
        let conn = self.conn.lock().unwrap();
        let cloud_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM summary_custom_template
             WHERE user_id = ?1 AND deleted_at IS NULL",
            params![cloud],
            |r| r.get(0),
        )?;
        let local_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM summary_custom_template
             WHERE user_id = ?1 AND deleted_at IS NULL",
            params![local],
            |r| r.get(0),
        )?;
        if local_count == 0 {
            return Ok(false);
        }
        if cloud_count > 0 {
            return Ok(false);
        }
        let now = super::now_ms();
        conn.execute(
            "UPDATE summary_custom_template SET user_id = ?1, updated_at = ?2
             WHERE user_id = ?3 AND deleted_at IS NULL",
            params![cloud, now, local],
        )?;
        let migrated_ids: Vec<String> = {
            let mut stmt = conn.prepare(
                "SELECT id FROM summary_custom_template
                 WHERE user_id = ?1 AND deleted_at IS NULL",
            )?;
            let rows = stmt
                .query_map(params![cloud], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        for id in &migrated_ids {
            super::DbHandle::sync_enqueue_row_push_conn(
                &conn,
                crate::sync::SyncPushTable::SummaryCustomTemplate,
                id,
            )?;
        }
        let local_prefs_key = format!("{SUMMARY_TEMPLATE_PREFS_KEY}:{local}");
        let cloud_prefs_key = format!("{SUMMARY_TEMPLATE_PREFS_KEY}:{cloud}");
        if let Ok(Some(raw)) = conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1",
                params![local_prefs_key],
                |r| r.get::<_, String>(0),
            )
            .optional()
        {
            conn.execute(
                "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![cloud_prefs_key, raw],
            )?;
        }
        Ok(true)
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
        if self.summary_templates_db_authority()? {
            return Ok(false);
        }
        let existing = self.list_summary_custom_templates(None)?;
        if !existing.is_empty() {
            let conn = self.conn.lock().unwrap();
            Self::set_summary_templates_db_authority_conn(&conn)?;
            return Ok(false);
        }
        let sanitized =
            sanitize_summary_custom_templates(settings.summary_custom_templates.clone());
        if sanitized.is_empty() && settings.summary_template_store_version.is_none() {
            return Ok(false);
        }
        let now = super::now_ms();
        self.replace_summary_custom_templates(None, &sanitized, now)?;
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
                    sections_json, position, updated_at, deleted_at, row_version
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
                    row_version: r.get(11)?,
                })
            })
            .optional()?;
        Ok(row)
    }

    pub(crate) fn apply_summary_custom_template_from_remote_pull_conn(
        tx: &rusqlite::Transaction<'_>,
        row: &crate::sync::SummaryCustomTemplatePushRow,
    ) -> Result<(), DbError> {
        Self::apply_summary_custom_template_from_remote_pull_conn_inner(
            tx,
            row,
            crate::sync::turso::occ_guard_enabled("summary_custom_template"),
        )
    }

    /// Testable core (LUM-0083 pull-side convergence, mirroring voice_profile):
    /// guard OFF = byte-identical unconditional upsert; guard ON = OCC-aware —
    /// older remote keeps local (an unpushed edit is not clobbered), newer/insert
    /// applies AND adopts the remote `row_version` so a losing device converges.
    pub(crate) fn apply_summary_custom_template_from_remote_pull_conn_inner(
        tx: &rusqlite::Transaction<'_>,
        row: &crate::sync::SummaryCustomTemplatePushRow,
        occ: bool,
    ) -> Result<(), DbError> {
        if occ {
            let local: Option<(i64, i64, String, Option<i64>)> = tx
                .query_row(
                    "SELECT row_version, updated_at, name || '\u{1f}' || icon || '\u{1f}' || \
                            session_context || '\u{1f}' || instructions || '\u{1f}' || \
                            sections_json || '\u{1f}' || CAST(position AS TEXT) || '\u{1f}' || \
                            COALESCE(user_id, ''), deleted_at \
                     FROM summary_custom_template WHERE id = ?1",
                    rusqlite::params![row.id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let decision = match &local {
                None => crate::sync::conflict::PullMergeDecision::Insert,
                Some((lv, lu, lfields, ldel)) => {
                    let sep = '\u{1f}';
                    let remote_fields = format!(
                        "{}{sep}{}{sep}{}{sep}{}{sep}{}{sep}{}{sep}{}",
                        row.name,
                        row.icon,
                        row.session_context,
                        row.instructions,
                        row.sections_json,
                        row.position,
                        row.user_id
                    );
                    let content_equal = lfields == &remote_fields && ldel == &row.deleted_at;
                    crate::sync::conflict::classify_pull_merge(
                        Some(*lv),
                        Some(*lu),
                        row.row_version,
                        Some(row.updated_at),
                        content_equal,
                    )
                }
            };
            if decision == crate::sync::conflict::PullMergeDecision::KeepLocal {
                return Ok(());
            }
            tx.execute(
                "INSERT INTO summary_custom_template (
                    id, user_id, name, icon, created_by, session_context, instructions,
                    sections_json, position, updated_at, deleted_at, row_version
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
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
                   row_version = excluded.row_version",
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
                    row.row_version,
                ],
            )?;
            return Ok(());
        }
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

    #[test]
    fn seed_default_recap_templates_inserts_all_builtins_once() {
        let db = DbHandle::open_in_memory().unwrap();
        let uid = "user-seed";
        let n = db
            .seed_default_recap_templates_for_user(uid, false)
            .unwrap();
        assert_eq!(n, BUILTIN_SEED_ORDER.len());
        let again = db
            .seed_default_recap_templates_for_user(uid, false)
            .unwrap();
        assert_eq!(again, 0);
        let loaded = db.list_summary_custom_templates(Some(uid)).unwrap();
        assert_eq!(loaded.len(), BUILTIN_SEED_ORDER.len());
        assert!(loaded
            .iter()
            .any(|t| t.id == "smart_recap" && t.created_by == "lumen"));
    }

    #[test]
    fn migrate_default_edit_override_to_personal_template() {
        let db = DbHandle::open_in_memory().unwrap();
        let uid = "user-migrate";
        let now = super::super::now_ms();
        let ov = SummaryCustomTemplate {
            id: "default-edit:meeting".into(),
            name: "Custom meeting".into(),
            icon: "rocket".into(),
            created_by: "you".into(),
            session_context: "ctx".into(),
            sections: vec![SummaryCustomTemplateSection {
                id: "s1".into(),
                title: "My summary".into(),
                details: String::new(),
                group: String::new(),
            }],
            instructions: String::new(),
        };
        db.replace_summary_custom_templates(Some(uid), &[ov], now)
            .unwrap();
        let n = db.migrate_default_edit_overrides_to_bare_ids().unwrap();
        assert_eq!(n, 1);
        let loaded = db.list_summary_custom_templates(Some(uid)).unwrap();
        let meeting = loaded
            .iter()
            .find(|t| t.id == "personal-legacy-smart_recap")
            .expect("personal migrated template row");
        assert_eq!(meeting.name, "Custom meeting");
        assert_eq!(meeting.created_by, "you");
        assert!(!loaded.iter().any(|t| t.id == "default-edit:meeting"));
    }

    #[test]
    fn migrate_bare_builtin_edit_to_personal_and_restore_canonical() {
        let db = DbHandle::open_in_memory().unwrap();
        let uid = "user-bare-edit";
        db.seed_default_recap_templates_for_user(uid, false)
            .unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE summary_custom_template
                 SET name = 'My edited recap', session_context = 'My private workflow'
                 WHERE id = 'smart_recap' AND user_id = ?1",
                params![uid],
            )
            .unwrap();
        }

        let migrated = db.migrate_default_edit_overrides_to_bare_ids().unwrap();
        assert_eq!(migrated, 1);
        let loaded = db.list_summary_custom_templates(Some(uid)).unwrap();
        let personal = loaded
            .iter()
            .find(|template| template.id == "personal-legacy-bare-smart_recap")
            .expect("personal copy");
        assert_eq!(personal.name, "My edited recap");
        assert_eq!(personal.created_by, "you");
        let canonical = loaded
            .iter()
            .find(|template| template.id == "smart_recap")
            .expect("canonical template");
        assert_eq!(canonical.name, "Smart Recap");
        assert_eq!(canonical.created_by, "lumen");
    }

    #[test]
    fn migrate_actual_legacy_alias_edits_to_personal_and_canonical_rows() {
        for (legacy_id, canonical_id) in [
            ("meeting", "smart_recap"),
            ("daily_standup", "team_sync"),
            ("technical_product_meeting", "design_engineering_review"),
        ] {
            let db = DbHandle::open_in_memory().unwrap();
            let uid = format!("user-{legacy_id}");
            let edited = SummaryCustomTemplate {
                id: legacy_id.into(),
                name: format!("Edited {legacy_id}"),
                icon: "flag".into(),
                created_by: "lumen".into(),
                session_context: "A legacy custom workflow".into(),
                sections: vec![SummaryCustomTemplateSection {
                    id: "legacy-s1".into(),
                    title: "My section".into(),
                    details: "My rules".into(),
                    group: String::new(),
                }],
                instructions: "My legacy instructions".into(),
            };
            db.replace_summary_custom_templates(Some(&uid), &[edited], super::super::now_ms())
                .unwrap();

            assert_eq!(db.migrate_default_edit_overrides_to_bare_ids().unwrap(), 1);
            let loaded = db.list_summary_custom_templates(Some(&uid)).unwrap();
            assert!(loaded.iter().any(|template| {
                template.id == format!("personal-legacy-bare-{canonical_id}")
                    && template.name == format!("Edited {legacy_id}")
                    && template.created_by == "you"
            }));
            assert!(loaded.iter().any(|template| {
                template.id == canonical_id
                    && template.created_by == "lumen"
                    && template.name != format!("Edited {legacy_id}")
            }));
            assert!(!loaded.iter().any(|template| template.id == legacy_id));
        }
    }

    #[test]
    fn delete_all_templates_round_trip() {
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
        db.replace_summary_custom_templates(None, &[], now + 1)
            .unwrap();
        let loaded = db.list_summary_custom_templates(None).unwrap();
        assert!(loaded.is_empty(), "deleted templates must not reappear");
        assert!(db.summary_templates_db_authority().unwrap());
        let pending_delete: i64 = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM sync_state
                 WHERE table_name = 'summary_custom_template' AND row_id = 't1'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(
            pending_delete, 1,
            "deleted template should enqueue cloud tombstone"
        );
    }
}

#[cfg(test)]
mod occ_pull_tests {
    use crate::db::DbHandle;
    use crate::sync::SummaryCustomTemplatePushRow;

    fn remote_row(name: &str, row_version: i64, updated_at: i64) -> SummaryCustomTemplatePushRow {
        SummaryCustomTemplatePushRow {
            id: "t1".into(),
            user_id: "u1".into(),
            name: name.into(),
            icon: "✨".into(),
            created_by: "user".into(),
            session_context: "ctx".into(),
            instructions: "instr".into(),
            sections_json: "[]".into(),
            position: 0,
            updated_at,
            deleted_at: None,
            row_version,
        }
    }

    fn local_state(db: &DbHandle) -> (String, i64) {
        let conn = db.test_conn();
        conn.query_row(
            "SELECT name, row_version FROM summary_custom_template WHERE id='t1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    }

    fn seed_local(db: &DbHandle, name: &str, row_version: i64, updated_at: i64) {
        let conn = db.test_conn();
        conn.execute(
            "INSERT INTO summary_custom_template (id, user_id, name, icon, created_by, \
             session_context, instructions, sections_json, position, updated_at, row_version) \
             VALUES ('t1', 'u1', ?1, '✨', 'user', 'ctx', 'instr', '[]', 0, ?2, ?3)",
            rusqlite::params![name, updated_at, row_version],
        )
        .unwrap();
    }

    fn apply(db: &DbHandle, row: &SummaryCustomTemplatePushRow, occ: bool) {
        let mut conn = db.test_conn();
        let tx = conn.transaction().unwrap();
        DbHandle::apply_summary_custom_template_from_remote_pull_conn_inner(&tx, row, occ).unwrap();
        tx.commit().unwrap();
    }

    /// LUM-0083 pull-side convergence, template edition: guard ON keeps a
    /// newer local edit, adopts a newer remote INCLUDING its row_version.
    #[test]
    fn pull_apply_is_occ_aware_when_guarded() {
        // Older remote → KeepLocal (unpushed local edit survives).
        let db = DbHandle::open_in_memory().unwrap();
        seed_local(&db, "local newer", 5, 500);
        apply(&db, &remote_row("older remote", 3, 300), true);
        assert_eq!(local_state(&db), ("local newer".into(), 5));

        // Newer remote → applied AND row_version adopted (loser converges).
        apply(&db, &remote_row("newer remote", 8, 800), true);
        assert_eq!(local_state(&db), ("newer remote".into(), 8));

        // Guard OFF → unconditional apply, historical bump-by-one behavior.
        let db2 = DbHandle::open_in_memory().unwrap();
        seed_local(&db2, "local newer", 5, 500);
        apply(&db2, &remote_row("older remote", 3, 300), false);
        let (name, version) = local_state(&db2);
        assert_eq!(name, "older remote", "OFF path stays unconditional");
        assert_eq!(version, 6, "OFF path keeps the historical local bump");
    }
}
