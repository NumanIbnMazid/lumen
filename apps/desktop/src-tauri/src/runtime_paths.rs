//! Process-local storage roots.
//!
//! Release builds always use the user's `~/.lumen` directory. Debug live
//! replays may opt into a separate root so vendor fixtures cannot touch a
//! person's sessions, recordings, entitlement cache, or usage outbox.

use std::path::PathBuf;

fn normal_lumen_data_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".lumen")
}

#[cfg(debug_assertions)]
fn debug_replay_data_root_from_values(
    replay_opt_in: Option<&str>,
    data_dir: Option<&str>,
    token: Option<&str>,
    user_id: Option<&str>,
) -> Option<PathBuf> {
    if replay_opt_in.is_none_or(|value| value.trim() != "1") {
        return None;
    }
    let data_dir = data_dir?.trim();
    let token = token?.trim();
    let user_id = user_id?.trim();
    if data_dir.is_empty() || token.is_empty() || user_id.is_empty() {
        return None;
    }
    Some(PathBuf::from(data_dir))
}

/// True when this process is a Rust test harness rather than the app.
///
/// `cfg!(test)` alone is not the answer. It is set only while compiling *this*
/// crate's own unit tests; an integration test in `tests/` links the library
/// compiled **without** it, so the constant reads `false` there even though the
/// process is plainly a test binary. That was measured, not assumed. What both
/// shapes share is that cargo puts the harness under `target/<…>/deps/`, while
/// `cargo run`, `cargo tauri dev` and an installed bundle never live there.
///
/// Memoised: `lumen_data_dir()` is called on every decrypt, every db open and
/// every entitlement read, and this must not become a syscall per call.
#[cfg(debug_assertions)]
fn is_test_process() -> bool {
    static IS_TEST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS_TEST.get_or_init(|| {
        cfg!(test)
            || std::env::current_exe().is_ok_and(|exe| {
                exe.parent()
                    .and_then(|dir| dir.file_name())
                    .is_some_and(|name| name == std::ffi::OsStr::new("deps"))
            })
    })
}

/// Scratch data root used in place of `~/.lumen` when this process is a test.
///
/// Per-**process**, not per-test, and deliberately not implemented by rewriting
/// `HOME` or `LUMEN_TEST_DATA_DIR`: those are process-global and would race
/// libtest's parallel threads.
#[cfg(debug_assertions)]
fn test_data_root() -> PathBuf {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("lumen-test-root-{}", std::process::id()));
        // Created eagerly so a caller that `read_dir`s the root behaves the same
        // way it would against a real install — the redirect should be invisible.
        let _ = std::fs::create_dir_all(&root);
        root
    })
    .clone()
}

/// Lumen-owned local state directory for this process.
///
/// `LUMEN_TEST_DATA_DIR` works only in debug builds after the explicit
/// `LUMEN_TEST_REPLAY=1` opt-in plus the replay token and test-user id. It is
/// intentionally ignored by release builds so runtime storage cannot be
/// redirected by environment.
///
/// A debug **test** process never resolves the real `~/.lumen` (LUM-0162). The
/// previous shape redirected only when all four replay variables were present,
/// so a bare `cargo test` — which sets none of them — fell through to the
/// developer's live meeting store. That was not theoretical: three tests were
/// writing files into it on every run. A control that fails open is not a
/// control, so the fallback is now a per-process scratch root.
pub fn lumen_data_dir() -> PathBuf {
    // Checked before the test guard so the app-driving replay harness keeps
    // its four-variable contract unchanged.
    if let Some(path) = debug_replay_data_root() {
        return path;
    }

    #[cfg(debug_assertions)]
    if is_test_process() {
        return test_data_root();
    }

    normal_lumen_data_dir()
}

/// The disposable data root of a debug live replay, when this process is one:
/// a debug build given the explicit `LUMEN_TEST_REPLAY=1` opt-in plus the data
/// dir, the replay token and the test-user id. `None` in every release build
/// and in a debug build without the whole tuple, so development-only output
/// keyed on it can never land beside a person's meetings (LUM-0333).
pub fn debug_replay_data_root() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    {
        debug_replay_data_root_from_values(
            std::env::var("LUMEN_TEST_REPLAY").ok().as_deref(),
            std::env::var("LUMEN_TEST_DATA_DIR").ok().as_deref(),
            std::env::var("LUMEN_TEST_API_TOKEN").ok().as_deref(),
            std::env::var("LUMEN_TEST_API_USER_ID").ok().as_deref(),
        )
    }
    #[cfg(not(debug_assertions))]
    {
        None
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::{
        debug_replay_data_root_from_values, is_test_process, lumen_data_dir, normal_lumen_data_dir,
        test_data_root,
    };

    /// LUM-0162. Red before the fix: with no replay variables set — which is
    /// what a bare `cargo test` gives you — `lumen_data_dir()` returned
    /// `normal_lumen_data_dir()` verbatim, i.e. the developer's live `~/.lumen`.
    ///
    /// Phrased against `normal_lumen_data_dir()` rather than a literal `$HOME`
    /// so it holds whether or not the caller exported the replay quartet; both
    /// arms must stay off the real root.
    #[test]
    fn test_process_never_resolves_the_real_lumen_data_root() {
        let resolved = lumen_data_dir();
        let real = normal_lumen_data_dir();
        assert!(
            !resolved.starts_with(&real),
            "test process resolved the real data root: {} is under {}",
            resolved.display(),
            real.display()
        );
    }

    /// The guard above is only worth something if the detector fires. If this
    /// goes red the redirect is silently off and the suite is writing to
    /// `~/.lumen` again — which is exactly how LUM-0162 stayed invisible.
    #[test]
    fn this_process_is_recognised_as_a_test_process() {
        assert!(is_test_process());
    }

    /// A redirect nothing can write to would just move the failure. Prove the
    /// scratch root is a real, writable directory.
    #[test]
    fn test_scratch_root_is_a_real_writable_directory() {
        let root = test_data_root();
        assert!(root.is_dir(), "scratch root missing: {}", root.display());
        let probe = root.join(format!("probe-{}.tmp", uuid::Uuid::new_v4()));
        std::fs::write(&probe, b"x").expect("scratch root must be writable");
        std::fs::remove_file(&probe).expect("cleanup");
    }

    #[test]
    fn debug_root_requires_all_explicit_replay_values() {
        assert_eq!(
            debug_replay_data_root_from_values(
                Some("1"),
                Some(" /tmp/lumen-test "),
                Some("token"),
                Some("user")
            ),
            Some(std::path::PathBuf::from("/tmp/lumen-test"))
        );
        assert!(debug_replay_data_root_from_values(
            Some("1"),
            Some("/tmp/lumen-test"),
            None,
            Some("user")
        )
        .is_none());
        assert!(debug_replay_data_root_from_values(
            Some("1"),
            Some("/tmp/lumen-test"),
            Some("token"),
            None
        )
        .is_none());
        assert!(debug_replay_data_root_from_values(
            Some("1"),
            Some("  "),
            Some("token"),
            Some("user")
        )
        .is_none());
        assert!(debug_replay_data_root_from_values(
            None,
            Some("/tmp/lumen-test"),
            Some("token"),
            Some("user")
        )
        .is_none());
    }
}
