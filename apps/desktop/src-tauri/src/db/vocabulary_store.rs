//! Persistence for the custom vocabulary library (LUM-0251).
//!
//! Stored as one JSON value in `app_meta`, keyed per user, the same shape the
//! summary template preferences already use. A vocabulary is a small list that
//! is read once per meeting and edited by hand — it does not need a table, and
//! not adding one avoids a migration for data that has no relational shape.
//!
//! # Privacy
//!
//! These terms are the user's colleagues, customers and internal project names.
//! Nothing here logs a term. Errors report counts and shapes only, and the
//! `LOCAL_PREFS_USER_ID` fallback keeps a signed-out library on this device
//! rather than attaching it to an account by accident.

use rusqlite::{params, OptionalExtension};

use super::{DbError, DbHandle};
use crate::vocabulary::VocabularyTerm;

const VOCABULARY_KEY: &str = "custom_vocabulary_v1";

/// A hard ceiling on what one library may hold. Well above any per-vendor send
/// limit on purpose: the user may keep more terms than a vendor will accept, and
/// the send path reports what it had to drop rather than refusing to store them.
/// It exists so a paste accident cannot grow the blob without bound.
pub const MAX_STORED_TERMS: usize = 2_000;

impl DbHandle {
    fn vocabulary_key(user_id: Option<&str>) -> String {
        let uid = user_id.unwrap_or(crate::ipc::settings::LOCAL_PREFS_USER_ID);
        format!("{VOCABULARY_KEY}:{uid}")
    }

    /// Replace the whole library. Terms arrive already normalized by
    /// `vocabulary::usable_terms`; this only bounds the size.
    pub fn save_vocabulary(
        &self,
        user_id: Option<&str>,
        terms: &[VocabularyTerm],
    ) -> Result<usize, DbError> {
        let bounded: Vec<&VocabularyTerm> = terms.iter().take(MAX_STORED_TERMS).collect();
        let json = serde_json::to_string(&bounded)?;
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![Self::vocabulary_key(user_id), json],
        )?;
        Ok(bounded.len())
    }

    /// The stored library, or an empty list when there is none.
    ///
    /// A corrupt blob reads as empty rather than failing the meeting: a
    /// vocabulary is an enhancement, and losing it must never be the reason a
    /// recording cannot start.
    pub fn load_vocabulary(&self, user_id: Option<&str>) -> Result<Vec<VocabularyTerm>, DbError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1",
                params![Self::vocabulary_key(user_id)],
                |r| r.get(0),
            )
            .optional()?;
        let Some(raw) = raw else {
            return Ok(Vec::new());
        };
        match serde_json::from_str::<Vec<VocabularyTerm>>(&raw) {
            Ok(terms) => Ok(terms.into_iter().take(MAX_STORED_TERMS).collect()),
            Err(error) => {
                // Shape only — never the value, which is the vocabulary itself.
                log::warn!("custom vocabulary could not be read ({error}); continuing without it");
                Ok(Vec::new())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(t: &str) -> VocabularyTerm {
        VocabularyTerm {
            term: t.to_string(),
            sounds_like: Vec::new(),
        }
    }

    fn db() -> DbHandle {
        DbHandle::open_in_memory().expect("open in-memory DB")
    }

    #[test]
    fn an_absent_library_reads_as_empty_not_as_an_error() {
        assert_eq!(db().load_vocabulary(None).unwrap(), Vec::new());
    }

    #[test]
    fn a_saved_library_round_trips_with_its_pronunciations() {
        let db = db();
        let terms = vec![
            VocabularyTerm {
                term: "Contoso".to_string(),
                sounds_like: vec!["con toe so".to_string()],
            },
            term("Northwind"),
        ];
        db.save_vocabulary(None, &terms).unwrap();
        assert_eq!(db.load_vocabulary(None).unwrap(), terms);
    }

    #[test]
    fn saving_replaces_rather_than_appends() {
        let db = db();
        db.save_vocabulary(None, &[term("First")]).unwrap();
        db.save_vocabulary(None, &[term("Second")]).unwrap();
        let loaded = db.load_vocabulary(None).unwrap();
        assert_eq!(loaded, vec![term("Second")]);
    }

    #[test]
    fn two_users_keep_separate_libraries() {
        let db = db();
        db.save_vocabulary(Some("user-a"), &[term("Alpha")])
            .unwrap();
        db.save_vocabulary(Some("user-b"), &[term("Bravo")])
            .unwrap();
        assert_eq!(
            db.load_vocabulary(Some("user-a")).unwrap(),
            vec![term("Alpha")]
        );
        assert_eq!(
            db.load_vocabulary(Some("user-b")).unwrap(),
            vec![term("Bravo")]
        );
        // ...and neither is the signed-out local library.
        assert_eq!(db.load_vocabulary(None).unwrap(), Vec::new());
    }

    #[test]
    fn a_paste_accident_cannot_grow_the_library_without_bound() {
        let db = db();
        let many: Vec<VocabularyTerm> = (0..MAX_STORED_TERMS + 500)
            .map(|i| term(&format!("Term{i:05}")))
            .collect();
        let stored = db.save_vocabulary(None, &many).unwrap();
        assert_eq!(stored, MAX_STORED_TERMS);
        assert_eq!(db.load_vocabulary(None).unwrap().len(), MAX_STORED_TERMS);
    }

    /// Losing a vocabulary must never be the reason a recording cannot start.
    #[test]
    fn a_corrupt_library_reads_as_empty_rather_than_failing_the_meeting() {
        let db = db();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO app_meta (key, value) VALUES (?1, ?2)",
                params![DbHandle::vocabulary_key(None), "{not json at all"],
            )
            .unwrap();
        }
        assert_eq!(db.load_vocabulary(None).unwrap(), Vec::new());
    }
}
