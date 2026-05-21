import { describe, expect, it } from 'vitest';

import type { SyncStatusSummary } from '../lib/diagnosticsTypes.js';
import { describeSyncStatus } from './useSyncStatus.js';

function base(overrides: Partial<SyncStatusSummary>): SyncStatusSummary {
  return {
    status: 'synced',
    authHealth: 'signed_in',
    remoteHealth: 'reachable',
    queueHealth: 'clean',
    pendingChanges: 0,
    lastSyncedAtUnixMs: null,
    lastPushedAtUnixMs: null,
    lastPulledAtUnixMs: null,
    signedIn: true,
    userEmail: 'user@example.com',
    message: null,
    recentPushError: null,
    recentPushFailures: [],
    conflictCount: 0,
    cloudSyncPaused: false,
    ...overrides,
  };
}

describe('describeSyncStatus', () => {
  it('reports local-first saved state when the queue is empty and cloud never synced', () => {
    const copy = describeSyncStatus(base({ status: 'synced', lastSyncedAtUnixMs: null }));
    expect(copy.headline).toBe('All changes saved on this device');
    expect(copy.tone).toBe('ok');
  });

  it('shows pending count instead of a generic saving headline', () => {
    const copy = describeSyncStatus(base({ status: 'pending', pendingChanges: 3, message: null }));
    expect(copy.headline).toBe('3 changes waiting to sync');
  });

  it('shows connecting detail only while actively syncing', () => {
    const copy = describeSyncStatus(
      base({
        status: 'syncing',
        pendingChanges: 0,
        message: 'Connecting to the cloud…',
      })
    );
    expect(copy.headline).toBe('Syncing your library…');
    expect(copy.detail).toBeNull();
  });

  it('explains how to resolve conflicts', () => {
    const copy = describeSyncStatus(
      base({
        status: 'conflict',
        conflictCount: 2,
        message: 'Some sessions have conflicting edits',
      })
    );
    expect(copy.headline).toBe('Conflicting edits need review');
    expect(copy.detail).toContain('2 sessions');
    expect(copy.detail).toContain('Cloud sync');
  });
});
