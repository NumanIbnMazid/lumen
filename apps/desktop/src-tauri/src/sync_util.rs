//! Small sync helpers used across the crate.

use std::sync::{Mutex, MutexGuard};

/// Lock a `std::sync::Mutex` without panicking on poison — recovers the inner value.
pub fn safe_lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
