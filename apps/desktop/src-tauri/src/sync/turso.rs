//! Remote Turso / libSQL client helpers (brief 0014).

/// Re-exported in every pull `WHERE` clause (see [`crate::sync::PULL_USER_SCOPE_SQL`]).
const USER_SCOPE: &str = crate::sync::PULL_USER_SCOPE_SQL;
const _USER_SCOPE_CHECK: &str = USER_SCOPE;

/// True when local rows are allowed to sync to Turso: signed-in Supabase user (`session_user_id`),
/// or explicit headless mode (`LUMEN_CLOUD_SYNC_HEADLESS=1` with `LUMEN_CLOUD_SYNC_AUTH_TOKEN`).
///
/// Without this gate, a dev `.env` Turso token alone would push `user_id`-NULL rows while the user
/// appears signed out in the app.
pub fn cloud_sync_remote_actor_ready() -> bool {
    if crate::sync::supabase_auth::session_user_id()
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty())
    {
        return true;
    }
    std::env::var("LUMEN_CLOUD_SYNC_HEADLESS")
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
        && cloud_sync_auth_token_from_env().is_some()
}

/// Turso libSQL bearer: `LUMEN_CLOUD_SYNC_AUTH_TOKEN` if set, otherwise Supabase access JWT (when
/// available). Does **not** apply [`cloud_sync_remote_actor_ready`] — use [`remote_credentials`]
/// for anything that talks to the remote database.
pub(crate) fn resolved_turso_auth_token() -> Option<String> {
    cloud_sync_auth_token_from_env().or_else(super::supabase_auth::current_access_token_for_turso)
}

/// Returns `(database_url, auth_token)` when the URL is set, a bearer token is available, and an
/// authenticated **actor** is present (see [`cloud_sync_remote_actor_ready`]).
///
/// **Order:** non-empty `LUMEN_CLOUD_SYNC_AUTH_TOKEN` wins (Turso platform token). Otherwise the
/// Supabase access JWT from [`super::supabase_auth`] after refresh — so you can stay signed in for
/// `user.id` / sync cursors while Turso still accepts a CLI-issued token without JWKS bridging.
pub fn remote_credentials() -> Option<(String, String)> {
    // A file-as-mic live replay uses a real control-plane bearer to exercise
    // entitlements, quota, routing, vendor provisioning, and usage. It must
    // never use that bearer to pull or push the user's Turso library: remote
    // voice profiles would pre-enrol the fixture and invalidate labelled
    // speaker-recall measurements. This is debug-only and requires the full
    // explicit replay opt-in; release builds always keep remote sync enabled.
    if crate::sync::supabase_auth::isolated_debug_replay_active() {
        return None;
    }

    let url = std::env::var("LUMEN_CLOUD_SYNC_URL").ok()?;
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let token = resolved_turso_auth_token()?;
    let token = token.trim().to_string();
    if token.is_empty() {
        return None;
    }
    if !cloud_sync_remote_actor_ready() {
        return None;
    }
    Some((url.to_string(), token))
}

/// True when libSQL/Hrana rejected the bearer (stale JWT, whitespace-corrupt token, etc.).
pub(crate) fn is_turso_auth_error_message(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("invalid token")
        || m.contains("unauthorized")
        || m.contains("forbidden")
        || m.contains("status=401")
        || m.contains("status=403")
}

fn remote_op_timeout() -> std::time::Duration {
    const DEFAULT_MS: u64 = 10_000;
    std::env::var("LUMEN_CLOUD_SYNC_REMOTE_OP_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .map(std::time::Duration::from_millis)
        .unwrap_or(std::time::Duration::from_millis(DEFAULT_MS))
}

async fn with_remote_timeout_dyn<T, E, F>(label: &str, fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, E>>,
    E: std::fmt::Display,
{
    let timeout_dur = remote_op_timeout();
    match tokio::time::timeout(timeout_dur, fut).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(format!("{label}: {e}")),
        Err(_) => Err(format!(
            "{label}: timed out after {} s",
            timeout_dur.as_secs()
        )),
    }
}

async fn remote_execute(
    label: &'static str,
    conn: &libsql::Connection,
    sql: &str,
    params: impl libsql::params::IntoParams,
) -> Result<u64, String> {
    with_remote_timeout_dyn(label, conn.execute(sql, params)).await
}

fn occ_enabled() -> bool {
    std::env::var("LUMEN_CLOUD_SYNC_OCC_ENABLED")
        .map(|s| s.trim() != "0" && !s.eq_ignore_ascii_case("false"))
        .unwrap_or(true)
}

/// Pure predicate: is `table` opted into the phase-3 OCC guard by `allowlist`?
/// `allowlist` is the raw `LUMEN_SYNC_OCC_GUARD` value — a comma-separated list of
/// table names, or `*` / `all` for every table. Case-insensitive, whitespace-tolerant.
/// Extracted so the parsing is unit-testable without mutating process env.
fn occ_guard_table_in_allowlist(allowlist: &str, table: &str) -> bool {
    allowlist.split(',').map(str::trim).any(|entry| {
        !entry.is_empty()
            && (entry == "*"
                || entry.eq_ignore_ascii_case("all")
                || entry.eq_ignore_ascii_case(table))
    })
}

/// Tables whose OCC guard is ON by default: the loop-safe pair LUM-0084 made
/// convergent. The remaining LUM-0083 tables join this list as their guarded
/// push lands. (Decision 2026-07-26, delegated eng+CEO review: pre-launch,
/// default-OFF flags meant the soak clock could never start while the legacy
/// paths — with the known F1/F2 defects — stayed the exercised reality.)
const DEFAULT_OCC_GUARD_TABLES: &[&str] = &["voice_profile", "voice_profile_identifier"];

/// Per-table gate for the LUM-0083 OCC-guard generalization. Default **ON**
/// for [`DEFAULT_OCC_GUARD_TABLES`]; setting `LUMEN_SYNC_OCC_GUARD` OVERRIDES
/// the default entirely (comma-separated allowlist, `*`/`all` for every table,
/// empty/`none` disables all) — the env var is a kill-switch/scoping override,
/// not an opt-in. The global `LUMEN_CLOUD_SYNC_OCC_ENABLED=0` kill-switch
/// still disables everything (checked at each call site via `occ_enabled()`).
pub(crate) fn occ_guard_enabled(table: &str) -> bool {
    match std::env::var("LUMEN_SYNC_OCC_GUARD") {
        Ok(v) => occ_guard_table_in_allowlist(&v, table),
        Err(_) => DEFAULT_OCC_GUARD_TABLES.contains(&table),
    }
}

/// Per-table gate for the LUM-0082 composite pull-cursor generalization. Same
/// allowlist grammar as [`occ_guard_enabled`] (`LUMEN_SYNC_COMPOSITE_CURSOR` =
/// comma-separated tables, or `*`/`all`). Default **ON for every table**
/// (decision 2026-07-26): the collision-safe keyset cursor `(watermark > ?1 OR
/// (watermark = ?1 AND id > ?2)) ORDER BY watermark, id` is `meeting`'s proven
/// shape, and leaving it dormant kept the F2 permanent-row-skip defect as the
/// exercised default. Setting the env var OVERRIDES the default (empty/`none`
/// disables all — the rollback path); `since_last_id` is already tracked by
/// `pull_tick::advance_cursor` for every table.
pub(crate) fn composite_cursor_enabled(table: &str) -> bool {
    match std::env::var("LUMEN_SYNC_COMPOSITE_CURSOR") {
        Ok(v) => occ_guard_table_in_allowlist(&v, table),
        Err(_) => true,
    }
}

// ---------------------------------------------------------------------------
// LUM-0086 — heartbeat-gated remote tombstone purge
//
// A soft-deleted (`deleted_at`-set) meeting and its subtree stay in Turso as a
// *tombstone* so every device observes the delete on its next pull. Without a
// purge job those tombstones accumulate forever (unbounded storage growth). This
// job hard-deletes a tombstone once it is provably safe — every still-active
// device has synced strictly past the delete — or unconditionally after a 90-day
// TTL for abandoned/never-returning devices. All timestamps are epoch-ms
// (`crate::db::now_ms`).
// ---------------------------------------------------------------------------

/// A device counts as "active" for a given tombstone when its heartbeat is newer
/// than the tombstone's `deleted_at` minus this window. Matches Lumen's 30-day
/// local Trash retention (same order of magnitude, already user-familiar).
const TOMBSTONE_ACTIVE_DEVICE_WINDOW_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// A tombstone older than this is hard-deleted unconditionally, bounding storage
/// growth from abandoned devices that would otherwise block the heartbeat gate
/// forever.
const TOMBSTONE_PURGE_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1000;

/// One active (non-removed) device's last-seen heartbeat, epoch-ms.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DeviceHeartbeat {
    pub last_seen_at: i64,
}

/// Pure gate for `LUMEN_SYNC_TOMBSTONE_PURGE`, extracted so the parsing is
/// unit-testable without mutating process env. Default **OFF**; any non-empty,
/// non-`0`, non-`false` value enables it (mirrors the `occ_enabled` grammar).
fn tombstone_purge_flag_enabled(raw: Option<&str>) -> bool {
    raw.map(|s| {
        let s = s.trim();
        !s.is_empty() && s != "0" && !s.eq_ignore_ascii_case("false")
    })
    .unwrap_or(false)
}

/// Whether the remote tombstone purge job may run. Default **OFF** — landing this
/// code changes no production behavior until an operator sets
/// `LUMEN_SYNC_TOMBSTONE_PURGE`. While off, tombstones simply accumulate (safe,
/// storage-cost-only — today's behavior).
pub(crate) fn tombstone_purge_enabled() -> bool {
    tombstone_purge_flag_enabled(std::env::var("LUMEN_SYNC_TOMBSTONE_PURGE").ok().as_deref())
}

/// Pure purge decision for one tombstone. `deleted_at` is the tombstone's own
/// timestamp (the moment the row became a tombstone). `devices` are the actor's
/// active (non-removed) device heartbeats. `now` is the current epoch-ms.
///
/// Purge iff either:
/// - the tombstone is older than the 90-day TTL (`now - deleted_at >= TTL`), or
/// - every device seen within 30 days *before* the delete has since synced
///   strictly past it (`last_seen_at > deleted_at`). Devices last seen more than
///   30 days before the delete are treated as abandoned and never block. Zero
///   relevant devices ⇒ vacuously purgeable (nothing active can resurrect it).
///
/// Strict `>` throughout: a heartbeat exactly equal to `deleted_at` has not
/// observed the delete and still blocks the purge.
pub(crate) fn tombstone_purge_decision(
    deleted_at: i64,
    devices: &[DeviceHeartbeat],
    now: i64,
) -> bool {
    if now.saturating_sub(deleted_at) >= TOMBSTONE_PURGE_TTL_MS {
        return true;
    }
    let active_window_start = deleted_at.saturating_sub(TOMBSTONE_ACTIVE_DEVICE_WINDOW_MS);
    devices
        .iter()
        .filter(|d| d.last_seen_at > active_window_start)
        .all(|d| d.last_seen_at > deleted_at)
}

fn recording_encrypted_path_for_cloud(path: &Option<String>) -> Option<String> {
    path.as_ref().and_then(|p| {
        std::path::Path::new(p)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
    })
}

/// Opens a remote libSQL connection after optional Supabase refresh (new connection per call).
pub async fn connect_remote_libsql(url: &str) -> Result<libsql::Connection, String> {
    if crate::sync::supabase_auth::is_supabase_env_configured() && !uses_env_token_as_turso_bearer()
    {
        crate::sync::supabase_auth::ensure_fresh_access_token()
            .await
            .map_err(|e| format!("supabase session: {e}"))?;
    }
    let token = resolved_turso_auth_token().ok_or("remote auth token missing")?;
    let token = token.trim().to_string();
    if token.is_empty() {
        return Err("remote auth token empty".to_string());
    }
    let db = libsql::Builder::new_remote(url.to_string(), token)
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    db.connect().map_err(|e| format!("libsql connect: {e}"))
}

fn cloud_sync_auth_token_from_env() -> Option<String> {
    let token = std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN").ok()?;
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

/// True when non-empty `LUMEN_CLOUD_SYNC_AUTH_TOKEN` will be chosen as the libSQL bearer (see
/// [`remote_credentials`]). Background sync skips Supabase access-token refresh in that case.
pub(crate) fn uses_env_token_as_turso_bearer() -> bool {
    cloud_sync_auth_token_from_env().is_some()
}

/// Tight per-call timeout so a corporate proxy / hung TLS handshake can't strand the sync
/// worker on one operation. libsql's lower layers don't surface their own deadline, which is
/// why the legacy worker appeared to "stick" on `Syncing…` whenever the network was flaky.
async fn with_remote_timeout<T, E, F>(label: &str, fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, E>>,
    E: std::fmt::Display,
{
    with_remote_timeout_dyn(label, fut).await
}

/// Tables that were officially dropped from the remote schema in brief 0015
/// phase 5 (`docs/sql/turso-cleanup-0015.sql`). Any trigger / view / index on
/// the remote that still references one of these names is by definition an
/// orphan from an older schema migration — dropping it is safe because the
/// thing it depends on no longer exists. `heal_remote_orphans_for_dropped_table`
/// only acts on this allow-list.
pub const LEGACY_DROPPED_REMOTE_TABLES: &[&str] = &[
    "transcript_segment",
    "speaker_embedding",
    "speaker",
    "voice_embedding",
    "summary_document",
];

/// Result of [`heal_remote_orphans_for_dropped_table`]. Splits what we *can*
/// auto-fix (`dropped`) from what we *found referencing the missing table but
/// could not safely auto-drop* (`stuck_references`). The caller surfaces both
/// so the user can take action when an auto-drop isn't sufficient.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OrphanScanResult {
    /// Human-readable list of dropped objects, e.g. `["trigger trg_x", "view v_y"]`.
    pub dropped: Vec<String>,
    /// Human-readable list of objects (typically regular tables with FK constraints
    /// to the missing table) that we found referencing it but cannot drop without
    /// losing data. Caller should surface these by name so the user knows what to
    /// fix manually (recreate per the baseline schema, or run the flush + baseline
    /// recipe in `docs/sql/turso-flush-replicated-tables.sql`).
    pub stuck_references: Vec<String>,
}

/// Scans the remote `sqlite_master` for any object referencing `missing_table`
/// in its `CREATE …` SQL and acts on it:
///
/// - Triggers / views / indexes / **virtual tables** that mention the missing
///   table are dropped (their state is derived; recreating them is harmless).
/// - **Regular tables** that mention the missing table (e.g., `private_note`
///   created with `transcript_segment_id REFERENCES transcript_segment(id)`
///   from a pre-0015 baseline) are *not* dropped — that would lose user
///   data — but their name is returned in `stuck_references` so the caller
///   can surface "your `private_note` table still has an FK to the missing
///   `transcript_segment`; recreate per `docs/sql/turso-baseline-schema.sql`".
///
/// This auto-heals the historically-common failure mode where brief 0015
/// phase 5 dropped `transcript_segment` / `speaker_embedding` / `speaker`
/// from the remote without rebuilding tables that still carry FK
/// constraints to those names; subsequent `meeting` upserts then fail with
/// `SQLite error: no such table: …`.
///
/// Only acts when `missing_table` is in [`LEGACY_DROPPED_REMOTE_TABLES`];
/// other "no such table" errors mean the remote schema is broken in a way
/// we cannot safely guess at and require manual operator attention.
/// Pure classifier for one `sqlite_master` row matching the broad
/// `sql LIKE '%missing_table%'` scan. Extracted from
/// [`heal_remote_orphans_for_dropped_table`] so the dispatch table is unit
/// testable without a libsql connection.
///
/// Virtual tables (FTS5/RTREE/…) are derived state — safe to drop when their
/// underlying content table is gone. Regular tables hold user data; we never
/// auto-drop them, we just surface them for manual remediation.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OrphanRowPlan {
    /// Emit `DROP <kind> IF EXISTS "name"`.
    Drop { kind: &'static str, name: String },
    /// Cannot auto-drop; caller will surface `label` to the user.
    Stuck { label: String },
}

pub(crate) fn classify_sqlite_master_row(typ: &str, name: &str, sql: &str) -> OrphanRowPlan {
    let typ_lower = typ.to_ascii_lowercase();
    let sql_lower = sql.to_ascii_lowercase();
    match typ_lower.as_str() {
        "trigger" => OrphanRowPlan::Drop {
            kind: "TRIGGER",
            name: name.to_string(),
        },
        "view" => OrphanRowPlan::Drop {
            kind: "VIEW",
            name: name.to_string(),
        },
        "index" => OrphanRowPlan::Drop {
            kind: "INDEX",
            name: name.to_string(),
        },
        "table" => {
            if sql_lower.contains("create virtual table") {
                OrphanRowPlan::Drop {
                    kind: "TABLE",
                    name: name.to_string(),
                }
            } else {
                OrphanRowPlan::Stuck {
                    label: format!("table `{name}`"),
                }
            }
        }
        // Unknown / future types — surface rather than guess. `_` is a safety
        // net; SQLite/libsql currently only emit the four types above.
        other => OrphanRowPlan::Stuck {
            label: format!("{other} `{name}`"),
        },
    }
}

pub async fn heal_remote_orphans_for_dropped_table(
    conn: &libsql::Connection,
    missing_table: &str,
) -> Result<OrphanScanResult, String> {
    if !LEGACY_DROPPED_REMOTE_TABLES.contains(&missing_table) {
        return Ok(OrphanScanResult::default());
    }
    let pattern = format!("%{missing_table}%");
    // The `LIKE` over `sql` filters out NULL `sql` rows implicitly (NULL LIKE
    // anything is NULL, which is falsy). No `IS NOT NULL` clause needed.
    // We pull `sql` too so we can distinguish virtual tables from regular ones.
    let mut rows = with_remote_timeout(
        "sqlite_master introspect",
        conn.query(
            "SELECT type, name, sql FROM sqlite_master WHERE sql LIKE ?1",
            libsql::params![pattern],
        ),
    )
    .await?;
    let mut plans: Vec<OrphanRowPlan> = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("sqlite_master row: {e}"))?
    {
        let typ: String = row.get(0).map_err(|e| format!("{e}"))?;
        let name: String = row.get(1).map_err(|e| format!("{e}"))?;
        let sql: String = row.get(2).map_err(|e| format!("{e}"))?;
        plans.push(classify_sqlite_master_row(&typ, &name, &sql));
    }
    let mut result = OrphanScanResult::default();
    for plan in plans {
        match plan {
            OrphanRowPlan::Drop { kind, name } => {
                // `DROP <KIND> IF EXISTS "name"` — quoting protects identifiers that
                // were created with reserved-word or mixed-case names by older builds.
                let sql = format!("DROP {kind} IF EXISTS \"{name}\"");
                match with_remote_timeout("drop orphan", conn.execute(&sql, ())).await {
                    Ok(_) => {
                        log::warn!(
                            "[cloud-sync] auto-healed remote: dropped orphan {} '{}' that referenced missing table '{}'",
                            kind, name, missing_table
                        );
                        result
                            .dropped
                            .push(format!("{} {}", kind.to_lowercase(), name));
                    }
                    Err(e) => {
                        log::warn!(
                            "[cloud-sync] auto-heal failed to drop {} '{}': {}",
                            kind,
                            name,
                            e
                        );
                        // Drop attempt failed for an unexpected reason (permissions,
                        // libsql quirk). Promote to a stuck reference so the user
                        // sees it surfaced in the diagnostic rather than vanishing.
                        result.stuck_references.push(format!(
                            "{} `{}` (drop failed: {})",
                            kind.to_lowercase(),
                            name,
                            e
                        ));
                    }
                }
            }
            OrphanRowPlan::Stuck { label } => {
                result.stuck_references.push(label);
            }
        }
    }
    Ok(result)
}

/// Lightweight connectivity check (Hrana over HTTPS). Bounded by [`REMOTE_OP_TIMEOUT`].
pub async fn ping_remote(url: &str, token: &str) -> Result<(), String> {
    let db = with_remote_timeout(
        "libsql build",
        libsql::Builder::new_remote(url.to_string(), token.to_string()).build(),
    )
    .await?;
    let conn = db.connect().map_err(|e| format!("libsql connect: {e}"))?;
    with_remote_timeout("libsql execute", conn.execute("SELECT 1", ())).await?;
    Ok(())
}

/// Upserts one `meeting` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_meeting_remote(
    conn: &libsql::Connection,
    row: &super::MeetingPushRow,
) -> Result<(), String> {
    remote_execute(
        "meeting upsert",
        conn,
        "INSERT INTO meeting (id, title, status, created_at, started_at, ended_at, \
         duration_ms, title_regen_after_stop, deleted_at, user_id, updated_at, \
         folder_id, calendar_attendees, folder_updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT(id) DO UPDATE SET
             title=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.title ELSE meeting.title END,
             status=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.status ELSE meeting.status END,
             started_at=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.started_at ELSE meeting.started_at END,
             ended_at=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.ended_at ELSE meeting.ended_at END,
             duration_ms=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.duration_ms ELSE meeting.duration_ms END,
             title_regen_after_stop=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.title_regen_after_stop ELSE meeting.title_regen_after_stop END,
             deleted_at=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.deleted_at ELSE meeting.deleted_at END,
             calendar_attendees=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.calendar_attendees ELSE meeting.calendar_attendees END,
             updated_at=CASE WHEN COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0) THEN excluded.updated_at ELSE meeting.updated_at END,
             folder_id=CASE WHEN ((excluded.folder_updated_at IS NOT NULL AND (meeting.folder_updated_at IS NULL OR excluded.folder_updated_at > meeting.folder_updated_at OR (excluded.folder_updated_at = meeting.folder_updated_at AND COALESCE(excluded.folder_id,'') <= COALESCE(meeting.folder_id,'')))) OR (excluded.folder_updated_at IS NULL AND meeting.folder_updated_at IS NULL AND COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0))) THEN excluded.folder_id ELSE meeting.folder_id END,
             folder_updated_at=CASE WHEN ((excluded.folder_updated_at IS NOT NULL AND (meeting.folder_updated_at IS NULL OR excluded.folder_updated_at > meeting.folder_updated_at OR (excluded.folder_updated_at = meeting.folder_updated_at AND COALESCE(excluded.folder_id,'') <= COALESCE(meeting.folder_id,'')))) OR (excluded.folder_updated_at IS NULL AND meeting.folder_updated_at IS NULL AND COALESCE(excluded.updated_at,0) >= COALESCE(meeting.updated_at,0))) THEN excluded.folder_updated_at ELSE meeting.folder_updated_at END
         WHERE COALESCE(excluded.user_id,'')=COALESCE(meeting.user_id,'')",
        (
            row.id.clone(),
            row.title.clone(),
            row.status.clone(),
            row.created_at,
            row.started_at,
            row.ended_at,
            row.duration_ms,
            row.title_regen_after_stop,
            row.deleted_at,
            row.user_id.clone(),
            row.updated_at,
            row.folder_id.clone(),
            row.calendar_attendees.clone(),
            row.folder_updated_at,
        ),
    )
    .await?;
    Ok(())
}

/// Upserts one `device` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_device_remote(
    conn: &libsql::Connection,
    row: &super::DevicePushRow,
) -> Result<(), String> {
    remote_execute(
        "device upsert",
        conn,
        "INSERT OR REPLACE INTO device (id, user_id, label, platform, created_at, last_seen_at, \
         removed_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            row.id.clone(),
            row.user_id.clone(),
            row.label.clone(),
            row.platform.clone(),
            row.created_at,
            row.last_seen_at,
            row.removed_at,
        ),
    )
    .await?;
    Ok(())
}

/// Upserts one `user_preferences` row (per Supabase user id).
pub async fn upsert_user_preferences_remote(
    conn: &libsql::Connection,
    row: &super::UserPreferencesPushRow,
) -> Result<(), String> {
    remote_execute(
        "user_preferences upsert",
        conn,        "INSERT INTO user_preferences (user_id, payload_json, updated_at, deleted_at, row_version) \
         VALUES (?1, ?2, ?3, ?4, 1) \
         ON CONFLICT(user_id) DO UPDATE SET \
           payload_json = excluded.payload_json, \
           updated_at = excluded.updated_at, \
           deleted_at = excluded.deleted_at",
        (
            row.user_id.clone(),
            row.payload_json.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await?;
    Ok(())
}

/// Upserts one `voice_profile` row. The remote database must define the same columns as local SQLite.
// Guarded-push SQL for the LUM-0083 OCC generalization, shared with the rusqlite regression
// tests so the tests exercise the exact statements production runs (no drift). Same `?N`
// positional binding under both libSQL (remote) and rusqlite (test) — identical semantics.
const VOICE_PROFILE_OCC_UPDATE_SQL: &str =
    "UPDATE voice_profile SET name = ?1, created_at = ?2, user_id = ?3, updated_at = ?4, \
     deleted_at = ?5, row_version = ?6 \
     WHERE id = ?7 AND row_version < ?8";
const VOICE_PROFILE_OCC_INSERT_SQL: &str =
    "INSERT OR IGNORE INTO voice_profile (id, name, created_at, user_id, updated_at, \
     deleted_at, row_version) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";
/// LUM-0078: the ONLY statement that writes biometric ciphertext remotely — a
/// separate, deliberate write so the base row upserts stay byte-identical to
/// the pre-biometric shape (a sibling device without local consent can rename
/// the profile without clobbering another device's uploaded ciphertext), and
/// so the future consent-withdrawal wipe is an explicit operation.
const VOICE_PROFILE_CIPHERTEXT_UPDATE_SQL: &str =
    "UPDATE voice_profile SET encrypted_acoustic_embedding = ?1, dek_key_id = ?2, \
     acoustic_embedding_model = ?3 \
     WHERE id = ?4";
/// LUM-0155: tombstone propagation for a voice profile OUTSIDE the consented
/// egress scope.
///
/// Two properties carry the whole design and neither is incidental:
/// 1. **`name` is absent from the SET list.** A third party's display name is
///    the disclosure this gate exists to prevent, and a tombstone must not
///    become a back door for it.
/// 2. **UPDATE only — there is no INSERT counterpart.** A profile the server
///    has never seen must not be created by its own deletion. `WHERE id = ?`
///    with no row simply affects 0 rows, which is the correct outcome: there is
///    nothing remote to erase.
///
/// `row_version < ?` keeps the same OCC discipline as the full upsert so a
/// stale device cannot roll a newer remote row backwards.
const VOICE_PROFILE_TOMBSTONE_ONLY_SQL: &str =
    "UPDATE voice_profile SET updated_at = ?1, deleted_at = ?2, row_version = ?3 \
     WHERE id = ?4 AND row_version < ?5 AND deleted_at IS NULL";
const VOICE_PROFILE_IDENT_OCC_UPDATE_SQL: &str =
    "UPDATE voice_profile_identifier SET voice_profile_id = ?1, vendor = ?2, identifier = ?3, \
     created_at = ?4, user_id = ?5, updated_at = ?6, deleted_at = ?7, row_version = ?8 \
     WHERE id = ?9 AND row_version < ?10";
const VOICE_PROFILE_IDENT_OCC_INSERT_SQL: &str =
    "INSERT OR IGNORE INTO voice_profile_identifier (id, voice_profile_id, vendor, identifier, \
     created_at, user_id, updated_at, deleted_at, row_version) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";

/// Upserts one `voice_profile` row (LUM-0083 phase 3). When the per-table OCC guard is
/// enabled a stale device's push cannot clobber a newer remote row — including a newer
/// *tombstone* — which is the LUM-0057 delete-resurrection fix.
pub async fn upsert_voice_profile_remote(
    conn: &libsql::Connection,
    row: &super::VoiceProfilePushRow,
) -> Result<super::UpsertOutcome, String> {
    let occ = occ_enabled() && occ_guard_enabled("voice_profile");
    upsert_voice_profile_remote_inner(conn, row, occ).await
}

/// LUM-0155: propagates the deletion of an out-of-scope voice profile without
/// disclosing its display name — see [`VOICE_PROFILE_TOMBSTONE_ONLY_SQL`].
///
/// Returns `Applied` whether or not a remote row matched: 0 rows affected means
/// the server never held this profile, which is already the desired end state,
/// so the queue must settle rather than retry forever.
pub async fn tombstone_voice_profile_remote(
    conn: &libsql::Connection,
    row: &super::VoiceProfilePushRow,
) -> Result<super::UpsertOutcome, String> {
    remote_execute(
        "voice_profile tombstone-only",
        conn,
        VOICE_PROFILE_TOMBSTONE_ONLY_SQL,
        (
            row.updated_at,
            row.deleted_at,
            row.row_version,
            row.id.clone(),
            row.row_version,
        ),
    )
    .await?;
    Ok(super::UpsertOutcome::Applied)
}

/// Testable core of [`upsert_voice_profile_remote`]. `occ` is resolved by the public
/// wrapper from the env flags so tests can exercise the guarded path against an in-memory
/// libSQL DB without mutating process env.
async fn upsert_voice_profile_remote_inner(
    conn: &libsql::Connection,
    row: &super::VoiceProfilePushRow,
    occ: bool,
) -> Result<super::UpsertOutcome, String> {
    if !occ {
        // Flag-off path: byte-for-byte today's unconditional upsert (row_version untouched,
        // matching pre-LUM-0083 behavior so a flag flip reverts with zero code change).
        remote_execute(
            "voice_profile upsert",
            conn,
            "INSERT INTO voice_profile (id, name, created_at, user_id, updated_at, deleted_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT(id) DO UPDATE SET \
               name = excluded.name, \
               created_at = excluded.created_at, \
               user_id = excluded.user_id, \
               updated_at = excluded.updated_at, \
               deleted_at = excluded.deleted_at",
            (
                row.id.clone(),
                row.name.clone(),
                row.created_at,
                row.user_id.clone(),
                row.updated_at,
                row.deleted_at,
            ),
        )
        .await?;
        return Ok(super::UpsertOutcome::Applied);
    }

    // Guarded path: update only when the remote version is strictly older than ours
    // (last-write-wins by `row_version`), matching `upsert_transcript_document_remote`.
    let updated = remote_execute(
        "voice_profile OCC update",
        conn,
        VOICE_PROFILE_OCC_UPDATE_SQL,
        (
            row.name.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
            row.row_version,
            row.id.clone(),
            row.row_version,
        ),
    )
    .await?;
    if updated > 0 {
        return Ok(super::UpsertOutcome::Applied);
    }

    let inserted = remote_execute(
        "voice_profile OCC insert",
        conn,
        VOICE_PROFILE_OCC_INSERT_SQL,
        (
            row.id.clone(),
            row.name.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
            row.row_version,
        ),
    )
    .await?;
    if inserted > 0 {
        Ok(super::UpsertOutcome::Applied)
    } else {
        Ok(super::UpsertOutcome::Conflict)
    }
}

/// LUM-0122: the consent-withdrawal remote wipe. Scoped by user_id (the data
/// plane's isolation model): every one of the user's rows loses its ciphertext
/// columns, honouring the pinned consent promise "delete the cloud copy".
const VOICE_PROFILE_WIPE_CIPHERTEXT_SQL: &str =
    "UPDATE voice_profile SET encrypted_acoustic_embedding = NULL, dek_key_id = NULL, \
     acoustic_embedding_model = NULL \
     WHERE user_id = ?1 AND (encrypted_acoustic_embedding IS NOT NULL OR dek_key_id IS NOT NULL)";
const VOICEPRINT_ESCROW_DELETE_SQL: &str = "DELETE FROM voiceprint_key_escrow WHERE user_id = ?1";

/// LUM-0155: the third leg of the wipe. `voice_profile_identifier.identifier`
/// is a **plaintext** vendor speaker print — voice-derived data the server can
/// read. Before this existed, grant-then-withdraw left those rows on the server
/// permanently, which makes the consent an irrevocable disclosure rather than a
/// revocable one (Art. 7(3) / Art. 17).
///
/// Hard `DELETE`, not a tombstone: a tombstone would retain the identifier
/// value in the row, which is precisely the thing being erased.
///
/// The `voice_profile_id IN (...)` leg catches rows written before the user
/// stamp existed (`user_id` nullable, see the local DDL) — a wipe that erases
/// only the stamped rows is not an erasure.
const VOICE_PROFILE_IDENTIFIER_WIPE_SQL: &str = "DELETE FROM voice_profile_identifier \
     WHERE user_id = ?1 \
        OR voice_profile_id IN (SELECT id FROM voice_profile WHERE user_id = ?1)";

/// Executes all three legs of the Art. 17 wipe (ciphertext columns, escrow row,
/// plaintext vendor prints) for `user_id`. Caller marks the outbox row complete
/// only on `Ok`.
///
/// **Every leg is attempted even when an earlier one fails** (LUM-0155). The
/// previous version short-circuited on the first `?`, so a failing ciphertext
/// UPDATE meant the escrow row was never even attempted — one transport error
/// silently reduced the erasure to nothing. Now each leg runs, the first error
/// is returned so the outbox stays pending and the tick retries, and the
/// failure is logged at **error** level naming the leg that failed. A
/// withdrawal that cannot delete must say so.
pub async fn wipe_voiceprint_remote(
    conn: &libsql::Connection,
    user_id: &str,
) -> Result<(), String> {
    let legs: [(&'static str, &'static str, &'static str); 3] = [
        (
            "ciphertext",
            "voiceprint wipe ciphertext",
            VOICE_PROFILE_WIPE_CIPHERTEXT_SQL,
        ),
        (
            "escrow",
            "voiceprint wipe escrow",
            VOICEPRINT_ESCROW_DELETE_SQL,
        ),
        (
            "vendor prints",
            "voiceprint wipe vendor prints",
            VOICE_PROFILE_IDENTIFIER_WIPE_SQL,
        ),
    ];
    let mut erased: [u64; 3] = [0; 3];
    let mut first_error: Option<String> = None;
    let mut failed_legs: Vec<&str> = Vec::new();

    for (idx, (leg, label, sql)) in legs.iter().enumerate() {
        match remote_execute(label, conn, sql, libsql::params![user_id.to_string()]).await {
            Ok(n) => erased[idx] = n,
            Err(e) => {
                failed_legs.push(leg);
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
    }

    if let Some(err) = first_error {
        // LOUD on purpose. A withdrawal that silently fails to delete is worse
        // than one that reports it could not: the user has already been told
        // the cloud copy is gone.
        log::error!(
            "[voiceprint] REMOTE ERASURE INCOMPLETE after consent withdrawal — leg(s) [{}] failed \
             ({err}). Data may remain on the server; the wipe stays queued and will retry. \
             Erased so far: {} ciphertext row(s), {} escrow row(s), {} vendor print(s).",
            failed_legs.join(", "),
            erased[0],
            erased[1],
            erased[2],
        );
        return Err(err);
    }

    log::info!(
        "[voiceprint] remote erasure complete: {} ciphertext row(s), {} escrow row(s), \
         {} vendor print(s)",
        erased[0],
        erased[1],
        erased[2],
    );
    Ok(())
}

/// LUM-0079: server escrow of the passphrase-wrapped DEK. One row per user;
/// re-setting the passphrase overwrites (and un-tombstones) the row. The blob
/// is opaque to the server — no decryption-capable key ever leaves the device.
const VOICEPRINT_ESCROW_UPSERT_SQL: &str =
    "INSERT INTO voiceprint_key_escrow (user_id, escrow_blob, dek_key_id, created_at, updated_at) \
     VALUES (?1, ?2, ?3, ?4, ?4) \
     ON CONFLICT(user_id) DO UPDATE SET escrow_blob = excluded.escrow_blob, \
       dek_key_id = excluded.dek_key_id, updated_at = excluded.updated_at, \
       deleted_at = NULL, row_version = voiceprint_key_escrow.row_version + 1";
const VOICEPRINT_ESCROW_FETCH_SQL: &str =
    "SELECT escrow_blob, dek_key_id FROM voiceprint_key_escrow \
     WHERE user_id = ?1 AND deleted_at IS NULL";

pub async fn upsert_voiceprint_escrow_remote(
    conn: &libsql::Connection,
    user_id: &str,
    escrow_blob: &[u8],
    dek_key_id: &str,
) -> Result<(), String> {
    remote_execute(
        "voiceprint escrow upsert",
        conn,
        VOICEPRINT_ESCROW_UPSERT_SQL,
        libsql::params![
            user_id.to_string(),
            escrow_blob.to_vec(),
            dek_key_id.to_string(),
            crate::db::now_ms()
        ],
    )
    .await?;
    Ok(())
}

pub async fn fetch_voiceprint_escrow_remote(
    conn: &libsql::Connection,
    user_id: &str,
) -> Result<Option<(Vec<u8>, String)>, String> {
    let mut rows = with_remote_timeout(
        "voiceprint escrow fetch",
        conn.query(
            VOICEPRINT_ESCROW_FETCH_SQL,
            libsql::params![user_id.to_string()],
        ),
    )
    .await?;
    let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("escrow fetch row: {e}"))?
    else {
        return Ok(None);
    };
    Ok(Some((
        row.get(0).map_err(|e| format!("{e}"))?,
        row.get(1).map_err(|e| format!("{e}"))?,
    )))
}

/// Library organisation push and pull (LUM-0264).
///
/// Last-write-wins on `updated_at`, matching how `folder` and `tag` are edited:
/// renaming a folder on two devices is a genuine conflict with no better answer
/// than "the later edit", and neither carries content worth a merge dialog.
/// `meeting_tag` cannot conflict in content at all — it exists or it is
/// tombstoned — so the same rule resolves it exactly.
const FOLDER_UPSERT_SQL: &str =
    "INSERT INTO folder (id, name, user_id, created_at, updated_at, deleted_at, row_version) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
     ON CONFLICT(id) DO UPDATE SET name = excluded.name, user_id = excluded.user_id, \
       updated_at = excluded.updated_at, deleted_at = excluded.deleted_at, \
       row_version = excluded.row_version \
     WHERE excluded.updated_at >= folder.updated_at AND COALESCE(excluded.user_id, '') = COALESCE(folder.user_id, '')";

const TAG_UPSERT_SQL: &str =
    "INSERT INTO tag (id, name, color, user_id, created_at, updated_at, deleted_at, row_version) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
     ON CONFLICT(id) DO UPDATE SET name = excluded.name, color = excluded.color, \
       user_id = excluded.user_id, updated_at = excluded.updated_at, \
       deleted_at = excluded.deleted_at, row_version = excluded.row_version \
     WHERE excluded.updated_at >= tag.updated_at AND COALESCE(excluded.user_id, '') = COALESCE(tag.user_id, '')";

const MEETING_TAG_UPSERT_SQL: &str =
    "INSERT INTO meeting_tag (meeting_id, tag_id, user_id, created_at, updated_at, deleted_at, \
       row_version) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
     ON CONFLICT(meeting_id, tag_id) DO UPDATE SET user_id = excluded.user_id, \
       updated_at = excluded.updated_at, deleted_at = excluded.deleted_at, \
       row_version = excluded.row_version \
     WHERE excluded.updated_at >= meeting_tag.updated_at AND COALESCE(excluded.user_id, '') = COALESCE(meeting_tag.user_id, '')";

pub async fn upsert_folder_remote(
    conn: &libsql::Connection,
    row: &super::FolderPushRow,
) -> Result<(), String> {
    remote_execute(
        "folder upsert",
        conn,
        FOLDER_UPSERT_SQL,
        libsql::params![
            row.id.clone(),
            row.name.clone(),
            row.user_id.clone(),
            row.created_at,
            row.updated_at,
            row.deleted_at,
            row.row_version
        ],
    )
    .await?;
    Ok(())
}

pub async fn upsert_tag_remote(
    conn: &libsql::Connection,
    row: &super::TagPushRow,
) -> Result<(), String> {
    remote_execute(
        "tag upsert",
        conn,
        TAG_UPSERT_SQL,
        libsql::params![
            row.id.clone(),
            row.name.clone(),
            row.color.clone(),
            row.user_id.clone(),
            row.created_at,
            row.updated_at,
            row.deleted_at,
            row.row_version
        ],
    )
    .await?;
    Ok(())
}

pub async fn upsert_meeting_tag_remote(
    conn: &libsql::Connection,
    row: &super::MeetingTagPushRow,
) -> Result<(), String> {
    remote_execute(
        "meeting_tag upsert",
        conn,
        MEETING_TAG_UPSERT_SQL,
        libsql::params![
            row.meeting_id.clone(),
            row.tag_id.clone(),
            row.user_id.clone(),
            row.created_at,
            row.updated_at,
            row.deleted_at,
            row.row_version
        ],
    )
    .await?;
    Ok(())
}

/// Remote receipt order is independent of the client edit timestamp.
pub struct OrganisationPullRow<T> {
    pub sequence: i64,
    pub row: T,
}
impl<T> std::ops::Deref for OrganisationPullRow<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.row
    }
}

pub async fn fetch_folders_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    _since_last_id: &str,
    limit: i64,
) -> Result<Vec<OrganisationPullRow<super::FolderPushRow>>, String> {
    let mut rows = conn.query(
            "SELECT source.id, source.name, source.user_id, source.created_at, source.updated_at, source.deleted_at, source.row_version, change.sequence
             FROM folder source JOIN organisation_change change
               ON change.table_name='folder' AND change.row_id=source.id
             WHERE change.sequence > ?1
               AND (?2 = '' OR source.user_id = ?2 OR TRIM(COALESCE(source.user_id, '')) = '')
             ORDER BY change.sequence ASC LIMIT ?3",
            libsql::params![since_exclusive, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql folder pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql folder pull row: {e}"))?
    {
        out.push(OrganisationPullRow {
            sequence: row.get(7).map_err(|e| e.to_string())?,
            row: folder_pull_row(row)?,
        });
    }
    Ok(out)
}

fn folder_pull_row(row: libsql::Row) -> Result<super::FolderPushRow, String> {
    Ok(super::FolderPushRow {
        id: row.get(0).map_err(|e| format!("{e}"))?,
        name: row.get(1).map_err(|e| format!("{e}"))?,
        user_id: row.get(2).map_err(|e| format!("{e}"))?,
        created_at: row.get(3).map_err(|e| format!("{e}"))?,
        updated_at: row.get(4).map_err(|e| format!("{e}"))?,
        deleted_at: row.get(5).map_err(|e| format!("{e}"))?,
        row_version: row.get(6).map_err(|e| format!("{e}"))?,
    })
}

pub async fn fetch_folder_by_id_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    id: &str,
) -> Result<Option<super::FolderPushRow>, String> {
    with_remote_timeout("folder hydration", async {
        let mut rows = conn
            .query(
                "SELECT id, name, user_id, created_at, updated_at, deleted_at, row_version FROM folder \
                 WHERE id = ?1 AND (?2 = '' OR user_id = ?2 OR TRIM(COALESCE(user_id, '')) = '')",
                libsql::params![id, scope_user_id],
            )
            .await
            .map_err(|e| format!("libsql folder hydration: {e}"))?;
        rows.next()
            .await
            .map_err(|e| format!("libsql folder hydration row: {e}"))?
            .map(folder_pull_row)
            .transpose()
    })
    .await
}

pub async fn fetch_tags_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    _since_last_id: &str,
    limit: i64,
) -> Result<Vec<OrganisationPullRow<super::TagPushRow>>, String> {
    let mut rows = conn.query(
            "SELECT source.id, source.name, source.color, source.user_id, source.created_at, source.updated_at, source.deleted_at, source.row_version, change.sequence
             FROM tag source JOIN organisation_change change
               ON change.table_name='tag' AND change.row_id=source.id
             WHERE change.sequence > ?1
               AND (?2 = '' OR source.user_id = ?2 OR TRIM(COALESCE(source.user_id, '')) = '')
             ORDER BY change.sequence ASC LIMIT ?3",
            libsql::params![since_exclusive, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql tag pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql tag pull row: {e}"))?
    {
        out.push(OrganisationPullRow {
            sequence: row.get(8).map_err(|e| e.to_string())?,
            row: tag_pull_row(row)?,
        });
    }
    Ok(out)
}

fn tag_pull_row(row: libsql::Row) -> Result<super::TagPushRow, String> {
    Ok(super::TagPushRow {
        id: row.get(0).map_err(|e| format!("{e}"))?,
        name: row.get(1).map_err(|e| format!("{e}"))?,
        color: row.get(2).map_err(|e| format!("{e}"))?,
        user_id: row.get(3).map_err(|e| format!("{e}"))?,
        created_at: row.get(4).map_err(|e| format!("{e}"))?,
        updated_at: row.get(5).map_err(|e| format!("{e}"))?,
        deleted_at: row.get(6).map_err(|e| format!("{e}"))?,
        row_version: row.get(7).map_err(|e| format!("{e}"))?,
    })
}

pub async fn fetch_tag_by_id_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    id: &str,
) -> Result<Option<super::TagPushRow>, String> {
    with_remote_timeout("tag hydration", async {
        let mut rows = conn
            .query(
                "SELECT id, name, color, user_id, created_at, updated_at, deleted_at, row_version FROM tag \
                 WHERE id = ?1 AND (?2 = '' OR user_id = ?2 OR TRIM(COALESCE(user_id, '')) = '')",
                libsql::params![id, scope_user_id],
            )
            .await
            .map_err(|e| format!("libsql tag hydration: {e}"))?;
        rows.next()
            .await
            .map_err(|e| format!("libsql tag hydration row: {e}"))?
            .map(tag_pull_row)
            .transpose()
    })
    .await
}

pub async fn fetch_meeting_tags_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    _since_last_id: &str,
    limit: i64,
) -> Result<Vec<OrganisationPullRow<super::MeetingTagPushRow>>, String> {
    let mut rows = conn.query(
            "SELECT source.meeting_id, source.tag_id, source.user_id, source.created_at, source.updated_at, source.deleted_at, source.row_version, change.sequence
             FROM meeting_tag source JOIN organisation_change change
               ON change.table_name='meeting_tag' AND change.row_id=source.meeting_id || '|' || source.tag_id
             WHERE change.sequence > ?1
               AND (?2 = '' OR source.user_id = ?2 OR TRIM(COALESCE(source.user_id, '')) = '')
             ORDER BY change.sequence ASC LIMIT ?3",
            libsql::params![since_exclusive, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql meeting_tag pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql meeting_tag pull row: {e}"))?
    {
        out.push(OrganisationPullRow {
            sequence: row.get(7).map_err(|e| e.to_string())?,
            row: super::MeetingTagPushRow {
                meeting_id: row.get(0).map_err(|e| format!("{e}"))?,
                tag_id: row.get(1).map_err(|e| format!("{e}"))?,
                user_id: row.get(2).map_err(|e| format!("{e}"))?,
                created_at: row.get(3).map_err(|e| format!("{e}"))?,
                updated_at: row.get(4).map_err(|e| format!("{e}"))?,
                deleted_at: row.get(5).map_err(|e| format!("{e}"))?,
                row_version: row.get(6).map_err(|e| format!("{e}"))?,
            },
        });
    }
    Ok(out)
}

/// LUM-0269: server escrow of the passphrase-wrapped transcript library DEK.
/// Same shape and same guarantee as the voiceprint escrow above — one row per
/// user, opaque to the service — but a separate row and a separate key, because
/// transcript bodies and biometric templates must not share a compromise.
pub(crate) const TRANSCRIPT_ESCROW_INSERT_SQL: &str =
    "INSERT INTO transcript_key_escrow (user_id, escrow_blob, dek_key_id, created_at, updated_at) \
     VALUES (?1, ?2, ?3, ?4, ?4) ON CONFLICT(user_id) DO NOTHING";
pub(crate) const TRANSCRIPT_ESCROW_CAS_SQL: &str =
    "UPDATE transcript_key_escrow SET escrow_blob = ?2, dek_key_id = ?3, updated_at = ?4, \
     row_version = row_version + 1 WHERE user_id = ?1 AND dek_key_id = ?5 \
     AND row_version = ?6 AND deleted_at IS NULL";
const TRANSCRIPT_ESCROW_FETCH_SQL: &str =
    "SELECT escrow_blob, dek_key_id, row_version FROM transcript_key_escrow \
     WHERE user_id = ?1 AND deleted_at IS NULL";

pub(crate) async fn publish_transcript_escrow_remote(
    conn: &libsql::Connection,
    user_id: &str,
    escrow_blob: &[u8],
    dek_key_id: &str,
    expected: Option<(&str, i64)>,
) -> Result<(), String> {
    let changed = match expected {
        None => {
            remote_execute(
                "transcript escrow initialize",
                conn,
                TRANSCRIPT_ESCROW_INSERT_SQL,
                libsql::params![
                    user_id,
                    escrow_blob.to_vec(),
                    dek_key_id,
                    crate::db::now_ms()
                ],
            )
            .await?
        }
        Some((key_id, version)) => {
            remote_execute(
                "transcript escrow compare and swap",
                conn,
                TRANSCRIPT_ESCROW_CAS_SQL,
                libsql::params![
                    user_id,
                    escrow_blob.to_vec(),
                    dek_key_id,
                    crate::db::now_ms(),
                    key_id,
                    version
                ],
            )
            .await?
        }
    };
    if changed != 1 {
        return Err("Transcript recovery changed on another device. Unlock with the current passphrase and retry.".into());
    }
    Ok(())
}

pub async fn fetch_transcript_escrow_remote(
    conn: &libsql::Connection,
    user_id: &str,
) -> Result<Option<(Vec<u8>, String, i64)>, String> {
    let mut rows = with_remote_timeout(
        "transcript escrow fetch",
        conn.query(
            TRANSCRIPT_ESCROW_FETCH_SQL,
            libsql::params![user_id.to_string()],
        ),
    )
    .await?;
    let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("transcript escrow fetch row: {e}"))?
    else {
        return Ok(None);
    };
    Ok(Some((
        row.get(0).map_err(|e| format!("{e}"))?,
        row.get(1).map_err(|e| format!("{e}"))?,
        row.get(2).map_err(|e| format!("{e}"))?,
    )))
}

/// LUM-0078: writes the sealed voiceprint envelope for ONE profile — called by
/// the push tick strictly for the `voiceprint_egress_scope` profile, after the
/// base row upsert. Never called with `None` fields: absence of ciphertext
/// means this statement is simply not executed (nothing to clobber).
pub async fn update_voice_profile_ciphertext_remote(
    conn: &libsql::Connection,
    profile_id: &str,
    ciphertext: &[u8],
    dek_key_id: &str,
    model_tag: &str,
) -> Result<(), String> {
    remote_execute(
        "voice_profile ciphertext update",
        conn,
        VOICE_PROFILE_CIPHERTEXT_UPDATE_SQL,
        (
            ciphertext.to_vec(),
            dek_key_id.to_string(),
            model_tag.to_string(),
            profile_id.to_string(),
        ),
    )
    .await?;
    Ok(())
}

// LUM-0083: guarded-push SQL for summary_custom_template, shared with the
// rusqlite regression tests (same no-drift discipline as the voice pair).
const SUMMARY_CUSTOM_TEMPLATE_OCC_UPDATE_SQL: &str =
    "UPDATE summary_custom_template SET user_id = ?1, name = ?2, icon = ?3, created_by = ?4, \
     session_context = ?5, instructions = ?6, sections_json = ?7, position = ?8, \
     updated_at = ?9, deleted_at = ?10, row_version = ?11 \
     WHERE id = ?12 AND row_version < ?13";
const SUMMARY_CUSTOM_TEMPLATE_OCC_INSERT_SQL: &str =
    "INSERT OR IGNORE INTO summary_custom_template (id, user_id, name, icon, created_by, \
     session_context, instructions, sections_json, position, updated_at, deleted_at, row_version) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)";

/// Upserts one `summary_custom_template` row (LUM-0083). Guard ON: a stale
/// device's push cannot clobber a newer remote row or tombstone. Guard OFF:
/// byte-identical to the historical unconditional upsert.
pub async fn upsert_summary_custom_template_remote(
    conn: &libsql::Connection,
    row: &super::SummaryCustomTemplatePushRow,
) -> Result<super::UpsertOutcome, String> {
    let occ = occ_enabled() && occ_guard_enabled("summary_custom_template");
    upsert_summary_custom_template_remote_inner(conn, row, occ).await
}

async fn upsert_summary_custom_template_remote_inner(
    conn: &libsql::Connection,
    row: &super::SummaryCustomTemplatePushRow,
    occ: bool,
) -> Result<super::UpsertOutcome, String> {
    if !occ {
        remote_execute(
            "summary_custom_template upsert",
            conn,
            "INSERT INTO summary_custom_template (
                id, user_id, name, icon, created_by, session_context, instructions,
                sections_json, position, updated_at, deleted_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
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
               deleted_at = excluded.deleted_at",
            (
                row.id.clone(),
                row.user_id.clone(),
                row.name.clone(),
                row.icon.clone(),
                row.created_by.clone(),
                row.session_context.clone(),
                row.instructions.clone(),
                row.sections_json.clone(),
                row.position,
                row.updated_at,
                row.deleted_at,
            ),
        )
        .await?;
        return Ok(super::UpsertOutcome::Applied);
    }

    let updated = remote_execute(
        "summary_custom_template OCC update",
        conn,
        SUMMARY_CUSTOM_TEMPLATE_OCC_UPDATE_SQL,
        (
            row.user_id.clone(),
            row.name.clone(),
            row.icon.clone(),
            row.created_by.clone(),
            row.session_context.clone(),
            row.instructions.clone(),
            row.sections_json.clone(),
            row.position,
            row.updated_at,
            row.deleted_at,
            row.row_version,
            row.id.clone(),
            row.row_version,
        ),
    )
    .await?;
    if updated > 0 {
        return Ok(super::UpsertOutcome::Applied);
    }
    let inserted = remote_execute(
        "summary_custom_template OCC insert",
        conn,
        SUMMARY_CUSTOM_TEMPLATE_OCC_INSERT_SQL,
        (
            row.id.clone(),
            row.user_id.clone(),
            row.name.clone(),
            row.icon.clone(),
            row.created_by.clone(),
            row.session_context.clone(),
            row.instructions.clone(),
            row.sections_json.clone(),
            row.position,
            row.updated_at,
            row.deleted_at,
            row.row_version,
        ),
    )
    .await?;
    if inserted > 0 {
        Ok(super::UpsertOutcome::Applied)
    } else {
        Ok(super::UpsertOutcome::Conflict)
    }
}

/// Fetches one remote `summary_custom_template` row by id — the push tick's
/// `Conflict` arm uses it to distinguish converged from divergent (LUM-0084).
pub async fn fetch_summary_custom_template_by_id_remote(
    conn: &libsql::Connection,
    id: &str,
) -> Result<Option<super::SummaryCustomTemplatePushRow>, String> {
    let mut rows = with_remote_timeout(
        "summary_custom_template by id",
        conn.query(
            "SELECT id, user_id, name, icon, created_by, session_context, instructions, \
                    sections_json, position, updated_at, deleted_at, row_version \
             FROM summary_custom_template WHERE id = ?1 LIMIT 1",
            libsql::params![id],
        ),
    )
    .await?;
    let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_custom_template by id row: {e}"))?
    else {
        return Ok(None);
    };
    Ok(Some(read_summary_custom_template_row(&row)?))
}

fn read_summary_custom_template_row(
    row: &libsql::Row,
) -> Result<super::SummaryCustomTemplatePushRow, String> {
    Ok(super::SummaryCustomTemplatePushRow {
        id: row.get(0).map_err(|e| format!("{e}"))?,
        user_id: row.get(1).map_err(|e| format!("{e}"))?,
        name: row.get(2).map_err(|e| format!("{e}"))?,
        icon: row.get(3).map_err(|e| format!("{e}"))?,
        created_by: row.get(4).map_err(|e| format!("{e}"))?,
        session_context: row.get(5).map_err(|e| format!("{e}"))?,
        instructions: row.get(6).map_err(|e| format!("{e}"))?,
        sections_json: row.get(7).map_err(|e| format!("{e}"))?,
        position: row.get(8).map_err(|e| format!("{e}"))?,
        updated_at: row.get(9).map_err(|e| format!("{e}"))?,
        deleted_at: row.get(10).map_err(|e| format!("{e}"))?,
        row_version: row.get(11).map_err(|e| format!("{e}"))?,
    })
}

/// Upserts one `voice_profile_identifier` row (LUM-0083 phase 3). The remote database must
/// define the same columns as local SQLite. Guarded push: a stale device cannot clobber a
/// newer remote identifier row when the per-table OCC guard is enabled.
pub async fn upsert_voice_profile_identifier_remote(
    conn: &libsql::Connection,
    row: &super::VoiceProfileIdentifierPushRow,
) -> Result<super::UpsertOutcome, String> {
    let occ = occ_enabled() && occ_guard_enabled("voice_profile_identifier");
    upsert_voice_profile_identifier_remote_inner(conn, row, occ).await
}

/// Testable core of [`upsert_voice_profile_identifier_remote`] (see the `voice_profile`
/// counterpart for why `occ` is threaded rather than read from env here).
async fn upsert_voice_profile_identifier_remote_inner(
    conn: &libsql::Connection,
    row: &super::VoiceProfileIdentifierPushRow,
    occ: bool,
) -> Result<super::UpsertOutcome, String> {
    if !occ {
        // Flag-off path: today's unconditional `INSERT OR REPLACE` (row_version untouched).
        remote_execute(
            "voice_profile_identifier upsert",
            conn,
            "INSERT OR REPLACE INTO voice_profile_identifier (id, voice_profile_id, vendor, identifier, \
             created_at, user_id, updated_at, deleted_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            (
                row.id.clone(),
                row.voice_profile_id.clone(),
                row.vendor.clone(),
                row.identifier.clone(),
                row.created_at,
                row.user_id.clone(),
                row.updated_at,
                row.deleted_at,
            ),
        )
        .await?;
        return Ok(super::UpsertOutcome::Applied);
    }

    let updated = remote_execute(
        "voice_profile_identifier OCC update",
        conn,
        VOICE_PROFILE_IDENT_OCC_UPDATE_SQL,
        (
            row.voice_profile_id.clone(),
            row.vendor.clone(),
            row.identifier.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
            row.row_version,
            row.id.clone(),
            row.row_version,
        ),
    )
    .await?;
    if updated > 0 {
        return Ok(super::UpsertOutcome::Applied);
    }

    let inserted = remote_execute(
        "voice_profile_identifier OCC insert",
        conn,
        VOICE_PROFILE_IDENT_OCC_INSERT_SQL,
        (
            row.id.clone(),
            row.voice_profile_id.clone(),
            row.vendor.clone(),
            row.identifier.clone(),
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
            row.row_version,
        ),
    )
    .await?;
    if inserted > 0 {
        Ok(super::UpsertOutcome::Applied)
    } else {
        Ok(super::UpsertOutcome::Conflict)
    }
}

/// Upserts one `recording` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_recording_remote(
    conn: &libsql::Connection,
    row: &super::RecordingPushRow,
) -> Result<(), String> {
    let encrypted_path = recording_encrypted_path_for_cloud(&row.encrypted_path);
    remote_execute(
        "recording upsert",
        conn,
        "INSERT OR REPLACE INTO recording (id, meeting_id, status, encrypted_path, duration_ms, \
         created_at, user_id, updated_at, origin_device_id, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        (
            row.id.clone(),
            row.meeting_id.clone(),
            row.status.clone(),
            encrypted_path,
            row.duration_ms,
            row.created_at,
            row.user_id.clone(),
            row.updated_at,
            row.origin_device_id.clone(),
            row.deleted_at,
        ),
    )
    .await?;
    Ok(())
}

/// The wire boundary for transcript bodies (LUM-0269).
///
/// One invariant, enforced here and nowhere else: **`TranscriptDocumentPushRow.content`
/// is always plaintext gzip while it is in this process, and always sealed once
/// it is on the wire.** Push seals in the bind, pull opens in the fetch, and
/// every caller above — the OCC comparator, the conflict recorder, the healers,
/// the materialiser — keeps working on gzip exactly as it did when body sync was
/// disabled. Sealing further up would have meant teaching each of those about
/// ciphertext; sealing further down is not possible.
fn transcript_owner_for_wire(owner: Option<&str>, account: &str) -> Result<Option<String>, String> {
    if account.is_empty() || owner.is_some_and(|owner| !owner.trim().is_empty() && owner != account)
    {
        return Err("Transcript belongs to a different account.".into());
    }
    Ok(Some(account.to_string()))
}
fn seal_body_for_wire(
    meeting_id: &str,
    body: &[u8],
    account: &str,
) -> Result<(Vec<u8>, String), String> {
    seal_loaded_body(
        meeting_id,
        body,
        crate::crypto::transcript_key::load_library_dek(account),
    )
}
fn seal_loaded_body(
    meeting_id: &str,
    body: &[u8],
    key: Option<(crate::crypto::voiceprint::Dek, String)>,
) -> Result<(Vec<u8>, String), String> {
    let Some((dek, id)) = key else {
        return Err(
            "transcript backup is locked on this device: set or restore a recovery passphrase \
             before transcripts can sync"
                .to_string(),
        );
    };
    crate::crypto::transcript_seal::seal_transcript_body(&dek, meeting_id, body)
        .map(|wire| (wire, id))
        .map_err(|e| format!("transcript seal: {e}"))
}

/// Outcome of reading one body off the wire.
pub(crate) enum WireBody {
    /// Opened with this device's key, or a pre-containment unsealed body.
    Plain { body: Vec<u8>, was_legacy: bool },
    /// Sealed under a key this device does not hold. Local state must be kept.
    Locked,
}

/// Opens a body that came off the wire.
///
/// A legacy pre-LUM-0160 gzip body is returned as-is and flagged. Those are
/// bodies pushed before transcript sync was contained, and they are the only
/// reason an owner who reinstalls today might get anything back at all. The
/// caller decides what to do with the flag; this function does not silently
/// treat unsealed remote bytes as equivalent to sealed ones.
pub(crate) fn open_body_from_wire(meeting_id: &str, wire: &[u8], account: &str) -> WireBody {
    use crate::crypto::transcript_seal as seal;
    if seal::is_legacy_unsealed(wire) {
        return WireBody::Plain {
            body: wire.to_vec(),
            was_legacy: true,
        };
    }
    let Some((dek, _id)) = crate::crypto::transcript_key::load_library_dek(account) else {
        return WireBody::Locked;
    };
    match seal::open_transcript_body(&dek, meeting_id, wire) {
        Ok(body) => WireBody::Plain {
            body,
            was_legacy: false,
        },
        Err(e) => {
            log::warn!("transcript body for {meeting_id} could not be opened: {e}");
            WireBody::Locked
        }
    }
}

/// Upserts one `transcript_document` row (brief 0015 phase 4). `meeting_id` is the logical primary key.
const TRANSCRIPT_FORCE_SQL: &str = "INSERT OR REPLACE INTO transcript_document (meeting_id, content, content_size, segment_count, \
             doc_schema, row_version, user_id, updated_at, deleted_at, created_at, model) \
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11 \
         WHERE EXISTS (SELECT 1 FROM transcript_key_escrow WHERE user_id = ?7 \
         AND dek_key_id = ?12 AND deleted_at IS NULL)";
const TRANSCRIPT_UPDATE_SQL: &str = "UPDATE transcript_document SET content = ?1, content_size = ?2, segment_count = ?3, \
         doc_schema = ?4, row_version = ?5, user_id = ?6, updated_at = ?7, deleted_at = ?8, model = ?9 \
         WHERE meeting_id = ?10 AND row_version < ?11 \
         AND EXISTS (SELECT 1 FROM transcript_key_escrow WHERE user_id = ?6 \
         AND dek_key_id = ?12 AND deleted_at IS NULL)";
const TRANSCRIPT_INSERT_SQL: &str =
    "INSERT OR IGNORE INTO transcript_document (meeting_id, content, content_size, segment_count, \
         doc_schema, row_version, user_id, updated_at, deleted_at, created_at, model) \
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11 \
         WHERE EXISTS (SELECT 1 FROM transcript_key_escrow WHERE user_id = ?7 \
         AND dek_key_id = ?12 AND deleted_at IS NULL)";

pub async fn upsert_transcript_document_remote(
    conn: &libsql::Connection,
    row: &super::TranscriptDocumentPushRow,
) -> Result<super::UpsertOutcome, String> {
    let _operation = crate::ipc::transcript_backup::TRANSCRIPT_KEY_OPERATION
        .lock()
        .await;
    let actor = super::supabase_auth::TranscriptActorSnapshot::capture()?;
    let user_id = transcript_owner_for_wire(row.user_id.as_deref(), &actor.user_id)?;
    let (content, key_id) = actor.with_current(|| {
        seal_body_for_wire(&row.meeting_id, row.content.as_ref(), &actor.user_id)
    })?;
    if !occ_enabled() {
        let changed = remote_execute(
            "transcript_document upsert",
            conn,
            TRANSCRIPT_FORCE_SQL,
            (
                row.meeting_id.clone(),
                content,
                row.content_size,
                row.segment_count,
                row.doc_schema,
                row.row_version,
                user_id.clone(),
                row.updated_at,
                row.deleted_at,
                row.created_at,
                row.model.clone(),
                key_id.clone(),
            ),
        )
        .await?;
        if changed != 1 {
            return Err(
                "Transcript recovery key changed; unlock with its current passphrase.".into(),
            );
        }
        return Ok(super::UpsertOutcome::Applied);
    }

    // Guard: update remote only if its version is strictly less than ours (last-write-wins).
    // Using `row_version` directly (not `row_version - 1`) so normal sequential single-device
    // edits succeed: remote is always at local - 1 after a successful push, so
    // `remote < local` is true. Concurrent edits (both sides at same version) are
    // correctly detected as Conflict via INSERT OR IGNORE falling through to 0 rows.
    let threshold = row.row_version;
    let updated = remote_execute(
        "transcript_document OCC update",
        conn,
        TRANSCRIPT_UPDATE_SQL,
        (
            content.clone(),
            row.content_size,
            row.segment_count,
            row.doc_schema,
            row.row_version,
            user_id.clone(),
            row.updated_at,
            row.deleted_at,
            row.model.clone(),
            row.meeting_id.clone(),
            threshold,
            key_id.clone(),
        ),
    )
    .await?;
    if updated > 0 {
        return Ok(super::UpsertOutcome::Applied);
    }

    let inserted = remote_execute(
        "transcript_document OCC insert",
        conn,
        TRANSCRIPT_INSERT_SQL,
        (
            row.meeting_id.clone(),
            content,
            row.content_size,
            row.segment_count,
            row.doc_schema,
            row.row_version,
            user_id,
            row.updated_at,
            row.deleted_at,
            row.created_at,
            row.model.clone(),
            key_id.clone(),
        ),
    )
    .await?;
    if inserted > 0 {
        Ok(super::UpsertOutcome::Applied)
    } else {
        let remote = fetch_transcript_escrow_remote(conn, &actor.user_id).await?;
        if !remote.is_some_and(|(_, id, _)| id == key_id) {
            return Err(
                "Transcript recovery key changed; unlock with its current passphrase.".into(),
            );
        }
        Ok(super::UpsertOutcome::Conflict)
    }
}

/// Force-publishes one `transcript_document` row after the user chose keep_local — bypasses OCC.
pub async fn upsert_transcript_document_remote_force(
    conn: &libsql::Connection,
    row: &super::TranscriptDocumentPushRow,
) -> Result<(), String> {
    let _operation = crate::ipc::transcript_backup::TRANSCRIPT_KEY_OPERATION
        .lock()
        .await;
    let actor = super::supabase_auth::TranscriptActorSnapshot::capture()?;
    let user_id = transcript_owner_for_wire(row.user_id.as_deref(), &actor.user_id)?;
    let (content, key_id) = actor.with_current(|| {
        seal_body_for_wire(&row.meeting_id, row.content.as_ref(), &actor.user_id)
    })?;
    let changed = remote_execute(
        "transcript_document force upsert",
        conn,
        TRANSCRIPT_FORCE_SQL,
        (
            row.meeting_id.clone(),
            content,
            row.content_size,
            row.segment_count,
            row.doc_schema,
            row.row_version,
            user_id,
            row.updated_at,
            row.deleted_at,
            row.created_at,
            row.model.clone(),
            key_id.clone(),
        ),
    )
    .await?;
    if changed != 1 {
        return Err("Transcript recovery key changed; unlock with its current passphrase.".into());
    }
    Ok(())
}

/// Upserts one `summary` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_summary_remote(
    conn: &libsql::Connection,
    row: &super::SummaryPushRow,
) -> Result<(), String> {
    remote_execute(
        "summary upsert",
        conn,
        "INSERT OR REPLACE INTO summary (id, meeting_id, title, template, output_language, \
         detail_level, provider, model, created_at, fallback_notice, user_id, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        (
            row.id.clone(),
            row.meeting_id.clone(),
            row.title.clone(),
            row.template.clone(),
            row.output_language.clone(),
            row.detail_level.clone(),
            row.provider.clone(),
            row.model.clone(),
            row.created_at,
            row.fallback_notice.clone(),
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await?;
    Ok(())
}

/// Upserts one `summary_section` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_summary_section_remote(
    conn: &libsql::Connection,
    row: &super::SummarySectionPushRow,
) -> Result<(), String> {
    remote_execute(
        "summary_section upsert",
        conn,
        "INSERT OR REPLACE INTO summary_section (id, summary_id, position, title, content, \
         speakers_json, anchor_time_s, transcript_context, end_time_s, original_content, \
         manually_edited_at, user_id, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        (
            row.id.clone(),
            row.summary_id.clone(),
            row.position,
            row.title.clone(),
            row.content.clone(),
            row.speakers_json.clone(),
            row.anchor_time_s,
            row.transcript_context.clone(),
            row.end_time_s,
            row.original_content.clone(),
            row.manually_edited_at,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await?;
    Ok(())
}

/// Upserts one `summary_action_item` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_summary_action_item_remote(
    conn: &libsql::Connection,
    row: &super::SummaryActionItemPushRow,
) -> Result<(), String> {
    remote_execute(
        "summary_action_item upsert",
        conn,
        "INSERT OR REPLACE INTO summary_action_item (id, summary_id, position, text, user_id, \
         updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            row.id.clone(),
            row.summary_id.clone(),
            row.position,
            row.text.clone(),
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await?;
    Ok(())
}

/// Upserts one `summary_timestamp` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_summary_timestamp_remote(
    conn: &libsql::Connection,
    row: &super::SummaryTimestampPushRow,
) -> Result<(), String> {
    remote_execute(
        "summary_timestamp upsert",
        conn,
        "INSERT OR REPLACE INTO summary_timestamp (id, summary_id, label, time_s, user_id, \
         updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            row.id.clone(),
            row.summary_id.clone(),
            row.label.clone(),
            row.time_s,
            row.user_id.clone(),
            row.updated_at,
            row.deleted_at,
        ),
    )
    .await?;
    Ok(())
}

/// Upserts one `private_note` row. The remote database must define the same columns as local SQLite.
pub async fn upsert_private_note_remote(
    conn: &libsql::Connection,
    row: &super::PrivateNotePushRow,
) -> Result<(), String> {
    remote_execute(
        "private_note upsert",
        conn,        "INSERT OR REPLACE INTO private_note (id, meeting_id, timestamp_ms, transcript_segment_id, \
         text, created_at, updated_at, user_id, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            row.id.clone(),
            row.meeting_id.clone(),
            row.timestamp_ms,
            row.transcript_segment_id.clone(),
            row.text.clone(),
            row.created_at,
            row.updated_at,
            row.user_id.clone(),
            row.deleted_at,
        ),
    )
    .await?;
    Ok(())
}

/// Upserts one `session_chat_message` row to the Turso remote.
pub async fn upsert_session_chat_message_remote(
    conn: &libsql::Connection,
    row: &super::SessionChatMessagePushRow,
) -> Result<(), String> {
    remote_execute(
        "session_chat_message upsert",
        conn,
        "INSERT OR REPLACE INTO session_chat_message \
         (id, meeting_id, role, content, model, created_at, updated_at, user_id, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        libsql::params![
            row.id.clone(),
            row.meeting_id.clone(),
            row.role.clone(),
            row.content.clone(),
            row.model.clone(),
            row.created_at,
            row.updated_at,
            row.user_id.clone(),
            row.deleted_at,
        ],
    )
    .await?;
    Ok(())
}

pub(crate) fn session_chat_message_pull_watermark(row: &super::SessionChatMessagePushRow) -> i64 {
    row.updated_at.max(row.created_at)
}

pub async fn fetch_session_chat_messages_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::SessionChatMessagePushRow>, String> {
    fetch_session_chat_messages_changed_since_remote_on_conn(
        conn,
        scope_user_id,
        since_exclusive,
        since_last_id,
        limit,
    )
    .await
}

async fn fetch_session_chat_messages_changed_since_remote_on_conn(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::SessionChatMessagePushRow>, String> {
    // LUM-0082 composite cursor (see fetch_voice_profiles_changed_since_remote).
    let mut rows = if composite_cursor_enabled("session_chat_message") {
        conn.query(
            "SELECT id, meeting_id, role, content, model, created_at, updated_at, user_id, deleted_at \
             FROM session_chat_message \
             WHERE (COALESCE(updated_at, created_at) > ?1 \
                    OR (COALESCE(updated_at, created_at) = ?1 AND id > ?2)) \
               AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC, id ASC \
             LIMIT ?5",
            libsql::params![
                since_exclusive,
                since_last_id,
                scope_user_id,
                scope_user_id,
                limit
            ],
        )
        .await
    } else {
        let scope = super::PULL_USER_SCOPE_SQL;
        let sql = format!(
            "SELECT id, meeting_id, role, content, model, created_at, updated_at, user_id, deleted_at \
             FROM session_chat_message \
             WHERE COALESCE(updated_at, created_at) > ?1 AND {scope} \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4"
        );
        conn.query(
            &sql,
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql session_chat_message pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(r) = rows
        .next()
        .await
        .map_err(|e| format!("libsql session_chat_message pull row: {e}"))?
    {
        out.push(super::SessionChatMessagePushRow {
            id: r.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: r.get(1).map_err(|e| format!("{e}"))?,
            role: r.get(2).map_err(|e| format!("{e}"))?,
            content: r.get(3).map_err(|e| format!("{e}"))?,
            model: r.get(4).map_err(|e| format!("{e}"))?,
            created_at: r.get(5).map_err(|e| format!("{e}"))?,
            updated_at: r.get(6).map_err(|e| format!("{e}"))?,
            user_id: r.get(7).map_err(|e| format!("{e}"))?,
            deleted_at: r.get(8).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

/// Counts non-deleted meetings in Turso for the signed-in user (post-flush detection).
pub async fn count_remote_active_meetings(
    conn: &libsql::Connection,
    scope_user_id: &str,
) -> Result<i64, String> {
    let sql = "SELECT COUNT(*) FROM meeting WHERE deleted_at IS NULL AND (?1 = '' OR user_id = ?2 OR TRIM(COALESCE(user_id, '')) = '')".to_string();
    let mut rows = with_remote_timeout(
        "meeting count query",
        conn.query(&sql, libsql::params![scope_user_id, scope_user_id]),
    )
    .await?;
    let row = rows
        .next()
        .await
        .map_err(|e| format!("libsql meeting count row: {e}"))?
        .ok_or_else(|| "libsql meeting count: no row".to_string())?;
    row.get(0).map_err(|e| format!("{e}"))
}

/// Counts non-deleted voice profiles in Turso for the signed-in user.
pub async fn count_remote_active_voice_profiles(
    conn: &libsql::Connection,
    scope_user_id: &str,
) -> Result<i64, String> {
    let sql = "SELECT COUNT(*) FROM voice_profile
         WHERE deleted_at IS NULL
           AND (?1 = '' OR user_id = ?2 OR TRIM(COALESCE(user_id, '')) = '')";
    let mut rows = with_remote_timeout(
        "voice_profile count query",
        conn.query(sql, libsql::params![scope_user_id, scope_user_id]),
    )
    .await?;
    let row = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_profile count row: {e}"))?
        .ok_or_else(|| "libsql voice_profile count: no row".to_string())?;
    row.get(0).map_err(|e| format!("{e}"))
}

/// Counts non-deleted recap templates in Turso for the signed-in user (and legacy `__local__` rows).
pub async fn count_remote_active_summary_custom_templates(
    conn: &libsql::Connection,
    scope_user_id: &str,
) -> Result<i64, String> {
    let local_prefs = crate::ipc::settings::LOCAL_PREFS_USER_ID;
    let sql = "SELECT COUNT(*) FROM summary_custom_template
         WHERE deleted_at IS NULL
           AND (?1 = '' OR user_id = ?2 OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '')";
    let mut rows = with_remote_timeout(
        "summary_custom_template count query",
        conn.query(
            sql,
            libsql::params![scope_user_id, scope_user_id, local_prefs],
        ),
    )
    .await?;
    let row = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_custom_template count row: {e}"))?
        .ok_or_else(|| "libsql summary_custom_template count: no row".to_string())?;
    row.get(0).map_err(|e| format!("{e}"))
}

/// Unscoped meeting count — detects a wiped remote DB vs user_id partition mismatch.
pub async fn count_remote_active_meetings_unscoped(
    conn: &libsql::Connection,
) -> Result<i64, String> {
    let mut rows = with_remote_timeout(
        "meeting unscoped count query",
        conn.query("SELECT COUNT(*) FROM meeting WHERE deleted_at IS NULL", ()),
    )
    .await?;
    let row = rows
        .next()
        .await
        .map_err(|e| format!("libsql meeting unscoped count row: {e}"))?
        .ok_or_else(|| "libsql meeting unscoped count: no row".to_string())?;
    row.get(0).map_err(|e| format!("{e}"))
}

/// Unscoped voice-profile count.
pub async fn count_remote_active_voice_profiles_unscoped(
    conn: &libsql::Connection,
) -> Result<i64, String> {
    let mut rows = with_remote_timeout(
        "voice_profile unscoped count query",
        conn.query(
            "SELECT COUNT(*) FROM voice_profile WHERE deleted_at IS NULL",
            (),
        ),
    )
    .await?;
    let row = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_profile unscoped count row: {e}"))?
        .ok_or_else(|| "libsql voice_profile unscoped count: no row".to_string())?;
    row.get(0).map_err(|e| format!("{e}"))
}

/// Unscoped recap-template count.
pub async fn count_remote_active_summary_custom_templates_unscoped(
    conn: &libsql::Connection,
) -> Result<i64, String> {
    let mut rows = with_remote_timeout(
        "summary_custom_template unscoped count query",
        conn.query(
            "SELECT COUNT(*) FROM summary_custom_template WHERE deleted_at IS NULL",
            (),
        ),
    )
    .await?;
    let row = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_custom_template unscoped count row: {e}"))?
        .ok_or_else(|| "libsql summary_custom_template unscoped count: no row".to_string())?;
    row.get(0).map_err(|e| format!("{e}"))
}

/// Fetches `meeting` rows changed after `since_exclusive` for the Turso → local pull path.
/// When `scope_user_id` is non-empty, rows with that `user_id` **or** legacy empty `user_id` are
/// returned (brief 0014 §A). See [`super::PULL_USER_SCOPE_SQL`].
const REMOTE_MEETING_TITLE_PROJECTION: &str = "substr(title, 1, 160) AS title";

fn changed_meetings_pull_sql() -> String {
    format!(
        "SELECT id, {REMOTE_MEETING_TITLE_PROJECTION}, status, created_at, started_at, ended_at, duration_ms, \
         title_regen_after_stop, deleted_at, user_id, updated_at, folder_id, calendar_attendees, folder_updated_at \
         FROM meeting \
         WHERE (
           COALESCE(updated_at, started_at, created_at) > ?1
           OR (
             COALESCE(updated_at, started_at, created_at) = ?1
             AND id > ?2
           )
         ) AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
         ORDER BY COALESCE(updated_at, started_at, created_at) ASC, id ASC \
         LIMIT ?5"
    )
}

fn meeting_by_id_pull_sql() -> String {
    format!(
        "SELECT id, {REMOTE_MEETING_TITLE_PROJECTION}, status, created_at, started_at, ended_at, duration_ms, \
         title_regen_after_stop, deleted_at, user_id, updated_at, folder_id, calendar_attendees, folder_updated_at \
         FROM meeting \
         WHERE id = ?1 \
           AND ({USER_SCOPE})"
    )
}

pub(crate) async fn fetch_meeting_changes_by_receipt_remote(
    conn: &libsql::Connection,
    user: &str,
    since: i64,
    limit: i64,
) -> Result<Vec<OrganisationPullRow<super::MeetingPushRow>>, String> {
    let mut rows=conn.query("SELECT m.id,substr(m.title,1,160),m.status,m.created_at,m.started_at,m.ended_at,m.duration_ms,
        m.title_regen_after_stop,m.deleted_at,m.user_id,m.updated_at,m.folder_id,m.calendar_attendees,m.folder_updated_at,c.sequence
        FROM meeting m JOIN organisation_change c ON c.table_name='meeting' AND c.row_id=m.id
        WHERE c.sequence>?1 AND (?2='' OR m.user_id=?2 OR TRIM(COALESCE(m.user_id,''))='') ORDER BY c.sequence LIMIT ?3",libsql::params![since,user,limit]).await.map_err(|e|format!("meeting change pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().await.map_err(|e| e.to_string())? {
        out.push(OrganisationPullRow {
            sequence: row.get(14).map_err(|e| e.to_string())?,
            row: meeting_pull_row(row)?,
        });
    }
    Ok(out)
}

fn meeting_pull_row(row: libsql::Row) -> Result<super::MeetingPushRow, String> {
    Ok(super::MeetingPushRow {
        id: row.get(0).map_err(|e| e.to_string())?,
        title: row.get(1).map_err(|e| e.to_string())?,
        status: row.get(2).map_err(|e| e.to_string())?,
        created_at: row.get(3).map_err(|e| e.to_string())?,
        started_at: row.get(4).map_err(|e| e.to_string())?,
        ended_at: row.get(5).map_err(|e| e.to_string())?,
        duration_ms: row.get(6).map_err(|e| e.to_string())?,
        title_regen_after_stop: row.get(7).map_err(|e| e.to_string())?,
        deleted_at: row.get(8).map_err(|e| e.to_string())?,
        user_id: row.get(9).map_err(|e| e.to_string())?,
        updated_at: row.get(10).map_err(|e| e.to_string())?,
        folder_id: row.get(11).map_err(|e| e.to_string())?,
        calendar_attendees: row.get(12).map_err(|e| e.to_string())?,
        folder_updated_at: row.get(13).map_err(|e| e.to_string())?,
    })
}

pub async fn fetch_meetings_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::MeetingPushRow>, String> {
    let sql = changed_meetings_pull_sql();
    let mut rows = with_remote_timeout(
        "meeting pull query",
        conn.query(
            &sql,
            libsql::params![
                since_exclusive,
                since_last_id,
                scope_user_id,
                scope_user_id,
                limit
            ],
        ),
    )
    .await?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql meeting pull row: {e}"))?
    {
        out.push(meeting_pull_row(row)?);
    }
    Ok(out)
}

/// Fetches a single `meeting` row by id for pull dependency hydration (transcript/recording/summary).
pub async fn fetch_meeting_by_id_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    meeting_id: &str,
) -> Result<Option<super::MeetingPushRow>, String> {
    let sql = meeting_by_id_pull_sql();
    let mut rows = conn
        .query(
            &sql,
            libsql::params![meeting_id, scope_user_id, scope_user_id],
        )
        .await
        .map_err(|e| format!("libsql meeting by id pull: {e}"))?;
    let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql meeting by id pull row: {e}"))?
    else {
        return Ok(None);
    };
    Ok(Some(meeting_pull_row(row)?))
}

pub async fn fetch_summary_by_id_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    summary_id: &str,
) -> Result<Option<super::SummaryPushRow>, String> {
    let sql = format!(
        "SELECT id, meeting_id, title, template, output_language, detail_level, provider, model, created_at, \
         fallback_notice, user_id, updated_at, deleted_at \
         FROM summary \
         WHERE id = ?1 \
           AND ({USER_SCOPE})"
    );
    let mut rows = conn
        .query(
            &sql,
            libsql::params![summary_id, scope_user_id, scope_user_id],
        )
        .await
        .map_err(|e| format!("libsql summary by id pull: {e}"))?;
    let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary by id pull row: {e}"))?
    else {
        return Ok(None);
    };
    Ok(Some(super::SummaryPushRow {
        id: row.get(0).map_err(|e| format!("{e}"))?,
        meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
        title: row.get(2).map_err(|e| format!("{e}"))?,
        template: row.get(3).map_err(|e| format!("{e}"))?,
        output_language: row.get(4).map_err(|e| format!("{e}"))?,
        detail_level: row.get(5).map_err(|e| format!("{e}"))?,
        provider: row.get(6).map_err(|e| format!("{e}"))?,
        model: row.get(7).map_err(|e| format!("{e}"))?,
        created_at: row.get(8).map_err(|e| format!("{e}"))?,
        fallback_notice: row.get(9).map_err(|e| format!("{e}"))?,
        user_id: row.get(10).map_err(|e| format!("{e}"))?,
        updated_at: row.get(11).map_err(|e| format!("{e}"))?,
        deleted_at: row.get(12).map_err(|e| format!("{e}"))?,
    }))
}

pub(crate) fn device_pull_watermark(row: &super::DevicePushRow) -> i64 {
    row.removed_at
        .unwrap_or(row.last_seen_at)
        .max(row.created_at)
}

/// Fetches `device` rows changed after `since_exclusive` (Turso → local pull).
pub async fn fetch_devices_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::DevicePushRow>, String> {
    let mut rows = if composite_cursor_enabled("device") {
        conn.query(
            "SELECT id, user_id, label, platform, created_at, last_seen_at, removed_at \
             FROM device \
             WHERE (COALESCE(removed_at, last_seen_at, created_at) > ?1 \
                    OR (COALESCE(removed_at, last_seen_at, created_at) = ?1 AND id > ?2)) \
               AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(removed_at, last_seen_at, created_at) ASC, id ASC \
             LIMIT ?5",
            libsql::params![
                since_exclusive,
                since_last_id,
                scope_user_id,
                scope_user_id,
                limit
            ],
        )
        .await
    } else {
        conn.query(
            "SELECT id, user_id, label, platform, created_at, last_seen_at, removed_at \
             FROM device \
             WHERE COALESCE(removed_at, last_seen_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(removed_at, last_seen_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql device pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql device pull row: {e}"))?
    {
        out.push(super::DevicePushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            user_id: row.get(1).map_err(|e| format!("{e}"))?,
            label: row.get(2).map_err(|e| format!("{e}"))?,
            platform: row.get(3).map_err(|e| format!("{e}"))?,
            created_at: row.get(4).map_err(|e| format!("{e}"))?,
            last_seen_at: row.get(5).map_err(|e| format!("{e}"))?,
            removed_at: row.get(6).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn user_preferences_pull_watermark(row: &super::UserPreferencesPushRow) -> i64 {
    row.updated_at
}

pub async fn fetch_user_preferences_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::UserPreferencesPushRow>, String> {
    // No surrogate `id` column (one row per `user_id`), so `user_id` is the tiebreak key.
    let mut rows = if composite_cursor_enabled("user_preferences") {
        conn.query(
            "SELECT user_id, payload_json, updated_at, deleted_at \
             FROM user_preferences \
             WHERE (updated_at > ?1 OR (updated_at = ?1 AND user_id > ?2)) \
               AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY updated_at ASC, user_id ASC \
             LIMIT ?5",
            libsql::params![
                since_exclusive,
                since_last_id,
                scope_user_id,
                scope_user_id,
                limit
            ],
        )
        .await
    } else {
        conn.query(
            "SELECT user_id, payload_json, updated_at, deleted_at \
             FROM user_preferences \
             WHERE updated_at > ?1 \
               AND (?2 = '' OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY updated_at ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql user_preferences pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql user_preferences pull row: {e}"))?
    {
        out.push(super::UserPreferencesPushRow {
            user_id: row.get(0).map_err(|e| format!("{e}"))?,
            payload_json: row.get(1).map_err(|e| format!("{e}"))?,
            updated_at: row.get(2).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(3).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn voice_profile_pull_watermark(row: &super::VoiceProfilePushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

/// Fetches one remote `voice_profile` row by id (LUM-0084 slice 2B). Used by the push
/// tick's OCC-`Conflict` arm to decide whether a rejected push is already converged
/// (clear pending) or a genuine divergence (record a `sync_conflict`).
pub async fn fetch_voice_profile_by_id_remote(
    conn: &libsql::Connection,
    id: &str,
) -> Result<Option<super::VoiceProfilePushRow>, String> {
    let mut rows = with_remote_timeout(
        "voice_profile by id",
        conn.query(
            "SELECT id, name, created_at, user_id, updated_at, deleted_at, row_version, \
             encrypted_acoustic_embedding, dek_key_id, acoustic_embedding_model \
             FROM voice_profile WHERE id = ?1 LIMIT 1",
            libsql::params![id],
        ),
    )
    .await?;
    let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_profile by id row: {e}"))?
    else {
        return Ok(None);
    };
    Ok(Some(super::VoiceProfilePushRow {
        id: row.get(0).map_err(|e| format!("{e}"))?,
        name: row.get(1).map_err(|e| format!("{e}"))?,
        created_at: row.get(2).map_err(|e| format!("{e}"))?,
        user_id: row.get(3).map_err(|e| format!("{e}"))?,
        updated_at: row.get(4).map_err(|e| format!("{e}"))?,
        deleted_at: row.get(5).map_err(|e| format!("{e}"))?,
        row_version: row.get(6).map_err(|e| format!("{e}"))?,
        encrypted_acoustic_embedding: row.get(7).map_err(|e| format!("{e}"))?,
        dek_key_id: row.get(8).map_err(|e| format!("{e}"))?,
        acoustic_embedding_model: row.get(9).map_err(|e| format!("{e}"))?,
    }))
}

/// Fetches one remote `voice_profile_identifier` row by id (LUM-0084 slice 2B).
pub async fn fetch_voice_profile_identifier_by_id_remote(
    conn: &libsql::Connection,
    id: &str,
) -> Result<Option<super::VoiceProfileIdentifierPushRow>, String> {
    let mut rows = with_remote_timeout(
        "voice_profile_identifier by id",
        conn.query(
            "SELECT id, voice_profile_id, vendor, identifier, created_at, user_id, updated_at, \
             deleted_at, row_version FROM voice_profile_identifier WHERE id = ?1 LIMIT 1",
            libsql::params![id],
        ),
    )
    .await?;
    let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_profile_identifier by id row: {e}"))?
    else {
        return Ok(None);
    };
    Ok(Some(super::VoiceProfileIdentifierPushRow {
        id: row.get(0).map_err(|e| format!("{e}"))?,
        voice_profile_id: row.get(1).map_err(|e| format!("{e}"))?,
        vendor: row.get(2).map_err(|e| format!("{e}"))?,
        identifier: row.get(3).map_err(|e| format!("{e}"))?,
        created_at: row.get(4).map_err(|e| format!("{e}"))?,
        user_id: row.get(5).map_err(|e| format!("{e}"))?,
        updated_at: row.get(6).map_err(|e| format!("{e}"))?,
        deleted_at: row.get(7).map_err(|e| format!("{e}"))?,
        row_version: row.get(8).map_err(|e| format!("{e}"))?,
    }))
}

pub async fn fetch_voice_profiles_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::VoiceProfilePushRow>, String> {
    // LUM-0082: keyset (composite) cursor when opted in — cannot skip rows sharing
    // an `updated_at` millisecond at a LIMIT boundary (F2). Default OFF = the plain
    // watermark cursor, byte-identical to before.
    let mut rows = if composite_cursor_enabled("voice_profile") {
        conn.query(
            "SELECT id, name, created_at, user_id, updated_at, deleted_at, row_version, \
             encrypted_acoustic_embedding, dek_key_id, acoustic_embedding_model \
             FROM voice_profile \
             WHERE (COALESCE(updated_at, created_at) > ?1 \
                    OR (COALESCE(updated_at, created_at) = ?1 AND id > ?2)) \
               AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC, id ASC \
             LIMIT ?5",
            libsql::params![
                since_exclusive,
                since_last_id,
                scope_user_id,
                scope_user_id,
                limit
            ],
        )
        .await
    } else {
        conn.query(
            "SELECT id, name, created_at, user_id, updated_at, deleted_at, row_version, \
             encrypted_acoustic_embedding, dek_key_id, acoustic_embedding_model \
             FROM voice_profile \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql voice_profile pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_profile pull row: {e}"))?
    {
        out.push(super::VoiceProfilePushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            name: row.get(1).map_err(|e| format!("{e}"))?,
            created_at: row.get(2).map_err(|e| format!("{e}"))?,
            user_id: row.get(3).map_err(|e| format!("{e}"))?,
            updated_at: row.get(4).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(5).map_err(|e| format!("{e}"))?,
            row_version: row.get(6).map_err(|e| format!("{e}"))?,
            encrypted_acoustic_embedding: row.get(7).map_err(|e| format!("{e}"))?,
            dek_key_id: row.get(8).map_err(|e| format!("{e}"))?,
            acoustic_embedding_model: row.get(9).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn summary_custom_template_pull_watermark(
    row: &super::SummaryCustomTemplatePushRow,
) -> i64 {
    row.updated_at
}

pub async fn fetch_summary_custom_templates_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::SummaryCustomTemplatePushRow>, String> {
    // LUM-0082 composite cursor (see fetch_voice_profiles_changed_since_remote).
    let mut rows = if composite_cursor_enabled("summary_custom_template") {
        conn.query(
            "SELECT id, user_id, name, icon, created_by, session_context, instructions,
                    sections_json, position, updated_at, deleted_at, row_version
             FROM summary_custom_template
             WHERE (updated_at > ?1 OR (updated_at = ?1 AND id > ?2))
               AND (?3 = '' OR user_id = ?4 OR user_id = ?5 OR TRIM(COALESCE(user_id, '')) = '')
             ORDER BY updated_at ASC, id ASC
             LIMIT ?6",
            libsql::params![
                since_exclusive,
                since_last_id,
                scope_user_id,
                scope_user_id,
                crate::ipc::settings::LOCAL_PREFS_USER_ID,
                limit
            ],
        )
        .await
    } else {
        conn.query(
            "SELECT id, user_id, name, icon, created_by, session_context, instructions,
                    sections_json, position, updated_at, deleted_at, row_version
             FROM summary_custom_template
             WHERE updated_at > ?1
               AND (?2 = '' OR user_id = ?3 OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '')
             ORDER BY updated_at ASC
             LIMIT ?5",
            libsql::params![
                since_exclusive,
                scope_user_id,
                scope_user_id,
                crate::ipc::settings::LOCAL_PREFS_USER_ID,
                limit
            ],
        )
        .await
    }
    .map_err(|e| format!("libsql summary_custom_template pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_custom_template pull row: {e}"))?
    {
        out.push(super::SummaryCustomTemplatePushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            user_id: row.get(1).map_err(|e| format!("{e}"))?,
            name: row.get(2).map_err(|e| format!("{e}"))?,
            icon: row.get(3).map_err(|e| format!("{e}"))?,
            created_by: row.get(4).map_err(|e| format!("{e}"))?,
            session_context: row.get(5).map_err(|e| format!("{e}"))?,
            instructions: row.get(6).map_err(|e| format!("{e}"))?,
            sections_json: row.get(7).map_err(|e| format!("{e}"))?,
            position: row.get(8).map_err(|e| format!("{e}"))?,
            updated_at: row.get(9).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(10).map_err(|e| format!("{e}"))?,
            row_version: row.get(11).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn voice_profile_identifier_pull_watermark(
    row: &super::VoiceProfileIdentifierPushRow,
) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_voice_profile_identifiers_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::VoiceProfileIdentifierPushRow>, String> {
    // LUM-0082 composite cursor (see fetch_voice_profiles_changed_since_remote).
    let mut rows = if composite_cursor_enabled("voice_profile_identifier") {
        conn.query(
            "SELECT id, voice_profile_id, vendor, identifier, created_at, user_id, updated_at, deleted_at, row_version \
             FROM voice_profile_identifier \
             WHERE (COALESCE(updated_at, created_at) > ?1 \
                    OR (COALESCE(updated_at, created_at) = ?1 AND id > ?2)) \
               AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC, id ASC \
             LIMIT ?5",
            libsql::params![since_exclusive, since_last_id, scope_user_id, scope_user_id, limit],
        )
        .await
    } else {
        conn.query(
            "SELECT id, voice_profile_id, vendor, identifier, created_at, user_id, updated_at, deleted_at, row_version \
             FROM voice_profile_identifier \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql voice_profile_identifier pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql voice_profile_identifier pull row: {e}"))?
    {
        out.push(super::VoiceProfileIdentifierPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            voice_profile_id: row.get(1).map_err(|e| format!("{e}"))?,
            vendor: row.get(2).map_err(|e| format!("{e}"))?,
            identifier: row.get(3).map_err(|e| format!("{e}"))?,
            created_at: row.get(4).map_err(|e| format!("{e}"))?,
            user_id: row.get(5).map_err(|e| format!("{e}"))?,
            updated_at: row.get(6).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(7).map_err(|e| format!("{e}"))?,
            row_version: row.get(8).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn recording_pull_watermark(row: &super::RecordingPushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_recordings_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::RecordingPushRow>, String> {
    // LUM-0082 composite cursor (see fetch_voice_profiles_changed_since_remote).
    let mut rows = if composite_cursor_enabled("recording") {
        conn.query(
            "SELECT id, meeting_id, status, encrypted_path, duration_ms, created_at, user_id, updated_at, origin_device_id, deleted_at \
             FROM recording \
             WHERE (COALESCE(updated_at, created_at) > ?1 \
                    OR (COALESCE(updated_at, created_at) = ?1 AND id > ?2)) \
               AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC, id ASC \
             LIMIT ?5",
            libsql::params![
                since_exclusive,
                since_last_id,
                scope_user_id,
                scope_user_id,
                limit
            ],
        )
        .await
    } else {
        conn.query(
            "SELECT id, meeting_id, status, encrypted_path, duration_ms, created_at, user_id, updated_at, origin_device_id, deleted_at \
             FROM recording \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql recording pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql recording pull row: {e}"))?
    {
        out.push(super::RecordingPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
            status: row.get(2).map_err(|e| format!("{e}"))?,
            encrypted_path: row.get(3).map_err(|e| format!("{e}"))?,
            duration_ms: row.get(4).map_err(|e| format!("{e}"))?,
            created_at: row.get(5).map_err(|e| format!("{e}"))?,
            user_id: row.get(6).map_err(|e| format!("{e}"))?,
            updated_at: row.get(7).map_err(|e| format!("{e}"))?,
            origin_device_id: row.get(8).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(9).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn transcript_document_pull_watermark(row: &super::TranscriptDocumentPushRow) -> i64 {
    row.updated_at
}

pub(crate) struct FetchedTranscriptDocument {
    pub row: super::TranscriptDocumentPushRow,
    pub was_legacy: bool,
    pub actor: super::supabase_auth::TranscriptActorSnapshot,
}

pub(crate) async fn fetch_transcript_document_by_meeting_remote(
    conn: &libsql::Connection,
    meeting_id: &str,
) -> Result<Option<FetchedTranscriptDocument>, String> {
    let actor = super::supabase_auth::TranscriptActorSnapshot::capture()?;
    let mut rows = with_remote_timeout(
        "transcript_document by meeting",
        conn.query(
            "SELECT meeting_id, content, content_size, segment_count, doc_schema, row_version, \
             user_id, updated_at, deleted_at, created_at, model \
             FROM transcript_document WHERE meeting_id = ?1 LIMIT 1",
            libsql::params![meeting_id],
        ),
    )
    .await?;
    let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql transcript_document by meeting row: {e}"))?
    else {
        return Ok(None);
    };
    let meeting_id_col: String = row.get(0).map_err(|e| format!("{e}"))?;
    let wire: Vec<u8> = row.get(1).map_err(|e| format!("{e}"))?;
    open_fetched_transcript_document(
        super::TranscriptDocumentPushRow {
            meeting_id: meeting_id_col,
            content: wire.into(),
            content_size: row.get(2).map_err(|e| format!("{e}"))?,
            segment_count: row.get(3).map_err(|e| format!("{e}"))?,
            doc_schema: row.get(4).map_err(|e| format!("{e}"))?,
            row_version: row.get(5).map_err(|e| format!("{e}"))?,
            user_id: row.get(6).map_err(|e| format!("{e}"))?,
            updated_at: row.get(7).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(8).map_err(|e| format!("{e}"))?,
            created_at: row.get(9).map_err(|e| format!("{e}"))?,
            model: row.get(10).map_err(|e| format!("{e}"))?,
        },
        actor,
    )
}

/// Decode the single-document response without discarding its wire provenance.
/// Locked bodies stay absent; neither ciphertext nor a changed actor is adopted.
pub(crate) fn open_fetched_transcript_document(
    mut row: super::TranscriptDocumentPushRow,
    actor: super::supabase_auth::TranscriptActorSnapshot,
) -> Result<Option<FetchedTranscriptDocument>, String> {
    actor.ensure_current()?;
    transcript_owner_for_wire(row.user_id.as_deref(), &actor.user_id)?;
    let WireBody::Plain { body, was_legacy } =
        open_body_from_wire(&row.meeting_id, &row.content, &actor.user_id)
    else {
        return Ok(None);
    };
    row.content = body.into();
    Ok(Some(FetchedTranscriptDocument {
        row,
        was_legacy,
        actor,
    }))
}

/// One page of remote transcript documents, already opened.
pub(crate) struct TranscriptPullBatch {
    /// Rows whose body this device could read. Content is plaintext gzip.
    pub rows: Vec<super::TranscriptDocumentPushRow>,
    /// Of those, the meeting ids whose remote body was a pre-containment
    /// unsealed blob. The caller adopts these fill-only.
    pub legacy_meeting_ids: std::collections::HashSet<String>,
    /// Rows seen but not readable with this device's key.
    pub locked: usize,
    /// Highest watermark across every row seen, readable or not.
    ///
    /// The cursor advances on this rather than on `rows`, so a permanently
    /// unreadable row — sealed by a key the account has since reset — costs one
    /// transcript instead of wedging every later pull behind it forever.
    pub max_watermark: Option<(i64, String)>,
}

pub(crate) const TRANSCRIPT_PULL_SQL: &str =
    "SELECT meeting_id, content, content_size, segment_count, doc_schema, row_version, \
     user_id, updated_at, deleted_at, created_at, model FROM transcript_document \
     WHERE (updated_at > ?1 OR (updated_at = ?1 AND meeting_id > ?2)) \
       AND (user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '') \
     ORDER BY updated_at ASC, meeting_id ASC LIMIT ?4";

pub(crate) async fn fetch_transcript_documents_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<TranscriptPullBatch, String> {
    if scope_user_id.is_empty() {
        return Err("Transcript account is missing.".into());
    }
    let mut rows = conn
        .query(
            TRANSCRIPT_PULL_SQL,
            libsql::params![since_exclusive, since_last_id, scope_user_id, limit],
        )
        .await
        .map_err(|e| format!("libsql transcript_document pull: {e}"))?;
    let mut batch = TranscriptPullBatch {
        rows: Vec::new(),
        legacy_meeting_ids: std::collections::HashSet::new(),
        locked: 0,
        max_watermark: None,
    };
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql transcript_document pull row: {e}"))?
    {
        let meeting_id: String = row.get(0).map_err(|e| format!("{e}"))?;
        let wire: Vec<u8> = row.get(1).map_err(|e| format!("{e}"))?;
        let updated_at: i64 = row.get(7).map_err(|e| format!("{e}"))?;
        let created_at: i64 = row.get(9).map_err(|e| format!("{e}"))?;
        let (body, was_legacy) = match open_body_from_wire(&meeting_id, &wire, scope_user_id) {
            WireBody::Plain { body, was_legacy } => (body, was_legacy),
            WireBody::Locked => {
                batch.locked += 1;
                // Restoring any key rewinds this account's transcript cursor,
                // so a transient wrong key never permanently consumes a row.
                batch.max_watermark = Some((updated_at, meeting_id));
                continue;
            }
        };
        if was_legacy {
            batch.legacy_meeting_ids.insert(meeting_id.clone());
        }
        batch.rows.push(super::TranscriptDocumentPushRow {
            meeting_id,
            content: std::sync::Arc::<[u8]>::from(body),
            content_size: row.get(2).map_err(|e| format!("{e}"))?,
            segment_count: row.get(3).map_err(|e| format!("{e}"))?,
            doc_schema: row.get(4).map_err(|e| format!("{e}"))?,
            row_version: row.get(5).map_err(|e| format!("{e}"))?,
            user_id: row.get(6).map_err(|e| format!("{e}"))?,
            updated_at,
            deleted_at: row.get(8).map_err(|e| format!("{e}"))?,
            created_at,
            model: row.get(10).map_err(|e| format!("{e}"))?,
        });
        let last = batch.rows.last().expect("just pushed");
        batch.max_watermark = Some((
            transcript_document_pull_watermark(last),
            last.meeting_id.clone(),
        ));
    }
    Ok(batch)
}

pub(crate) fn summary_pull_watermark(row: &super::SummaryPushRow) -> i64 {
    row.updated_at.unwrap_or(row.created_at)
}

pub async fn fetch_summaries_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::SummaryPushRow>, String> {
    let mut rows = if composite_cursor_enabled("summary") {
        conn.query(
            "SELECT id, meeting_id, title, template, output_language, detail_level, provider, model, created_at, \
             fallback_notice, user_id, updated_at, deleted_at \
             FROM summary \
             WHERE (COALESCE(updated_at, created_at) > ?1 OR (COALESCE(updated_at, created_at) = ?1 AND id > ?2)) \
               AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC, id ASC \
             LIMIT ?5",
            libsql::params![since_exclusive, since_last_id, scope_user_id, scope_user_id, limit],
        )
        .await
    } else {
        conn.query(
            "SELECT id, meeting_id, title, template, output_language, detail_level, provider, model, created_at, \
             fallback_notice, user_id, updated_at, deleted_at \
             FROM summary \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql summary pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary pull row: {e}"))?
    {
        out.push(super::SummaryPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
            title: row.get(2).map_err(|e| format!("{e}"))?,
            template: row.get(3).map_err(|e| format!("{e}"))?,
            output_language: row.get(4).map_err(|e| format!("{e}"))?,
            detail_level: row.get(5).map_err(|e| format!("{e}"))?,
            provider: row.get(6).map_err(|e| format!("{e}"))?,
            model: row.get(7).map_err(|e| format!("{e}"))?,
            created_at: row.get(8).map_err(|e| format!("{e}"))?,
            fallback_notice: row.get(9).map_err(|e| format!("{e}"))?,
            user_id: row.get(10).map_err(|e| format!("{e}"))?,
            updated_at: row.get(11).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(12).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn summary_section_pull_watermark(row: &super::SummarySectionPushRow) -> i64 {
    row.updated_at
        .unwrap_or(row.summary_created_at)
        .max(row.summary_created_at)
}

pub async fn fetch_summary_sections_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::SummarySectionPushRow>, String> {
    let mut rows = if composite_cursor_enabled("summary_section") {
        conn.query(
            "SELECT ss.id, ss.summary_id, s.created_at, ss.position, ss.title, ss.content, ss.speakers_json, ss.anchor_time_s, \
             ss.transcript_context, ss.end_time_s, ss.original_content, ss.manually_edited_at, ss.user_id, ss.updated_at, ss.deleted_at \
             FROM summary_section ss \
             INNER JOIN summary s ON s.id = ss.summary_id \
             WHERE (COALESCE(ss.updated_at, s.created_at) > ?1 OR (COALESCE(ss.updated_at, s.created_at) = ?1 AND ss.id > ?2)) \
               AND (?3 = '' OR ss.user_id = ?4) \
             ORDER BY COALESCE(ss.updated_at, s.created_at) ASC, ss.id ASC \
             LIMIT ?5",
            libsql::params![since_exclusive, since_last_id, scope_user_id, scope_user_id, limit],
        )
        .await
    } else {
        conn.query(
            "SELECT ss.id, ss.summary_id, s.created_at, ss.position, ss.title, ss.content, ss.speakers_json, ss.anchor_time_s, \
             ss.transcript_context, ss.end_time_s, ss.original_content, ss.manually_edited_at, ss.user_id, ss.updated_at, ss.deleted_at \
             FROM summary_section ss \
             INNER JOIN summary s ON s.id = ss.summary_id \
             WHERE COALESCE(ss.updated_at, s.created_at) > ?1 \
               AND (?2 = '' OR ss.user_id = ?3) \
             ORDER BY COALESCE(ss.updated_at, s.created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql summary_section pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_section pull row: {e}"))?
    {
        out.push(super::SummarySectionPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            summary_id: row.get(1).map_err(|e| format!("{e}"))?,
            summary_created_at: row.get(2).map_err(|e| format!("{e}"))?,
            position: row.get(3).map_err(|e| format!("{e}"))?,
            title: row.get(4).map_err(|e| format!("{e}"))?,
            content: row.get(5).map_err(|e| format!("{e}"))?,
            speakers_json: row.get(6).map_err(|e| format!("{e}"))?,
            anchor_time_s: row.get(7).map_err(|e| format!("{e}"))?,
            transcript_context: row.get(8).map_err(|e| format!("{e}"))?,
            end_time_s: row.get(9).map_err(|e| format!("{e}"))?,
            original_content: row.get(10).map_err(|e| format!("{e}"))?,
            manually_edited_at: row.get(11).map_err(|e| format!("{e}"))?,
            user_id: row.get(12).map_err(|e| format!("{e}"))?,
            updated_at: row.get(13).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(14).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn summary_action_item_pull_watermark(row: &super::SummaryActionItemPushRow) -> i64 {
    row.updated_at
        .unwrap_or(row.summary_created_at)
        .max(row.summary_created_at)
}

pub async fn fetch_summary_action_items_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::SummaryActionItemPushRow>, String> {
    let mut rows = if composite_cursor_enabled("summary_action_item") {
        conn.query(
            "SELECT sai.id, sai.summary_id, s.created_at, sai.position, sai.text, sai.user_id, sai.updated_at, sai.deleted_at \
             FROM summary_action_item sai \
             INNER JOIN summary s ON s.id = sai.summary_id \
             WHERE (COALESCE(sai.updated_at, s.created_at) > ?1 OR (COALESCE(sai.updated_at, s.created_at) = ?1 AND sai.id > ?2)) \
               AND (?3 = '' OR sai.user_id = ?4) \
             ORDER BY COALESCE(sai.updated_at, s.created_at) ASC, sai.id ASC \
             LIMIT ?5",
            libsql::params![since_exclusive, since_last_id, scope_user_id, scope_user_id, limit],
        )
        .await
    } else {
        conn.query(
            "SELECT sai.id, sai.summary_id, s.created_at, sai.position, sai.text, sai.user_id, sai.updated_at, sai.deleted_at \
             FROM summary_action_item sai \
             INNER JOIN summary s ON s.id = sai.summary_id \
             WHERE COALESCE(sai.updated_at, s.created_at) > ?1 \
               AND (?2 = '' OR sai.user_id = ?3) \
             ORDER BY COALESCE(sai.updated_at, s.created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql summary_action_item pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_action_item pull row: {e}"))?
    {
        out.push(super::SummaryActionItemPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            summary_id: row.get(1).map_err(|e| format!("{e}"))?,
            summary_created_at: row.get(2).map_err(|e| format!("{e}"))?,
            position: row.get(3).map_err(|e| format!("{e}"))?,
            text: row.get(4).map_err(|e| format!("{e}"))?,
            user_id: row.get(5).map_err(|e| format!("{e}"))?,
            updated_at: row.get(6).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(7).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn summary_timestamp_pull_watermark(row: &super::SummaryTimestampPushRow) -> i64 {
    row.updated_at
        .unwrap_or(row.summary_created_at)
        .max(row.summary_created_at)
}

pub async fn fetch_summary_timestamps_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::SummaryTimestampPushRow>, String> {
    let mut rows = if composite_cursor_enabled("summary_timestamp") {
        conn.query(
            "SELECT st.id, st.summary_id, s.created_at, st.label, st.time_s, st.user_id, st.updated_at, st.deleted_at \
             FROM summary_timestamp st \
             INNER JOIN summary s ON s.id = st.summary_id \
             WHERE (COALESCE(st.updated_at, s.created_at) > ?1 OR (COALESCE(st.updated_at, s.created_at) = ?1 AND st.id > ?2)) \
               AND (?3 = '' OR st.user_id = ?4) \
             ORDER BY COALESCE(st.updated_at, s.created_at) ASC, st.id ASC \
             LIMIT ?5",
            libsql::params![since_exclusive, since_last_id, scope_user_id, scope_user_id, limit],
        )
        .await
    } else {
        conn.query(
            "SELECT st.id, st.summary_id, s.created_at, st.label, st.time_s, st.user_id, st.updated_at, st.deleted_at \
             FROM summary_timestamp st \
             INNER JOIN summary s ON s.id = st.summary_id \
             WHERE COALESCE(st.updated_at, s.created_at) > ?1 \
               AND (?2 = '' OR st.user_id = ?3) \
             ORDER BY COALESCE(st.updated_at, s.created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql summary_timestamp pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql summary_timestamp pull row: {e}"))?
    {
        out.push(super::SummaryTimestampPushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            summary_id: row.get(1).map_err(|e| format!("{e}"))?,
            summary_created_at: row.get(2).map_err(|e| format!("{e}"))?,
            label: row.get(3).map_err(|e| format!("{e}"))?,
            time_s: row.get(4).map_err(|e| format!("{e}"))?,
            user_id: row.get(5).map_err(|e| format!("{e}"))?,
            updated_at: row.get(6).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(7).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

pub(crate) fn private_note_pull_watermark(row: &super::PrivateNotePushRow) -> i64 {
    row.updated_at.max(row.created_at)
}

/// Remote child tables keyed by `summary_id`, deleted via the summary subquery
/// before `summary` itself. Guarded against `TURSO_SCHEMA` drift by
/// `every_meeting_scoped_remote_table_is_covered_by_the_subtree_delete`.
const SUMMARY_SCOPED_REMOTE_TABLES: &[&str] = &[
    "summary_action_item",
    "summary_section",
    "summary_timestamp",
];

/// Remote tables keyed directly by `meeting_id`, deleted before the `meeting`
/// row itself. `session_chat_message` and `private_notes_document` were missing
/// here until LUM-0116 — meeting deletion left their rows orphaned in Turso
/// forever (a privacy leak, since chat + private-notes content survived a
/// permanent delete). Same drift guard as above.
///
/// `transcript_segment`, `speaker_embedding`, and `speaker` were dropped from
/// the remote in brief 0015 phase 5 (docs/sql/turso-cleanup-0015.sql). Cloud
/// transcripts live entirely in `transcript_document`; the device materialises
/// per-row tables locally on the fly.
const MEETING_SCOPED_REMOTE_TABLES: &[&str] = &[
    "summary",
    "private_note",
    "session_chat_message",
    "private_notes_document",
    "transcript_document",
    "recording",
    // LUM-0264. Permanently deleting a meeting has to take its tag links with
    // it: the tag itself outlives the meeting, but a join pointing at a
    // meeting that no longer exists is a row nothing can ever read or clean up.
    "meeting_tag",
];

/// Deletes replicated Turso rows for `meeting_id` in FK-safe order (mirrors local
/// [`crate::db::DbHandle::hard_delete_meeting_in_conn`], minus `meeting_search` and local-only
/// tables). Idempotent when remote rows are already absent.
pub async fn delete_meeting_scope_remote(
    conn: &libsql::Connection,
    meeting_id: &str,
) -> Result<(), String> {
    let e = |err: libsql::Error| format!("libsql execute: {err}");
    let mid = meeting_id.to_string();

    for table in SUMMARY_SCOPED_REMOTE_TABLES {
        conn.execute(
            &format!(
                "DELETE FROM {table} WHERE summary_id IN (SELECT id FROM summary WHERE meeting_id = ?1)"
            ),
            [mid.clone()],
        )
        .await
        .map_err(e)?;
    }
    for table in MEETING_SCOPED_REMOTE_TABLES {
        conn.execute(
            &format!("DELETE FROM {table} WHERE meeting_id = ?1"),
            [mid.clone()],
        )
        .await
        .map_err(e)?;
    }
    conn.execute("DELETE FROM meeting WHERE id = ?1", [mid])
        .await
        .map_err(e)?;
    Ok(())
}

/// Connects to Turso and runs [`delete_meeting_scope_remote`], bounded by [`REMOTE_OP_TIMEOUT`].
pub async fn delete_meeting_scope_on_remote(
    url: &str,
    token: &str,
    meeting_id: &str,
) -> Result<(), String> {
    with_remote_timeout("turso delete meeting scope (connect+exec)", async {
        let db = libsql::Builder::new_remote(url.to_string(), token.to_string())
            .build()
            .await
            .map_err(|e| format!("libsql build: {e}"))?;
        let conn = db.connect().map_err(|e| format!("libsql connect: {e}"))?;
        delete_meeting_scope_remote(&conn, meeting_id).await
    })
    .await
}

/// When [`remote_credentials`] is available, removes the meeting subtree on Turso before local
/// permanent delete. Logs and swallows errors so offline / flaky networks do not block trash
/// emptying.
///
/// **Never** call [`tauri::async_runtime::block_on`] here: sync Tauri commands (e.g. `empty_trash`)
/// can run on Tokio worker threads; nesting `block_on` on the same runtime can recurse and
/// **overflow the stack on Windows** (STATUS_STACK_OVERFLOW).
pub fn try_delete_remote_meeting_scope_best_effort(meeting_id: &str) {
    let Some((url, tok)) = remote_credentials() else {
        return;
    };
    let mid = meeting_id.to_string();
    let join = std::thread::Builder::new()
        .name("lumen-turso-meeting-delete".to_string())
        .spawn(move || -> Result<(), String> {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("turso delete runtime: {e}"))?;
            rt.block_on(delete_meeting_scope_on_remote(&url, &tok, &mid))
        });

    let join = match join {
        Ok(j) => j,
        Err(e) => {
            log::warn!("Turso meeting delete thread spawn failed for {meeting_id}: {e}");
            return;
        }
    };

    match join.join() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            log::warn!(
                "Turso meeting delete failed for {meeting_id} (local permanent delete still proceeds): {e}"
            );
        }
        Err(_) => {
            log::warn!(
                "Turso meeting delete panicked for {meeting_id} (local permanent delete still proceeds)"
            );
        }
    }
}

/// Loads the actor's active (`removed_at IS NULL`) device heartbeats from Turso —
/// the safety gate for [`tombstone_purge_decision`]. Scoped to the actor (plus
/// legacy empty-`user_id` rows), matching the sync pull predicate.
pub async fn fetch_active_device_heartbeats_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
) -> Result<Vec<DeviceHeartbeat>, String> {
    let sql = "SELECT last_seen_at FROM device \
               WHERE removed_at IS NULL \
                 AND (?1 = '' OR user_id = ?2 OR TRIM(COALESCE(user_id, '')) = '')";
    let mut rows = with_remote_timeout(
        "tombstone purge: device heartbeats",
        conn.query(sql, libsql::params![scope_user_id, scope_user_id]),
    )
    .await?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql device heartbeat row: {e}"))?
    {
        out.push(DeviceHeartbeat {
            last_seen_at: row.get(0).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

/// User-scoped remote tables whose tombstones are purged row-by-row (LUM-0116),
/// as `(table, primary-key column)`. Children precede parents
/// (`voice_profile_identifier` before `voice_profile`). Biometric voiceprint
/// tables are NOT here — their erasure is LUM-0057's crypto-shred, not this
/// hygiene job. Guarded against `TURSO_SCHEMA` drift by
/// `non_meeting_tombstone_tables_exist_with_pk_scope_and_deleted_at`.
const NON_MEETING_TOMBSTONE_TABLES: &[(&str, &str)] = &[
    ("voice_profile_identifier", "id"),
    ("voice_profile", "id"),
    ("user_preferences", "user_id"),
    ("summary_custom_template", "id"),
];

/// Loads one table's tombstoned rows (`deleted_at IS NOT NULL`) for the actor,
/// as `(primary key, deleted_at)`. `table`/`pk` come from the compile-time
/// [`NON_MEETING_TOMBSTONE_TABLES`] list, never from input.
pub async fn fetch_table_tombstones_remote(
    conn: &libsql::Connection,
    table: &str,
    pk: &str,
    scope_user_id: &str,
) -> Result<Vec<(String, i64)>, String> {
    let sql = format!(
        "SELECT {pk}, deleted_at FROM {table} \
         WHERE deleted_at IS NOT NULL \
           AND (?1 = '' OR user_id = ?2 OR TRIM(COALESCE(user_id, '')) = '')"
    );
    let mut rows = with_remote_timeout(
        "tombstone purge: table tombstones",
        conn.query(&sql, libsql::params![scope_user_id, scope_user_id]),
    )
    .await?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql {table} tombstone row: {e}"))?
    {
        let key: String = row.get(0).map_err(|e| format!("{e}"))?;
        let deleted_at: i64 = row.get(1).map_err(|e| format!("{e}"))?;
        out.push((key, deleted_at));
    }
    Ok(out)
}

/// Loads tombstoned meetings (`deleted_at IS NOT NULL`) for the actor from Turso,
/// as `(meeting_id, deleted_at)`.
pub async fn fetch_tombstoned_meetings_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
) -> Result<Vec<(String, i64)>, String> {
    let sql = "SELECT id, deleted_at FROM meeting \
               WHERE deleted_at IS NOT NULL \
                 AND (?1 = '' OR user_id = ?2 OR TRIM(COALESCE(user_id, '')) = '')";
    let mut rows = with_remote_timeout(
        "tombstone purge: tombstoned meetings",
        conn.query(sql, libsql::params![scope_user_id, scope_user_id]),
    )
    .await?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql tombstoned meeting row: {e}"))?
    {
        let id: String = row.get(0).map_err(|e| format!("{e}"))?;
        let deleted_at: i64 = row.get(1).map_err(|e| format!("{e}"))?;
        out.push((id, deleted_at));
    }
    Ok(out)
}

/// Runs one remote tombstone-purge pass: load the actor's active-device heartbeats
/// and tombstoned meetings once, then hard-delete — via the existing FK-safe
/// [`delete_meeting_scope_remote`] — each tombstone whose [`tombstone_purge_decision`]
/// passes. Returns the number of meetings purged.
///
/// Scope is the meeting subtree (the dominant tombstone volume: transcripts,
/// recordings, summaries). Non-meeting tombstones (`voice_profile`,
/// `user_preferences`, `summary_custom_template`, …) are a documented follow-up;
/// biometric voiceprint tables are erased by LUM-0057's crypto-shred, not this job.
/// Reusing `delete_meeting_scope_remote` is safe against a read→delete race because
/// delete-beats-edit is the shipped precedence, so a tombstone every active device
/// has already observed cannot be resurrected before we hard-delete it.
pub async fn purge_remote_tombstones(
    url: &str,
    token: &str,
    scope_user_id: &str,
    now_ms: i64,
) -> Result<usize, String> {
    with_remote_timeout("turso tombstone purge (connect+scan+delete)", async {
        let db = libsql::Builder::new_remote(url.to_string(), token.to_string())
            .build()
            .await
            .map_err(|e| format!("libsql build: {e}"))?;
        let conn = db.connect().map_err(|e| format!("libsql connect: {e}"))?;

        let devices: Vec<DeviceHeartbeat> =
            fetch_active_device_heartbeats_remote(&conn, scope_user_id).await?;
        let tombstones: Vec<(String, i64)> =
            fetch_tombstoned_meetings_remote(&conn, scope_user_id).await?;

        let mut purged = 0usize;
        for (meeting_id, deleted_at) in tombstones {
            if tombstone_purge_decision(deleted_at, &devices, now_ms) {
                delete_meeting_scope_remote(&conn, &meeting_id).await?;
                purged += 1;
            }
        }

        // LUM-0116: user-scoped tables whose tombstones purge row-by-row under
        // the same heartbeat/TTL policy.
        for (table, pk) in NON_MEETING_TOMBSTONE_TABLES {
            let rows: Vec<(String, i64)> =
                fetch_table_tombstones_remote(&conn, table, pk, scope_user_id).await?;
            for (key, deleted_at) in rows {
                if tombstone_purge_decision(deleted_at, &devices, now_ms) {
                    // Guard on the exact `deleted_at` we read: a row revived (or
                    // re-tombstoned) between scan and delete no longer matches and
                    // is skipped — a live row can never be lost to this DELETE.
                    conn.execute(
                        &format!("DELETE FROM {table} WHERE {pk} = ?1 AND deleted_at = ?2"),
                        libsql::params![key, deleted_at],
                    )
                    .await
                    .map_err(|err| format!("libsql execute: {err}"))?;
                    purged += 1;
                }
            }
        }
        // Pin the async block's `Result` type so the generic `with_remote_timeout`
        // wrapper does not leave inference open (an unpinned block makes the `for`
        // loop's `IntoIterator` resolution spiral through objc2's `&Retained`
        // blanket impls — rustc E0275).
        Ok::<usize, String>(purged)
    })
    .await
}

/// Best-effort remote tombstone purge (LUM-0086). No-op unless
/// `LUMEN_SYNC_TOMBSTONE_PURGE` is set. Fire-and-forget on its own OS thread with a
/// current-thread runtime — never nest `block_on` on a Tokio worker
/// (STATUS_STACK_OVERFLOW on Windows) — and detached (no join) so a slow/flaky
/// network purge never delays startup. Logs and swallows every error.
pub fn try_purge_remote_tombstones_best_effort() {
    if !tombstone_purge_enabled() {
        return;
    }
    let Some((url, tok)) = remote_credentials() else {
        return;
    };
    let scope_user_id = crate::sync::cloud_sync_actor_user_id();
    let now = crate::db::now_ms();
    let spawn = std::thread::Builder::new()
        .name("lumen-turso-tombstone-purge".to_string())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    log::warn!("Turso tombstone purge runtime: {e}");
                    return;
                }
            };
            match rt.block_on(purge_remote_tombstones(&url, &tok, &scope_user_id, now)) {
                Ok(0) => {}
                Ok(count) => {
                    log::info!("Turso tombstone purge removed {count} tombstoned meeting(s)")
                }
                Err(e) => log::warn!("Turso tombstone purge failed (non-fatal): {e}"),
            }
        });
    if let Err(e) = spawn {
        log::warn!("Turso tombstone purge thread spawn failed: {e}");
    }
}

pub async fn fetch_private_notes_changed_since_remote(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::PrivateNotePushRow>, String> {
    fetch_private_notes_changed_since_remote_on_conn(
        conn,
        scope_user_id,
        since_exclusive,
        since_last_id,
        limit,
    )
    .await
}

async fn fetch_private_notes_changed_since_remote_on_conn(
    conn: &libsql::Connection,
    scope_user_id: &str,
    since_exclusive: i64,
    since_last_id: &str,
    limit: i64,
) -> Result<Vec<super::PrivateNotePushRow>, String> {
    // LUM-0082 composite cursor (see fetch_voice_profiles_changed_since_remote).
    let mut rows = if composite_cursor_enabled("private_note") {
        conn.query(
            "SELECT id, meeting_id, timestamp_ms, transcript_segment_id, text, created_at, updated_at, user_id, deleted_at \
             FROM private_note \
             WHERE (COALESCE(updated_at, created_at) > ?1 \
                    OR (COALESCE(updated_at, created_at) = ?1 AND id > ?2)) \
               AND (?3 = '' OR user_id = ?4 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC, id ASC \
             LIMIT ?5",
            libsql::params![
                since_exclusive,
                since_last_id,
                scope_user_id,
                scope_user_id,
                limit
            ],
        )
        .await
    } else {
        conn.query(
            "SELECT id, meeting_id, timestamp_ms, transcript_segment_id, text, created_at, updated_at, user_id, deleted_at \
             FROM private_note \
             WHERE COALESCE(updated_at, created_at) > ?1 \
               AND (?2 = '' OR user_id = ?3 OR TRIM(COALESCE(user_id, '')) = '') \
             ORDER BY COALESCE(updated_at, created_at) ASC \
             LIMIT ?4",
            libsql::params![since_exclusive, scope_user_id, scope_user_id, limit],
        )
        .await
    }
    .map_err(|e| format!("libsql private_note pull: {e}"))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|e| format!("libsql private_note pull row: {e}"))?
    {
        out.push(super::PrivateNotePushRow {
            id: row.get(0).map_err(|e| format!("{e}"))?,
            meeting_id: row.get(1).map_err(|e| format!("{e}"))?,
            timestamp_ms: row.get(2).map_err(|e| format!("{e}"))?,
            transcript_segment_id: row.get(3).map_err(|e| format!("{e}"))?,
            text: row.get(4).map_err(|e| format!("{e}"))?,
            created_at: row.get(5).map_err(|e| format!("{e}"))?,
            updated_at: row.get(6).map_err(|e| format!("{e}"))?,
            user_id: row.get(7).map_err(|e| format!("{e}"))?,
            deleted_at: row.get(8).map_err(|e| format!("{e}"))?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod remote_credentials_tests {
    use super::super::supabase_auth;
    use super::remote_credentials;

    /// Crate-wide, not module-private (`crate::sync_util::test_env_lock`).
    /// A lock only this module holds does not stop a test in another module
    /// from reading the env vars these tests set.
    fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        crate::sync_util::test_env_lock()
    }

    // ---- LUM-0087 decision (2026-07-26): default-ON flag semantics --------

    #[test]
    fn occ_guard_defaults_on_for_loop_safe_pair_and_env_overrides() {
        let _g = env_lock();
        std::env::remove_var("LUMEN_SYNC_OCC_GUARD");
        // Unset env → the loop-safe pair is ON, everything else OFF.
        assert!(super::occ_guard_enabled("voice_profile"));
        assert!(super::occ_guard_enabled("voice_profile_identifier"));
        assert!(!super::occ_guard_enabled("private_note"));
        // Set env → full override: empty disables even the defaults (rollback).
        std::env::set_var("LUMEN_SYNC_OCC_GUARD", "");
        assert!(!super::occ_guard_enabled("voice_profile"));
        // Set env → scoping override wins in both directions.
        std::env::set_var("LUMEN_SYNC_OCC_GUARD", "private_note");
        assert!(super::occ_guard_enabled("private_note"));
        assert!(!super::occ_guard_enabled("voice_profile"));
        std::env::remove_var("LUMEN_SYNC_OCC_GUARD");
    }

    #[test]
    fn composite_cursor_defaults_on_for_all_and_env_overrides() {
        let _g = env_lock();
        std::env::remove_var("LUMEN_SYNC_COMPOSITE_CURSOR");
        assert!(super::composite_cursor_enabled("recording"));
        assert!(super::composite_cursor_enabled("user_preferences"));
        // Empty env value = kill-switch for every table (the rollback path).
        std::env::set_var("LUMEN_SYNC_COMPOSITE_CURSOR", "");
        assert!(!super::composite_cursor_enabled("recording"));
        // Partial list scopes per-table.
        std::env::set_var("LUMEN_SYNC_COMPOSITE_CURSOR", "recording");
        assert!(super::composite_cursor_enabled("recording"));
        assert!(!super::composite_cursor_enabled("device"));
        std::env::remove_var("LUMEN_SYNC_COMPOSITE_CURSOR");
    }

    // ---- LUM-0086: heartbeat-gated remote tombstone purge -----------------

    const DAY_MS: i64 = 24 * 60 * 60 * 1000;

    fn hb(last_seen_at: i64) -> super::DeviceHeartbeat {
        super::DeviceHeartbeat { last_seen_at }
    }

    #[test]
    fn tombstone_purge_flag_defaults_off_and_parses_truthy() {
        assert!(!super::tombstone_purge_flag_enabled(None));
        assert!(!super::tombstone_purge_flag_enabled(Some("")));
        assert!(!super::tombstone_purge_flag_enabled(Some("   ")));
        assert!(!super::tombstone_purge_flag_enabled(Some("0")));
        assert!(!super::tombstone_purge_flag_enabled(Some("false")));
        assert!(!super::tombstone_purge_flag_enabled(Some("FALSE")));
        assert!(super::tombstone_purge_flag_enabled(Some("1")));
        assert!(super::tombstone_purge_flag_enabled(Some("true")));
        assert!(super::tombstone_purge_flag_enabled(Some("on")));
    }

    #[test]
    fn tombstone_purge_enabled_reads_env_default_off() {
        let _g = env_lock();
        std::env::remove_var("LUMEN_SYNC_TOMBSTONE_PURGE");
        assert!(!super::tombstone_purge_enabled());
        std::env::set_var("LUMEN_SYNC_TOMBSTONE_PURGE", "1");
        assert!(super::tombstone_purge_enabled());
        std::env::remove_var("LUMEN_SYNC_TOMBSTONE_PURGE");
    }

    #[test]
    fn tombstone_blocked_while_active_device_predates_delete() {
        // Design test #5 / AC regression: a device active within the 30-day window
        // but last seen BEFORE the delete has not observed it — must block the purge,
        // else it would resurrect the row on that device's next pull.
        let deleted_at = 1_000_000_000;
        let devices = [hb(deleted_at - 5 * DAY_MS)];
        let now = deleted_at + DAY_MS; // well under the 90-day TTL
        assert!(!super::tombstone_purge_decision(deleted_at, &devices, now));
    }

    #[test]
    fn tombstone_purges_when_all_active_devices_seen_after_delete() {
        let deleted_at = 1_000_000_000;
        let devices = [hb(deleted_at + 60 * 60 * 1000), hb(deleted_at + 2 * DAY_MS)];
        let now = deleted_at + 3 * DAY_MS;
        assert!(super::tombstone_purge_decision(deleted_at, &devices, now));
    }

    #[test]
    fn tombstone_ttl_forces_purge_despite_stale_device() {
        // A device that predates the delete would normally block, but the 90-day TTL
        // wins unconditionally for abandoned/never-returning devices.
        let deleted_at = 1_000_000_000;
        let devices = [hb(deleted_at - DAY_MS)];
        let now = deleted_at + 91 * DAY_MS;
        assert!(super::tombstone_purge_decision(deleted_at, &devices, now));
    }

    #[test]
    fn tombstone_ignores_devices_abandoned_before_window() {
        // A device last seen > 30 days before the delete is abandoned and never blocks.
        let deleted_at = 1_000_000_000;
        let devices = [hb(deleted_at - 40 * DAY_MS)];
        let now = deleted_at + DAY_MS;
        assert!(super::tombstone_purge_decision(deleted_at, &devices, now));
    }

    #[test]
    fn tombstone_no_devices_purges_vacuously() {
        let deleted_at = 1_000_000_000;
        let now = deleted_at + DAY_MS;
        assert!(super::tombstone_purge_decision(deleted_at, &[], now));
    }

    #[test]
    fn tombstone_heartbeat_equal_to_delete_still_blocks() {
        // Strict `>`: a heartbeat exactly at the delete instant has not observed it.
        let deleted_at = 1_000_000_000;
        let devices = [hb(deleted_at)];
        let now = deleted_at + DAY_MS;
        assert!(!super::tombstone_purge_decision(deleted_at, &devices, now));
    }

    #[test]
    fn tombstone_one_stale_active_device_blocks_the_batch() {
        // Mixed: one synced past, one active-but-not-synced ⇒ blocked.
        let deleted_at = 1_000_000_000;
        let devices = [hb(deleted_at + DAY_MS), hb(deleted_at - DAY_MS)];
        let now = deleted_at + 2 * DAY_MS;
        assert!(!super::tombstone_purge_decision(deleted_at, &devices, now));
    }

    #[test]
    fn tombstone_synced_device_plus_abandoned_device_purges() {
        // Mixed: one synced past, one abandoned (outside window, ignored) ⇒ purge.
        let deleted_at = 1_000_000_000;
        let devices = [hb(deleted_at + DAY_MS), hb(deleted_at - 40 * DAY_MS)];
        let now = deleted_at + 2 * DAY_MS;
        assert!(super::tombstone_purge_decision(deleted_at, &devices, now));
    }

    fn turso_tables_with_column(column: &str) -> Vec<String> {
        let mut out = Vec::new();
        for block in crate::sync::turso_bootstrap::TURSO_SCHEMA
            .split("CREATE TABLE IF NOT EXISTS ")
            .skip(1)
        {
            let name = block.split('(').next().unwrap_or("").trim();
            let body = block.split(");").next().unwrap_or("");
            let has = body
                .lines()
                .map(str::trim)
                .any(|line| line.starts_with(column) && line.len() > column.len());
            if has {
                out.push(name.to_string());
            }
        }
        out.sort();
        out
    }

    /// Schema-drift tripwire (LUM-0116): every remote table keyed by
    /// `meeting_id`/`summary_id` must be in the subtree-delete lists. This is
    /// exactly how `session_chat_message` and `private_notes_document`
    /// previously leaked — added to `TURSO_SCHEMA` but never to
    /// `delete_meeting_scope_remote`.
    #[test]
    fn every_meeting_scoped_remote_table_is_covered_by_the_subtree_delete() {
        let mut meeting_scoped = turso_tables_with_column("meeting_id");
        meeting_scoped.retain(|t| t != "meeting");
        let mut expected: Vec<String> = super::MEETING_SCOPED_REMOTE_TABLES
            .iter()
            .map(|t| t.to_string())
            .collect();
        expected.sort();
        assert_eq!(
            meeting_scoped, expected,
            "a meeting-scoped remote table is not covered by delete_meeting_scope_remote — update MEETING_SCOPED_REMOTE_TABLES"
        );

        let summary_scoped = turso_tables_with_column("summary_id");
        let mut expected: Vec<String> = super::SUMMARY_SCOPED_REMOTE_TABLES
            .iter()
            .map(|t| t.to_string())
            .collect();
        expected.sort();
        assert_eq!(
            summary_scoped, expected,
            "a summary-scoped remote table is not covered by delete_meeting_scope_remote — update SUMMARY_SCOPED_REMOTE_TABLES"
        );
    }

    /// The non-meeting purge builds SQL from `NON_MEETING_TOMBSTONE_TABLES`;
    /// each entry must exist in `TURSO_SCHEMA` with its stated primary key, a
    /// `deleted_at` tombstone column, and the `user_id` column the scoping
    /// predicate relies on.
    #[test]
    fn non_meeting_tombstone_tables_exist_with_pk_scope_and_deleted_at() {
        for (table, pk) in super::NON_MEETING_TOMBSTONE_TABLES {
            let block = crate::sync::turso_bootstrap::TURSO_SCHEMA
                .split("CREATE TABLE IF NOT EXISTS ")
                .skip(1)
                .find(|b| b.split('(').next().unwrap_or("").trim() == *table)
                .unwrap_or_else(|| panic!("{table} missing from TURSO_SCHEMA"));
            let body = block.split(");").next().unwrap_or("");
            for column in [*pk, "deleted_at", "user_id"] {
                assert!(
                    body.lines()
                        .map(str::trim)
                        .any(|line| line.starts_with(column) && line.len() > column.len()),
                    "{table} lacks required column {column}"
                );
            }
        }
    }

    #[test]
    fn tombstone_ttl_boundary_is_inclusive() {
        let deleted_at = 1_000_000_000;
        let devices = [hb(deleted_at - DAY_MS)]; // would block if not for the TTL
                                                 // Exactly 90 days ⇒ purge (>=).
        let at_ttl = deleted_at + super::TOMBSTONE_PURGE_TTL_MS;
        assert!(super::tombstone_purge_decision(
            deleted_at, &devices, at_ttl
        ));
        // One ms under 90 days ⇒ still blocked by the stale device.
        let under_ttl = deleted_at + super::TOMBSTONE_PURGE_TTL_MS - 1;
        assert!(!super::tombstone_purge_decision(
            deleted_at, &devices, under_ttl
        ));
    }

    #[test]
    fn prefers_lumen_cloud_sync_auth_token_over_supabase_access_jwt() {
        let _g = env_lock();
        let _session = supabase_auth::test_session_guard();
        supabase_auth::test_reset_session_and_disk();
        std::env::set_var("LUMEN_CLOUD_SYNC_URL", "libsql://example.turso.io");
        std::env::set_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "turso-cli-token");
        supabase_auth::test_seed_session_with_access_token("supabase-access-jwt");
        let (_, token) = remote_credentials().expect("remote_credentials");
        assert_eq!(token, "turso-cli-token");
        std::env::remove_var("LUMEN_CLOUD_SYNC_URL");
        std::env::remove_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN");
        std::env::remove_var("LUMEN_CLOUD_SYNC_HEADLESS");
        supabase_auth::test_reset_session_and_disk();
    }

    #[test]
    fn env_token_without_signin_requires_headless_flag() {
        let _g = env_lock();
        let _session = supabase_auth::test_session_guard();
        supabase_auth::test_reset_session_and_disk();
        std::env::set_var("LUMEN_CLOUD_SYNC_URL", "libsql://example.turso.io");
        std::env::set_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "turso-cli-token");
        std::env::remove_var("LUMEN_CLOUD_SYNC_HEADLESS");
        assert!(
            remote_credentials().is_none(),
            "platform token alone must not enable remote sync without LUMEN_CLOUD_SYNC_HEADLESS=1"
        );
        std::env::set_var("LUMEN_CLOUD_SYNC_HEADLESS", "1");
        let (_, token) = remote_credentials().expect("remote_credentials with headless");
        assert_eq!(token, "turso-cli-token");
        std::env::remove_var("LUMEN_CLOUD_SYNC_URL");
        std::env::remove_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN");
        std::env::remove_var("LUMEN_CLOUD_SYNC_HEADLESS");
        supabase_auth::test_reset_session_and_disk();
    }

    #[test]
    fn falls_back_to_supabase_when_env_token_missing() {
        let _g = env_lock();
        let _session = supabase_auth::test_session_guard();
        supabase_auth::test_reset_session_and_disk();
        std::env::set_var("LUMEN_CLOUD_SYNC_URL", "libsql://example.turso.io");
        supabase_auth::test_seed_session_with_access_token("only-supabase-jwt");
        let (_, token) = remote_credentials().expect("remote_credentials");
        assert_eq!(token, "only-supabase-jwt");
        std::env::remove_var("LUMEN_CLOUD_SYNC_URL");
        supabase_auth::test_reset_session_and_disk();
    }

    #[test]
    fn isolated_debug_replay_never_exposes_remote_credentials() {
        let _g = env_lock();
        let _session = supabase_auth::test_session_guard();
        supabase_auth::test_reset_session_and_disk();
        std::env::set_var("LUMEN_CLOUD_SYNC_URL", "libsql://example.turso.io");
        std::env::set_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "turso-cli-token");
        std::env::set_var("LUMEN_CLOUD_SYNC_HEADLESS", "1");
        std::env::set_var("LUMEN_TEST_REPLAY", "1");
        std::env::set_var("LUMEN_TEST_DATA_DIR", "/tmp/lumen-live-replay-test");
        std::env::set_var("LUMEN_TEST_API_TOKEN", "test-control-plane-token");
        std::env::set_var(
            "LUMEN_TEST_API_USER_ID",
            "00000000-0000-0000-0000-000000000001",
        );

        assert!(
            remote_credentials().is_none(),
            "an isolated replay must be unable to connect to Turso even when a sync token exists"
        );

        std::env::remove_var("LUMEN_CLOUD_SYNC_URL");
        std::env::remove_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN");
        std::env::remove_var("LUMEN_CLOUD_SYNC_HEADLESS");
        std::env::remove_var("LUMEN_TEST_REPLAY");
        std::env::remove_var("LUMEN_TEST_DATA_DIR");
        std::env::remove_var("LUMEN_TEST_API_TOKEN");
        std::env::remove_var("LUMEN_TEST_API_USER_ID");
        supabase_auth::test_reset_session_and_disk();
    }

    #[test]
    fn uses_env_token_flag_trims_empty() {
        let _g = env_lock();
        std::env::set_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "not-empty");
        assert!(super::uses_env_token_as_turso_bearer());
        std::env::set_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "   ");
        assert!(!super::uses_env_token_as_turso_bearer());
        std::env::remove_var("LUMEN_CLOUD_SYNC_AUTH_TOKEN");
        assert!(!super::uses_env_token_as_turso_bearer());
    }

    #[test]
    fn summary_pull_watermarks_use_parent_created_floor() {
        let sec = crate::sync::SummarySectionPushRow {
            id: "a".into(),
            summary_id: "b".into(),
            summary_created_at: 42,
            position: 0,
            title: String::new(),
            content: String::new(),
            speakers_json: None,
            anchor_time_s: None,
            transcript_context: None,
            end_time_s: None,
            original_content: None,
            manually_edited_at: None,
            user_id: None,
            updated_at: None,
            deleted_at: None,
        };
        assert_eq!(super::summary_section_pull_watermark(&sec), 42);
        let mut sec2 = sec.clone();
        sec2.updated_at = Some(99);
        assert_eq!(super::summary_section_pull_watermark(&sec2), 99);
    }
}

#[cfg(test)]
mod meeting_pull_bounds_tests {
    use super::{changed_meetings_pull_sql, meeting_by_id_pull_sql};

    #[test]
    fn every_remote_meeting_fetch_projects_title_before_row_decode() {
        for sql in [changed_meetings_pull_sql(), meeting_by_id_pull_sql()] {
            assert!(
                sql.contains("SELECT id, substr(title, 1, 160) AS title, status"),
                "remote title must be bounded in SQL before libsql decodes the row: {sql}"
            );
            assert!(!sql.contains("SELECT id, title, status"));
        }
    }
}

#[cfg(test)]
mod legacy_dropped_tables_tests {
    use super::LEGACY_DROPPED_REMOTE_TABLES;

    #[test]
    fn includes_summary_document_blob_table() {
        assert!(LEGACY_DROPPED_REMOTE_TABLES.contains(&"summary_document"));
    }
}

#[cfg(test)]
mod orphan_scan_tests {
    //! Pure dispatch-table tests for [`classify_sqlite_master_row`]. The async
    //! `heal_remote_orphans_for_dropped_table` itself needs a live libsql
    //! connection so isn't exercised here, but every branch of the
    //! categorisation logic — which is the part that historically missed FK
    //! references on regular tables — is covered.

    use super::{classify_sqlite_master_row, OrphanRowPlan, OrphanScanResult};

    #[test]
    fn trigger_is_dropped() {
        let plan = classify_sqlite_master_row(
            "trigger",
            "trg_propagate_to_transcript_segment",
            "CREATE TRIGGER trg_propagate_to_transcript_segment \
             AFTER INSERT ON meeting BEGIN \
                 INSERT INTO transcript_segment(meeting_id) VALUES (NEW.id); \
             END",
        );
        assert_eq!(
            plan,
            OrphanRowPlan::Drop {
                kind: "TRIGGER",
                name: "trg_propagate_to_transcript_segment".into()
            }
        );
    }

    #[test]
    fn view_is_dropped() {
        let plan = classify_sqlite_master_row(
            "view",
            "v_segment_counts",
            "CREATE VIEW v_segment_counts AS SELECT meeting_id, COUNT(*) FROM transcript_segment GROUP BY 1",
        );
        assert_eq!(
            plan,
            OrphanRowPlan::Drop {
                kind: "VIEW",
                name: "v_segment_counts".into()
            }
        );
    }

    #[test]
    fn index_is_dropped() {
        let plan = classify_sqlite_master_row(
            "index",
            "idx_transcript_segment_meeting",
            "CREATE INDEX idx_transcript_segment_meeting ON transcript_segment(meeting_id)",
        );
        assert_eq!(
            plan,
            OrphanRowPlan::Drop {
                kind: "INDEX",
                name: "idx_transcript_segment_meeting".into()
            }
        );
    }

    #[test]
    fn virtual_table_is_dropped() {
        // FTS5 contentless table tied to the dropped `transcript_segment`. Safe to
        // auto-drop — its content table is gone, so it's already non-functional.
        let plan = classify_sqlite_master_row(
            "table",
            "transcript_segment_fts",
            "CREATE VIRTUAL TABLE transcript_segment_fts USING fts5(\
                content='transcript_segment', text)",
        );
        assert_eq!(
            plan,
            OrphanRowPlan::Drop {
                kind: "TABLE",
                name: "transcript_segment_fts".into()
            }
        );
    }

    #[test]
    fn virtual_table_detection_is_case_insensitive() {
        // libsql / SQLite preserve the original casing in `sql`. Some older
        // builds wrote `CREATE Virtual Table …` (mixed-case keywords); the
        // detector must not miss those.
        let plan = classify_sqlite_master_row(
            "table",
            "transcript_segment_fts",
            "create Virtual TABLE transcript_segment_fts USING fts5(content='transcript_segment')",
        );
        assert!(matches!(plan, OrphanRowPlan::Drop { kind: "TABLE", .. }));
    }

    #[test]
    fn regular_table_with_fk_is_stuck_not_dropped() {
        // The historic failure case: `private_note` was created with an FK to
        // `transcript_segment` from a pre-brief-0015 baseline. Cleanup dropped
        // `transcript_segment` itself but the FK constraint on `private_note`
        // tombstoned the table name, and subsequent meeting upserts fail with
        // `no such table: transcript_segment`. Auto-drop is NOT safe — we'd lose
        // user data. Surface as a stuck reference instead so the diagnostic
        // names the offender precisely.
        let plan = classify_sqlite_master_row(
            "table",
            "private_note",
            "CREATE TABLE private_note (\
                id TEXT PRIMARY KEY, \
                meeting_id TEXT NOT NULL REFERENCES meeting(id), \
                transcript_segment_id TEXT REFERENCES transcript_segment(id), \
                text TEXT NOT NULL, \
                created_at INTEGER NOT NULL\
            )",
        );
        assert_eq!(
            plan,
            OrphanRowPlan::Stuck {
                label: "table `private_note`".into()
            }
        );
    }

    #[test]
    fn unknown_type_is_surfaced_not_dropped() {
        // Future-proof: if libsql ever adds a new `type` (e.g., a typed pragma
        // entry), we surface its name rather than guessing at a DROP statement
        // that might be wrong.
        let plan = classify_sqlite_master_row(
            "tablespace",
            "weird_thing",
            "CREATE TABLESPACE weird_thing REFERENCING transcript_segment",
        );
        assert_eq!(
            plan,
            OrphanRowPlan::Stuck {
                label: "tablespace `weird_thing`".into()
            }
        );
    }

    #[test]
    fn type_string_is_case_insensitive() {
        // SQLite reliably emits lowercase `type` ("trigger" / "view" / "index" /
        // "table"), but a defensive title-case match protects against libsql
        // versions that normalise the column differently.
        assert!(matches!(
            classify_sqlite_master_row("Trigger", "x", "CREATE TRIGGER x …"),
            OrphanRowPlan::Drop {
                kind: "TRIGGER",
                ..
            }
        ));
        assert!(matches!(
            classify_sqlite_master_row("TABLE", "y", "CREATE VIRTUAL TABLE y USING fts5(…)"),
            OrphanRowPlan::Drop { kind: "TABLE", .. }
        ));
    }

    #[test]
    fn orphan_scan_result_default_is_empty() {
        let r = OrphanScanResult::default();
        assert!(r.dropped.is_empty());
        assert!(r.stuck_references.is_empty());
    }
}

#[cfg(test)]
mod occ_guard_tests {
    use super::{
        occ_guard_table_in_allowlist, SUMMARY_CUSTOM_TEMPLATE_OCC_INSERT_SQL,
        SUMMARY_CUSTOM_TEMPLATE_OCC_UPDATE_SQL, VOICEPRINT_ESCROW_DELETE_SQL,
        VOICE_PROFILE_CIPHERTEXT_UPDATE_SQL, VOICE_PROFILE_IDENTIFIER_WIPE_SQL,
        VOICE_PROFILE_IDENT_OCC_INSERT_SQL, VOICE_PROFILE_IDENT_OCC_UPDATE_SQL,
        VOICE_PROFILE_OCC_INSERT_SQL, VOICE_PROFILE_OCC_UPDATE_SQL,
        VOICE_PROFILE_TOMBSTONE_ONLY_SQL, VOICE_PROFILE_WIPE_CIPHERTEXT_SQL,
    };
    use crate::sync::UpsertOutcome;
    use rusqlite::{params, Connection};

    #[test]
    fn occ_guard_allowlist_matches_name_wildcards_and_ignores_blanks() {
        assert!(occ_guard_table_in_allowlist(
            "voice_profile",
            "voice_profile"
        ));
        assert!(occ_guard_table_in_allowlist(
            " voice_profile , summary ",
            "summary"
        ));
        assert!(occ_guard_table_in_allowlist(
            "VOICE_PROFILE",
            "voice_profile"
        ));
        assert!(occ_guard_table_in_allowlist("*", "anything"));
        assert!(occ_guard_table_in_allowlist("all", "voice_profile"));
        // non-members + empty/blank entries never match (default-OFF safety)
        assert!(!occ_guard_table_in_allowlist("summary", "voice_profile"));
        assert!(!occ_guard_table_in_allowlist("", "voice_profile"));
        assert!(!occ_guard_table_in_allowlist("  ,  ", "voice_profile"));
        assert!(!occ_guard_table_in_allowlist(
            "voice_profile",
            "voice_profile_identifier"
        ));
    }

    // libSQL's local backend can't run in-process here (its bundled SQLite fights rusqlite's
    // over the global `sqlite3_config` threading mode), so these regression tests drive the
    // SAME guarded SQL constants the production upsert functions execute (`VOICE_PROFILE_OCC_*`)
    // through rusqlite, mirroring the fns' update-then-insert-else-conflict control flow. This
    // validates the OCC semantics that matter — a stale/older push is rejected, a newer one
    // wins — against a real SQLite engine with identical statements.
    fn guarded_upsert_profile(
        conn: &Connection,
        id: &str,
        name: &str,
        row_version: i64,
        deleted_at: Option<i64>,
    ) -> UpsertOutcome {
        let updated = conn
            .execute(
                VOICE_PROFILE_OCC_UPDATE_SQL,
                params![
                    name,
                    1_i64,
                    "u1",
                    row_version * 10,
                    deleted_at,
                    row_version,
                    id,
                    row_version
                ],
            )
            .unwrap();
        if updated > 0 {
            return UpsertOutcome::Applied;
        }
        let inserted = conn
            .execute(
                VOICE_PROFILE_OCC_INSERT_SQL,
                params![
                    id,
                    name,
                    1_i64,
                    "u1",
                    row_version * 10,
                    deleted_at,
                    row_version
                ],
            )
            .unwrap();
        if inserted > 0 {
            UpsertOutcome::Applied
        } else {
            UpsertOutcome::Conflict
        }
    }

    /// LUM-0078 (/cso review): the base OCC statements never mention the
    /// biometric columns — a sibling device's plain row push cannot clobber
    /// uploaded ciphertext — and the separate deliberate statement writes it.
    #[test]
    fn ciphertext_travels_only_via_the_deliberate_statement() {
        let conn = profile_conn();
        conn.execute_batch(
            "ALTER TABLE voice_profile ADD COLUMN encrypted_acoustic_embedding BLOB; \
             ALTER TABLE voice_profile ADD COLUMN dek_key_id TEXT; \
             ALTER TABLE voice_profile ADD COLUMN acoustic_embedding_model TEXT;",
        )
        .unwrap();
        for sql in [VOICE_PROFILE_OCC_UPDATE_SQL, VOICE_PROFILE_OCC_INSERT_SQL] {
            assert!(
                !sql.contains("encrypted_acoustic_embedding"),
                "base OCC statements must not touch biometric columns"
            );
        }

        assert_eq!(
            guarded_upsert_profile(&conn, "p1", "Me", 1, None),
            UpsertOutcome::Applied
        );
        conn.execute(
            VOICE_PROFILE_CIPHERTEXT_UPDATE_SQL,
            params![vec![7u8, 7, 7], "dek-1", "resnet34-lm", "p1"],
        )
        .unwrap();
        // A later plain-row push (rename from a non-consented sibling device)
        // leaves the uploaded ciphertext intact.
        assert_eq!(
            guarded_upsert_profile(&conn, "p1", "Renamed", 2, None),
            UpsertOutcome::Applied
        );
        let (blob, dek): (Option<Vec<u8>>, Option<String>) = conn
            .query_row(
                "SELECT encrypted_acoustic_embedding, dek_key_id FROM voice_profile WHERE id='p1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(blob.as_deref(), Some(&[7u8, 7, 7][..]));
        assert_eq!(dek.as_deref(), Some("dek-1"));
    }

    /// LUM-0122: the wipe statements clear ONLY the target user's ciphertext
    /// (and the escrow row), leaving other users' rows and non-biometric
    /// columns untouched.
    #[test]
    fn withdrawal_wipe_clears_only_the_users_ciphertext_and_escrow() {
        let conn = profile_conn();
        conn.execute_batch(
            "ALTER TABLE voice_profile ADD COLUMN encrypted_acoustic_embedding BLOB; \
             ALTER TABLE voice_profile ADD COLUMN dek_key_id TEXT; \
             ALTER TABLE voice_profile ADD COLUMN acoustic_embedding_model TEXT; \
             CREATE TABLE voiceprint_key_escrow (user_id TEXT PRIMARY KEY, escrow_blob BLOB NOT NULL, \
               dek_key_id TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER, \
               deleted_at INTEGER, row_version INTEGER NOT NULL DEFAULT 1); \
             INSERT INTO voice_profile (id, name, created_at, user_id, row_version, \
               encrypted_acoustic_embedding, dek_key_id, acoustic_embedding_model) \
               VALUES ('p1', 'Me', 1, 'u1', 1, x'0102', 'dek-1', 'resnet34-lm'); \
             INSERT INTO voice_profile (id, name, created_at, user_id, row_version, \
               encrypted_acoustic_embedding, dek_key_id, acoustic_embedding_model) \
               VALUES ('p2', 'Other', 1, 'u2', 1, x'0304', 'dek-2', 'resnet34-lm'); \
             INSERT INTO voiceprint_key_escrow (user_id, escrow_blob, dek_key_id, created_at) \
               VALUES ('u1', x'AA', 'dek-1', 1), ('u2', x'BB', 'dek-2', 1);",
        )
        .unwrap();
        conn.execute(VOICE_PROFILE_WIPE_CIPHERTEXT_SQL, params!["u1"])
            .unwrap();
        conn.execute(VOICEPRINT_ESCROW_DELETE_SQL, params!["u1"])
            .unwrap();

        let (p1_blob, p1_name): (Option<Vec<u8>>, String) = conn
            .query_row(
                "SELECT encrypted_acoustic_embedding, name FROM voice_profile WHERE id='p1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(p1_blob.is_none(), "u1 ciphertext wiped");
        assert_eq!(p1_name, "Me", "non-biometric columns untouched");
        let p2_blob: Option<Vec<u8>> = conn
            .query_row(
                "SELECT encrypted_acoustic_embedding FROM voice_profile WHERE id='p2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(p2_blob.is_some(), "another user's ciphertext untouched");
        let escrows: i64 = conn
            .query_row("SELECT COUNT(*) FROM voiceprint_key_escrow", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(escrows, 1, "only u1's escrow deleted");
    }

    /// LUM-0155 — THE BLOCKER-2 REGRESSION TEST. Fails on the pre-fix tree:
    /// `wipe_voiceprint_remote` ran exactly two statements, neither of which
    /// touched `voice_profile_identifier`, so grant-then-withdraw left the
    /// plaintext vendor speaker prints on the server permanently. A consent you
    /// cannot take the data back from is a disclosure, not a consent.
    ///
    /// Exercises the production SQL constant itself (same no-drift discipline
    /// as the sibling wipe test) — not a mock of the statement.
    #[test]
    fn withdrawal_wipe_deletes_the_users_plaintext_vendor_prints() {
        let conn = profile_conn();
        conn.execute_batch(
            "CREATE TABLE voice_profile_identifier (id TEXT PRIMARY KEY, voice_profile_id TEXT NOT NULL, \
               vendor TEXT NOT NULL, identifier TEXT NOT NULL, created_at INTEGER NOT NULL, \
               user_id TEXT, updated_at INTEGER, deleted_at INTEGER, row_version INTEGER NOT NULL DEFAULT 1); \
             INSERT INTO voice_profile (id, name, created_at, user_id, row_version) VALUES \
               ('p1', 'Me', 1, 'u1', 1), ('p2', 'Other', 1, 'u2', 1), ('p3', 'Legacy', 1, 'u1', 1); \
             INSERT INTO voice_profile_identifier (id, voice_profile_id, vendor, identifier, created_at, user_id) VALUES \
               ('i1', 'p1', 'speechmatics', 'print-stamped', 1, 'u1'), \
               ('i3', 'p3', 'speechmatics', 'print-unstamped', 1, NULL), \
               ('i2', 'p2', 'speechmatics', 'print-other-user', 1, 'u2');",
        )
        .unwrap();

        // BEFORE: the wipe was exactly these two statements. Run them and show
        // the plaintext prints are still there — this is the defect, executed.
        conn.execute_batch(
            "CREATE TABLE voiceprint_key_escrow (user_id TEXT PRIMARY KEY, escrow_blob BLOB NOT NULL, \
               dek_key_id TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER, \
               deleted_at INTEGER, row_version INTEGER NOT NULL DEFAULT 1); \
             ALTER TABLE voice_profile ADD COLUMN encrypted_acoustic_embedding BLOB; \
             ALTER TABLE voice_profile ADD COLUMN dek_key_id TEXT; \
             ALTER TABLE voice_profile ADD COLUMN acoustic_embedding_model TEXT;",
        )
        .unwrap();
        conn.execute(VOICE_PROFILE_WIPE_CIPHERTEXT_SQL, params!["u1"])
            .unwrap();
        conn.execute(VOICEPRINT_ESCROW_DELETE_SQL, params!["u1"])
            .unwrap();
        let survived_the_old_wipe: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM voice_profile_identifier WHERE user_id = 'u1' \
                 OR voice_profile_id IN (SELECT id FROM voice_profile WHERE user_id = 'u1')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            survived_the_old_wipe, 2,
            "pre-fix: withdrawal left both of the user's plaintext prints on the server"
        );

        // AFTER: the third leg erases them.
        let deleted = conn
            .execute(VOICE_PROFILE_IDENTIFIER_WIPE_SQL, params!["u1"])
            .unwrap();

        // Both of u1's prints go: the stamped one AND the one written before
        // the user stamp existed (reached via its parent profile).
        assert_eq!(deleted, 2, "stamped and unstamped rows both erased");
        let survivors: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT id FROM voice_profile_identifier ORDER BY id")
                .unwrap();
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            rows
        };
        assert_eq!(
            survivors,
            vec!["i2".to_string()],
            "another user's prints must not be collateral damage"
        );
        // Hard delete, not a tombstone: a tombstoned row would retain the
        // `identifier` value, which is the whole thing being erased.
        let remaining_values: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM voice_profile_identifier WHERE identifier LIKE 'print-stamped%' \
                 OR identifier LIKE 'print-unstamped%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(remaining_values, 0, "no print value survives the wipe");
    }

    /// LUM-0155 — THE BLOCKER-3 REGRESSION TEST. Fails on the pre-fix tree,
    /// where an out-of-scope tombstone went through `VOICE_PROFILE_OCC_UPDATE_SQL`
    /// (which SETs `name`) and `VOICE_PROFILE_OCC_INSERT_SQL` (which CREATES the
    /// row, name and all).
    ///
    /// The tombstone-only statement must (a) never write `name`, and (b) never
    /// insert — a profile the server has never seen must not be created by its
    /// own deletion.
    #[test]
    fn out_of_scope_tombstone_propagates_without_disclosing_the_name() {
        let conn = profile_conn();
        conn.execute(
            "INSERT INTO voice_profile (id, name, created_at, user_id, updated_at, row_version) \
             VALUES ('p1', 'Alice', 1, 'u1', 10, 1)",
            [],
        )
        .unwrap();

        // BEFORE: an out-of-scope tombstone went through the ordinary OCC
        // update, which SETs `name` — so deleting a colleague's profile
        // disclosed (or re-disclosed) their name. Executed here as the defect.
        conn.execute(
            VOICE_PROFILE_OCC_UPDATE_SQL,
            params![
                "Alice Renamed",
                1_i64,
                "u1",
                15_i64,
                999_i64,
                2_i64,
                "p1",
                2_i64
            ],
        )
        .unwrap();
        let leaked: String = conn
            .query_row("SELECT name FROM voice_profile WHERE id='p1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            leaked, "Alice Renamed",
            "pre-fix: the tombstone path wrote the display name to the server"
        );
        // Reset for the AFTER half.
        conn.execute(
            "UPDATE voice_profile SET name='Alice', deleted_at=NULL, row_version=1, updated_at=10 \
             WHERE id='p1'",
            [],
        )
        .unwrap();

        // AFTER (a): deletion propagates; the remote name is left exactly as it
        // was, even though the local row was renamed before deletion.
        let n = conn
            .execute(
                VOICE_PROFILE_TOMBSTONE_ONLY_SQL,
                params![20_i64, 999_i64, 2_i64, "p1", 2_i64],
            )
            .unwrap();
        assert_eq!(n, 1);
        let (name, deleted_at): (String, Option<i64>) = conn
            .query_row(
                "SELECT name, deleted_at FROM voice_profile WHERE id='p1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(deleted_at, Some(999), "deletion propagated");
        assert_eq!(
            name, "Alice",
            "the tombstone statement must not write the name column at all"
        );

        // (b) A profile the server never held is NOT created by its tombstone.
        let n = conn
            .execute(
                VOICE_PROFILE_TOMBSTONE_ONLY_SQL,
                params![20_i64, 999_i64, 2_i64, "never-pushed", 2_i64],
            )
            .unwrap();
        assert_eq!(n, 0, "no row matched");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM voice_profile WHERE id='never-pushed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0, "a tombstone must never INSERT a new remote row");

        // (c) OCC still holds: a stale device cannot roll the row backwards.
        let n = conn
            .execute(
                VOICE_PROFILE_TOMBSTONE_ONLY_SQL,
                params![5_i64, 111_i64, 1_i64, "p1", 1_i64],
            )
            .unwrap();
        assert_eq!(n, 0, "stale row_version rejected");
    }

    fn template_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE summary_custom_template (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, \
             name TEXT NOT NULL, icon TEXT NOT NULL, created_by TEXT NOT NULL, \
             session_context TEXT NOT NULL, instructions TEXT NOT NULL, \
             sections_json TEXT NOT NULL, position INTEGER NOT NULL, updated_at INTEGER NOT NULL, \
             deleted_at INTEGER, row_version INTEGER NOT NULL DEFAULT 1);",
        )
        .unwrap();
        conn
    }

    fn guarded_upsert_template(
        conn: &Connection,
        id: &str,
        name: &str,
        row_version: i64,
        deleted_at: Option<i64>,
    ) -> UpsertOutcome {
        let updated = conn
            .execute(
                SUMMARY_CUSTOM_TEMPLATE_OCC_UPDATE_SQL,
                params![
                    "u1",
                    name,
                    "✨",
                    "user",
                    "ctx",
                    "instr",
                    "[]",
                    0_i64,
                    row_version * 10,
                    deleted_at,
                    row_version,
                    id,
                    row_version
                ],
            )
            .unwrap();
        if updated > 0 {
            return UpsertOutcome::Applied;
        }
        let inserted = conn
            .execute(
                SUMMARY_CUSTOM_TEMPLATE_OCC_INSERT_SQL,
                params![
                    id,
                    "u1",
                    name,
                    "✨",
                    "user",
                    "ctx",
                    "instr",
                    "[]",
                    0_i64,
                    row_version * 10,
                    deleted_at,
                    row_version
                ],
            )
            .unwrap();
        if inserted > 0 {
            UpsertOutcome::Applied
        } else {
            UpsertOutcome::Conflict
        }
    }

    /// LUM-0083: the template guard matches the voice pair's semantics —
    /// stale pushes (including over a newer tombstone) are rejected, newer
    /// wins, equal versions conflict, new rows insert.
    #[test]
    fn summary_custom_template_occ_guard_matrix() {
        let conn = template_conn();
        assert_eq!(
            guarded_upsert_template(&conn, "t1", "Standup", 1, None),
            UpsertOutcome::Applied,
            "new row inserts"
        );
        assert_eq!(
            guarded_upsert_template(&conn, "t1", "Standup v3", 3, None),
            UpsertOutcome::Applied,
            "newer wins"
        );
        assert_eq!(
            guarded_upsert_template(&conn, "t1", "stale rename", 2, None),
            UpsertOutcome::Conflict,
            "stale push rejected"
        );
        assert_eq!(
            guarded_upsert_template(&conn, "t1", "same-version", 3, None),
            UpsertOutcome::Conflict,
            "equal version conflicts (no silent last-writer)"
        );
        let name: String = conn
            .query_row(
                "SELECT name FROM summary_custom_template WHERE id='t1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(name, "Standup v3");

        // Delete-resurrection: a newer tombstone survives a stale live push.
        assert_eq!(
            guarded_upsert_template(&conn, "t1", "Standup v5", 5, Some(999)),
            UpsertOutcome::Applied
        );
        assert_eq!(
            guarded_upsert_template(&conn, "t1", "resurrect attempt", 4, None),
            UpsertOutcome::Conflict
        );
        let deleted: Option<i64> = conn
            .query_row(
                "SELECT deleted_at FROM summary_custom_template WHERE id='t1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(deleted, Some(999), "tombstone survives the stale push");
    }

    fn profile_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE voice_profile (id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at INTEGER NOT NULL, \
             user_id TEXT, updated_at INTEGER, deleted_at INTEGER, row_version INTEGER NOT NULL DEFAULT 1);",
        )
        .unwrap();
        conn
    }

    // The core LUM-0057 fix: a stale device holding a pre-delete copy must NOT resurrect a
    // newer tombstoned voiceprint.
    #[test]
    fn voice_profile_stale_push_over_tombstone_is_rejected() {
        let conn = profile_conn();
        conn.execute(
            "INSERT INTO voice_profile (id, name, created_at, user_id, updated_at, deleted_at, row_version) \
             VALUES ('p1', 'Ada', 1, 'u1', 50, 999, 5)",
            [],
        )
        .unwrap();

        let outcome = guarded_upsert_profile(&conn, "p1", "Resurrected", 3, None);
        assert_eq!(
            outcome,
            UpsertOutcome::Conflict,
            "stale push must be rejected"
        );

        let (rv, del, name): (i64, Option<i64>, String) = conn
            .query_row(
                "SELECT row_version, deleted_at, name FROM voice_profile WHERE id='p1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(rv, 5, "row_version unchanged");
        assert_eq!(del, Some(999), "tombstone survives");
        assert_eq!(name, "Ada", "name not clobbered");
    }

    #[test]
    fn voice_profile_newer_push_applies_and_new_inserts() {
        let conn = profile_conn();
        conn.execute(
            "INSERT INTO voice_profile (id, name, created_at, user_id, updated_at, deleted_at, row_version) \
             VALUES ('p1', 'Ada', 1, 'u1', 50, NULL, 5)",
            [],
        )
        .unwrap();

        assert_eq!(
            guarded_upsert_profile(&conn, "p1", "Ada Lovelace", 7, None),
            UpsertOutcome::Applied
        );
        let name: String = conn
            .query_row("SELECT name FROM voice_profile WHERE id='p1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(name, "Ada Lovelace");

        assert_eq!(
            guarded_upsert_profile(&conn, "p2", "Kai", 1, None),
            UpsertOutcome::Applied
        );
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM voice_profile", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }

    // Equal version is a conflict too (concurrent edit, neither strictly newer).
    #[test]
    fn voice_profile_equal_version_push_is_conflict() {
        let conn = profile_conn();
        conn.execute(
            "INSERT INTO voice_profile (id, name, created_at, user_id, updated_at, deleted_at, row_version) \
             VALUES ('p1', 'Ada', 1, 'u1', 50, NULL, 5)",
            [],
        )
        .unwrap();
        assert_eq!(
            guarded_upsert_profile(&conn, "p1", "Other", 5, None),
            UpsertOutcome::Conflict
        );
    }

    #[test]
    fn voice_profile_identifier_stale_push_over_tombstone_is_rejected() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE voice_profile_identifier (id TEXT PRIMARY KEY, voice_profile_id TEXT NOT NULL, \
             vendor TEXT NOT NULL, identifier TEXT NOT NULL, created_at INTEGER NOT NULL, user_id TEXT, \
             updated_at INTEGER, deleted_at INTEGER, row_version INTEGER NOT NULL DEFAULT 1, \
             UNIQUE(vendor, identifier));",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO voice_profile_identifier (id, voice_profile_id, vendor, identifier, created_at, \
             user_id, updated_at, deleted_at, row_version) \
             VALUES ('i1', 'p1', 'speechmatics', 'S1', 1, 'u1', 50, 999, 5)",
            [],
        )
        .unwrap();

        // stale push at row_version 3 over remote 5
        let updated = conn
            .execute(
                VOICE_PROFILE_IDENT_OCC_UPDATE_SQL,
                params![
                    "p1",
                    "speechmatics",
                    "S1",
                    1_i64,
                    "u1",
                    30_i64,
                    Option::<i64>::None,
                    3_i64,
                    "i1",
                    3_i64
                ],
            )
            .unwrap();
        assert_eq!(updated, 0, "stale UPDATE affects no rows");
        let inserted = conn
            .execute(
                VOICE_PROFILE_IDENT_OCC_INSERT_SQL,
                params![
                    "i1",
                    "p1",
                    "speechmatics",
                    "S1",
                    1_i64,
                    "u1",
                    30_i64,
                    Option::<i64>::None,
                    3_i64
                ],
            )
            .unwrap();
        assert_eq!(
            inserted, 0,
            "INSERT OR IGNORE ignores existing id → Conflict"
        );

        let del: Option<i64> = conn
            .query_row(
                "SELECT deleted_at FROM voice_profile_identifier WHERE id='i1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(del, Some(999), "identifier tombstone survives stale push");
    }

    // LUM-0082: the composite pull cursor must not skip rows sharing an
    // `updated_at` millisecond at a LIMIT boundary (audit F2). Drives the same
    // WHERE/ORDER shape the production voice_profile pull uses when the flag is on
    // (rusqlite == libsql/SQLite semantics), and contrasts it with the plain
    // `updated_at > ?1` cursor that skips.
    #[test]
    fn composite_cursor_does_not_skip_rows_tied_at_a_limit_boundary() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE voice_profile (id TEXT PRIMARY KEY, updated_at INTEGER, created_at INTEGER);\
             INSERT INTO voice_profile VALUES ('p1',100,100),('p2',100,100),('p3',100,100);",
        )
        .unwrap();

        let composite = "SELECT id FROM voice_profile \
             WHERE (COALESCE(updated_at, created_at) > ?1 \
                    OR (COALESCE(updated_at, created_at) = ?1 AND id > ?2)) \
             ORDER BY COALESCE(updated_at, created_at) ASC, id ASC LIMIT ?3";

        // Tick 1: from (since=0, last='') take LIMIT 2 → p1, p2 (all tied at 100).
        let mut st = conn.prepare(composite).unwrap();
        let tick1: Vec<String> = st
            .query_map(params![0i64, "", 2i64], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(tick1, vec!["p1", "p2"]);
        // Cursor advances to (updated_at=100, last_id='p2'). Tick 2 → p3, NOT skipped.
        let tick2: Vec<String> = st
            .query_map(params![100i64, "p2", 2i64], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            tick2,
            vec!["p3"],
            "composite cursor returns the tied row past the LIMIT"
        );

        // The plain `updated_at > 100` cursor permanently skips p3 (the F2 bug).
        let mut plain = conn
            .prepare(
                "SELECT id FROM voice_profile WHERE COALESCE(updated_at, created_at) > ?1 \
                 ORDER BY COALESCE(updated_at, created_at) ASC LIMIT ?2",
            )
            .unwrap();
        let plain_tick2: Vec<String> = plain
            .query_map(params![100i64, 2i64], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            plain_tick2.is_empty(),
            "plain cursor permanently skips the tied row (F2)"
        );
    }

    // ── LUM-0269: what actually lands in the remote transcript column ──────
    //
    // The rule these guard is one sentence: a transcript body is sealed before
    // it is bound, and the only thing that can produce a bind value is
    // `seal_body_for_wire`. LUM-0160 was filed because that was not true.

    /// Stand-in for the remote `transcript_document` table, matching the DDL in
    /// `turso_bootstrap`. Same technique the voice_profile tests above use: run
    /// the real SQL constant against local SQLite and inspect what it stored.
    fn transcript_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE transcript_document (meeting_id TEXT PRIMARY KEY, content BLOB NOT NULL, \
             content_size INTEGER NOT NULL DEFAULT 0, segment_count INTEGER NOT NULL DEFAULT 0, \
             doc_schema INTEGER NOT NULL DEFAULT 1, row_version INTEGER NOT NULL DEFAULT 1, \
             user_id TEXT, updated_at INTEGER, deleted_at INTEGER, created_at INTEGER NOT NULL, \
             model TEXT);",
        )
        .unwrap();
        conn
    }

    const CANARY: &str = "Wilhelmina Ashgrove-Petrov said the quarterly numbers were wrong";

    fn canary_body() -> Vec<u8> {
        let json = format!(r#"{{"schema":1,"segments":[{{"id":"s1","text":"{CANARY}"}}]}}"#);
        crate::db::document_codec::gzip_json_bytes(json.as_bytes()).unwrap()
    }

    #[test]
    fn a_sealed_body_stored_remotely_yields_no_canary_and_no_gzip_magic() {
        let conn = transcript_conn();
        let dek = crate::crypto::voiceprint::Dek::generate();
        let sealed =
            crate::crypto::transcript_seal::seal_transcript_body(&dek, "m-1", &canary_body())
                .unwrap();
        conn.execute(
            "INSERT INTO transcript_document (meeting_id, content, content_size, segment_count, \
             doc_schema, row_version, user_id, updated_at, deleted_at, created_at, model) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                "m-1",
                sealed,
                0_i64,
                1_i64,
                1_i64,
                1_i64,
                "u1",
                1_i64,
                None::<i64>,
                1_i64,
                None::<String>
            ],
        )
        .unwrap();

        let stored: Vec<u8> = conn
            .query_row(
                "SELECT content FROM transcript_document WHERE meeting_id='m-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();

        // The service holds these bytes. Nothing legible may be in them.
        assert!(
            !stored.windows(CANARY.len()).any(|w| w == CANARY.as_bytes()),
            "the canary sentence survived into the remote column"
        );
        for fragment in ["Wilhelmina", "Ashgrove", "quarterly"] {
            assert!(
                !stored
                    .windows(fragment.len())
                    .any(|w| w == fragment.as_bytes()),
                "{fragment:?} survived into the remote column"
            );
        }
        assert!(
            !crate::crypto::transcript_seal::is_legacy_unsealed(&stored),
            "remote bytes must not be a bare gzip stream"
        );
        assert!(crate::crypto::transcript_seal::is_sealed(&stored));

        // And it is still the same transcript when it comes back.
        let opened =
            crate::crypto::transcript_seal::open_transcript_body(&dek, "m-1", &stored).unwrap();
        let json = crate::db::document_codec::gunzip_json_bytes(&opened).unwrap();
        assert!(String::from_utf8(json).unwrap().contains(CANARY));
    }

    /// The structural half of the guarantee. A canary test proves the sealed
    /// path is sealed; it cannot prove someone did not add a *second*,
    /// unsealed bind next to it. This reads the module's own source and
    /// asserts every transcript push still funnels through the one helper —
    /// the same shape as the "base OCC statements must not touch biometric
    /// columns" guard above, and the check that would have caught LUM-0160.
    #[test]
    fn every_transcript_push_binds_through_the_sealing_helper() {
        let src = include_str!("turso.rs");
        // Needles are assembled at runtime so this test does not match its own
        // source and quietly inflate every count it checks.
        let sealing_bind = format!("{}{}", "seal_body_for_wire(&row.", "meeting_id");
        let raw_bind = format!("{}{}", "row.content.", "to_vec()");
        let sealed_binds = src.matches(sealing_bind.as_str()).count();
        assert_eq!(
            sealed_binds, 2,
            "expected exactly the OCC and force push paths to seal; \
             a new transcript push must seal too"
        );
        for stmt in [
            "INSERT OR REPLACE INTO transcript_document",
            "UPDATE transcript_document SET content",
            "INSERT OR IGNORE INTO transcript_document",
        ] {
            assert!(
                src.contains(stmt),
                "push statement {stmt:?} moved or was renamed"
            );
        }
        assert!(
            !src.contains(raw_bind.as_str()),
            "a transcript body was bound without sealing it"
        );
    }

    #[test]
    fn a_locked_device_refuses_to_seal_rather_than_pushing_plaintext() {
        // Fails closed: with no key the helper errors, and the push path
        // propagates that instead of falling back to the raw body.
        let err = super::seal_loaded_body("m-1", &canary_body(), None).unwrap_err();
        assert!(
            err.contains("locked"),
            "a locked device must say so, got {err:?}"
        );
    }
    #[test]
    fn transcript_cursor_consumes_all_equal_timestamp_pages_exactly_once() {
        let conn = transcript_conn();
        for i in 0..301 {
            conn.execute("INSERT INTO transcript_document(meeting_id,content,user_id,updated_at,created_at) VALUES(?1,?2,'account-a',100,100)",
                params![format!("meeting-{i:04}"), vec![0_u8]]).unwrap();
        }
        let mut cursor = (0_i64, String::new());
        let mut seen = std::collections::HashSet::new();
        loop {
            let page: Vec<(String, i64)> = conn
                .prepare(super::TRANSCRIPT_PULL_SQL)
                .unwrap()
                .query_map(params![cursor.0, cursor.1, "account-a", 100], |r| {
                    Ok((r.get(0)?, r.get(7)?))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            if page.is_empty() {
                break;
            }
            for (id, time) in page {
                assert!(seen.insert(id.clone()));
                cursor = (time, id);
            }
        }
        assert_eq!(seen.len(), 301);
    }
    #[test]
    fn transcript_escrow_first_setup_and_rewrap_reset_are_compare_and_swap() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE transcript_key_escrow(user_id TEXT PRIMARY KEY,escrow_blob BLOB,dek_key_id TEXT,created_at INTEGER,updated_at INTEGER,deleted_at INTEGER,row_version INTEGER NOT NULL DEFAULT 1)").unwrap();
        // Both devices observed no row; only the winner may install its key.
        for _ in 0..2 {
            assert_eq!(
                conn.query_row("SELECT COUNT(*) FROM transcript_key_escrow", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_ESCROW_INSERT_SQL,
                params!["account-a", vec![1_u8], "key-a", 100]
            )
            .unwrap(),
            1
        );
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_ESCROW_INSERT_SQL,
                params!["account-a", vec![2_u8], "key-b", 100]
            )
            .unwrap(),
            0
        );
        // Reset wins version 1. An older rewrap must not restore the old key.
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_ESCROW_CAS_SQL,
                params!["account-a", vec![3_u8], "key-c", 101, "key-a", 1]
            )
            .unwrap(),
            1
        );
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_ESCROW_CAS_SQL,
                params!["account-a", vec![4_u8], "key-a", 102, "key-a", 1]
            )
            .unwrap(),
            0
        );
        assert_eq!(
            conn.query_row("SELECT dek_key_id FROM transcript_key_escrow", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "key-c"
        );
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_ESCROW_CAS_SQL,
                params!["account-b", vec![5_u8], "key-c", 103, "key-c", 2]
            )
            .unwrap(),
            0
        );
    }
    #[test]
    fn transcript_wire_refuses_another_accounts_rows() {
        assert!(super::transcript_owner_for_wire(Some("account-a"), "account-b").is_err());
        assert!(super::transcript_owner_for_wire(None, "").is_err());
        assert_eq!(
            super::transcript_owner_for_wire(Some("account-a"), "account-a")
                .unwrap()
                .as_deref(),
            Some("account-a")
        );
    }
    #[test]
    fn transcript_first_setup_race_installs_only_the_winners_key() {
        let dir = std::env::temp_dir().join(format!("lumen-escrow-race-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let database = dir.join("remote.sqlite");
        let conn = Connection::open(&database).unwrap();
        conn.execute_batch("CREATE TABLE transcript_key_escrow(user_id TEXT PRIMARY KEY,escrow_blob BLOB,dek_key_id TEXT,created_at INTEGER,updated_at INTEGER,deleted_at INTEGER,row_version INTEGER NOT NULL DEFAULT 1)").unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut threads = Vec::new();
        for index in 0..2 {
            let database = database.clone();
            let device = dir.join(format!("device-{index}"));
            let barrier = barrier.clone();
            threads.push(std::thread::spawn(move || {
                let conn = Connection::open(database).unwrap();
                conn.busy_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
                let count: i64 = conn
                    .query_row("SELECT COUNT(*) FROM transcript_key_escrow", [], |r| {
                        r.get(0)
                    })
                    .unwrap();
                assert_eq!(count, 0);
                let (key, id) = crate::crypto::transcript_key::mint_library_dek();
                let escrow =
                    crate::crypto::voiceprint::escrow_dek(&key, "synthetic recovery passphrase")
                        .unwrap();
                barrier.wait();
                let won = conn
                    .execute(
                        super::TRANSCRIPT_ESCROW_INSERT_SQL,
                        params!["account-a", escrow.as_bytes(), id, 100],
                    )
                    .unwrap()
                    == 1;
                if won {
                    crate::crypto::transcript_key::install_library_dek_in(
                        &device,
                        "account-a",
                        &key,
                        &id,
                    )
                    .unwrap();
                }
                assert_eq!(
                    crate::crypto::transcript_key::load_library_dek_in(&device, "account-a")
                        .is_some(),
                    won
                );
                (won, key, id)
            }));
        }
        let devices: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert_eq!(devices.iter().filter(|(won, _, _)| *won).count(), 1);
        let (blob, id): (Vec<u8>, String) = conn
            .query_row(
                "SELECT escrow_blob,dek_key_id FROM transcript_key_escrow",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let recovered = crate::crypto::voiceprint::recover_dek(
            &crate::crypto::voiceprint::EscrowBlob::from_bytes(blob),
            "synthetic recovery passphrase",
        )
        .unwrap();
        let (_, winner, winner_id) = devices.iter().find(|(won, _, _)| *won).unwrap();
        assert_eq!(&id, winner_id);
        let body = crate::db::document_codec::gzip_json_bytes(b"{}").unwrap();
        let wire = crate::crypto::transcript_seal::seal_transcript_body(
            winner,
            "synthetic-meeting",
            &body,
        )
        .unwrap();
        assert_eq!(
            crate::crypto::transcript_seal::open_transcript_body(
                &recovered,
                "synthetic-meeting",
                &wire
            )
            .unwrap(),
            body
        );
        drop(conn);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn transcript_push_sql_refuses_a_reset_or_another_accounts_key() {
        let conn = transcript_conn();
        conn.execute_batch("CREATE TABLE transcript_key_escrow(user_id TEXT PRIMARY KEY,dek_key_id TEXT,deleted_at INTEGER); INSERT INTO transcript_key_escrow VALUES('account-a','current-key',NULL)").unwrap();
        for statement in [super::TRANSCRIPT_FORCE_SQL, super::TRANSCRIPT_INSERT_SQL] {
            assert_eq!(
                conn.execute(
                    statement,
                    params![
                        "m-1",
                        vec![1_u8],
                        1,
                        1,
                        1,
                        1,
                        "account-a",
                        100,
                        None::<i64>,
                        100,
                        None::<String>,
                        "rejected-key"
                    ]
                )
                .unwrap(),
                0
            );
            assert_eq!(
                conn.execute(
                    statement,
                    params![
                        "m-1",
                        vec![1_u8],
                        1,
                        1,
                        1,
                        1,
                        "account-b",
                        100,
                        None::<i64>,
                        100,
                        None::<String>,
                        "current-key"
                    ]
                )
                .unwrap(),
                0
            );
        }
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_INSERT_SQL,
                params![
                    "m-1",
                    vec![1_u8],
                    1,
                    1,
                    1,
                    1,
                    "account-a",
                    100,
                    None::<i64>,
                    100,
                    None::<String>,
                    "current-key"
                ]
            )
            .unwrap(),
            1
        );
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_UPDATE_SQL,
                params![
                    vec![2_u8],
                    1,
                    1,
                    1,
                    2,
                    "account-a",
                    101,
                    None::<i64>,
                    None::<String>,
                    "m-1",
                    2,
                    "rejected-key"
                ]
            )
            .unwrap(),
            0
        );
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_UPDATE_SQL,
                params![
                    vec![2_u8],
                    1,
                    1,
                    1,
                    2,
                    "account-a",
                    101,
                    None::<i64>,
                    None::<String>,
                    "m-1",
                    2,
                    "current-key"
                ]
            )
            .unwrap(),
            1
        );
        conn.execute(
            "UPDATE transcript_key_escrow SET dek_key_id='reset-key'",
            [],
        )
        .unwrap();
        assert_eq!(
            conn.execute(
                super::TRANSCRIPT_FORCE_SQL,
                params![
                    "m-1",
                    vec![3_u8],
                    1,
                    1,
                    1,
                    3,
                    "account-a",
                    102,
                    None::<i64>,
                    100,
                    None::<String>,
                    "current-key"
                ]
            )
            .unwrap(),
            0
        );
        let stored: Vec<u8> = conn
            .query_row("SELECT content FROM transcript_document", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stored, vec![2_u8]);
    }
}
