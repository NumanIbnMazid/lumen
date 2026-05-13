import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

import type { DiagnosticInfo } from '../lib/diagnosticsTypes.js';

export interface CloudSyncActivitySnapshot {
  syncing: boolean;
  pendingPush: number;
}

/**
 * Polls diagnostics for global sync UI (sidebar / header). Light-weight (~every 2.5s).
 */
export function useCloudSyncActivityPoll(): CloudSyncActivitySnapshot {
  const [snap, setSnap] = useState<CloudSyncActivitySnapshot>({ syncing: false, pendingPush: 0 });

  const tick = useCallback(async () => {
    try {
      const d = await invoke<DiagnosticInfo>('get_diagnostic_info');
      setSnap({
        syncing: Boolean(d.cloudSync.syncTickActive),
        pendingPush: d.syncQueue.pendingPush,
      });
    } catch {
      setSnap({ syncing: false, pendingPush: 0 });
    }
  }, []);

  useEffect(() => {
    void tick();
    const id = window.setInterval(() => void tick(), 2500);
    return () => window.clearInterval(id);
  }, [tick]);

  return snap;
}
