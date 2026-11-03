//! Supabase Auth (GoTrue) for desktop: password sign-in, OAuth (Google / Apple), refresh, and
//! JWT bearer for Turso.
//!
//! Aligns with brief 0014 §A: stable account id is Supabase `user.id` (same as JWT `sub`).
//! Refresh tokens persist under the OS app data directory (same folder family as logs); access
//! tokens stay in process memory until they expire.

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use fs4::fs_std::FileExt;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use socket2::{Domain, Socket, Type};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::timeout;

/// Matches [`crate::main::APP_IDENTIFIER`] (`tauri.conf.json` identifier).
const APP_DATA_SUBDIR: &str = "app.lumen.desktop";
#[cfg(not(test))]
const REFRESH_TOKEN_FILENAME: &str = "supabase_refresh_token.json";

/// Service/user identifiers for the OS keychain entry that holds the Supabase refresh token
/// payload when the `secure_token_storage` feature is enabled. Kept distinct from the file
/// name so the keychain row is greppable in macOS Keychain Access / Windows Credential Manager.
#[cfg(all(feature = "secure_token_storage", not(test)))]
const KEYCHAIN_SERVICE: &str = "app.lumen.desktop";
#[cfg(all(feature = "secure_token_storage", not(test)))]
const KEYCHAIN_USER: &str = "supabase_refresh_token";

/// Loopback redirect for OAuth (PKCE). Must be allowed in Supabase → Authentication → URL config.
const OAUTH_CALLBACK_PORT: u16 = 57483;
const OAUTH_CALLBACK_PATH: &str = "/oauth/callback";
/// Max time to wait for the browser to hit the loopback callback after we open it. Shorter than
/// the old 120s outer timeout so closing the auth tab releases the in-process mutex quickly.
const OAUTH_CALLBACK_WAIT: Duration = Duration::from_secs(75);

/// Stable user-facing copy (SignIn + `userFacingError`); technical detail goes to logs + diagnostics only.
const MSG_OAUTH_COULD_NOT_START: &str = "Cloud sign-in could not start. Try again in a few seconds. For technical details, open Help and copy the diagnostic report.";
const MSG_OAUTH_BROWSER: &str =
    "Cloud sign-in could not open your browser. Check that a default browser is set, then try again.";

static LAST_AUTH_DIAGNOSTIC: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static OAUTH_FLOW_MUTEX: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
static OAUTH_ABORT_TX: OnceLock<Mutex<Option<tokio::sync::oneshot::Sender<()>>>> = OnceLock::new();
#[cfg(test)]
static TEST_SESSION_MUTEX: OnceLock<Mutex<()>> = OnceLock::new();

#[cfg(test)]
thread_local! {
    static TEST_FORBID_PERSISTED_DELETE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Returned when a newer OAuth attempt replaced this one — UI should ignore.
pub(crate) const OAUTH_FLOW_SUPERSEDED: &str = "oauth_flow_superseded";

fn oauth_abort_mtx() -> &'static Mutex<Option<tokio::sync::oneshot::Sender<()>>> {
    OAUTH_ABORT_TX.get_or_init(|| Mutex::new(None))
}

/// Aborts an in-flight loopback OAuth wait so the user can retry in another browser profile.
pub fn abort_pending_oauth_sign_in() {
    if let Ok(mut guard) = oauth_abort_mtx().lock() {
        if let Some(tx) = guard.take() {
            let _ = tx.send(());
        }
    }
}

fn last_auth_diag_mtx() -> &'static Mutex<Option<String>> {
    LAST_AUTH_DIAGNOSTIC.get_or_init(|| Mutex::new(None))
}

fn oauth_flow_mtx() -> &'static tokio::sync::Mutex<()> {
    OAUTH_FLOW_MUTEX.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Last OAuth / local sign-in failure detail for Help → Diagnostics (not shown in inline alerts).
pub fn last_auth_diagnostic_snapshot() -> Option<String> {
    last_auth_diag_mtx()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().cloned())
}

fn record_auth_diagnostic(detail: String) {
    if let Ok(mut g) = last_auth_diag_mtx().lock() {
        *g = Some(detail);
    }
}

fn clear_auth_diagnostic() {
    if let Ok(mut g) = last_auth_diag_mtx().lock() {
        *g = None;
    }
}

fn oauth_loopback_lock_path() -> Result<PathBuf, String> {
    let base =
        dirs::data_local_dir().ok_or_else(|| "could not resolve app data directory".to_string())?;
    Ok(base.join(APP_DATA_SUBDIR).join("oauth_loopback.lock"))
}

struct OauthLoopbackFileLock(std::fs::File);

impl OauthLoopbackFileLock {
    /// Exclusive lock so only one Lumen process can bind the fixed OAuth redirect port at a time.
    ///
    /// Audit F3: capped at [`OAUTH_LOCK_MAX_ATTEMPTS`] retries (~75 s at 200 ms intervals) so a
    /// stale lock from a crashed sibling process cannot burn CPU indefinitely. Returns a clear
    /// "max attempts" diagnostic on exhaustion so the user can act (kill stale process / wait).
    async fn try_acquire(max_wait: Duration) -> Result<Self, String> {
        const OAUTH_LOCK_BACKOFF: Duration = Duration::from_millis(200);
        // 375 = 75 s / 200 ms ; matches `OAUTH_CALLBACK_WAIT` so a stuck flow can't outlive its
        // sibling. Independent of `max_wait`'s deadline as a defence-in-depth bound.
        const OAUTH_LOCK_MAX_ATTEMPTS: u32 = 375;

        let path = oauth_loopback_lock_path()?;
        tokio::task::spawn_blocking(move || {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("create lock dir: {e}"))?;
            }
            let f = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(&path)
                .map_err(|e| format!("open lock file {}: {e}", path.display()))?;
            let deadline = Instant::now() + max_wait;
            for attempt in 0..OAUTH_LOCK_MAX_ATTEMPTS {
                match f.try_lock_exclusive() {
                    Ok(()) => return Ok(OauthLoopbackFileLock(f)),
                    Err(_) if Instant::now() < deadline => {
                        std::thread::sleep(OAUTH_LOCK_BACKOFF);
                    }
                    Err(e) => {
                        return Err(format!(
                            "oauth_loopback.lock not acquired on {} after {} attempts within {:?}: {e}",
                            path.display(),
                            attempt + 1,
                            max_wait,
                        ));
                    }
                }
            }
            Err(format!(
                "oauth_loopback.lock not acquired on {} after {OAUTH_LOCK_MAX_ATTEMPTS} attempts (deadline still pending). Another Lumen process may hold the lock; quit it or wait, then retry.",
                path.display(),
            ))
        })
        .await
        .map_err(|e| format!("oauth lock task join: {e}"))?
    }
}

impl Drop for OauthLoopbackFileLock {
    fn drop(&mut self) {
        let _ = fs4::fs_std::FileExt::unlock(&self.0);
    }
}

/// Blocking helper: binds the OAuth loopback port with retries and a small `thread::sleep` between
/// attempts. Must be called inside `spawn_blocking` so the sleep does not block the tokio executor.
fn bind_oauth_std_listener_with_retries() -> Result<std::net::TcpListener, std::io::Error> {
    const ATTEMPTS: u32 = 8;
    const GAP_MS: u64 = 150;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], OAUTH_CALLBACK_PORT));
    for attempt in 0..ATTEMPTS {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, None)?;
        socket.set_reuse_address(true)?;
        if let Err(e) = socket.bind(&addr.into()) {
            let k = e.kind();
            drop(socket);
            if matches!(k, ErrorKind::AddrInUse | ErrorKind::AddrNotAvailable)
                && attempt + 1 < ATTEMPTS
            {
                std::thread::sleep(Duration::from_millis(GAP_MS));
                continue;
            }
            return Err(e);
        }
        socket.listen(128)?;
        let std_listener: std::net::TcpListener = socket.into();
        return Ok(std_listener);
    }
    Err(std::io::Error::new(
        ErrorKind::AddrInUse,
        "bind retries exhausted",
    ))
}

#[derive(Clone, Debug)]
pub struct SupabaseSession {
    pub user_id: String,
    pub email: Option<String>,
    pub access_token: String,
    pub refresh_token: String,
    /// Unix seconds when `access_token` expires (GoTrue `expires_in` added to `issued_at`).
    pub expires_at_unix: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupabaseAuthStatus {
    pub signed_in: bool,
    pub user_id: Option<String>,
    pub user_email: Option<String>,
    pub supabase_url_configured: bool,
}

#[derive(Debug, Deserialize)]
struct GoTrueTokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    user: GoTrueUser,
}

#[derive(Debug, Deserialize)]
struct GoTrueUser {
    id: String,
    #[serde(default)]
    email: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoTrueErrorBody {
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedRefreshPayload {
    refresh_token: String,
}

static SESSION: OnceLock<Mutex<Option<SupabaseSession>>> = OnceLock::new();
static REFRESH_MUTEX: OnceLock<Mutex<()>> = OnceLock::new();
static PROACTIVE_REFRESH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn session_mtx() -> &'static Mutex<Option<SupabaseSession>> {
    SESSION.get_or_init(|| Mutex::new(None))
}

/// Audit F6: recover from a poisoned `SESSION` mutex instead of returning a fatal error string
/// that would wedge auth permanently. We log at warn level, then `into_inner()` to keep the
/// auth path usable; the underlying `Option<SupabaseSession>` is just data, not a held invariant.
fn session_guard_recoverable<'a>() -> std::sync::MutexGuard<'a, Option<SupabaseSession>> {
    match session_mtx().lock() {
        Ok(g) => g,
        Err(poisoned) => {
            log::warn!(
                "supabase auth: SESSION mutex was poisoned (likely panic during sign-in or refresh); recovering and continuing"
            );
            poisoned.into_inner()
        }
    }
}

fn unix_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Builds the in-memory session used by the live-vendor replay harness.
///
/// This is deliberately compiled only for debug builds. The caller gets the
/// bearer from its process environment; it is never persisted, synchronized,
/// or written to logs. The local API still owns authorization, entitlement,
/// quota, vendor routing, and every vendor credential.
#[cfg(debug_assertions)]
fn debug_replay_requested_values(
    replay_opt_in: Option<&str>,
    data_dir: Option<&str>,
    token: Option<&str>,
    user_id: Option<&str>,
) -> bool {
    replay_opt_in.is_some_and(|value| value.trim() == "1")
        && data_dir.is_some_and(|value| !value.trim().is_empty())
        && token.is_some_and(|value| !value.trim().is_empty())
        && user_id.is_some_and(|value| !value.trim().is_empty())
}

/// Whether this debug process is an explicitly requested file-as-mic replay.
///
/// This must be checked before *every* persisted-auth operation. macOS keychain
/// entries are shared by application identifier, so a test process must never
/// restore, overwrite, or delete a human's refresh token merely because it was
/// launched from the same development checkout.
#[cfg(debug_assertions)]
fn debug_replay_requested() -> bool {
    debug_replay_requested_values(
        std::env::var("LUMEN_TEST_REPLAY").ok().as_deref(),
        std::env::var("LUMEN_TEST_DATA_DIR").ok().as_deref(),
        std::env::var("LUMEN_TEST_API_TOKEN").ok().as_deref(),
        std::env::var("LUMEN_TEST_API_USER_ID").ok().as_deref(),
    )
}

/// True only for the explicitly isolated debug live-replay process.
///
/// The replay needs a real bearer for the local control plane so it exercises
/// entitlements, quota, routing, vendor provisioning, and usage. It must not
/// pull or push a person's cloud library: imported voice profiles contaminate
/// labelled-fixture scoring and can change acoustic consolidation. Release
/// builds always return `false`.
pub fn isolated_debug_replay_active() -> bool {
    #[cfg(debug_assertions)]
    {
        debug_replay_requested()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

/// True when the isolated debug replay additionally asked to run in the
/// background: the app must never activate itself, front a window, or take
/// focus, because a person may be working on this machine while the replay
/// runs (LUM-0237).
///
/// A bare `LUMEN_TEST_BACKGROUND=1` changes nothing — the full replay tuple
/// is required first — and, like every replay guard, the mode cannot exist in
/// a release build.
pub fn background_replay_active() -> bool {
    #[cfg(debug_assertions)]
    {
        background_replay_active_values(
            debug_replay_requested(),
            std::env::var("LUMEN_TEST_BACKGROUND").ok().as_deref(),
        )
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

/// The conjunction is the contract: the opt-in means nothing without the full
/// replay tuple. Split out so a test can assert exactly that.
#[cfg(debug_assertions)]
fn background_replay_active_values(replay_tuple_active: bool, background: Option<&str>) -> bool {
    replay_tuple_active && background_requested_value(background)
}

#[cfg(debug_assertions)]
fn background_requested_value(value: Option<&str>) -> bool {
    value.is_some_and(|raw| raw.trim() == "1")
}

#[cfg(debug_assertions)]
fn debug_api_session(token: &str, user_id: &str, now_unix: i64) -> Option<SupabaseSession> {
    let token = token.trim();
    let user_id = user_id.trim();
    if token.is_empty() || user_id.is_empty() {
        return None;
    }
    Some(SupabaseSession {
        // Matches the API's non-admin UUID-backed replay principal. This is
        // display-only; the API derives the actual caller from the bearer.
        user_id: user_id.to_owned(),
        email: Some("local-live-test@lumen.invalid".into()),
        access_token: token.to_owned(),
        refresh_token: String::new(),
        // A process-local test run cannot refresh this token. Keep it fresh
        // for a bounded workday; restarting the debug app clears it anyway.
        expires_at_unix: now_unix.saturating_add(12 * 60 * 60),
    })
}

/// Seeds the debug replay harness from `LUMEN_TEST_API_TOKEN`.
///
/// There is intentionally no release equivalent. This remains opt-in for a
/// single process; the replay guards below leave every persisted human session
/// untouched instead of restoring it into the test process.
#[cfg(debug_assertions)]
pub fn seed_debug_api_session_from_env() -> bool {
    if !debug_replay_requested() {
        return false;
    }
    let Ok(token) = std::env::var("LUMEN_TEST_API_TOKEN") else {
        return false;
    };
    let Ok(user_id) = std::env::var("LUMEN_TEST_API_USER_ID") else {
        return false;
    };
    let mut session = session_guard_recoverable();
    if session.is_some() {
        return false;
    }
    let Some(debug_session) = debug_api_session(&token, &user_id, unix_now_secs()) else {
        return false;
    };
    SESSION_GENERATION.fetch_add(1, Ordering::SeqCst);
    *session = Some(debug_session);
    true
}

#[cfg(not(test))]
fn refresh_token_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join(APP_DATA_SUBDIR).join(REFRESH_TOKEN_FILENAME))
}

/// File-backed persistence helper. Pure I/O on a caller-supplied path so tests can
/// exercise the round-trip without touching the user's real `~/Library/Application
/// Support` directory or the OS keychain.
fn read_file_refresh_payload(path: &Path) -> Option<PersistedRefreshPayload> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_file_refresh_payload(
    path: &Path,
    payload: &PersistedRefreshPayload,
) -> Result<(), String> {
    use std::io::Write;
    let parent = path
        .parent()
        .ok_or_else(|| "invalid refresh token file location".to_string())?;
    std::fs::create_dir_all(parent).map_err(|_| "could not create sign-in storage".to_string())?;
    if !std::fs::symlink_metadata(parent)
        .map_err(|_| "could not inspect sign-in storage".to_string())?
        .is_dir()
    {
        return Err("invalid sign-in storage directory".into());
    }
    let json = zeroize::Zeroizing::new(
        serde_json::to_vec(payload).map_err(|_| "could not encode refresh payload".to_string())?,
    );
    let temporary = parent.join(format!(".refresh-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<(), String> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|_| "could not create private sign-in file".to_string())?;
        file.write_all(&json)
            .and_then(|_| file.sync_all())
            .map_err(|_| "could not save sign-in file".to_string())?;
        std::fs::rename(&temporary, path)
            .map_err(|_| "could not publish sign-in file".to_string())?;
        #[cfg(unix)]
        std::fs::File::open(parent)
            .and_then(|file| file.sync_all())
            .map_err(|_| "could not sync sign-in storage".to_string())?;
        Ok(())
    })();
    let _ = std::fs::remove_file(temporary);
    result
}

// A stale protected entry must not silently shadow a newer fallback token.
#[cfg(any(test, feature = "secure_token_storage"))]
fn choose_refresh_payload(
    protected: PersistedRefreshPayload,
    fallback: Option<PersistedRefreshPayload>,
) -> Option<PersistedRefreshPayload> {
    if fallback.is_some_and(|file| file.refresh_token != protected.refresh_token) {
        log::warn!("supabase auth: saved sign-in records conflict; sign in again");
        return None;
    }
    Some(protected)
}

/// Reads the persisted refresh payload from the canonical location. With
/// `secure_token_storage` enabled (default), the OS keychain is the source of truth;
/// the file is consulted as a fallback so refresh tokens written on a previous build
/// (or via the file-fallback write path) are still recovered. Without the feature,
/// only the file is read.
///
/// Returning `None` here causes [`restore_session_from_disk`] to leave the user
/// signed out, so the keychain branch must stay symmetric with
/// [`write_persisted_refresh_payload`] — that asymmetry was the bug where every
/// app restart looked like an implicit sign-out.
#[cfg(not(test))]
fn read_persisted_refresh_payload() -> Option<PersistedRefreshPayload> {
    // Keep a debug replay completely in-process. In particular, never read a
    // real account from the OS keychain and then overwrite the replay bearer.
    #[cfg(debug_assertions)]
    if debug_replay_requested() {
        return None;
    }

    #[cfg(feature = "secure_token_storage")]
    {
        match read_keychain_refresh_payload() {
            Ok(Some(p)) => {
                let fallback =
                    refresh_token_path().and_then(|path| read_file_refresh_payload(&path));
                return choose_refresh_payload(p, fallback);
            }
            Ok(None) => {
                // No keychain entry yet (fresh install, or upgrade from a pre-keychain
                // build) — fall through to the file path below.
            }
            Err(e) => {
                log::warn!(
                    "supabase auth: keychain read failed ({e}); falling back to refresh token file so the user stays signed in"
                );
            }
        }
    }

    let path = refresh_token_path()?;
    read_file_refresh_payload(&path)
}

#[cfg(not(test))]
fn write_persisted_refresh_payload(payload: &PersistedRefreshPayload) -> Result<(), String> {
    // A harness bearer is deliberately ephemeral. Do not let an accidental
    // sign-in/refresh from the debug UI write any credential for this process.
    #[cfg(debug_assertions)]
    if debug_replay_requested() {
        let _ = payload;
        return Ok(());
    }

    // Audit F11: refresh token persists to OS keychain when `secure_token_storage` is
    // on (the default); plaintext file fallback narrows permissions to 0600 on Unix as
    // defence-in-depth. The fallback also activates when keychain writes are rejected
    // — for example, dev rebuilds on macOS can flip the signing identity and revoke
    // ACL on the existing Keychain entry, which used to leave the user permanently
    // signed out across restarts. The fallback file keeps sign-in working in that
    // case. This legacy managed-auth policy intentionally keeps the file backup.
    let path =
        refresh_token_path().ok_or_else(|| "could not resolve app data directory".to_string())?;

    #[cfg(feature = "secure_token_storage")]
    {
        match write_keychain_refresh_payload(payload) {
            Ok(()) => {
                // Dual-write: keep a chmod-0600 file backup so dev rebuilds that change the
                // macOS code-signing identity (breaking keychain ACL) still restore the session.
                if let Err(e) = write_file_refresh_payload(&path, payload) {
                    log::warn!(
                        "supabase auth: keychain ok but refresh token file backup failed: {e}"
                    );
                }
                return Ok(());
            }
            Err(e) => {
                log::warn!(
                    "supabase auth: protected store write failed ({e}); using the existing restricted-file fallback policy"
                );
                // Fall through to file write below.
            }
        }
    }

    write_file_refresh_payload(&path, payload)
}

#[cfg(not(test))]
fn delete_persisted_refresh_payload() -> Result<(), String> {
    #[cfg(debug_assertions)]
    if debug_replay_requested() {
        return Ok(());
    }
    let path =
        refresh_token_path().ok_or_else(|| "could not resolve app data directory".to_string())?;
    #[cfg(all(
        feature = "secure_token_storage",
        any(target_os = "macos", target_os = "windows")
    ))]
    {
        delete_refresh_with_store(
            &crate::credential_store::NativeStore,
            KEYCHAIN_SERVICE,
            KEYCHAIN_USER,
            &path,
        )
    }
    #[cfg(not(all(
        feature = "secure_token_storage",
        any(target_os = "macos", target_os = "windows")
    )))]
    {
        delete_refresh_file(&path)
    }
}

// Unit tests share only synthetic persistence under the session-test guard.
// Canonical disk paths and OS keychain helpers are not compiled into tests.
#[cfg(test)]
static TEST_REFRESH_TOKEN: Mutex<Option<String>> = Mutex::new(None);

#[cfg(test)]
fn read_persisted_refresh_payload() -> Option<PersistedRefreshPayload> {
    #[cfg(debug_assertions)]
    if debug_replay_requested() {
        return None;
    }
    crate::sync_util::safe_lock(&TEST_REFRESH_TOKEN)
        .clone()
        .map(|refresh_token| PersistedRefreshPayload { refresh_token })
}

#[cfg(test)]
fn write_persisted_refresh_payload(payload: &PersistedRefreshPayload) -> Result<(), String> {
    #[cfg(debug_assertions)]
    if debug_replay_requested() {
        return Ok(());
    }
    *crate::sync_util::safe_lock(&TEST_REFRESH_TOKEN) = Some(payload.refresh_token.clone());
    Ok(())
}

#[cfg(test)]
fn delete_persisted_refresh_payload() -> Result<(), String> {
    assert!(
        !TEST_FORBID_PERSISTED_DELETE.get(),
        "test session reset must not access persisted credentials"
    );
    #[cfg(debug_assertions)]
    if debug_replay_requested() {
        return Ok(());
    }
    *crate::sync_util::safe_lock(&TEST_REFRESH_TOKEN) = None;
    Ok(())
}

#[cfg(all(feature = "secure_token_storage", not(test)))]
fn read_keychain_refresh_payload() -> Result<Option<PersistedRefreshPayload>, String> {
    use crate::credential_store::{CredentialStore, NativeStore};
    NativeStore
        .get(KEYCHAIN_SERVICE, KEYCHAIN_USER)
        .map_err(|e| e.to_string())?
        .map(|json| {
            serde_json::from_str(&json).map_err(|_| "invalid stored refresh payload".to_string())
        })
        .transpose()
}

#[cfg(all(feature = "secure_token_storage", not(test)))]
fn write_keychain_refresh_payload(payload: &PersistedRefreshPayload) -> Result<(), String> {
    let json = zeroize::Zeroizing::new(
        serde_json::to_string(payload)
            .map_err(|_| "could not encode refresh payload".to_string())?,
    );
    crate::credential_store::set_verified(
        &crate::credential_store::NativeStore,
        KEYCHAIN_SERVICE,
        KEYCHAIN_USER,
        &json,
    )
    .map_err(|e| e.to_string())
}

#[cfg(any(
    test,
    all(
        feature = "secure_token_storage",
        any(target_os = "macos", target_os = "windows")
    )
))]
fn delete_refresh_with_store(
    store: &impl crate::credential_store::CredentialStore,
    service: &str,
    user: &str,
    path: &Path,
) -> Result<(), String> {
    crate::credential_store::delete_verified(store, service, user).map_err(|e| e.to_string())?;
    delete_refresh_file(path)
}
fn delete_refresh_file(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("could not remove saved sign-in; retry sign-out".into()),
    }
}

/// Non-empty `LUMEN_SUPABASE_URL` and `LUMEN_SUPABASE_ANON_KEY` (trimmed) — supplied by deployment /
/// admin env until a hosted admin dashboard exists.
pub fn is_supabase_env_configured() -> bool {
    supabase_url_trimmed().is_some() && supabase_anon_key_trimmed().is_some()
}

fn supabase_url_trimmed() -> Option<String> {
    if let Some(v) = option_env!("LUMEN_SUPABASE_URL") {
        let t = v.trim();
        if !t.is_empty() {
            return Some(t.trim_end_matches('/').to_string());
        }
    }
    let v = std::env::var("LUMEN_SUPABASE_URL").ok()?;
    let t = v.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.trim_end_matches('/').to_string())
    }
}

fn supabase_anon_key_trimmed() -> Option<String> {
    if let Some(v) = option_env!("LUMEN_SUPABASE_ANON_KEY") {
        let t = v.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let v = std::env::var("LUMEN_SUPABASE_ANON_KEY").ok()?;
    let t = v.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn session_from_gotrue(resp: GoTrueTokenResponse, issued_at: i64) -> SupabaseSession {
    let email = resp
        .user
        .email
        .as_ref()
        .map(|e| e.trim())
        .filter(|e| !e.is_empty())
        .map(|e| e.to_string());
    SupabaseSession {
        user_id: resp.user.id,
        email,
        access_token: resp.access_token,
        refresh_token: resp.refresh_token,
        expires_at_unix: issued_at.saturating_add(resp.expires_in),
    }
}

fn parse_gotrue_error(status: reqwest::StatusCode, body: &str) -> String {
    if let Ok(err) = serde_json::from_str::<GoTrueErrorBody>(body) {
        let a = err.error.unwrap_or_default();
        let b = err.error_description.unwrap_or_default();
        let merged = format!("{a} {b}").trim().to_string();
        if !merged.is_empty() {
            return format!("auth HTTP {status}: {merged}");
        }
    }
    let clipped: String = body.chars().take(80).collect();
    let redacted = if clipped.to_ascii_lowercase().contains("\"password\"") {
        "auth response omitted (may contain credentials)".to_string()
    } else {
        clipped
    };
    format!("auth HTTP {status}: {redacted}")
}

fn persist_new_session(resp: GoTrueTokenResponse) -> Result<SupabaseAuthStatus, String> {
    let issued = unix_now_secs();
    let session = session_from_gotrue(resp, issued);
    write_persisted_refresh_payload(&PersistedRefreshPayload {
        refresh_token: session.refresh_token.clone(),
    })?;
    // Audit F6: poison-resilient assign via `session_guard_recoverable`.
    replace_session(Some(session));
    auth_status()
}

async fn post_token(
    grant_type: &str,
    body: serde_json::Value,
) -> Result<GoTrueTokenResponse, String> {
    let base = supabase_url_trimmed().ok_or_else(|| "LUMEN_SUPABASE_URL is not set".to_string())?;
    let anon = supabase_anon_key_trimmed()
        .ok_or_else(|| "LUMEN_SUPABASE_ANON_KEY is not set".to_string())?;
    let url = format!("{base}/auth/v1/token?grant_type={grant_type}");
    let client = reqwest::Client::new();
    let res = client
        .post(&url)
        .header("apikey", &anon)
        .header("Authorization", format!("Bearer {anon}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("auth request: {e}"))?;
    let status = res.status();
    let text = res.text().await.map_err(|e| format!("auth body: {e}"))?;
    if !status.is_success() {
        return Err(parse_gotrue_error(status, &text));
    }
    serde_json::from_str::<GoTrueTokenResponse>(&text)
        .map_err(|e| format!("auth parse: {e}: {text}"))
}

/// Password grant (`grant_type=password`).
pub async fn sign_in_with_password(
    email: &str,
    password: &str,
) -> Result<SupabaseAuthStatus, String> {
    if !is_supabase_env_configured() {
        return Err(
            "Cloud sign-in is not enabled for this build. Your administrator can enable it."
                .to_string(),
        );
    }
    let body = serde_json::json!({
        "email": email,
        "password": password,
    });
    let resp = post_token("password", body).await?;
    persist_new_session(resp)
}

fn random_pkce_verifier() -> String {
    let mut buf = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

fn pkce_challenge_s256(verifier: &str) -> String {
    let hash = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash)
}

fn parse_oauth_callback_query(query: &str) -> (Option<String>, Option<String>) {
    let mut code: Option<String> = None;
    let mut err_parts: Vec<String> = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let dk = urlencoding::decode(k)
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| k.to_string());
        let dv = urlencoding::decode(v)
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| v.to_string());
        match dk.as_str() {
            "code" => code = Some(dv),
            "error" | "error_description" => err_parts.push(dv),
            _ => {}
        }
    }
    let err = if err_parts.is_empty() {
        None
    } else {
        Some(err_parts.join(": "))
    };
    (code, err)
}

fn oauth_success_page_html() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Signed in — Lumen</title>
  <style>
    * { box-sizing: border-box; }
    body {
      margin: 0;
      min-height: 100vh;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 24px;
      font-family: system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
      color: #14120f;
      background:
        radial-gradient(ellipse 80% 60% at 50% -10%, rgba(99,102,241,0.18), transparent 70%),
        radial-gradient(ellipse 60% 50% at 100% 100%, rgba(168,85,247,0.12), transparent 65%),
        #f7f5f0;
    }
    .card {
      width: min(420px, 100%);
      padding: 32px 28px;
      border-radius: 20px;
      text-align: center;
      background: rgba(255,255,255,0.82);
      border: 1px solid rgba(20,18,15,0.08);
      box-shadow: 0 24px 60px -32px rgba(20,18,15,0.25);
      backdrop-filter: blur(16px);
      -webkit-backdrop-filter: blur(16px);
    }
    .mark {
      width: 56px;
      height: 56px;
      margin: 0 auto 20px;
      border-radius: 16px;
      display: flex;
      align-items: center;
      justify-content: center;
      background: linear-gradient(135deg, #818cf8, #d946ef);
      box-shadow: 0 12px 32px -10px rgba(99,102,241,0.45);
      color: #fff;
      font-size: 28px;
      line-height: 1;
    }
    h1 {
      margin: 0 0 8px;
      font-size: 1.35rem;
      font-weight: 650;
      letter-spacing: -0.02em;
    }
    p {
      margin: 0;
      font-size: 0.95rem;
      line-height: 1.55;
      color: rgba(20,18,15,0.72);
    }
    .hint {
      margin-top: 18px;
      padding-top: 18px;
      border-top: 1px solid rgba(20,18,15,0.08);
      font-size: 0.85rem;
      color: rgba(20,18,15,0.55);
    }
  </style>
</head>
<body>
  <main class="card">
    <div class="mark" aria-hidden="true">✓</div>
    <h1>You’re signed in</h1>
    <p>Return to the Lumen app - your library will finish syncing there.</p>
    <p class="hint">You can close this browser tab now.</p>
  </main>
</body>
</html>"#
}

async fn read_oauth_callback_once(listener: &TcpListener) -> Result<String, String> {
    let (mut stream, _) = listener
        .accept()
        .await
        .map_err(|e| format!("OAuth callback connection failed: {e}"))?;
    let mut buf = vec![0u8; 16384];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| format!("OAuth callback read failed: {e}"))?;
    let req =
        std::str::from_utf8(&buf[..n]).map_err(|_| "OAuth callback: invalid UTF-8".to_string())?;
    let line = req
        .lines()
        .next()
        .ok_or_else(|| "OAuth callback: empty HTTP request".to_string())?;
    let mut parts = line.split_whitespace();
    let _method = parts
        .next()
        .ok_or_else(|| "OAuth callback: bad request line".to_string())?;
    let path_query = parts
        .next()
        .ok_or_else(|| "OAuth callback: missing path".to_string())?;
    let query = path_query.split_once('?').map(|(_, q)| q).unwrap_or("");
    let html = oauth_success_page_html();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = stream.write_all(response.as_bytes()).await;
    Ok(query.to_string())
}

fn build_authorize_url(
    provider: &str,
    redirect_to: &str,
    code_challenge: &str,
) -> Result<String, String> {
    let base = supabase_url_trimmed().ok_or_else(|| "LUMEN_SUPABASE_URL is not set".to_string())?;
    let enc_redirect = urlencoding::encode(redirect_to);
    let enc_challenge = urlencoding::encode(code_challenge);
    Ok(format!(
        "{base}/auth/v1/authorize?provider={provider}&redirect_to={enc_redirect}&code_challenge={enc_challenge}&code_challenge_method=S256"
    ))
}

async fn sign_in_with_oauth_inner(provider: &str) -> Result<SupabaseAuthStatus, String> {
    clear_auth_diagnostic();
    abort_pending_oauth_sign_in();
    let _flow_guard = oauth_flow_mtx().lock().await;

    let (abort_tx, abort_rx) = tokio::sync::oneshot::channel();
    if let Ok(mut guard) = oauth_abort_mtx().lock() {
        *guard = Some(abort_tx);
    }

    let _file_guard = OauthLoopbackFileLock::try_acquire(Duration::from_secs(12))
        .await
        .map_err(|diag| {
            log::error!("{diag}");
            record_auth_diagnostic(diag);
            MSG_OAUTH_COULD_NOT_START.to_string()
        })?;

    let std_listener = tokio::task::spawn_blocking(bind_oauth_std_listener_with_retries)
        .await
        .map_err(|e| {
            let diag = format!("oauth tcp bind task join: {e}");
            log::error!("{diag}");
            record_auth_diagnostic(diag);
            MSG_OAUTH_COULD_NOT_START.to_string()
        })?
        .map_err(|e| {
            let diag = format!(
                "oauth tcp bind 127.0.0.1:{OAUTH_CALLBACK_PORT}: {e}; os_error={:?}; \
                 another Lumen instance or app may hold the port; Supabase must allow redirect \
                 http://127.0.0.1:{OAUTH_CALLBACK_PORT}{OAUTH_CALLBACK_PATH}",
                e.raw_os_error()
            );
            log::error!("{diag}");
            record_auth_diagnostic(diag);
            MSG_OAUTH_COULD_NOT_START.to_string()
        })?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("oauth set_nonblocking: {e}"))?;
    let listener = TcpListener::from_std(std_listener).map_err(|e| {
        let diag = format!("oauth TcpListener::from_std: {e}");
        log::error!("{diag}");
        record_auth_diagnostic(diag);
        MSG_OAUTH_COULD_NOT_START.to_string()
    })?;

    let verifier = random_pkce_verifier();
    let challenge = pkce_challenge_s256(&verifier);
    let redirect_to = format!("http://127.0.0.1:{OAUTH_CALLBACK_PORT}{OAUTH_CALLBACK_PATH}");
    let authorize_url = build_authorize_url(provider, &redirect_to, &challenge)?;

    log::info!("Opening browser for Supabase OAuth ({provider})");
    if let Err(e) = open::that(&authorize_url) {
        let diag = format!(
            "open browser for OAuth: {e}; authorize_url_len={}",
            authorize_url.len()
        );
        log::error!("{diag}");
        record_auth_diagnostic(diag);
        return Err(MSG_OAUTH_BROWSER.to_string());
    }

    let query = match timeout(OAUTH_CALLBACK_WAIT, async {
        tokio::select! {
            biased;
            _ = abort_rx => Err(OAUTH_FLOW_SUPERSEDED.to_string()),
            q = read_oauth_callback_once(&listener) => q,
        }
    })
    .await
    {
        Ok(Ok(q)) => q,
        Ok(Err(e)) if e == OAUTH_FLOW_SUPERSEDED => return Err(e),
        Ok(Err(e)) => {
            record_auth_diagnostic(format!("oauth callback I/O: {e}"));
            return Err(MSG_OAUTH_COULD_NOT_START.to_string());
        }
        Err(_elapsed) => {
            record_auth_diagnostic(
                "oauth callback: timed out waiting for browser (tab closed or no redirect)"
                    .to_string(),
            );
            return Err(
                "Sign-in did not complete in the browser. If you closed the tab, try Continue with Google again."
                    .to_string(),
            );
        }
    };
    let (code, err) = parse_oauth_callback_query(&query);
    if let Some(e) = err {
        record_auth_diagnostic(format!("oauth callback provider error: {e}"));
        return Err(
            "Cloud sign-in did not finish in the browser. Try again, or use Help to copy diagnostics if this repeats."
                .to_string(),
        );
    }
    let code = code.ok_or_else(|| {
        record_auth_diagnostic(
            "oauth callback: missing authorization code (redirect URL mismatch?)".to_string(),
        );
        "Cloud sign-in did not finish in the browser. Try again.".to_string()
    })?;

    let body = serde_json::json!({
        "auth_code": code,
        "code_verifier": verifier,
    });
    let resp = post_token("pkce", body).await.map_err(|e| {
        record_auth_diagnostic(format!("oauth token exchange (pkce): {e}"));
        "Cloud sign-in could not be verified. Try again.".to_string()
    })?;
    let status = persist_new_session(resp)?;
    clear_auth_diagnostic();
    Ok(status)
}

/// Browser-based OAuth with PKCE (`google` or `apple`).
pub async fn sign_in_with_oauth(provider: &str) -> Result<SupabaseAuthStatus, String> {
    abort_pending_oauth_sign_in();
    if !is_supabase_env_configured() {
        return Err(
            "Cloud sign-in is not enabled for this build. Your administrator can enable it."
                .to_string(),
        );
    }
    let provider = match provider.trim().to_ascii_lowercase().as_str() {
        "google" => "google",
        "apple" => "apple",
        _ => return Err("Unsupported provider. Use google or apple.".to_string()),
    };
    sign_in_with_oauth_inner(provider).await
}

/// Refresh grant (`grant_type=refresh_token`).
async fn refresh_with_token(refresh_token: &str) -> Result<SupabaseSession, String> {
    let issued = unix_now_secs();
    let body = serde_json::json!({
        "refresh_token": refresh_token,
    });
    let resp = post_token("refresh_token", body).await?;
    let session = session_from_gotrue(resp, issued);
    write_persisted_refresh_payload(&PersistedRefreshPayload {
        refresh_token: session.refresh_token.clone(),
    })?;
    Ok(session)
}

/// Clears memory and on-disk refresh token.
pub fn sign_out() -> Result<(), String> {
    let result = delete_persisted_refresh_payload();
    // Audit F6: poison-resilient assign.
    replace_session(None);
    result
}

/// User-facing copy when a session exists but the access token cannot be renewed.
pub const MSG_CLOUD_SESSION_REFRESH_FAILED: &str =
    "Could not refresh your cloud session. Check your connection, then try again or sign out and sign in.";

fn access_token_fresh_enough() -> bool {
    if !is_supabase_env_configured() {
        return true;
    }
    let now = unix_now_secs();
    let g = session_guard_recoverable();
    match g.as_ref() {
        Some(s) => now < s.expires_at_unix.saturating_sub(120),
        None => false,
    }
}

fn session_may_need_refresh() -> bool {
    if !is_supabase_env_configured() {
        return false;
    }
    if access_token_fresh_enough() {
        return false;
    }
    session_user_id().is_some() || has_persisted_refresh_token()
}

/// Runs GoTrue refresh on a dedicated thread with its own Tokio runtime.
///
/// **Never** call [`tauri::async_runtime::block_on`] from sync IPC: Tauri commands can
/// execute on Tokio worker threads, and nesting `block_on` on the app runtime stalls every
/// webview IPC handler (SSO return, record, window close, etc.).
fn refresh_on_isolated_thread() -> Result<(), String> {
    let handle = std::thread::Builder::new()
        .name("lumen-supabase-refresh".into())
        .spawn(|| {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("refresh runtime: {e}"))?;
            rt.block_on(ensure_fresh_access_token())
        })
        .map_err(|e| format!("spawn refresh thread: {e}"))?;
    handle
        .join()
        .map_err(|_| "refresh thread panicked".to_string())?
}

/// Blocking refresh for sync paths that must have a JWT before an HTTP call (recording, usage).
/// Fast-paths when the in-memory token still has >120 s of lifetime; coalesces concurrent
/// refresh attempts behind [`REFRESH_MUTEX`].
pub fn ensure_fresh_access_token_blocking() -> Result<(), String> {
    if !is_supabase_env_configured() || access_token_fresh_enough() {
        return Ok(());
    }
    let _guard = REFRESH_MUTEX
        .get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| "session refresh lock poisoned".to_string())?;
    if access_token_fresh_enough() {
        return Ok(());
    }
    refresh_on_isolated_thread()
}

/// JWT bearer for Lumen cloud API calls. Returns immediately when the cached token is valid;
/// otherwise refreshes on an isolated thread (never blocks the Tauri async runtime).
pub fn cloud_api_access_token() -> Result<String, String> {
    if let Some(token) = current_access_token_for_turso() {
        return Ok(token);
    }
    ensure_fresh_access_token_blocking()?;
    if let Some(token) = current_access_token_for_turso() {
        return Ok(token);
    }
    if session_user_id().is_some() || has_persisted_refresh_token() {
        Err(MSG_CLOUD_SESSION_REFRESH_FAILED.to_string())
    } else {
        Err("sign in required".to_string())
    }
}

/// True when Supabase reports an in-memory session (matches sidebar "signed in").
pub fn cloud_session_active() -> bool {
    session_user_id().is_some()
}

/// Schedules a non-blocking refresh when the token is near expiry or missing.
pub fn spawn_proactive_token_refresh() {
    if !session_may_need_refresh() {
        return;
    }
    if PROACTIVE_REFRESH_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    tauri::async_runtime::spawn(async {
        struct ClearInFlight;
        impl Drop for ClearInFlight {
            fn drop(&mut self) {
                PROACTIVE_REFRESH_IN_FLIGHT.store(false, Ordering::SeqCst);
            }
        }
        let _guard = ClearInFlight;
        if let Err(e) = ensure_fresh_access_token().await {
            log::debug!("proactive Supabase session refresh: {e}");
        }
    });
}

pub fn auth_status() -> Result<SupabaseAuthStatus, String> {
    let supabase_url_configured = is_supabase_env_configured();
    // Read-only — never block on network here; SSO return and sidebar mount call this often.
    spawn_proactive_token_refresh();
    // Audit F6: poison-resilient read.
    let g = session_guard_recoverable();
    let (signed_in, user_id, user_email) = match g.as_ref() {
        Some(s) => (
            true,
            Some(s.user_id.clone()).filter(|id| !id.is_empty()),
            s.email.clone().filter(|e| !e.trim().is_empty()),
        ),
        None => (false, None, None),
    };
    Ok(SupabaseAuthStatus {
        signed_in,
        user_id,
        user_email,
        supabase_url_configured,
    })
}

/// Captures the authenticated account for a transcript operation. Credentials
/// and session generation never travel to logs or the frontend.
pub(crate) struct TranscriptActorSnapshot {
    pub user_id: String,
    token: zeroize::Zeroizing<String>,
    generation: u64,
}
static SESSION_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn replace_session(value: Option<SupabaseSession>) {
    let mut held = session_guard_recoverable();
    SESSION_GENERATION.fetch_add(1, Ordering::SeqCst);
    *held = value;
}
impl TranscriptActorSnapshot {
    pub fn capture() -> Result<Self, String> {
        let held = session_guard_recoverable();
        let session = held
            .as_ref()
            .ok_or("Sign in to manage transcript backups.")?;
        if session.user_id.trim().is_empty()
            || session.user_id.trim() != session.user_id
            || session.access_token.is_empty()
            || unix_now_secs() >= session.expires_at_unix
        {
            return Err("Sign in again to manage transcript backups.".into());
        }
        Ok(Self {
            user_id: session.user_id.clone(),
            token: zeroize::Zeroizing::new(session.access_token.clone()),
            generation: SESSION_GENERATION.load(Ordering::SeqCst),
        })
    }
    pub fn with_current<T>(&self, action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let held = session_guard_recoverable();
        let matches = held.as_ref().is_some_and(|session| {
            session.user_id == self.user_id
                && session.access_token == *self.token
                && unix_now_secs() < session.expires_at_unix
                && SESSION_GENERATION.load(Ordering::SeqCst) == self.generation
        });
        if !matches {
            return Err("Account session changed; retry the transcript operation.".into());
        }
        // Hold the session lock through the local commit. Sign-out cannot
        // interleave between validation and installing an account's key.
        action()
    }
    pub fn ensure_current(&self) -> Result<(), String> {
        self.with_current(|| Ok(()))
    }
}

/// Stable account id for Turso pull cursors when signed in.
pub fn session_user_id() -> Option<String> {
    let g = session_mtx().lock().ok()?;
    let u = g.as_ref()?.user_id.clone();
    if u.is_empty() {
        None
    } else {
        Some(u)
    }
}

/// JWT bearer for Turso after [`ensure_fresh_access_token`] (or on cold paths where refresh is not
/// yet possible). Returns the access token until **hard** expiry — not the last 120s of lifetime.
/// Treating the final two minutes as "missing" breaks `remote_credentials` when a proactive
/// refresh fails offline while the JWT is still valid for Turso.
pub fn current_access_token_for_turso() -> Option<String> {
    let g = session_mtx().lock().ok()?;
    let s = g.as_ref()?;
    if unix_now_secs() >= s.expires_at_unix {
        return None;
    }
    Some(s.access_token.clone())
}

pub fn has_usable_access_token() -> bool {
    current_access_token_for_turso().is_some()
}

/// True when a refresh token file exists (cold start can exchange it before the first Turso ping).
pub fn has_persisted_refresh_token() -> bool {
    read_persisted_refresh_payload().is_some()
}

/// Sends Supabase GoTrue password recovery email (`/auth/v1/recover`).
pub async fn request_password_reset(email: &str) -> Result<(), String> {
    if !is_supabase_env_configured() {
        return Err(
            "Cloud sign-in is not enabled for this build. Your administrator can enable it."
                .to_string(),
        );
    }
    let trimmed = email.trim();
    if trimmed.is_empty() {
        return Err("Enter the email address for your account.".to_string());
    }
    let base = supabase_url_trimmed().ok_or_else(|| "LUMEN_SUPABASE_URL is not set".to_string())?;
    let anon = supabase_anon_key_trimmed()
        .ok_or_else(|| "LUMEN_SUPABASE_ANON_KEY is not set".to_string())?;
    let url = format!("{base}/auth/v1/recover");
    let client = reqwest::Client::new();
    let res = client
        .post(&url)
        .header("apikey", &anon)
        .header("Authorization", format!("Bearer {anon}"))
        .json(&serde_json::json!({ "email": trimmed }))
        .send()
        .await
        .map_err(|e| format!("recover request: {e}"))?;
    let status = res.status();
    let text = res.text().await.map_err(|e| format!("recover body: {e}"))?;
    if !status.is_success() {
        return Err(parse_gotrue_error(status, &text));
    }
    Ok(())
}

/// Deletes the signed-in user at GoTrue (`DELETE /auth/v1/user`) using the current access token,
/// then clears the local session and refresh token file.
pub async fn delete_current_user() -> Result<(), String> {
    if !is_supabase_env_configured() {
        return Err(
            "Cloud sign-in is not enabled for this build. Your administrator can enable it."
                .to_string(),
        );
    }
    ensure_fresh_access_token().await?;
    let (base, anon, access_token) = {
        // Audit F6: poison-resilient read.
        let g = session_guard_recoverable();
        let Some(s) = g.as_ref() else {
            return Err("You are not signed in.".to_string());
        };
        (
            supabase_url_trimmed().ok_or_else(|| "LUMEN_SUPABASE_URL is not set".to_string())?,
            supabase_anon_key_trimmed()
                .ok_or_else(|| "LUMEN_SUPABASE_ANON_KEY is not set".to_string())?,
            s.access_token.clone(),
        )
    };
    let url = format!("{base}/auth/v1/user");
    let client = reqwest::Client::new();
    let res = client
        .delete(&url)
        .header("apikey", &anon)
        .header("Authorization", format!("Bearer {access_token}"))
        .send()
        .await
        .map_err(|e| format!("delete user request: {e}"))?;
    let status = res.status();
    let text = res
        .text()
        .await
        .map_err(|e| format!("delete user body: {e}"))?;
    if !status.is_success() {
        return Err(parse_gotrue_error(status, &text));
    }
    sign_out()?;
    Ok(())
}

/// Refreshes via GoTrue when the access token is missing or near expiry, using the in-memory or
/// persisted refresh token.
pub async fn ensure_fresh_access_token() -> Result<(), String> {
    if !is_supabase_env_configured() {
        return Ok(());
    }
    let now = unix_now_secs();
    let refresh_from_memory: Option<String> = {
        // Audit F6: poison-resilient read.
        let g = session_guard_recoverable();
        match g.as_ref() {
            Some(s) if now < s.expires_at_unix - 120 => return Ok(()),
            Some(s) => Some(s.refresh_token.clone()),
            None => None,
        }
    };
    let refresh_token = match refresh_from_memory {
        Some(rt) => rt,
        None => match read_persisted_refresh_payload() {
            Some(p) => p.refresh_token,
            None => return Ok(()),
        },
    };
    let session = refresh_with_token(&refresh_token).await?;
    // Audit F6: poison-resilient assign.
    replace_session(Some(session));
    Ok(())
}

/// Loads a persisted refresh token and exchanges it for a session (app cold start).
pub async fn restore_session_from_disk() -> Result<(), String> {
    // `seed_debug_api_session_from_env` runs before Tauri setup. Keep that
    // explicit debug identity authoritative instead of restoring a human
    // keychain session over it during startup.
    #[cfg(debug_assertions)]
    if debug_replay_requested() {
        return Ok(());
    }

    if !is_supabase_env_configured() {
        return Ok(());
    }
    let Some(p) = read_persisted_refresh_payload() else {
        return Ok(());
    };
    let session = refresh_with_token(&p.refresh_token).await?;
    // Audit F6: poison-resilient assign.
    replace_session(Some(session));
    Ok(())
}

#[cfg(test)]
/// Serializes tests that mutate the process-global auth session. Production
/// auth remains concurrent; this guard exists solely because a test session is
/// shared by every Rust test thread in this process.
pub fn test_session_guard() -> std::sync::MutexGuard<'static, ()> {
    TEST_SESSION_MUTEX
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Clears the synthetic session and test persistence in memory. Unit tests must
/// never erase the owner's refresh token or keychain entry through `sign_out`.
#[cfg(test)]
pub fn test_reset_session_and_disk() {
    replace_session(None);
    *crate::sync_util::safe_lock(&TEST_REFRESH_TOKEN) = None;
}

/// Seeds an in-memory session for tests that exercise [`crate::sync::turso::remote_credentials`].
#[cfg(test)]
pub fn test_seed_session_with_access_token(access_token: &str) {
    test_seed_session_for_user_with_access_token("test-user-id", access_token);
}

/// Seeds an in-memory session with a specific Supabase `user.id` (for multi-tenant tests).
#[cfg(test)]
pub fn test_seed_session_for_user_with_access_token(user_id: &str, access_token: &str) {
    let now = unix_now_secs();
    replace_session(Some(SupabaseSession {
        user_id: user_id.into(),
        email: Some("tester@example.com".into()),
        access_token: access_token.into(),
        refresh_token: "test-refresh-token".into(),
        expires_at_unix: now + 10_000,
    }));
}

/// Seeds a session whose JWT expires in `secs_left` seconds (may be negative for already-expired).
#[cfg(test)]
pub fn test_seed_session_expiring_in_secs(access_token: &str, secs_left: i64) {
    let now = unix_now_secs();
    replace_session(Some(SupabaseSession {
        user_id: "test-user-id".into(),
        email: Some("tester@example.com".into()),
        access_token: access_token.into(),
        refresh_token: "test-refresh-token".into(),
        expires_at_unix: now + secs_left,
    }));
}

#[cfg(test)]
mod test_session_reset_tests {
    use super::*;

    #[test]
    fn conflicting_refresh_records_do_not_restore_a_stale_token() {
        let payload = |value: &str| PersistedRefreshPayload {
            refresh_token: value.into(),
        };
        assert!(
            choose_refresh_payload(payload("synthetic-old"), Some(payload("synthetic-new")))
                .is_none()
        );
        assert_eq!(
            choose_refresh_payload(payload("synthetic-same"), Some(payload("synthetic-same")))
                .unwrap()
                .refresh_token,
            "synthetic-same"
        );
    }

    #[test]
    fn failed_protected_logout_does_not_claim_deletion_or_remove_recovery_file() {
        use crate::credential_store::{testing::Store, CredentialError};
        let dir = std::env::temp_dir().join(format!("lumen-logout-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("synthetic-refresh.json");
        std::fs::write(&path, b"synthetic-refresh").unwrap();
        let store = Store {
            delete_error: Some(CredentialError::Locked),
            ..Store::default()
        };
        assert!(delete_refresh_with_store(&store, "synthetic", "account", &path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"synthetic-refresh");
        delete_refresh_with_store(&Store::default(), "synthetic", "account", &path).unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn canonical_test_persistence_round_trips_without_os_storage() {
        let _env = crate::sync_util::test_env_lock();
        let _session = test_session_guard();
        test_reset_session_and_disk();
        assert!(read_persisted_refresh_payload().is_none());
        write_persisted_refresh_payload(&PersistedRefreshPayload {
            refresh_token: "synthetic-persisted-token".into(),
        })
        .unwrap();
        assert_eq!(
            read_persisted_refresh_payload().unwrap().refresh_token,
            "synthetic-persisted-token"
        );
        delete_persisted_refresh_payload().unwrap();
        assert!(read_persisted_refresh_payload().is_none());
    }

    #[test]
    fn resetting_test_session_never_accesses_persisted_credentials() {
        let _env = crate::sync_util::test_env_lock();
        let _session = test_session_guard();
        struct RestoreDeletePermission(bool);
        impl Drop for RestoreDeletePermission {
            fn drop(&mut self) {
                TEST_FORBID_PERSISTED_DELETE.set(self.0);
            }
        }
        let _restore = RestoreDeletePermission(TEST_FORBID_PERSISTED_DELETE.replace(true));
        test_seed_session_with_access_token("synthetic-access-token");
        *crate::sync_util::safe_lock(&TEST_REFRESH_TOKEN) = Some("synthetic-refresh-token".into());
        assert!(session_guard_recoverable().is_some());
        test_reset_session_and_disk();
        assert!(session_guard_recoverable().is_none());
        assert!(crate::sync_util::safe_lock(&TEST_REFRESH_TOKEN).is_none());
        test_reset_session_and_disk();
    }
}

#[cfg(test)]
mod cloud_api_access_token_tests {
    use super::{
        cloud_api_access_token, test_reset_session_and_disk, test_seed_session_expiring_in_secs,
        test_session_guard,
    };

    #[test]
    fn cloud_api_access_token_behavior() {
        let _session = test_session_guard();
        test_reset_session_and_disk();
        assert!(cloud_api_access_token().is_err());

        test_seed_session_expiring_in_secs("jwt-fresh", 3600);
        assert_eq!(cloud_api_access_token().ok().as_deref(), Some("jwt-fresh"));

        test_reset_session_and_disk();
        test_seed_session_expiring_in_secs("jwt-expired", -10);
        let err = cloud_api_access_token().expect_err("expected refresh failure");
        assert!(
            err.contains("Could not refresh your cloud session"),
            "unexpected error: {err}"
        );

        test_reset_session_and_disk();
    }
}

#[cfg(all(test, debug_assertions))]
mod debug_live_replay_session_tests {
    use super::{debug_api_session, debug_replay_requested_values};

    #[test]
    fn debug_replay_session_is_trimmed_in_memory_and_time_bounded() {
        let session = debug_api_session("  local-test-token  ", " test-user-id ", 100)
            .expect("non-empty token and user id");
        assert_eq!(session.user_id, "test-user-id");
        assert_eq!(session.access_token, "local-test-token");
        assert_eq!(session.expires_at_unix, 43_300);
        assert_eq!(session.refresh_token, "");
        assert!(debug_api_session("   ", "test-user-id", 100).is_none());
        assert!(debug_api_session("token", "   ", 100).is_none());
    }

    #[test]
    fn debug_replay_requires_both_explicit_identity_values() {
        assert!(debug_replay_requested_values(
            Some("1"),
            Some(" /tmp/lumen-test "),
            Some(" replay-token "),
            Some(" replay-user-id ")
        ));
        assert!(!debug_replay_requested_values(
            Some("1"),
            Some("/tmp/lumen-test"),
            Some("token"),
            None
        ));
        assert!(!debug_replay_requested_values(
            Some("1"),
            Some("/tmp/lumen-test"),
            None,
            Some("user-id")
        ));
        assert!(!debug_replay_requested_values(
            Some("1"),
            None,
            Some("token"),
            Some("user-id")
        ));
        assert!(!debug_replay_requested_values(
            Some("1"),
            Some("  "),
            Some("token"),
            Some("user-id")
        ));
        assert!(!debug_replay_requested_values(
            None,
            Some("/tmp/lumen-test"),
            Some("token"),
            Some("user-id")
        ));
        assert!(!debug_replay_requested_values(
            Some("true"),
            Some("/tmp/lumen-test"),
            Some("token"),
            Some("user-id")
        ));
    }

    #[test]
    fn background_mode_needs_the_exact_opt_in_value() {
        use super::background_requested_value;
        assert!(background_requested_value(Some("1")));
        assert!(background_requested_value(Some(" 1 ")));
        assert!(!background_requested_value(Some("true")));
        assert!(!background_requested_value(Some("0")));
        assert!(!background_requested_value(Some("")));
        assert!(!background_requested_value(None));
    }

    #[test]
    fn background_mode_is_inert_without_the_replay_tuple() {
        use super::background_replay_active_values;
        assert!(background_replay_active_values(true, Some("1")));
        assert!(!background_replay_active_values(false, Some("1")));
        assert!(!background_replay_active_values(true, None));
        assert!(!background_replay_active_values(false, None));
    }
}

#[cfg(test)]
mod turso_access_token_tests {
    use super::{
        current_access_token_for_turso, test_reset_session_and_disk,
        test_seed_session_expiring_in_secs, test_session_guard,
    };

    #[test]
    fn access_token_for_turso_available_inside_last_two_minutes_of_jwt_lifetime() {
        let _session = test_session_guard();
        test_reset_session_and_disk();
        test_seed_session_expiring_in_secs("jwt-near-expiry", 90);
        assert_eq!(
            current_access_token_for_turso().as_deref(),
            Some("jwt-near-expiry")
        );
        test_reset_session_and_disk();
    }

    #[test]
    fn access_token_for_turso_absent_after_hard_expiry() {
        let _session = test_session_guard();
        test_reset_session_and_disk();
        test_seed_session_expiring_in_secs("jwt-expired", -10);
        assert!(current_access_token_for_turso().is_none());
        test_reset_session_and_disk();
    }
}

#[cfg(test)]
mod oauth_success_page_tests {
    use super::oauth_success_page_html;

    #[test]
    fn success_page_includes_branded_copy_and_close_hint() {
        let html = oauth_success_page_html();
        assert!(html.contains("Signed in"));
        assert!(html.contains("Return to the Lumen app"));
        assert!(html.contains("close this browser tab"));
    }
}

#[cfg(test)]
mod pkce_tests {
    use super::pkce_challenge_s256;

    #[test]
    fn pkce_challenge_s256_known_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        // Matches `printf ... | openssl dgst -sha256 -binary | openssl base64 | tr '+/' '-_' | tr -d '='`
        assert_eq!(
            pkce_challenge_s256(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}

/// Regression tests for the persisted refresh-token round-trip. These exercise the
/// file fallback path directly so they never reach the real OS keychain: the bug
/// they lock in is that a previously-written refresh payload is still readable on
/// the next launch (which was broken when the keychain branch was added to writes
/// without a matching read).
#[cfg(test)]
mod refresh_payload_persistence_tests {
    use super::{read_file_refresh_payload, write_file_refresh_payload, PersistedRefreshPayload};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn tmp_path(name: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "lumen-test-refresh-{}-{}-{}.json",
            std::process::id(),
            n,
            name,
        ))
    }

    #[test]
    fn file_round_trip_preserves_refresh_token() {
        let path = tmp_path("round-trip");
        let _ = std::fs::remove_file(&path);
        let payload = PersistedRefreshPayload {
            refresh_token: "rt_round_trip_abcdef-12345".to_string(),
        };
        write_file_refresh_payload(&path, &payload).expect("write");
        let read = read_file_refresh_payload(&path).expect("read");
        assert_eq!(read.refresh_token, payload.refresh_token);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn failed_file_publication_preserves_existing_destination_and_removes_staging() {
        let root = tmp_path("publish-failure");
        let path = root.join("destination");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("sentinel"), b"synthetic").unwrap();
        let payload = PersistedRefreshPayload {
            refresh_token: "synthetic-refresh".into(),
        };
        assert!(write_file_refresh_payload(&path, &payload).is_err());
        assert_eq!(std::fs::read(path.join("sentinel")).unwrap(), b"synthetic");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn read_returns_none_when_file_missing() {
        let path = tmp_path("missing");
        let _ = std::fs::remove_file(&path);
        assert!(read_file_refresh_payload(&path).is_none());
    }

    #[test]
    fn read_returns_none_for_unparseable_payload() {
        let path = tmp_path("garbage");
        std::fs::write(&path, b"not-json").expect("seed");
        assert!(read_file_refresh_payload(&path).is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    #[test]
    fn file_is_chmod_0600_after_write() {
        use std::os::unix::fs::PermissionsExt;
        let path = tmp_path("perms");
        let _ = std::fs::remove_file(&path);
        write_file_refresh_payload(
            &path,
            &PersistedRefreshPayload {
                refresh_token: "rt_perms".into(),
            },
        )
        .expect("write");
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod transcript_actor_tests {
    use super::*;
    #[test]
    fn transcript_actor_rejects_empty_expired_and_changed_sessions() {
        let _guard = test_session_guard();
        replace_session(None);
        assert!(TranscriptActorSnapshot::capture().is_err());
        test_seed_session_for_user_with_access_token("", "synthetic");
        assert!(TranscriptActorSnapshot::capture().is_err());
        test_seed_session_expiring_in_secs("synthetic", -1);
        assert!(TranscriptActorSnapshot::capture().is_err());
        test_seed_session_for_user_with_access_token("account-a", "synthetic");
        let actor = TranscriptActorSnapshot::capture().unwrap();
        assert!(actor.ensure_current().is_ok());
        test_seed_session_for_user_with_access_token("account-b", "synthetic-b");
        let mut committed = false;
        assert!(actor
            .with_current(|| {
                committed = true;
                Ok(())
            })
            .is_err());
        assert!(!committed);
        test_seed_session_for_user_with_access_token("account-a", "synthetic");
        assert!(
            actor.ensure_current().is_err(),
            "A to B to A must invalidate an outstanding operation"
        );
        replace_session(None);
    }
}
