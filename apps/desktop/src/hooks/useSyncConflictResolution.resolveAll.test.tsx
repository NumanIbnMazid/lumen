// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeCalls: Array<{ cmd: string; args: unknown }> = [];
// resolve_meeting_conflict throws for this id; everything else succeeds.
let failConflictId: number | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    if (
      cmd === 'resolve_meeting_conflict' &&
      (args as { conflict_id?: number } | undefined)?.conflict_id === failConflictId
    ) {
      return Promise.reject(new Error('boom: row locked'));
    }
    return Promise.resolve(undefined);
  }),
}));

let refreshCount = 0;
vi.mock('./useSyncStatus.js', () => ({
  refreshSyncStatus: () => {
    refreshCount += 1;
  },
  useSyncStatus: () => null,
}));

import type { SyncConflictRow } from '../lib/syncConflictTypes.js';
import { useSyncConflictResolution } from './useSyncConflictResolution.js';

let latest: ReturnType<typeof useSyncConflictResolution> | null = null;
let onResolvedCount = 0;
function Probe() {
  latest = useSyncConflictResolution(async () => {
    onResolvedCount += 1;
  });
  return null;
}

function rowsOf(...ids: number[]): SyncConflictRow[] {
  return ids.map((id) => ({
    id,
    meetingId: `m${id}`,
    tableName: 'transcript_document',
    localVersion: 1,
    remoteVersion: 1,
    observedAt: 0,
  }));
}

async function micro() {
  await act(async () => {
    for (let i = 0; i < 6; i++) await Promise.resolve();
  });
}

describe('useSyncConflictResolution resolveAll partial failure (LUM-0100 #4)', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    latest = null;
    invokeCalls.length = 0;
    refreshCount = 0;
    onResolvedCount = 0;
    failConflictId = null;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
    vi.clearAllMocks();
  });

  it('still triggers sync + refresh + onResolved, and reports the failure count, when a row throws', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    failConflictId = 2; // the 2nd of 3 rows fails
    await act(async () => {
      await latest?.resolveAll(rowsOf(1, 2, 3), 'keep_local');
    });
    await micro();

    // All three rows were attempted (no early break on the failure).
    const attempts = invokeCalls.filter((c) => c.cmd === 'resolve_meeting_conflict');
    expect(attempts).toHaveLength(3);
    // The post-resolution work ran despite the failure (the bug: it used to be skipped).
    expect(invokeCalls.some((c) => c.cmd === 'trigger_cloud_sync_now')).toBe(true);
    expect(refreshCount).toBeGreaterThanOrEqual(1);
    expect(onResolvedCount).toBe(1);
    // The user is told how many failed, not left thinking it all worked.
    expect(latest?.error).toMatch(/1 of 3/);
    expect(latest?.bulkBusy).toBeNull();
  });

  it('clean run resolves all, syncs, and sets no error', async () => {
    await act(async () => {
      root.render(<Probe />);
    });
    await act(async () => {
      await latest?.resolveAll(rowsOf(1, 2), 'keep_remote');
    });
    await micro();

    expect(invokeCalls.filter((c) => c.cmd === 'resolve_meeting_conflict')).toHaveLength(2);
    expect(invokeCalls.some((c) => c.cmd === 'trigger_cloud_sync_now')).toBe(true);
    expect(onResolvedCount).toBe(1);
    expect(latest?.error).toBeNull();
  });
});
