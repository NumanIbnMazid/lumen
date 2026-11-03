import { invoke } from '@tauri-apps/api/core';
import { useCallback, useState } from 'react';
import { actionErrorMessage } from '../lib/actionErrorMessage.js';

import { refreshSyncStatus } from '../hooks/useSyncStatus.js';
import { type SyncConflictRow, conflictGroupKey } from '../lib/syncConflictTypes.js';

export function useSyncConflictResolution(onResolved?: () => void | Promise<void>) {
  const [resolvingId, setResolvingId] = useState<number | null>(null);
  const [bulkBusy, setBulkBusy] = useState<'local' | 'remote' | null>(null);
  const [error, setError] = useState<string | null>(null);

  const resolveOne = useCallback(
    async (conflictId: number, resolution: 'keep_local' | 'keep_remote') => {
      setResolvingId(conflictId);
      setError(null);
      try {
        await invoke('resolve_meeting_conflict', {
          conflict_id: conflictId,
          resolution,
        });
        await invoke('trigger_cloud_sync_now').catch(() => {});
        refreshSyncStatus();
        try {
          await onResolved?.();
        } catch (error) {
          setError(
            `Conflict resolved, but the updated list could not be loaded. ${actionErrorMessage(error, 'list_unresolved_sync_conflicts')}`
          );
        }
      } catch (e) {
        setError(actionErrorMessage(e, 'resolve_meeting_conflict'));
      } finally {
        setResolvingId(null);
      }
    },
    [onResolved]
  );

  const resolveAll = useCallback(
    async (rows: SyncConflictRow[], resolution: 'keep_local' | 'keep_remote') => {
      if (rows.length === 0) return;
      setBulkBusy(resolution === 'keep_local' ? 'local' : 'remote');
      setError(null);
      let failed = 0;
      let lastErr: unknown = null;
      try {
        // Continue on error: one row's failure must not abandon the rest, and the
        // rows that DID resolve must still be synced + refreshed (below), not left
        // stale until the next poll with cloud sync silently blocked.
        for (const row of rows) {
          try {
            await invoke('resolve_meeting_conflict', {
              conflict_id: row.id,
              resolution,
            });
          } catch (e) {
            failed += 1;
            lastErr = e;
          }
        }
      } finally {
        // Always run — even if some rows failed — so the resolved ones reflect + sync.
        await invoke('trigger_cloud_sync_now').catch(() => {});
        refreshSyncStatus();
        try {
          await onResolved?.();
        } catch {
          /* refresh callback failure must not mask the resolution outcome */
        }
        setBulkBusy(null);
      }
      if (failed > 0) {
        const msg = actionErrorMessage(lastErr, 'resolve_meeting_conflict');
        setError(`${failed} of ${rows.length} couldn’t be resolved: ${msg}`);
      }
    },
    [onResolved]
  );

  return {
    resolveOne,
    resolveAll,
    resolvingId,
    bulkBusy,
    error,
    isBusy: resolvingId !== null || bulkBusy !== null,
  };
}

/** Count distinct conflict entities — meetings by id, non-meeting rows by (table, row). */
export function countConflictSessions(rows: SyncConflictRow[]): number {
  return new Set(rows.map(conflictGroupKey)).size;
}
