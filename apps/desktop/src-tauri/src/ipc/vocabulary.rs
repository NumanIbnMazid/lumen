//! Reading and writing the custom vocabulary library (LUM-0251).
//!
//! Terms are normalized on the way in rather than at the point of use, so what
//! is stored is what will be sent, and the caller learns immediately which of
//! its terms were unusable instead of discovering later that a meeting ignored
//! them.
//!
//! Nothing here logs a term: the library is the user's colleagues, customers and
//! internal project names.

use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::db::DbHandle;
use crate::vocabulary::{usable_terms, VocabularyTerm};

/// The outcome of a save, so the UI can say what happened to the terms the user
/// typed rather than silently dropping some of them.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VocabularySaveResult {
    pub stored: usize,
    /// Terms that could not be used: too short, too long, punctuation only, or a
    /// duplicate of one already in the list.
    pub rejected: usize,
}

fn active_user_id() -> Option<String> {
    crate::sync::supabase_auth::session_user_id()
}

#[tauri::command]
pub fn get_custom_vocabulary(db: State<'_, Arc<DbHandle>>) -> Result<Vec<VocabularyTerm>, String> {
    db.load_vocabulary(active_user_id().as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_custom_vocabulary(
    terms: Vec<VocabularyTerm>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<VocabularySaveResult, String> {
    let submitted = terms.len();
    let usable = usable_terms(&terms);
    let stored = db
        .save_vocabulary(active_user_id().as_deref(), &usable)
        .map_err(|e| e.to_string())?;
    Ok(VocabularySaveResult {
        stored,
        rejected: submitted.saturating_sub(stored),
    })
}

/// Add one term without resending the whole library — the path behind "add this
/// word from the transcript", which is how a vocabulary grows in practice
/// rather than through a settings page nobody fills in.
///
/// Returns whether the library changed, so the caller can tell "added" from
/// "you already had that" without comparing lists.
#[tauri::command]
pub fn add_custom_vocabulary_term(
    term: String,
    sounds_like: Option<Vec<String>>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<bool, String> {
    let uid = active_user_id();
    let mut existing = db
        .load_vocabulary(uid.as_deref())
        .map_err(|e| e.to_string())?;
    let before = usable_terms(&existing).len();
    existing.push(VocabularyTerm {
        term,
        sounds_like: sounds_like.unwrap_or_default(),
    });
    let merged = usable_terms(&existing);
    if merged.len() == before {
        // Unusable, or already present under a different case. Not an error —
        // the user asked for a state that already holds.
        return Ok(false);
    }
    db.save_vocabulary(uid.as_deref(), &merged)
        .map_err(|e| e.to_string())?;
    Ok(true)
}
