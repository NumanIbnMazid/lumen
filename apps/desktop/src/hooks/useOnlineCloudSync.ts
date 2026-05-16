import { invoke } from '@tauri-apps/api/core';
import { useEffect } from 'react';

import { presentAppError } from '../lib/globalErrorHandlers.js';

const ONLINE_DEBOUNCE_MS = 400;

/**
 * When the app is online: run one cloud sync on mount, and again after the `online` event.
 * Debounces rapid `online` bursts (e.g. flaky Wi‑Fi). Rust serializes ticks across UI + background.
 */
export function useOnlineCloudSync(): void {
  useEffect(() => {
    let cancelled = false;
    let debounceTimer: ReturnType<typeof setTimeout> | undefined;

    const runSync = () => {
      if (cancelled || !navigator.onLine) return;
      void invoke('trigger_cloud_sync_now').catch((e) => {
        presentAppError(e);
      });
    };

    const onOnline = () => {
      clearTimeout(debounceTimer);
      debounceTimer = setTimeout(() => {
        if (!cancelled) runSync();
      }, ONLINE_DEBOUNCE_MS);
    };

    window.addEventListener('online', onOnline);
    if (navigator.onLine) runSync();

    return () => {
      cancelled = true;
      clearTimeout(debounceTimer);
      window.removeEventListener('online', onOnline);
    };
  }, []);
}
