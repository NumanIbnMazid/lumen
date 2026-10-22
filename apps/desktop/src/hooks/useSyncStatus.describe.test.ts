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

  it('shows an actionable warning for the exact pending backup lock', () => {
    const copy = describeSyncStatus(
      base({
        status: 'pending',
        pendingChanges: 9,
        recentPushError: 'transcript backup is locked on this device',
        message: 'transcript backup is locked on this device',
      })
    );
    expect(copy).toMatchObject({
      headline: 'Unlock transcript backup',
      tone: 'warn',
      action: 'transcript_backup',
    });
    expect(copy.detail).toContain('recovery passphrase');
  });

  it.each([
    'signed_out',
    'offline',
    'conflict',
    'syncing',
    'disabled',
    'unavailable',
    'synced',
  ] as const)('does not override %s with an old backup-lock error', (status) => {
    const copy = describeSyncStatus(
      base({
        status,
        pendingChanges: 9,
        recentPushError: 'transcript backup is locked on this device',
      })
    );
    expect(copy.headline).not.toBe('Unlock transcript backup');
  });

  it('preserves pause and ignores unrelated locked errors', () => {
    expect(
      describeSyncStatus(
        base({
          status: 'pending',
          pendingChanges: 9,
          cloudSyncPaused: true,
          recentPushError: 'transcript backup is locked on this device',
        })
      ).headline
    ).toBe('Cloud sync paused');
    expect(
      describeSyncStatus(
        base({ status: 'pending', pendingChanges: 9, recentPushError: 'database is locked' })
      ).tone
    ).toBe('progress');
    expect(
      describeSyncStatus(
        base({
          status: 'pending',
          pendingChanges: 0,
          recentPushError: 'transcript backup is locked on this device',
        })
      ).tone
    ).toBe('progress');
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
