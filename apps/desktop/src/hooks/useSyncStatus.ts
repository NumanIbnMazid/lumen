import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useSyncExternalStore } from 'react';

import type { SyncStatusSummary } from '../lib/diagnosticsTypes.js';
import { isTauriRuntime } from '../lib/tauriRuntime.js';

const KNOWN_STATUSES = new Set([
  'synced',
  'syncing',
  'pending',
  'offline',
  'signed_out',
  'disabled',
  'conflict',
  'unavailable',
]);

const UNAVAILABLE_SNAP: SyncStatusSummary = {
  status: 'unavailable',
  authHealth: 'disabled',
  remoteHealth: 'disabled',
  queueHealth: 'error_reading_queue',
  pendingChanges: 0,
  lastSyncedAtUnixMs: null,
  lastPushedAtUnixMs: null,
  lastPulledAtUnixMs: null,
  signedIn: false,
  userEmail: null,
  message: 'Sync status unavailable — open Settings',
  recentPushError: null,
  recentPushFailures: [],
  conflictCount: 0,
  cloudSyncPaused: false,
};

let currentSnap: SyncStatusSummary | null = null;
let consecutiveFailures = 0;
const subscribers = new Set<() => void>();
let pollTimer: ReturnType<typeof setTimeout> | undefined;
let subscriberCount = 0;
let settingsListenerReady = false;

function emit() {
  for (const cb of subscribers) cb();
}

function getSnapshot(): SyncStatusSummary | null {
  return currentSnap;
}

function subscribe(cb: () => void): () => void {
  subscribers.add(cb);
  subscriberCount += 1;
  if (subscriberCount === 1) {
    void pollLoop();
    if (!settingsListenerReady && isTauriRuntime()) {
      settingsListenerReady = true;
      void listen('settings-changed', () => {
        refreshSyncStatus();
      });
    }
  }
  return () => {
    subscribers.delete(cb);
    subscriberCount = Math.max(0, subscriberCount - 1);
    if (subscriberCount === 0 && pollTimer) {
      clearTimeout(pollTimer);
      pollTimer = undefined;
    }
  };
}

async function fetchSyncStatus(): Promise<void> {
  try {
    const s = await invoke<SyncStatusSummary | null>('get_sync_status_summary');
    if (!s || !KNOWN_STATUSES.has(s.status)) {
      // null = command returned no summary (offline / not-yet-ready / dev mock);
      // an unknown status string is a real surprise. Both degrade to unavailable,
      // but only warn on the surprising case — reading s.status off null threw.
      if (s) console.warn(`unknown sync status: ${s.status}`);
      currentSnap = UNAVAILABLE_SNAP;
    } else {
      currentSnap = s;
    }
    consecutiveFailures = 0;
  } catch (e) {
    consecutiveFailures += 1;
    // Background poll — never modal; Settings shows explicit errors for user actions.
    console.warn('get_sync_status_summary failed', e);
    if (consecutiveFailures >= 5) {
      currentSnap = UNAVAILABLE_SNAP;
    }
  }
  emit();
}

async function pollLoop(): Promise<void> {
  if (subscriberCount === 0) return;
  await fetchSyncStatus();
  if (subscriberCount === 0) return;
  const delay =
    consecutiveFailures >= 5
      ? 60_000
      : consecutiveFailures >= 3
        ? 30_000
        : currentSnap?.status === 'syncing'
          ? 1200
          : 2500;
  pollTimer = setTimeout(() => void pollLoop(), delay);
}

/** Immediate status refresh (e.g. after pause toggle). */
export function refreshSyncStatus(): void {
  void fetchSyncStatus();
}

/** Await a fresh status snapshot — used after an explicit "Sync now" action. */
export async function refreshSyncStatusNow(): Promise<SyncStatusSummary | null> {
  await fetchSyncStatus();
  return currentSnap;
}

/** Singleton sync status store — one poll loop for all consumers. */
export function useSyncStatus(): SyncStatusSummary | null {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

export function describeSyncStatus(s: SyncStatusSummary | null): {
  headline: string;
  detail: string | null;
  tone: 'ok' | 'progress' | 'warn' | 'muted';
  action?: 'transcript_backup';
} {
  if (!s) {
    return { headline: 'Loading…', detail: null, tone: 'muted' };
  }
  if (s.status === 'unavailable') {
    return {
      headline: 'Sync status unavailable',
      detail: s.message,
      tone: 'warn',
    };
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
  if (s.cloudSyncPaused) {
    return {
      headline: 'Cloud sync paused',
      detail: 'Resume in Settings when you are ready.',
      tone: 'muted',
    };
  }
  if (s.status === 'conflict') {
    return {
      headline: 'Conflicting edits need review',
      detail:
        s.conflictCount > 0
          ? `${s.conflictCount} session${s.conflictCount === 1 ? '' : 's'} — open Cloud sync below to choose which edit to keep.`
          : (s.message ?? 'Open Cloud sync settings to resolve.'),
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
    if (
      s.pendingChanges > 0 &&
      (s.recentPushError ?? s.message) === 'transcript backup is locked on this device'
    ) {
      return {
        headline: 'Unlock transcript backup',
        detail:
          'Transcripts are waiting on this device. Open Transcript backup to enter your recovery passphrase or set up backup for the first time.',
        tone: 'warn',
        action: 'transcript_backup',
      };
    }
    return {
      headline:
        s.pendingChanges > 0
          ? `${formatPending(s.pendingChanges)} waiting to sync`
          : 'Preparing cloud backup…',
      detail: s.message ?? null,
      tone: 'progress',
    };
  }
  return {
    headline: s.lastSyncedAtUnixMs
      ? 'All changes saved to the cloud'
      : 'All changes saved on this device',
    detail:
      formatLastSynced(s.lastSyncedAtUnixMs) ??
      (s.signedIn ? 'Cloud backup runs automatically when online' : null),
    tone: 'ok',
  };
}

function formatPending(n: number): string {
  if (n <= 0) return 'a few changes';
  if (n === 1) return '1 change';
  if (n >= 10_000_000) return '10M+ changes';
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
