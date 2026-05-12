//! Cloud library sync (brief 0014).
//!
//! The **push/pull engine, Turso, and auth** are not wired yet. This module
//! holds the shared vocabulary for `sync_state.state` and table names so
//! [`crate::db::DbHandle`] can enqueue rows when local data changes. A later
//! change will spawn a Tokio task that drains `pending_push` rows.
//!
//! Other states from the brief (`pending_delete`, `clean`) will be used once
//! the worker marks round-trips and tombstones.

/// `sync_state.state` — row is dirty and should be upserted to the cloud.
pub const STATE_PENDING_PUSH: &str = "pending_push";

/// `sync_state.state` — a round-trip is in progress (worker must not clobber).
pub const STATE_IN_FLIGHT: &str = "in_flight";

pub const TABLE_MEETING: &str = "meeting";
pub const TABLE_RECORDING: &str = "recording";
