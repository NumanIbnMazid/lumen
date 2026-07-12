# LUM-0100 — Cloud-sync / Settings UI bug-hunt findings

**Status:** Todo — findings captured (iter 36 bug-hunt subagent); not yet fixed
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-13
**Related:** the recurring "missing-timeout / re-entrancy / stale-event flicker" class (LUM-0097),
`AccountProfilePage.tsx`, `CloudSyncSettingsPanel.tsx`, `CloudSyncConflictsSection.tsx`,
`SyncConflictResolveDialog.tsx`, `useSyncConflictResolution.ts`

Found by a read-only bug-hunt subagent over the un-audited Settings / Automations / Cloud-sync surfaces.
Verify each against current code before fixing (line numbers may drift). Ranked most-severe first.

## 1. [Med-High] Profile edits reverted by a settings-sync effect mid-edit
`AccountProfilePage.tsx` (~105-108) — `useEffect(… setForm(settings.cloudAccountProfile ?? …), [settings])`
unconditionally overwrites local `form` whenever the `settings` context ref changes, with no
editing/save-in-flight guard. Typing → Save → keep typing: the save resolves, `settings` updates, the
effect fires, in-progress keystrokes are discarded. Also fires on any `settings-changed` broadcast from
Pulse. **Fix:** only reset from settings on first load / when not dirty (track `dirty`/`initialized`), or
key the reset on identity (sign-in) change.

## 2. [Med] Pause toggle flickers back to stale value; no reconcile if the poll is dropped
`CloudSyncSettingsPanel.tsx` (~97-113) — `onTogglePause` nulls the optimistic value in `finally` while the
post-write `refreshSyncStatus()` is fire-and-forget; `cloudSyncPaused = pauseOptimistic ?? summary?…`
falls back to the stale summary between invoke-resolve and the fetch landing → visible flip-back-then-forward,
and if the refresh is dropped it stays stale until the 2.5s poll. **Fix:** await the refresh before clearing
optimistic, or hold optimistic until `summary.cloudSyncPaused` equals it.

## 3. [Med] Resolve dialog re-opens on its own after conflicts clear
`CloudSyncConflictsSection.tsx` (~28/45/47) + `SyncConflictResolveDialog.tsx` (~47) — `dialogOpen` is never
set false when conflicts reach 0; the dialog only hides because it `return null`s on empty rows. When the
8s poll later finds a new conflict, `rows` becomes non-empty and the dialog spontaneously pops open over
the user's work. **Fix:** reset `setDialogOpen(false)` when `rows.length` transitions to 0.

## 4. [Med] Bulk "Keep all" partial failure leaves conflicts half-resolved, sync not triggered, no refresh
`useSyncConflictResolution.ts` (~33-55) — `resolveAll` loops `await invoke(...)` sequentially; a throw
breaks to `catch`, so the post-loop `trigger_cloud_sync_now` + `refreshSyncStatus()`/`onResolved()` never
run. Rows before the failure are resolved server-side but the UI still shows all as unresolved and sync
stays blocked. **Fix:** refresh + trigger sync in a `finally`; consider continue-on-error with a
succeeded/failed count surfaced.

## 5. [Med] Async actions have no timeout — a hung Tauri command wedges the panel in "Syncing…"
`CloudSyncSettingsPanel.tsx` (~77-95, also `onSignOut`, `onTogglePause`) — `onSyncNow` awaits
`trigger_cloud_sync_now` + `refreshSyncStatusNow()` with no timeout; `syncBusy` clears only in `finally`.
If the Rust command stalls (unreachable remote), the button stays "Syncing…" and Sync/Sign-out stay disabled
forever with no recovery. **Fix:** `Promise.race` timeout that re-enables with a "taking longer than
expected — retrying in background" state. (Same class as the LUM-0097 watchdog fixes.)

## Minor (noted)
- `CloudSyncSettingsPanel.tsx` (~85-88): `after?.lastSyncedAtUnixMs !== before` reports "Sync run complete."
  when `after` is null (`undefined !== number|null` is true). Low.
- `useSyncStatus.ts` (~57-62) / `useSupabaseAuth.ts` (~38-44): module-singleton `listen(...)` discards its
  unlisten fn; never torn down. Bounded, wasted IPC only. Low.

Surfaces that looked clean: `AppearancePanel`, `Automations` (thin wrapper), `usePolling`, `useSettings`
save-with-stale-revision retry.

## Acceptance
- [ ] Each finding verified against current code, then fixed with a test (or dismissed with a reason).
