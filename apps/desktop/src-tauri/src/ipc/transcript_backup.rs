//! LUM-0269 — transcript backup: the key the owner needs to get their
//! transcripts back after a reinstall.
//!
//! The shape deliberately mirrors [`super::voiceprint_sync`], because the
//! problem is the same one (a key that must survive the machine) and a second
//! invented pattern would be a second thing to audit. The differences are
//! substantive, not stylistic:
//!
//! * **No consent gate.** A voiceprint is Art. 9 biometric data belonging
//!   partly to third parties, so it needs explicit consent. A transcript is the
//!   reader's own meeting, already stored locally; sealing it for backup is not
//!   a new disclosure, it is the removal of one.
//! * **Minting is guarded.** The voiceprint DEK may be minted per device. This
//!   one may not: see [`crate::crypto::transcript_key`]. If the account already
//!   has an escrow, this device must recover that key, never mint beside it.
//!   Getting that wrong produces a device whose backups are perfect and whose
//!   restores are empty — the exact failure LUM-0269 was filed for.

use std::sync::Arc;

use serde::Serialize;
use tauri::State;
use zeroize::Zeroize;

use crate::db::DbHandle;
use crate::sync::supabase_auth::TranscriptActorSnapshot;

/// Argon2id makes a short passphrase expensive to grind, not safe. Ten
/// characters is the floor the voiceprint escrow already uses; keeping them
/// equal means one rule to explain rather than two.
const MIN_PASSPHRASE_CHARS: usize = 10;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptBackupState {
    /// Cloud sync is configured at all on this device.
    pub sync_configured: bool,
    /// This device holds the account's transcript key, so it can both back up
    /// and read back.
    pub key_present: bool,
    /// A recovery escrow has been pushed, so a *future* device can restore.
    /// Without this, backups still work and restores do not — which is worth
    /// saying out loud in the UI rather than implying by omission.
    pub escrow_set: bool,
    /// Milliseconds since epoch when the escrow was last written.
    pub escrow_set_at_ms: Option<i64>,
    /// Recordings are deliberately never uploaded. Surfaced so Settings can
    /// state it rather than let the owner infer that "backed up" covers audio.
    pub recordings_stay_on_device: bool,
    pub min_passphrase_chars: usize,
}

/// Key publication and transcript pulls share this lock so restore cannot
/// rewind a cursor while an older pull is committing it again.
pub(crate) static TRANSCRIPT_KEY_OPERATION: tokio::sync::Mutex<()> =
    tokio::sync::Mutex::const_new(());

fn escrow_meta_key(account: &str) -> String {
    format!("{}:{account}", crate::db::APP_META_TRANSCRIPT_ESCROW_SET_AT)
}
fn state_for(db: &DbHandle) -> Result<TranscriptBackupState, String> {
    let actor = TranscriptActorSnapshot::capture().ok();
    let escrow_set_at = match &actor {
        Some(actor) => db
            .app_meta_text(&escrow_meta_key(&actor.user_id))
            .map_err(|e| e.to_string())?
            .and_then(|v| v.parse::<i64>().ok()),
        None => None,
    };
    let state = TranscriptBackupState {
        sync_configured: crate::sync::turso::remote_credentials().is_some(),
        key_present: actor
            .as_ref()
            .is_some_and(|a| crate::crypto::transcript_key::load_library_dek(&a.user_id).is_some()),
        escrow_set: escrow_set_at.is_some(),
        escrow_set_at_ms: escrow_set_at,
        recordings_stay_on_device: true,
        min_passphrase_chars: MIN_PASSPHRASE_CHARS,
    };
    if let Some(actor) = actor {
        actor.ensure_current()?;
    }
    Ok(state)
}
async fn connection_for(actor: &TranscriptActorSnapshot) -> Result<libsql::Connection, String> {
    actor.ensure_current()?;
    let (url, token) = crate::sync::turso::remote_credentials()
        .ok_or_else(|| "Cloud sync is not set up on this device yet.".to_string())?;
    actor.ensure_current()?;
    let remote = libsql::Builder::new_remote(url, token)
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    actor.ensure_current()?;
    remote.connect().map_err(|e| format!("libsql connect: {e}"))
}
fn install_recovered_key(
    db: &DbHandle,
    actor: &TranscriptActorSnapshot,
    dek: &crate::crypto::voiceprint::Dek,
    id: &str,
) -> Result<(), String> {
    finish_recovery(db, actor, id, |_| {
        crate::crypto::transcript_key::install_library_dek(&actor.user_id, dek, id)
            .map_err(|e| format!("install key: {e}"))
    })
}
fn finish_recovery(
    db: &DbHandle,
    actor: &TranscriptActorSnapshot,
    key_id: &str,
    install: impl FnOnce(&rusqlite::Connection) -> Result<(), String>,
) -> Result<(), String> {
    db.with_current_transcript_actor(actor, |conn| {
        // This autocommit must finish before exposing the new key. If install
        // fails, replay is harmless; if the process exits after install, no row
        // stays lost. Use the borrowed connection throughout the actor guard.
        conn.execute(
            "INSERT INTO sync_pull_cursor
                (user_id, table_name, pulled_through, last_seen_id, last_synced_at)
             VALUES (?1, 'transcript_document', 0, '', ?2)
             ON CONFLICT(user_id, table_name) DO UPDATE SET
                pulled_through = 0, last_seen_id = '', last_synced_at = excluded.last_synced_at",
            rusqlite::params![actor.user_id, crate::db::now_ms()],
        )
        .map_err(|e| e.to_string())?;
        install(conn)?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        crate::db::transcript_backup_backfill::enqueue_backup_backlog_conn(
            &tx,
            &actor.user_id,
            key_id,
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![
                escrow_meta_key(&actor.user_id),
                crate::db::now_ms().to_string()
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        crate::sync::notifier::pulse_local_change();
        Ok(())
    })
}

/// Upgrade path for devices which already recovered a key before backlog
/// reconciliation existed. Runs before claiming push rows, even on a nonempty
/// remote account; a locked device cannot mark this migration complete.
pub(crate) fn reconcile_installed_transcript_backup(db: &DbHandle) -> Result<(), String> {
    let _operation = TRANSCRIPT_KEY_OPERATION.blocking_lock();
    let Ok(actor) = TranscriptActorSnapshot::capture() else {
        return Ok(());
    };
    let Some((_dek, key_id)) = crate::crypto::transcript_key::load_library_dek(&actor.user_id)
    else {
        return Ok(());
    };
    if db.reconcile_transcript_backup_backlog(&actor, &key_id)? > 0 {
        crate::sync::notifier::pulse_local_change();
    }
    Ok(())
}

async fn publish_then_install<F>(
    actor: &TranscriptActorSnapshot,
    publication: F,
    install: impl FnOnce() -> Result<(), String>,
) -> Result<(), String>
where
    F: std::future::Future<Output = Result<(), String>>,
{
    actor.ensure_current()?;
    publication.await?;
    actor.ensure_current()?;
    install()
}
fn key_for_setup(
    local: Option<(crate::crypto::voiceprint::Dek, String)>,
    remote: Option<&(Vec<u8>, String, i64)>,
) -> Result<(crate::crypto::voiceprint::Dek, String), String> {
    match (local, remote) {
        (Some(pair), Some((_, remote_id, _))) if pair.1 == *remote_id => Ok(pair),
        (None, None) => Ok(crate::crypto::transcript_key::mint_library_dek()),
        (Some(_), None) => Err("Local transcript key has no recovery escrow. Restore or explicitly reset before setup.".into()),
        _ => Err("Unlock with this account's existing recovery passphrase first.".into()),
    }
}

#[tauri::command]
pub fn get_transcript_backup_state(
    db: State<'_, Arc<DbHandle>>,
) -> Result<TranscriptBackupState, String> {
    state_for(&db)
}

/// Publish escrow before installing any newly minted key. A losing first
/// setup never enables encryption under its rejected key.
#[tauri::command]
pub async fn set_transcript_recovery_passphrase(
    mut passphrase: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<TranscriptBackupState, String> {
    let result = async {
        if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
            return Err(format!(
                "Recovery passphrase must be at least {MIN_PASSPHRASE_CHARS} characters."
            ));
        }
        let actor = TranscriptActorSnapshot::capture()?;
        let _operation = TRANSCRIPT_KEY_OPERATION.lock().await;
        let conn = connection_for(&actor).await?;
        crate::sync::turso_bootstrap::ensure_schema().await?;
        actor.ensure_current()?;
        let remote =
            crate::sync::turso::fetch_transcript_escrow_remote(&conn, &actor.user_id).await?;
        actor.ensure_current()?;
        let (dek, id) = key_for_setup(
            crate::crypto::transcript_key::load_library_dek_checked(&actor.user_id)
                .map_err(|e| e.to_string())?,
            remote.as_ref(),
        )?;
        let escrow = crate::crypto::voiceprint::escrow_dek(&dek, &passphrase)
            .map_err(|e| format!("escrow wrap: {e}"))?;
        actor.ensure_current()?;
        publish_then_install(
            &actor,
            crate::sync::turso::publish_transcript_escrow_remote(
                &conn,
                &actor.user_id,
                escrow.as_bytes(),
                &id,
                remote
                    .as_ref()
                    .map(|(_, id, version)| (id.as_str(), *version)),
            ),
            || install_recovered_key(&db, &actor, &dek, &id),
        )
        .await
    }
    .await;
    passphrase.zeroize();
    result?;
    state_for(&db)
}
#[tauri::command]
pub async fn restore_transcript_key(
    mut passphrase: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<TranscriptBackupState, String> {
    let result = async {
        let actor = TranscriptActorSnapshot::capture()?;
        let _operation = TRANSCRIPT_KEY_OPERATION.lock().await;
        let conn = connection_for(&actor).await?;
        let Some((blob, id, version)) = crate::sync::turso::fetch_transcript_escrow_remote(&conn, &actor.user_id).await? else {
            return Err("No recovery key found for your account. Set a recovery passphrase on a device that still has your transcripts.".into());
        };
        let escrow = crate::crypto::voiceprint::EscrowBlob::from_bytes(blob);
        let dek = crate::crypto::voiceprint::recover_dek(&escrow, &passphrase).map_err(|_| "That recovery passphrase is not correct.".to_string())?;
        actor.ensure_current()?;
        // A reset or rewrap during recovery invalidates this snapshot too.
        let current = crate::sync::turso::fetch_transcript_escrow_remote(&conn, &actor.user_id).await?;
        if !current.is_some_and(|(_, current_id, current_version)| current_id == id && current_version == version) {
            return Err("Transcript recovery changed on another device. Retry with its current passphrase.".into());
        }
        install_recovered_key(&db, &actor, &dek, &id)
    }.await;
    passphrase.zeroize();
    result?;
    state_for(&db)
}
#[tauri::command]
pub async fn reset_transcript_key(
    mut passphrase: String,
    orphan_existing_backups: bool,
    db: State<'_, Arc<DbHandle>>,
) -> Result<TranscriptBackupState, String> {
    let result = async {
        if !orphan_existing_backups { return Err("Resetting permanently orphans existing transcript backups. Confirm that explicitly.".into()); }
        if passphrase.chars().count() < MIN_PASSPHRASE_CHARS { return Err(format!("Recovery passphrase must be at least {MIN_PASSPHRASE_CHARS} characters.")); }
        let actor = TranscriptActorSnapshot::capture()?;
        let _operation = TRANSCRIPT_KEY_OPERATION.lock().await;
        let conn = connection_for(&actor).await?;
        crate::sync::turso_bootstrap::ensure_schema().await?;
        actor.ensure_current()?;
        let remote = crate::sync::turso::fetch_transcript_escrow_remote(&conn, &actor.user_id).await?;
        let (dek, id) = crate::crypto::transcript_key::mint_library_dek();
        let escrow = crate::crypto::voiceprint::escrow_dek(&dek, &passphrase).map_err(|e| format!("escrow wrap: {e}"))?;
        actor.ensure_current()?;
        publish_then_install(&actor, crate::sync::turso::publish_transcript_escrow_remote(&conn, &actor.user_id, escrow.as_bytes(), &id,
            remote.as_ref().map(|(_, id, version)| (id.as_str(), *version))), || install_recovered_key(&db, &actor, &dek, &id)).await

    }.await;
    passphrase.zeroize();
    result?;
    state_for(&db)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_never_rewraps_a_different_remote_key_or_adopts_an_unpublished_key() {
        let (local, id) = crate::crypto::transcript_key::mint_library_dek();
        let remote = (vec![], "other-key".into(), 1);
        assert!(key_for_setup(Some((local, id)), Some(&remote)).is_err());
        assert!(key_for_setup(None, Some(&remote)).is_err());
        assert!(key_for_setup(
            Some(crate::crypto::transcript_key::mint_library_dek()),
            None
        )
        .is_err());
        assert!(key_for_setup(None, None).is_ok());
    }
    #[tokio::test]
    async fn failed_or_stale_publication_never_installs_its_key() {
        use crate::sync::supabase_auth::{
            test_seed_session_for_user_with_access_token, test_session_guard,
        };
        let _guard = test_session_guard();
        test_seed_session_for_user_with_access_token("account-a", "synthetic-a");
        let actor = TranscriptActorSnapshot::capture().unwrap();
        let mut installed = false;
        assert!(
            publish_then_install(&actor, async { Err("network failure".into()) }, || {
                installed = true;
                Ok(())
            })
            .await
            .is_err()
        );
        assert!(!installed);
        assert!(publish_then_install(
            &actor,
            async {
                tokio::task::yield_now().await;
                test_seed_session_for_user_with_access_token("account-b", "synthetic-b");
                Ok(())
            },
            || {
                installed = true;
                Ok(())
            }
        )
        .await
        .is_err());
        assert!(!installed);
    }
    #[test]
    fn restoring_a_key_rewinds_only_its_accounts_locked_rows_before_install() {
        use crate::sync::supabase_auth::{
            test_seed_session_for_user_with_access_token, test_session_guard,
        };
        let _guard = test_session_guard();
        test_seed_session_for_user_with_access_token("account-a", "synthetic-a");
        let actor = TranscriptActorSnapshot::capture().unwrap();
        let db = DbHandle::open_in_memory().unwrap();
        for account in ["account-a", "account-b"] {
            db.sync_pull_cursor_ensure_row(account, "transcript_document")
                .unwrap();
            db.sync_pull_cursor_set_pulled_through(
                account,
                "transcript_document",
                100,
                "meeting-0100",
                101,
            )
            .unwrap();
        }
        finish_recovery(&db, &actor, "synthetic-key", |conn| {
            assert_eq!(
                conn.query_row("SELECT pulled_through, last_seen_id FROM sync_pull_cursor WHERE user_id = 'account-a' AND table_name = 'transcript_document'", [], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))).unwrap(),
                (0, String::new())
            );
            Ok(())
        })
        .unwrap();
        assert_eq!(
            db.sync_pull_cursor_read("account-b", "transcript_document")
                .unwrap(),
            (100, "meeting-0100".into())
        );
        assert!(db
            .app_meta_text(&escrow_meta_key("account-a"))
            .unwrap()
            .is_some());
        assert!(db
            .app_meta_text(&escrow_meta_key("account-b"))
            .unwrap()
            .is_none());
    }
    #[test]
    fn stale_actor_cannot_rewind_or_install_a_recovered_key() {
        use crate::sync::supabase_auth::{
            test_reset_session_and_disk, test_seed_session_for_user_with_access_token,
            test_session_guard,
        };
        let _guard = test_session_guard();
        test_seed_session_for_user_with_access_token("synthetic-account", "synthetic-token");
        let actor = TranscriptActorSnapshot::capture().unwrap();
        let db = DbHandle::open_in_memory().unwrap();
        db.sync_pull_cursor_ensure_row(&actor.user_id, "transcript_document")
            .unwrap();
        db.sync_pull_cursor_set_pulled_through(
            &actor.user_id,
            "transcript_document",
            100,
            "synthetic-last",
            101,
        )
        .unwrap();
        test_reset_session_and_disk();
        test_seed_session_for_user_with_access_token("synthetic-account", "synthetic-token");
        let mut installed = false;
        assert!(finish_recovery(&db, &actor, "synthetic-key", |_| {
            installed = true;
            Ok(())
        })
        .is_err());
        assert!(!installed);
        assert_eq!(
            db.sync_pull_cursor_read(&actor.user_id, "transcript_document")
                .unwrap(),
            (100, "synthetic-last".into())
        );
        assert!(db
            .app_meta_text(&escrow_meta_key(&actor.user_id))
            .unwrap()
            .is_none());
        test_reset_session_and_disk();
    }

    #[test]
    fn failed_key_install_keeps_the_committed_rewind_without_success_metadata() {
        use crate::sync::supabase_auth::{
            test_reset_session_and_disk, test_seed_session_for_user_with_access_token,
            test_session_guard,
        };
        let _guard = test_session_guard();
        test_seed_session_for_user_with_access_token("synthetic-account", "synthetic-token");
        let actor = TranscriptActorSnapshot::capture().unwrap();
        let db = DbHandle::open_in_memory().unwrap();
        db.sync_pull_cursor_ensure_row(&actor.user_id, "transcript_document")
            .unwrap();
        db.sync_pull_cursor_set_pulled_through(
            &actor.user_id,
            "transcript_document",
            100,
            "synthetic-last",
            101,
        )
        .unwrap();
        assert!(finish_recovery(&db, &actor, "synthetic-key", |conn| {
            assert!(conn.is_autocommit(), "rewind committed before key install");
            Err("synthetic install failure".into())
        })
        .is_err());
        assert_eq!(
            db.sync_pull_cursor_read(&actor.user_id, "transcript_document")
                .unwrap(),
            (0, String::new())
        );
        assert!(db
            .app_meta_text(&escrow_meta_key(&actor.user_id))
            .unwrap()
            .is_none());
        test_reset_session_and_disk();
    }

    #[test]
    fn restoring_matching_key_replays_documents_skipped_under_a_wrong_key() {
        use crate::crypto::{transcript_key, transcript_seal};
        use crate::sync::supabase_auth::{
            test_seed_session_for_user_with_access_token, test_session_guard,
        };
        let _guard = test_session_guard();
        test_seed_session_for_user_with_access_token("account-a", "synthetic-a");
        let actor = TranscriptActorSnapshot::capture().unwrap();
        let local = DbHandle::open_in_memory().unwrap();
        local
            .sync_pull_cursor_ensure_row("account-a", "transcript_document")
            .unwrap();
        let remote = rusqlite::Connection::open_in_memory().unwrap();
        remote.execute_batch("CREATE TABLE transcript_document(meeting_id TEXT PRIMARY KEY, content BLOB, content_size INTEGER, segment_count INTEGER, doc_schema INTEGER, row_version INTEGER, user_id TEXT, updated_at INTEGER, deleted_at INTEGER, created_at INTEGER, model TEXT)").unwrap();
        let dir = std::env::temp_dir().join(format!("lumen-locked-retry-{}", uuid::Uuid::new_v4()));
        let (right, right_id) = transcript_key::mint_library_dek();
        let (wrong, wrong_id) = transcript_key::mint_library_dek();
        let body = crate::db::document_codec::gzip_json_bytes(b"{}").unwrap();
        let wire = transcript_seal::seal_transcript_body(&right, "meeting-1", &body).unwrap();
        remote.execute("INSERT INTO transcript_document(meeting_id,content,user_id,updated_at) VALUES('meeting-1',?1,'account-a',100)",rusqlite::params![wire]).unwrap();
        transcript_key::install_library_dek_in(&dir, "account-a", &wrong, &wrong_id).unwrap();
        let read_page = || {
            let cursor = local
                .sync_pull_cursor_read("account-a", "transcript_document")
                .unwrap();
            remote
                .prepare(crate::sync::turso::TRANSCRIPT_PULL_SQL)
                .unwrap()
                .query_map(
                    rusqlite::params![cursor.0, cursor.1, "account-a", 100],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)),
                )
                .unwrap()
                .map(Result::unwrap)
                .collect::<Vec<_>>()
        };
        let first = read_page();
        assert_eq!(first.len(), 1);
        assert!(transcript_seal::open_transcript_body(&wrong, &first[0].0, &first[0].1).is_err());
        local
            .sync_pull_cursor_set_pulled_through(
                "account-a",
                "transcript_document",
                100,
                "meeting-1",
                101,
            )
            .unwrap();
        assert!(read_page().is_empty());
        finish_recovery(&local, &actor, "synthetic-key", |_| {
            transcript_key::install_library_dek_in(&dir, "account-a", &right, &right_id)
                .map_err(|e| e.to_string())
        })
        .unwrap();
        let retry = read_page();
        assert_eq!(retry.len(), 1);
        let (installed, _) = transcript_key::load_library_dek_in(&dir, "account-a").unwrap();
        assert_eq!(
            transcript_seal::open_transcript_body(&installed, &retry[0].0, &retry[0].1).unwrap(),
            body
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod backup_backlog_tests;
