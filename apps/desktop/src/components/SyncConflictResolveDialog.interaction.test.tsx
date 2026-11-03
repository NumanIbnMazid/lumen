// @vitest-environment happy-dom
/**
 * LUM-0023 — dispatch regression tests for the conflict-resolution dialog.
 *
 * This is the user's data-survival decision point: "Keep this device" MUST
 * dispatch `keep_local` and "Keep other device" MUST dispatch `keep_remote`
 * for exactly the clicked row. A swapped or mis-keyed dispatch silently
 * destroys one side's edits, so these tests pin the full button → IPC payload
 * chain (previously untested — the Rust matrix covers everything after IPC).
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeCalls: Array<{ cmd: string; args: unknown }> = [];
let failConflictId: number | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    if (
      cmd === 'resolve_meeting_conflict' &&
      (args as { conflict_id?: number } | undefined)?.conflict_id === failConflictId
    ) {
      return Promise.reject(new Error('SQLITE_BUSY synthetic-private-row'));
    }
    return Promise.resolve(undefined);
  }),
}));

vi.mock('../hooks/useSyncStatus.js', () => ({
  refreshSyncStatus: () => {},
  useSyncStatus: () => null,
}));

import type { SyncConflictRow } from '../lib/syncConflictTypes.js';
import { SyncConflictResolveDialog } from './SyncConflictResolveDialog.js';

function row(id: number, overrides: Partial<SyncConflictRow> = {}): SyncConflictRow {
  return {
    id,
    meetingId: `m${id}`,
    tableName: 'transcript_document',
    localVersion: 3,
    remoteVersion: 4,
    observedAt: 1_700_000_000_000,
    meetingTitle: `Meeting ${id}`,
    ...overrides,
  };
}

let host: HTMLDivElement;
let root: Root | null = null;
let resolvedCount = 0;

function render(rows: SyncConflictRow[], open = true) {
  root = createRoot(host);
  act(() => {
    root?.render(
      <MemoryRouter>
        <SyncConflictResolveDialog
          open={open}
          onClose={() => {}}
          rows={rows}
          onResolved={() => {
            resolvedCount += 1;
          }}
        />
      </MemoryRouter>
    );
  });
}

function buttonsByText(text: string): HTMLButtonElement[] {
  return Array.from(document.querySelectorAll('button')).filter(
    (button) => button.textContent?.trim() === text
  ) as HTMLButtonElement[];
}

async function click(button: HTMLButtonElement | undefined) {
  if (!button) throw new Error('button not found');
  await act(async () => {
    button.click();
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });
}

function resolveCalls() {
  return invokeCalls.filter((call) => call.cmd === 'resolve_meeting_conflict');
}

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  invokeCalls.length = 0;
  failConflictId = null;
  resolvedCount = 0;
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host.remove();
  document.body.innerHTML = '';
});

describe('SyncConflictResolveDialog dispatch', () => {
  it('renders nothing when closed or when there are no rows', () => {
    render([], true);
    expect(document.querySelector('dialog')).toBeNull();
    act(() => root?.unmount());
    render([row(1)], false);
    expect(document.querySelector('dialog')).toBeNull();
  });

  it('"Keep this device" dispatches keep_local for exactly the clicked row', async () => {
    render([row(7), row(9)]);
    await click(buttonsByText('Keep this device')[1]);
    expect(resolveCalls()).toEqual([
      { cmd: 'resolve_meeting_conflict', args: { conflict_id: 9, resolution: 'keep_local' } },
    ]);
    expect(invokeCalls.some((call) => call.cmd === 'trigger_cloud_sync_now')).toBe(true);
    expect(resolvedCount).toBe(1);
  });

  it('"Keep other device" dispatches keep_remote for exactly the clicked row', async () => {
    render([row(7), row(9)]);
    await click(buttonsByText('Keep other device')[0]);
    expect(resolveCalls()).toEqual([
      { cmd: 'resolve_meeting_conflict', args: { conflict_id: 7, resolution: 'keep_remote' } },
    ]);
    expect(resolvedCount).toBe(1);
  });

  it('bulk "Keep all on this device" resolves every row as keep_local', async () => {
    render([row(1), row(2), row(3)]);
    await click(buttonsByText('Keep all on this device')[0]);
    expect(resolveCalls()).toEqual([
      { cmd: 'resolve_meeting_conflict', args: { conflict_id: 1, resolution: 'keep_local' } },
      { cmd: 'resolve_meeting_conflict', args: { conflict_id: 2, resolution: 'keep_local' } },
      { cmd: 'resolve_meeting_conflict', args: { conflict_id: 3, resolution: 'keep_local' } },
    ]);
    expect(invokeCalls.filter((call) => call.cmd === 'trigger_cloud_sync_now')).toHaveLength(1);
  });

  it('bulk "Keep all on other devices" resolves every row as keep_remote', async () => {
    render([row(1), row(2)]);
    await click(buttonsByText('Keep all on other devices')[0]);
    expect(resolveCalls().map((call) => (call.args as { resolution: string }).resolution)).toEqual([
      'keep_remote',
      'keep_remote',
    ]);
  });

  it('a failing row surfaces a partial-failure alert and does not abandon the rest', async () => {
    failConflictId = 2;
    render([row(1), row(2), row(3)]);
    await click(buttonsByText('Keep all on this device')[0]);
    // All three rows attempted despite the middle failure.
    expect(
      resolveCalls().map((call) => (call.args as { conflict_id: number }).conflict_id)
    ).toEqual([1, 2, 3]);
    const alert = document.querySelector('[role="alert"]');
    expect(alert?.textContent).toContain('1 of 3');
    expect(alert?.textContent).toContain('Resolve sync conflict');
    expect(alert?.textContent).toContain('Another operation is using the local library');
    expect(alert?.textContent).not.toContain('synthetic-private-row');
    // Sync still triggered so the resolved rows are not left stale.
    expect(invokeCalls.filter((call) => call.cmd === 'trigger_cloud_sync_now')).toHaveLength(1);
  });

  it('a non-meeting conflict renders its entity label and no session link', () => {
    render([
      row(5, {
        meetingId: null,
        tableName: 'voice_profile',
        rowKey: 'vp-1',
        entityTitle: 'Work Laptop Mic',
      }),
    ]);
    expect(document.body.textContent).toContain('Work Laptop Mic');
    expect(document.body.textContent).toContain('voice profile');
    expect(document.querySelector('a[href^="/sessions/"]')).toBeNull();
    // Per-row resolution buttons are still offered for non-meeting rows.
    expect(buttonsByText('Keep this device')).toHaveLength(1);
    expect(buttonsByText('Keep other device')).toHaveLength(1);
  });

  it('a meeting conflict links to its session', () => {
    render([row(4)]);
    const link = document.querySelector('a[href="/sessions/m4"]');
    expect(link).not.toBeNull();
  });
});
