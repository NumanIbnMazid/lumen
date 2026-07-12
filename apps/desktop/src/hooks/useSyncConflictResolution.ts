import { invoke } from '@tauri-apps/api/core';
import { useCallback, useState } from 'react';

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
        await onResolved?.();
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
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
      try {
        for (const row of rows) {
          await invoke('resolve_meeting_conflict', {
            conflict_id: row.id,
            resolution,
          });
        }
        await invoke('trigger_cloud_sync_now').catch(() => {});
        refreshSyncStatus();
        await onResolved?.();
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        setBulkBusy(null);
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
