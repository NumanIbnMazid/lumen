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
    if !replay_opt_in.is_some_and(|value| value.trim() == "1") {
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

/// Lumen-owned local state directory for this process.
///
/// `LUMEN_TEST_DATA_DIR` works only in debug builds after the explicit
/// `LUMEN_TEST_REPLAY=1` opt-in plus the replay token and test-user id. It is
/// intentionally ignored by release builds so runtime storage cannot be
/// redirected by environment.
pub fn lumen_data_dir() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(path) = debug_replay_data_root_from_values(
        std::env::var("LUMEN_TEST_REPLAY").ok().as_deref(),
        std::env::var("LUMEN_TEST_DATA_DIR").ok().as_deref(),
        std::env::var("LUMEN_TEST_API_TOKEN").ok().as_deref(),
        std::env::var("LUMEN_TEST_API_USER_ID").ok().as_deref(),
    ) {
        return path;
    }

    normal_lumen_data_dir()
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::debug_replay_data_root_from_values;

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
