import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';

import type { UnresolvedSyncConflictRow } from '../lib/diagnosticsTypes.js';
import { useSyncStatus } from './useSyncStatus.js';

const POLL_MS = 8_000;

export function useUnresolvedSyncConflicts(enabled = true) {
  const [rows, setRows] = useState<UnresolvedSyncConflictRow[]>([]);
  const [loading, setLoading] = useState(true);
  const syncStatus = useSyncStatus();
  const sawSyncingRef = useRef(false);

  const refresh = useCallback(async () => {
    if (!enabled) {
      setRows([]);
      setLoading(false);
      return;
    }
    try {
      const result = await invoke<UnresolvedSyncConflictRow[]>('list_unresolved_sync_conflicts');
      setRows(result ?? []);
    } catch {
      setRows([]);
    } finally {
      setLoading(false);
    }
  }, [enabled]);

  useEffect(() => {
    void refresh();
    if (!enabled) return undefined;
    const id = window.setInterval(() => void refresh(), POLL_MS);
    return () => window.clearInterval(id);
  }, [enabled, refresh]);

  // After boot sync completes, re-fetch so auto-healed conflicts do not flash stale UI.
  useEffect(() => {
    if (!enabled) return;
    if (syncStatus?.status === 'syncing') {
      sawSyncingRef.current = true;
      return;
    }
    if (sawSyncingRef.current) {
      sawSyncingRef.current = false;
      void refresh();
      return;
    }
    if (syncStatus?.lastSyncedAtUnixMs != null) {
      void refresh();
    }
  }, [enabled, refresh, syncStatus?.status, syncStatus?.lastSyncedAtUnixMs]);

  // Only meeting-scoped conflicts carry a meetingId; non-meeting rows
  // (voice_profile) are excluded from this set (LUM-0085).
  const meetingIds = new Set(rows.map((r) => r.meetingId).filter((m): m is string => m != null));

  return { rows, loading, refresh, meetingIds, count: rows.length };
}
