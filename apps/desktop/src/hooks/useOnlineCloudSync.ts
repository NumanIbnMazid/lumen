import { invoke } from '@tauri-apps/api/core';
import { useEffect } from 'react';

const ONLINE_DEBOUNCE_MS = 400;
/** Let OAuth / session restore finish before the first catch-up tick. */
const STARTUP_SYNC_DELAY_MS = 3500;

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
      void invoke('trigger_cloud_sync_now').catch(() => {
        // Background catch-up — NeedsRetry/offline is normal; worker retries on its own.
      });
    };

    const onOnline = () => {
      clearTimeout(debounceTimer);
      debounceTimer = setTimeout(() => {
        if (!cancelled) runSync();
      }, ONLINE_DEBOUNCE_MS);
    };

    window.addEventListener('online', onOnline);
    const startupTimer = setTimeout(() => {
      if (!cancelled) runSync();
    }, STARTUP_SYNC_DELAY_MS);

    return () => {
      clearTimeout(startupTimer);
      cancelled = true;
      clearTimeout(debounceTimer);
      window.removeEventListener('online', onOnline);
    };
  }, []);
}
