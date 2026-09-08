//! Small sync helpers used across the crate.

use std::sync::{Mutex, MutexGuard};

/// Lock a `std::sync::Mutex` without panicking on poison — recovers the inner value.
pub fn safe_lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The one lock every test that reads or writes process environment must hold.
///
/// Process environment is global to the test binary, and libtest runs tests in
/// parallel threads of one process. So a test that sets `LUMEN_TEST_REPLAY` is
/// not only changing its own world — it is changing the world of every test
/// running at that instant, including ones that never mention env at all.
///
/// That is not hypothetical here. `ipc::cloud_sync::tests::
/// unconfigured_url_reports_fully_disabled_and_calm` carried a comment saying
/// it was env-free and "can never contribute to the documented parallel-run
/// flake class". It was wrong: `build_status_summary` calls
/// `isolated_debug_replay_active()`, which reads four env vars, and while
/// `sync::turso`'s replay test had them set the status came back as the replay
/// message instead of `None`. Measured: one to three failures per full
/// `cargo test` run on `main`, varying between runs, every one passing alone.
///
/// A module-private lock cannot fix that, because the two tests were in
/// different modules with different locks. This one is crate-wide on purpose.
/// When a test also needs `test_session_guard`, acquire this lock first.
///
/// It is not poison-aware by accident: a test that panics while holding it must
/// not wedge every later env test behind a poisoned mutex, because the panic is
/// already the failure being reported.
#[cfg(test)]
pub fn test_env_lock() -> MutexGuard<'static, ()> {
    static ENV: Mutex<()> = Mutex::new(());
    safe_lock(&ENV)
}

/// The lock every test using the boundary-planning test barrier must hold.
///
/// `BOUNDARY_PLANNING_TEST_BARRIER` is a single global slot, so installing a
/// barrier *overwrites* whatever was there — dropping the previous test's
/// `entered` sender and turning its `recv_timeout` into `Disconnected` rather
/// than a timeout. Five tests install into that one slot, and libtest runs them
/// in parallel threads of one process, so under load they clobbered each other.
///
/// Measured on `main`: `paused_engine_row_and_timeline_planning_do_not_delay_-
/// real_tail_or_fifo`, `paused_boundary_planner_releases_session_and_exits_-
/// after_teardown` and `paused_max_boundary_planner_is_cancelled_by_stop_and_-
/// reconnect_while_pause_is_held` failed in varying combinations, one to three
/// per full run, every one passing alone.
///
/// The lock is acquired inside `install_boundary_planning_test_barrier` and
/// handed back as a guard, so a test cannot install a barrier without holding
/// it. Making the slot per-meeting would also work and is a larger change than
/// this earns.
#[cfg(test)]
pub fn test_boundary_planner_lock() -> MutexGuard<'static, ()> {
    static PLANNER: Mutex<()> = Mutex::new(());
    safe_lock(&PLANNER)
}

/// Sets environment variables for the body of one test, restores whatever was
/// there before, and holds [`test_env_lock`] throughout.
///
/// Three separate bugs made this necessary, and each one alone was survivable:
///
/// 1. Tests in different modules used **different** locks, or none, so their
///    writes overlapped.
/// 2. Two injector tests set `LUMEN_TEST_REPLAY` and friends and **never
///    removed them**, so from the moment either ran, every later test in the
///    process was in replay mode.
/// 3. The reader that noticed — `ipc::cloud_sync::tests::unconfigured_url_-
///    reports_fully_disabled_and_calm` — took no lock at all, because its own
///    comment said it was env-free. `build_status_summary` reaches
///    `isolated_debug_replay_active()`, which reads four env vars.
///
/// Together they produced one to three failures per full `cargo test` run on
/// `main`, varying between runs, every one passing in isolation — and reading
/// as somebody's regression rather than as tests colliding.
///
/// `Drop` restores before the guard releases the lock: the next test to take
/// the lock must not find a leftover value, and a test that had a real value
/// before must get it back.
#[cfg(test)]
pub struct TestEnvVars {
    saved: Vec<(&'static str, Option<String>)>,
    _guard: MutexGuard<'static, ()>,
}

#[cfg(test)]
impl TestEnvVars {
    /// Takes the lock, saves the current values, then sets the new ones.
    pub fn set(pairs: &[(&'static str, String)]) -> Self {
        Self::set_with_guard(pairs, test_env_lock())
    }

    /// Uses an already-held environment lock without acquiring it again.
    /// Acquire that lock before the session guard in tests that need both;
    /// construct this scope afterward so values restore before either unlocks.
    pub fn set_with_guard(
        pairs: &[(&'static str, String)],
        guard: MutexGuard<'static, ()>,
    ) -> Self {
        let saved = pairs
            .iter()
            .map(|(key, value)| {
                let previous = std::env::var(key).ok();
                std::env::set_var(key, value);
                (*key, previous)
            })
            .collect();
        Self {
            saved,
            _guard: guard,
        }
    }
}

#[cfg(test)]
impl Drop for TestEnvVars {
    fn drop(&mut self) {
        for (key, previous) in &self.saved {
            match previous {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{test_env_lock, TestEnvVars};
    use std::sync::mpsc;

    #[test]
    fn existing_env_guard_restores_values_before_next_reader() {
        const KEY: &str = "LUMEN_TEST_ENV_GUARD_RESTORATION";
        let guard = test_env_lock();
        let previous = std::env::var(KEY).ok();
        let scope = TestEnvVars::set_with_guard(&[(KEY, "temporary".into())], guard);
        assert_eq!(std::env::var(KEY).as_deref(), Ok("temporary"));
        let (started_tx, started_rx) = mpsc::channel();
        let (read_tx, read_rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            let _guard = test_env_lock();
            read_tx.send(std::env::var(KEY).ok()).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(matches!(read_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        drop(scope);
        assert_eq!(read_rx.recv().unwrap(), previous);
        reader.join().unwrap();
    }
}
