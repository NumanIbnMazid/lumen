import { invoke } from '@tauri-apps/api/core';
import { useEffect, useRef, useState } from 'react';

import type { SyncStatusSummary } from '../lib/diagnosticsTypes.js';

/**
 * Polls the user-facing cloud sync summary. Lightweight on the backend: a single fast
 * indexed `COUNT(*)` plus in-memory worker state — safe to refresh every couple of seconds
 * without contending with live transcription on the SQLite mutex.
 *
 * The hook bumps to a fast cadence (500 ms) while the worker is mid-tick so the UI catches
 * the moment the queue drains, and falls back to 2.5 s while idle. A single `setTimeout`
 * chain self-adjusts based on the most recent status — there is no `setInterval` driven by
 * a stale closure, so the dependency array stays empty.
 */
export function useSyncStatus(): SyncStatusSummary | null {
  const [snap, setSnap] = useState<SyncStatusSummary | null>(null);
  const statusRef = useRef<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const loop = async () => {
      if (cancelled) return;
      try {
        const s = await invoke<SyncStatusSummary>('get_sync_status_summary');
        if (!cancelled) {
          setSnap(s);
          statusRef.current = s.status;
        }
      } catch {
        if (!cancelled) {
          setSnap(null);
          statusRef.current = null;
        }
      }
      if (cancelled) return;
      const delay = statusRef.current === 'syncing' ? 500 : 2500;
      timer = setTimeout(() => void loop(), delay);
    };

    void loop();

    return () => {
      cancelled = true;
      if (timer) clearTimeout(timer);
    };
  }, []);

  return snap;
}

/** Human-readable line for a given sync state. Kept in one place so sidebar + settings agree. */
export function describeSyncStatus(s: SyncStatusSummary | null): {
  headline: string;
  detail: string | null;
  tone: 'ok' | 'progress' | 'warn' | 'muted';
} {
  if (!s) {
    return { headline: 'Loading…', detail: null, tone: 'muted' };
  }
  if (s.status === 'disabled') {
    return {
      headline: 'Cloud sync is off',
      detail: 'Sessions stay on this device only.',
      tone: 'muted',
    };
  }
  if (s.status === 'signed_out') {
    return {
      headline: 'Sign in to back up your sessions',
      detail: s.message,
      tone: 'warn',
    };
  }
  if (s.status === 'syncing') {
    return {
      headline:
        s.pendingChanges > 0
          ? `Syncing ${formatPending(s.pendingChanges)}…`
          : 'Syncing your library…',
      detail: null,
      tone: 'progress',
    };
  }
  if (s.status === 'offline') {
    return {
      headline: 'Offline — will sync when you’re back',
      detail: s.message ?? null,
      tone: 'warn',
    };
  }
  if (s.status === 'pending') {
    return {
      headline:
        s.pendingChanges > 0
          ? `${formatPending(s.pendingChanges)} waiting to sync`
          : 'Saving the latest changes…',
      detail: s.message ?? null,
      tone: 'progress',
    };
  }
  return {
    headline: 'All changes saved to the cloud',
    detail: formatLastSynced(s.lastSyncedAtUnixMs),
    tone: 'ok',
  };
}

function formatPending(n: number): string {
  if (n <= 0) return 'a few changes';
  if (n === 1) return '1 change';
  if (n < 1000) return `${n} changes`;
  return `${Math.round(n / 100) / 10}k changes`;
}

function formatLastSynced(unixMs: number | null): string | null {
  if (unixMs == null || unixMs <= 0) return null;
  const ago = Math.max(0, Date.now() - unixMs);
  if (ago < 5_000) return 'Last sync just now';
  if (ago < 60_000) return `Last sync ${Math.round(ago / 1000)}s ago`;
  if (ago < 3_600_000) return `Last sync ${Math.round(ago / 60_000)} min ago`;
  return `Last sync ${Math.round(ago / 3_600_000)} h ago`;
}
