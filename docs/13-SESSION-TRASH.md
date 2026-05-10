# Session Trash (desktop)

Sessions are **soft-deleted**: deleting from the library sets `meeting.deleted_at` to the current Unix timestamp (milliseconds). Rows stay in SQLite until the user **restores** them, **empties Trash**, or the **30-day retention** job removes them on startup.

## Behavior

| Action | Result |
| --- | --- |
| **Move to Trash** (Sessions list or session detail) | Sets `deleted_at`; removes the meeting from FTS search index rows until restored |
| **Restore** | Clears `deleted_at`; rebuilds FTS row for that meeting |
| **Delete forever** / **Empty Trash** | Hard-deletes the meeting and dependent rows (same cascade as the pre-trash `delete_meeting` behavior) |
| **Startup purge** | Permanently deletes meetings with `deleted_at` older than **30 days** |

Active-session lists and search use `WHERE deleted_at IS NULL`. **`get_meeting`** still returns trashed sessions so deep links and the Trash UI can show details with a restore banner.

Voice library aggregates exclude trashed meetings so counts reflect the active library only.

## IPC (Tauri)

- `delete_meeting` — soft delete  
- `list_trashed_meetings`  
- `restore_meeting`  
- `permanently_delete_meeting`  
- `empty_trash` — returns count removed  

## UI

- **Sidebar → Trash** (`/trash`)
- Session detail: banner + **Restore** when `deletedAt` is set; primary destructive action becomes **Delete permanently**
