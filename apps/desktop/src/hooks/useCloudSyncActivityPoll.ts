import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

import type { DiagnosticInfo } from '../lib/diagnosticsTypes.js';

export interface CloudSyncActivitySnapshot {
  syncing: boolean;
  /** Rows still in the upload pipeline: `pending_push` + `in_flight` (matches Settings → Cloud sync). */
  pendingPush: number;
}

/**
 * Polls diagnostics for global sync UI (sidebar / header). Uses the live
 * `pending_push + in_flight` total so the count drops as uploads complete; `pending_push` alone
 * can stay flat while batches are claimed or after failures that revert rows.
 */
export function useCloudSyncActivityPoll(): CloudSyncActivitySnapshot {
  const [snap, setSnap] = useState<CloudSyncActivitySnapshot>({ syncing: false, pendingPush: 0 });

  const tick = useCallback(async () => {
    try {
      const d = await invoke<DiagnosticInfo>('get_diagnostic_info');
      const outstanding = d.syncQueue.pendingPush + d.syncQueue.inFlight;
      setSnap({
        syncing: Boolean(d.cloudSync.syncTickActive),
        pendingPush: outstanding,
      });
    } catch {
      setSnap({ syncing: false, pendingPush: 0 });
    }
  }, []);

  useEffect(() => {
    void tick();
    const id = window.setInterval(() => void tick(), 1500);
    return () => window.clearInterval(id);
  }, [tick]);

  return snap;
}
