//! Rust-native Turso (libSQL) schema bootstrap.
//!
//! Replaces the deleted Python `scripts/turso_migrate.py` (brief 0017).
//! The remote schema mirrors the local SQLite schema in `db/mod.rs` so a
//! row pushed from one device materialises with the same shape on every
//! other device when pulled. Every table is created with
//! `CREATE TABLE IF NOT EXISTS`, so this is idempotent — calling it on
//! every sign-in / push-tick wake costs one round trip with no data
//! movement when the cloud is already at the target schema.
//!
//! Schema parity policy: the SQL string below MUST stay byte-aligned
//! (modulo whitespace) with the local `SCHEMA` constant. When the local
//! schema bumps `LUMEN_SCHEMA_VERSION`, update both in lock-step.

use std::sync::atomic::{AtomicBool, Ordering};

use super::turso::connect_remote_libsql;

/// Forward-only Turso schema. Mirrors the local SQLite `SCHEMA` constant
/// at the structural level — every column the push/pull codecs write or
/// read must be present here. Pure secondary indexes are listed below the
/// table block. Idempotent: every statement is `IF NOT EXISTS`.
///
/// Two notable structural differences from local:
///
/// - No `meeting_search` FTS5 virtual table — the cloud doesn't run full
///   text search, that's a local-only concern.
/// - No `locally_purged_meeting` — that's a per-device opt-out, never
///   replicated.
pub(crate) const TURSO_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meeting (
    id                      TEXT PRIMARY KEY,
    title                   TEXT,
    status                  TEXT NOT NULL DEFAULT 'recording',
    created_at              INTEGER NOT NULL,
    started_at              INTEGER,
    ended_at                INTEGER,
    duration_ms             INTEGER,
    title_regen_after_stop  INTEGER NOT NULL DEFAULT 0,
    deleted_at              INTEGER,
    user_id                 TEXT,
    updated_at              INTEGER,
    origin_device_id        TEXT,
    row_version             INTEGER NOT NULL DEFAULT 1,
    declared_language       TEXT,
    detected_language       TEXT
);

CREATE TABLE IF NOT EXISTS recording (
    id                  TEXT PRIMARY KEY,
    meeting_id          TEXT NOT NULL,
    status              TEXT NOT NULL DEFAULT 'recording',
    encrypted_path      TEXT,
    duration_ms         INTEGER,
    created_at          INTEGER NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    origin_device_id    TEXT,
    deleted_at          INTEGER,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS transcript_document (
    meeting_id          TEXT PRIMARY KEY,
    content             BLOB NOT NULL,
    content_size        INTEGER NOT NULL,
    segment_count       INTEGER NOT NULL,
    doc_schema          INTEGER NOT NULL DEFAULT 1,
    row_version         INTEGER NOT NULL DEFAULT 1,
    user_id             TEXT,
    updated_at          INTEGER NOT NULL,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    created_at          INTEGER NOT NULL,
    model               TEXT
);

CREATE TABLE IF NOT EXISTS private_notes_document (
    meeting_id          TEXT PRIMARY KEY,
    content             BLOB NOT NULL,
    content_size        INTEGER NOT NULL,
    note_count          INTEGER NOT NULL,
    doc_schema          INTEGER NOT NULL DEFAULT 1,
    row_version         INTEGER NOT NULL DEFAULT 1,
    user_id             TEXT,
    updated_at          INTEGER NOT NULL,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    created_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS summary (
    id                  TEXT PRIMARY KEY,
    meeting_id          TEXT NOT NULL,
    title               TEXT NOT NULL,
    template            TEXT NOT NULL,
    output_language     TEXT,
    detail_level        TEXT,
    provider            TEXT NOT NULL,
    model               TEXT,
    fallback_notice     TEXT,
    created_at          INTEGER NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_section (
    id                  TEXT PRIMARY KEY,
    summary_id          TEXT NOT NULL,
    position            INTEGER NOT NULL,
    title               TEXT NOT NULL,
    content             TEXT NOT NULL,
    speakers_json       TEXT,
    anchor_time_s       REAL,
    end_time_s          REAL,
    transcript_context  TEXT,
    original_content    TEXT,
    manually_edited_at  INTEGER,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_action_item (
    id                  TEXT PRIMARY KEY,
    summary_id          TEXT NOT NULL,
    position            INTEGER NOT NULL,
    text                TEXT NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_timestamp (
    id                  TEXT PRIMARY KEY,
    summary_id          TEXT NOT NULL,
    label               TEXT NOT NULL,
    time_s              REAL NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS private_note (
    id                      TEXT PRIMARY KEY,
    meeting_id              TEXT NOT NULL,
    timestamp_ms            INTEGER NOT NULL,
    transcript_segment_id   TEXT,
    text                    TEXT NOT NULL,
    created_at              INTEGER NOT NULL,
    updated_at              INTEGER NOT NULL,
    user_id                 TEXT,
    deleted_at              INTEGER,
    origin_device_id        TEXT,
    row_version             INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS session_chat_message (
    id               TEXT PRIMARY KEY,
    meeting_id       TEXT NOT NULL,
    role             TEXT NOT NULL,
    content          TEXT NOT NULL,
    model            TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL DEFAULT 0,
    user_id          TEXT,
    deleted_at       INTEGER,
    origin_device_id TEXT,
    row_version      INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS voice_profile (
    id                  TEXT PRIMARY KEY,
    name                TEXT NOT NULL,
    created_at          INTEGER NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1,
    -- Cross-device voiceprint sync (LUM-0077). Only the ENCRYPTED voiceprint
    -- leaves a device (device-DEK-sealed, AAD = profile_id|model_tag); the
    -- plaintext embedding is never synced. model tag guards cross-generation
    -- matches, dek_key_id names the key that sealed the ciphertext.
    encrypted_acoustic_embedding BLOB,
    acoustic_embedding_model     TEXT,
    dek_key_id                   TEXT
);

CREATE TABLE IF NOT EXISTS voice_profile_identifier (
    id                  TEXT PRIMARY KEY,
    voice_profile_id    TEXT NOT NULL,
    vendor              TEXT NOT NULL,
    identifier          TEXT NOT NULL,
    created_at          INTEGER NOT NULL,
    user_id             TEXT,
    updated_at          INTEGER,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS device (
    id              TEXT PRIMARY KEY,
    user_id         TEXT NOT NULL DEFAULT '',
    label           TEXT NOT NULL,
    platform        TEXT NOT NULL,
    created_at      INTEGER NOT NULL,
    last_seen_at    INTEGER NOT NULL,
    removed_at      INTEGER
);

CREATE TABLE IF NOT EXISTS user_preferences (
    user_id         TEXT PRIMARY KEY,
    payload_json    TEXT NOT NULL,
    updated_at      INTEGER NOT NULL,
    deleted_at      INTEGER,
    row_version     INTEGER NOT NULL DEFAULT 1
);

-- Per-user voiceprint DEK escrow (LUM-0077). Holds ONLY the opaque escrow blob
-- ([salt|Argon2id-wrapped-DEK]); the server can never decrypt it (D2/D5). One
-- row per user, scoped like every synced entity by user_id (the data plane's
-- isolation model — a shared Turso DB filtered by user_id, no plaintext key).
CREATE TABLE IF NOT EXISTS voiceprint_key_escrow (
    user_id         TEXT PRIMARY KEY,
    escrow_blob     BLOB NOT NULL,
    dek_key_id      TEXT NOT NULL,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER,
    deleted_at      INTEGER,
    row_version     INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS folder (
    id                  TEXT PRIMARY KEY,
    name                TEXT NOT NULL,
    user_id             TEXT,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL DEFAULT 0,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS tag (
    id                  TEXT PRIMARY KEY,
    name                TEXT NOT NULL,
    color               TEXT,
    user_id             TEXT,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL DEFAULT 0,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS meeting_tag (
    meeting_id          TEXT NOT NULL,
    tag_id              TEXT NOT NULL,
    created_at          INTEGER NOT NULL DEFAULT 0,
    user_id             TEXT,
    updated_at          INTEGER NOT NULL DEFAULT 0,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (meeting_id, tag_id)
);

CREATE TABLE IF NOT EXISTS transcript_key_escrow (
    user_id         TEXT PRIMARY KEY,
    escrow_blob     BLOB NOT NULL,
    dek_key_id      TEXT NOT NULL,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER,
    deleted_at      INTEGER,
    row_version     INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS summary_custom_template (
    id                  TEXT PRIMARY KEY,
    user_id             TEXT NOT NULL,
    name                TEXT NOT NULL DEFAULT '',
    icon                TEXT NOT NULL DEFAULT 'document-text',
    created_by          TEXT NOT NULL DEFAULT 'you',
    session_context     TEXT NOT NULL DEFAULT '',
    instructions        TEXT NOT NULL DEFAULT '',
    sections_json       TEXT NOT NULL DEFAULT '[]',
    position            INTEGER NOT NULL DEFAULT 0,
    updated_at          INTEGER NOT NULL,
    deleted_at          INTEGER,
    origin_device_id    TEXT,
    row_version         INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_recording_meeting          ON recording(meeting_id);
CREATE INDEX IF NOT EXISTS idx_summary_meeting_created    ON summary(meeting_id, created_at);
CREATE INDEX IF NOT EXISTS idx_summary_section_summary    ON summary_section(summary_id, position);
CREATE INDEX IF NOT EXISTS idx_summary_action_item_summary ON summary_action_item(summary_id, position);
CREATE INDEX IF NOT EXISTS idx_summary_timestamp_summary  ON summary_timestamp(summary_id, time_s);
CREATE INDEX IF NOT EXISTS idx_private_note_meeting       ON private_note(meeting_id, timestamp_ms);
CREATE INDEX IF NOT EXISTS idx_session_chat_meeting
    ON session_chat_message(meeting_id, created_at);
CREATE INDEX IF NOT EXISTS idx_session_chat_user_updated
    ON session_chat_message(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_meeting_user_updated       ON meeting(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_recording_user_updated     ON recording(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_transcript_document_user_updated
    ON transcript_document(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_private_notes_document_user_updated
    ON private_notes_document(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_user_preferences_user_updated
    ON user_preferences(user_id, updated_at);
CREATE INDEX IF NOT EXISTS idx_summary_custom_template_user
    ON summary_custom_template(user_id, deleted_at);
CREATE INDEX IF NOT EXISTS idx_voice_profile_identifier_profile
    ON voice_profile_identifier(voice_profile_id);
";

/// Cached across a single process lifetime: once we've successfully run
/// `TURSO_SCHEMA` against the configured remote, we don't bother retrying
/// on every push-tick wake. The bootstrap is cheap, but cheaper still to
/// skip when we know it succeeded.
static SCHEMA_APPLIED: AtomicBool = AtomicBool::new(false);

/// Vestigial remote tables dropped from the replicated schema. Applied on every
/// bootstrap so older Turso databases shed dead weight without manual SQL.
const LEGACY_REMOTE_TABLE_DROPS: &[&str] = &["summary_document"];

/// ADD COLUMN migrations for columns added after a table was first deployed.
/// Errors are silently ignored — libSQL returns an error when the column
/// already exists, which is the normal case after the first successful run.
pub(crate) const REMOTE_COLUMN_MIGRATIONS: &[&str] = &[
    "ALTER TABLE summary ADD COLUMN model TEXT",
    "ALTER TABLE transcript_document ADD COLUMN model TEXT",
    "ALTER TABLE session_chat_message ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE session_chat_message ADD COLUMN user_id TEXT",
    "ALTER TABLE session_chat_message ADD COLUMN deleted_at INTEGER",
    "ALTER TABLE session_chat_message ADD COLUMN origin_device_id TEXT",
    "ALTER TABLE session_chat_message ADD COLUMN row_version INTEGER NOT NULL DEFAULT 1",
    // Cross-device voiceprint sync (LUM-0077) — encrypted columns for remotes
    // that predate the voice_profile CREATE above (voiceprint_key_escrow is a
    // new CREATE TABLE, so it needs no ALTER).
    "ALTER TABLE voice_profile ADD COLUMN encrypted_acoustic_embedding BLOB",
    "ALTER TABLE voice_profile ADD COLUMN acoustic_embedding_model TEXT",
    "ALTER TABLE voice_profile ADD COLUMN dek_key_id TEXT",
    // Library organisation (LUM-0264) for remotes created before folders and
    // tags existed. The two tables above are new CREATEs and need no ALTER;
    // these two columns live on a `meeting` table that already exists.
    "ALTER TABLE meeting ADD COLUMN folder_id TEXT",
    "ALTER TABLE meeting ADD COLUMN folder_updated_at INTEGER",
    "ALTER TABLE meeting ADD COLUMN calendar_attendees TEXT",
];

/// An accepted write receives its sequence inside the same SQLite transaction
/// as the row change. AUTOINCREMENT never reuses a consumed receipt, including
/// after deletion. Keeping one receipt per physical row bounds ledger storage.
/// Separate bootstrap avoids feeding trigger bodies through the DDL splitter.
pub(crate) async fn ensure_organisation_change_log(
    conn: &libsql::Connection,
) -> Result<(), String> {
    let tx = conn
        .transaction_with_behavior(libsql::TransactionBehavior::Immediate)
        .await
        .map_err(|e| format!("organisation change migration begin: {e}"))?;
    let result = async {
        tx.execute("CREATE TABLE IF NOT EXISTS organisation_change (sequence INTEGER PRIMARY KEY AUTOINCREMENT, table_name TEXT NOT NULL, row_id TEXT NOT NULL, UNIQUE(table_name,row_id))", ()).await.map_err(|e|e.to_string())?;
        for (table, new_key, old_key, key) in [
            ("folder", "NEW.id", "OLD.id", "id"),
            ("tag", "NEW.id", "OLD.id", "id"),
            ("meeting_tag", "NEW.meeting_id || '|' || NEW.tag_id", "OLD.meeting_id || '|' || OLD.tag_id", "meeting_id || '|' || tag_id"),
        ] {
            for (event, key_expr) in [("INSERT",new_key),("UPDATE",new_key)] {
                tx.execute(&format!("CREATE TRIGGER IF NOT EXISTS {table}_change_{} AFTER {event} ON {table} BEGIN
                    DELETE FROM organisation_change WHERE table_name='{table}' AND row_id={key_expr};
                    INSERT INTO organisation_change(table_name,row_id) VALUES ('{table}',{key_expr}); END",event.to_ascii_lowercase()),()).await.map_err(|e| e.to_string())?;
            }
            tx.execute(&format!("CREATE TRIGGER IF NOT EXISTS {table}_change_delete AFTER DELETE ON {table} BEGIN DELETE FROM organisation_change WHERE table_name='{table}' AND row_id={old_key}; END"),()).await.map_err(|e| e.to_string())?;
            tx.execute(&format!("INSERT OR IGNORE INTO organisation_change(table_name,row_id) SELECT '{table}',{key} FROM {table} ORDER BY {key}"),()).await.map_err(|e|e.to_string())?;
        }
        tx.execute("CREATE TRIGGER IF NOT EXISTS meeting_change_insert AFTER INSERT ON meeting BEGIN
            INSERT INTO organisation_change(table_name,row_id) VALUES ('meeting',NEW.id); END",()).await.map_err(|e|e.to_string())?;
        tx.execute("CREATE TRIGGER IF NOT EXISTS meeting_change_update AFTER UPDATE ON meeting BEGIN
            DELETE FROM organisation_change WHERE table_name='meeting' AND row_id=NEW.id;
            INSERT INTO organisation_change(table_name,row_id) VALUES ('meeting',NEW.id); END",()).await.map_err(|e|e.to_string())?;
        tx.execute("CREATE TRIGGER IF NOT EXISTS meeting_change_delete AFTER DELETE ON meeting BEGIN DELETE FROM organisation_change WHERE table_name='meeting' AND row_id=OLD.id; END",()).await.map_err(|e|e.to_string())?;
        tx.execute("INSERT OR IGNORE INTO organisation_change(table_name,row_id) SELECT 'meeting',id FROM meeting ORDER BY id",()).await.map_err(|e|e.to_string())?;
        Ok::<_,String>(())
    }.await;
    match result {
        Ok(()) => tx
            .commit()
            .await
            .map_err(|e| format!("organisation change migration commit: {e}")),
        Err(error) => {
            let _ = tx.rollback().await;
            Err(format!("organisation change migration: {error}"))
        }
    }
}

/// Clears the in-process schema cache so the next [`ensure_schema`] re-applies DDL.
/// Used when pull/push surfaces `no such table` for a table that should exist.
pub fn invalidate_schema_cache() {
    SCHEMA_APPLIED.store(false, Ordering::Relaxed);
}

/// Run `TURSO_SCHEMA` against the configured remote libSQL endpoint. No-op
/// after the first success in this process. Failures are surfaced to the
/// caller so the cloud-sync status UI can show a clear error rather than
/// silently failing every push.
pub async fn ensure_schema() -> Result<(), String> {
    if SCHEMA_APPLIED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let url = match std::env::var("LUMEN_CLOUD_SYNC_URL") {
        Ok(u) if !u.trim().is_empty() => u.trim().to_string(),
        _ => return Err("LUMEN_CLOUD_SYNC_URL not set".to_string()),
    };
    let conn = connect_remote_libsql(&url).await?;
    // Apply each statement individually — libsql's `execute_batch` exists
    // but we want per-statement error messages if any fail (the error
    // surface goes straight to the cloud-sync status UI). Split with a
    // comment/string-aware splitter: a naive `split(';')` cut statements in
    // half at semicolons inside `--` comments (e.g. "AAD = profile_id|model_tag);
    // the …"), which failed the whole bootstrap with "incomplete input".
    for trimmed in split_sql_statements(TURSO_SCHEMA) {
        let sql = format!("{trimmed};");
        conn.execute(&sql, ())
            .await
            .map_err(|e| format!("turso ddl `{}`: {e}", first_sql_token(&trimmed)))?;
    }
    for table in LEGACY_REMOTE_TABLE_DROPS {
        let sql = format!("DROP TABLE IF EXISTS {table};");
        if let Err(e) = conn.execute(&sql, ()).await {
            log::warn!("[lumen] cloud sync: drop legacy remote table `{table}`: {e}");
        }
    }
    for stmt in REMOTE_COLUMN_MIGRATIONS {
        // Ignore errors: libSQL returns an error when the column already exists,
        // which is the expected state after the first successful migration.
        let _ = conn.execute(stmt, ()).await;
    }
    ensure_organisation_change_log(&conn).await?;
    SCHEMA_APPLIED.store(true, Ordering::Relaxed);
    log::info!("[lumen] cloud sync: Turso schema bootstrap complete");
    Ok(())
}

/// Split a DDL script into individual statements, treating a `;` as a terminator
/// only when it is NOT inside a `--` line comment or a single-quoted string.
///
/// The prior `split(';')` broke the whole bootstrap: two schema comments contain
/// a semicolon (`… AAD = profile_id|model_tag); the …`), so the split cut a
/// `CREATE TABLE` in half and libSQL rejected the fragment with
/// "incomplete input". Comments are dropped; string contents (including `''`
/// escapes and any `;` within) are preserved verbatim.
fn split_sql_statements(script: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut chars = script.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            current.push(c);
            if c == '\'' {
                // `''` is an escaped quote — consume the pair, stay in string.
                if chars.peek() == Some(&'\'') {
                    current.push(chars.next().unwrap());
                } else {
                    in_string = false;
                }
            }
            continue;
        }
        match c {
            '\'' => {
                in_string = true;
                current.push(c);
            }
            '-' if chars.peek() == Some(&'-') => {
                // Line comment — skip through the newline (keep the newline so
                // token boundaries survive), dropping the comment body.
                chars.next();
                for cc in chars.by_ref() {
                    if cc == '\n' {
                        current.push('\n');
                        break;
                    }
                }
            }
            ';' => {
                let trimmed = current.trim();
                if !trimmed.is_empty() {
                    statements.push(trimmed.to_string());
                }
                current.clear();
            }
            _ => current.push(c),
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        statements.push(trimmed.to_string());
    }
    statements
}

/// Best-effort sniff of the leading SQL keyword chain for nicer error
/// messages (e.g. "CREATE TABLE meeting" vs the whole 600-byte CREATE).
fn first_sql_token(sql: &str) -> &str {
    let trimmed = sql.trim_start();
    // Find end of "CREATE TABLE foo" / "CREATE INDEX foo" / etc.
    let mut end = 0;
    let mut tokens = 0;
    for (i, ch) in trimmed.char_indices() {
        if ch.is_whitespace() {
            tokens += 1;
            if tokens >= 3 {
                end = i;
                break;
            }
        }
    }
    if end == 0 {
        trimmed
    } else {
        &trimmed[..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_sql_token_extracts_create_table_name() {
        assert_eq!(
            first_sql_token("CREATE TABLE meeting ( … )"),
            "CREATE TABLE meeting"
        );
        assert_eq!(
            first_sql_token("CREATE INDEX IF NOT EXISTS idx_foo …"),
            "CREATE INDEX IF"
        );
    }

    #[test]
    fn split_sql_statements_ignores_semicolons_in_comments_and_strings() {
        let script = "CREATE TABLE a (\n  x TEXT DEFAULT 'a;b' -- note; has a semicolon\n);\n\
                      CREATE INDEX i ON a(x);";
        let stmts = split_sql_statements(script);
        assert_eq!(
            stmts.len(),
            2,
            "comment/string semicolons are not terminators"
        );
        assert!(stmts[0].starts_with("CREATE TABLE a"));
        assert!(
            stmts[0].contains("'a;b'"),
            "string literal preserved verbatim"
        );
        assert!(!stmts[0].contains("note"), "line comment dropped");
        assert!(stmts[1].starts_with("CREATE INDEX i"));
    }

    /// Regression for the every-launch bootstrap failure: two schema comments
    /// contain a `;`, so the old `split(';')` cut a CREATE TABLE in half and
    /// libSQL rejected the fragment ("incomplete input"). Each statement the
    /// splitter now yields must parse — executed one-by-one exactly like
    /// `ensure_schema` does against the remote.
    #[test]
    fn split_sql_statements_yields_only_valid_statements_for_real_schema() {
        let stmts = split_sql_statements(TURSO_SCHEMA);
        assert!(stmts.len() > 10, "schema split into many statements");
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        for s in &stmts {
            conn.execute(&format!("{s};"), [])
                .unwrap_or_else(|e| panic!("split statement failed to execute:\n{s}\n---\n{e}"));
        }
    }

    /// LUM-0081 (cloud-sync redesign phase 1): audit every table the OCC-guard
    /// rollout (LUM-0083) needs to guard on. `row_version` has been present since
    /// each table's first appearance in `TURSO_SCHEMA` except `session_chat_message`
    /// (backfilled via `REMOTE_COLUMN_MIGRATIONS`) — this pins the invariant so a
    /// future table added without `row_version` fails CI instead of silently
    /// falling back to unconditional overwrite once its push is guarded.
    #[test]
    fn every_occ_guard_table_has_row_version_in_turso_schema() {
        use rusqlite::OptionalExtension;
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(TURSO_SCHEMA).unwrap();
        for table in [
            "meeting",
            "recording",
            "transcript_document",
            "private_notes_document",
            "summary",
            "summary_section",
            "summary_action_item",
            "summary_timestamp",
            "private_note",
            "session_chat_message",
            "voice_profile",
            "voice_profile_identifier",
            "user_preferences",
            "summary_custom_template",
        ] {
            let sql = "SELECT 1 FROM pragma_table_info(?1) WHERE name = 'row_version' LIMIT 1";
            let hit: Option<i64> = conn
                .query_row(sql, rusqlite::params![table], |_| Ok(1))
                .optional()
                .unwrap();
            assert!(
                hit.is_some(),
                "{table}.row_version missing from TURSO_SCHEMA"
            );
        }
    }

    #[test]
    fn turso_schema_includes_summary_custom_template() {
        assert!(TURSO_SCHEMA.contains("CREATE TABLE IF NOT EXISTS summary_custom_template"));
        assert!(TURSO_SCHEMA.contains("idx_summary_custom_template_user"));
    }

    #[test]
    fn turso_schema_includes_voiceprint_sync_columns_and_escrow() {
        // LUM-0077: encrypted voiceprint columns on voice_profile (fresh remotes)
        // AND back-fill migrations (existing remotes), plus the per-user escrow.
        assert!(TURSO_SCHEMA.contains("encrypted_acoustic_embedding BLOB"));
        assert!(TURSO_SCHEMA.contains("dek_key_id                   TEXT"));
        assert!(TURSO_SCHEMA.contains("CREATE TABLE IF NOT EXISTS voiceprint_key_escrow"));
        assert!(TURSO_SCHEMA.contains("CREATE TABLE IF NOT EXISTS transcript_key_escrow"));
        for table in ["folder", "tag", "meeting_tag"] {
            assert!(
                TURSO_SCHEMA.contains(&format!("CREATE TABLE IF NOT EXISTS {table} (")),
                "LUM-0264: {table} must exist remotely or its push fails on every tick"
            );
        }
        for column in ["folder_id", "calendar_attendees"] {
            assert!(
                REMOTE_COLUMN_MIGRATIONS
                    .iter()
                    .any(|sql| sql.contains(&format!("meeting ADD COLUMN {column}"))),
                "LUM-0264: an existing remote needs {column} added by ALTER"
            );
        }
        assert!(TURSO_SCHEMA.contains("escrow_blob     BLOB NOT NULL"));
        for col in [
            "encrypted_acoustic_embedding",
            "acoustic_embedding_model",
            "dek_key_id",
        ] {
            assert!(
                REMOTE_COLUMN_MIGRATIONS
                    .iter()
                    .any(|m| m.contains("voice_profile") && m.contains(col)),
                "existing remotes must back-fill voice_profile.{col}"
            );
        }
        // The plaintext voiceprint must NEVER be replicated. `acoustic_embedding_count`
        // is unique to the device-local plaintext trio and must be absent here
        // (`acoustic_embedding_model` IS present — it's needed for the AAD/tag guard).
        assert!(
            !TURSO_SCHEMA.contains("acoustic_embedding_count"),
            "plaintext voiceprint columns must never be in the Turso schema"
        );
    }

    #[test]
    fn turso_schema_includes_session_chat_and_model_columns() {
        assert!(TURSO_SCHEMA.contains("CREATE TABLE IF NOT EXISTS session_chat_message"));
        assert!(TURSO_SCHEMA.contains("idx_session_chat_meeting"));
        assert!(TURSO_SCHEMA.contains("idx_session_chat_user_updated"));
        // CREATE TABLE definitions (fresh remotes) and REMOTE_COLUMN_MIGRATIONS
        // (existing remotes) must both carry the brief-0022 model columns.
        assert!(TURSO_SCHEMA.contains("model               TEXT"));
        assert!(REMOTE_COLUMN_MIGRATIONS
            .iter()
            .any(|s| s.contains("summary ADD COLUMN model")));
        assert!(REMOTE_COLUMN_MIGRATIONS
            .iter()
            .any(|s| s.contains("transcript_document ADD COLUMN model")));
    }
}
