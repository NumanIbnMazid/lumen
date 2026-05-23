# Brief 0023 — Cloud Sync v2: OCC Fix, Last-Write-Wins, Multi-Device Improvements

## Status

**Done** — all changes merged to `feat/cloud-sync-v2` → `main`.

## Problem

Users reported cloud sync conflicts occurring "too frequently". Three root causes were identified:

### Root Cause 1 (Critical): OCC Guard Off-by-One

`turso.rs::upsert_transcript_document_remote` computed:

```rust
let threshold = row.row_version.saturating_sub(1);  // BUG: local - 1
// ...
WHERE row_version < ?11  // remote must be < local - 1 (i.e., ≤ local - 2)
```

In normal sequential single-device use, after Device A pushes v=N to remote, remote is at v=N. Device A then makes another edit (local becomes v=N+1). The next push used threshold=N, checking `WHERE remote < N`. Since remote is exactly N, `N < N` is false → OCC conflict triggered for **every** sequential edit after the first. A single-device user making two edits to the same meeting would see a user-facing conflict.

**Fix**: `let threshold = row.row_version;` — the guard becomes `WHERE remote < local`, which correctly allows sequential pushes (remote=N-1 < N) and correctly rejects concurrent conflicting pushes (remote=N ≥ N).

### Root Cause 2: Blind INSERT OR REPLACE on Pull

11 tables used `INSERT OR REPLACE` in `apply_*_from_remote_pull_conn`. This clobbered **newer** local edits with older remote data:

- Device A edits meeting title at T3 (pending push)
- Device A pulls stale T1 data from remote → `INSERT OR REPLACE` overwrites T3 with T1 → data loss

**Fix**: Changed to `INSERT OR IGNORE` + `UPDATE WHERE COALESCE(local.updated_at, 0) <= COALESCE(remote.updated_at, 0)` for:
- `apply_meeting_from_remote_pull_conn`
- `apply_summary_from_remote_pull_conn`
- `apply_summary_section_from_remote_pull_conn`
- `apply_summary_action_item_from_remote_pull_conn`
- `apply_summary_timestamp_from_remote_pull_conn`
- `apply_private_note_from_remote_pull_conn`

### Root Cause 3: Duplicate Parameter Bug

`useSyncConflictResolution.ts` called `invoke('resolve_meeting_conflict', { conflict_id, conflictId, resolution })` — both camelCase and snake_case aliases of the same field. Tauri's Rust handler only accepts `conflict_id`. The extra `conflictId` was silently ignored by Tauri but wasted bytes in every IPC call.

**Fix**: Removed duplicate `conflictId` from both `resolveOne` and the loop in `resolveAll`.

## Changes

| File | Change |
|------|--------|
| `src-tauri/src/sync/turso.rs` | Fix OCC threshold: `row.row_version` (was `row.row_version - 1`) |
| `src-tauri/src/db/mod.rs` | Last-write-wins for 6 per-row pull functions |
| `src/hooks/useSyncConflictResolution.ts` | Remove duplicate `conflictId` param |

## Invariants Preserved

- `occ_winning_row_version` formula (`max(remote+2, local+1)`) still works with the fixed guard. After conflict resolution, the winning local version is always > remote (beats `WHERE remote < local` since local = remote+2 > remote). No change needed.
- All 267 Rust tests pass. TypeScript compiles clean.
- The `try_suppress_recurring_transcript_conflict_conn` suppression logic is unaffected — it fires during the pull-side conflict path, not the push-side OCC path.

## Multi-Device Sync Behaviour After Fix

| Scenario | Before | After |
|----------|--------|-------|
| Single device, 2 sequential edits | OCC conflict on 2nd push | Push succeeds ✓ |
| Two devices, concurrent edits | OCC conflict (correct) | OCC conflict (correct) ✓ |
| Pull older remote over newer local | Silent data loss | Local kept, remote discarded ✓ |
| Conflict resolution IPC | Wasted `conflictId` param | Clean single param ✓ |

## Remaining Work (Future Briefs)

- Brief 0015 Phase 4 completion: add `private_notes_document` to sync pipeline (currently the local table exists but has no push/pull)
- Apply `classify_pull_merge` to `voice_profile` and `recording` tables (low priority — these are rarely edited on multiple devices simultaneously)
