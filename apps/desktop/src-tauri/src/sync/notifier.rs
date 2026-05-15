//! Cross-thread notify channel for the cloud sync worker (brief 0014 §D.5 v2).
//!
//! The legacy push worker polled `sync_state` every 120 s. That stranded a meeting if the user
//! quit Lumen within two minutes of finishing it, and it left the sync engine ignorant of fresh
//! local writes — even a manual edit had to wait for the next tick.
//!
//! This module bridges the two halves: `DbHandle::sync_enqueue_row_push_conn` calls
//! [`pulse_local_change`] right after a row lands in `sync_state` with `pending_push`, and the
//! background worker in [`super::push_tick`] awaits [`notified`]. A short debounce in the worker
//! coalesces bursts (e.g. a finalize that re-enqueues 720 transcript rows in one transaction).
//!
//! Two atomics support the same loop:
//!
//! * [`set_recording_active`] / [`is_recording_active`] — while a meeting is recording, the worker
//!   uses a longer debounce so live transcript inserts don't trigger a Turso round-trip every
//!   couple of seconds. Pulls are also skipped to keep the live-capture critical path cool.
//! * [`record_local_change_at_unix_ms`] / [`last_local_change_at_unix_ms`] — surfaced in
//!   diagnostics so the UI can report "saved" vs "saving" without scanning `sync_state`.
//!
//! Both atomics are deliberately lock-free and best-effort. A missed pulse is recovered by the
//! idle ticker in [`super::push_tick`] (currently 15 min) and by the shutdown flush wired in
//! `main.rs`.

use std::sync::{
    atomic::{AtomicBool, AtomicI64, Ordering},
    OnceLock,
};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::Notify;

static NOTIFY: OnceLock<Notify> = OnceLock::new();
static IS_RECORDING: AtomicBool = AtomicBool::new(false);
static LAST_LOCAL_CHANGE_UNIX_MS: AtomicI64 = AtomicI64::new(0);

fn notify_handle() -> &'static Notify {
    NOTIFY.get_or_init(Notify::new)
}

fn unix_ms_wall_clock() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_millis().min(i128::from(i64::MAX) as u128)) as i64)
        .unwrap_or(0)
}

/// Best-effort wake-up signal for the cloud sync worker. Safe to call from any thread,
/// including inside a `rusqlite::Connection` borrow — it only touches a single `Notify`.
///
/// Records the wall-clock time of the change so diagnostics can show "saved 3 s ago" without
/// scanning `sync_state` on every UI poll.
pub fn pulse_local_change() {
    LAST_LOCAL_CHANGE_UNIX_MS.store(unix_ms_wall_clock(), Ordering::SeqCst);
    notify_handle().notify_one();
}

/// Returns a future that resolves when [`pulse_local_change`] is called.
pub async fn notified() {
    notify_handle().notified().await;
}

/// Sets the live-recording flag; the sync worker reads this to lengthen its debounce.
pub fn set_recording_active(active: bool) {
    IS_RECORDING.store(active, Ordering::SeqCst);
}

/// True while a meeting is actively being captured. Worker uses a longer debounce in that case.
pub fn is_recording_active() -> bool {
    IS_RECORDING.load(Ordering::SeqCst)
}

/// Wall-clock Unix ms of the most recent [`pulse_local_change`] (0 if none in this process).
#[allow(dead_code)] // Reserved for future "saved 3 s ago" UI when last_successful_sync_at is unset.
pub fn last_local_change_at_unix_ms() -> i64 {
    LAST_LOCAL_CHANGE_UNIX_MS.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_flag_round_trips() {
        set_recording_active(false);
        assert!(!is_recording_active());
        set_recording_active(true);
        assert!(is_recording_active());
        set_recording_active(false);
        assert!(!is_recording_active());
    }

    #[test]
    fn pulse_records_a_recent_timestamp() {
        let before = unix_ms_wall_clock();
        pulse_local_change();
        let after = last_local_change_at_unix_ms();
        assert!(
            after >= before,
            "pulse should advance the last-change clock (before={before}, after={after})",
        );
    }
}
