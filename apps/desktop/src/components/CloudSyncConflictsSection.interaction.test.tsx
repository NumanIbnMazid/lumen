// @vitest-environment happy-dom
/**
 * LUM-0023 — regression tests for the Settings conflict callout.
 *
 * Pins the previously untested surface: visibility gating, per-entity grouping
 * (meetings by id, non-meeting rows by table+key), bulk dispatch through the
 * real hook to IPC, and opening the shared resolution dialog.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeCalls: Array<{ cmd: string; args: unknown }> = [];

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    return Promise.resolve(undefined);
  }),
}));

vi.mock('../hooks/useSyncStatus.js', () => ({
  refreshSyncStatus: () => {},
  useSyncStatus: () => null,
}));

import type { SyncConflictRow } from '../lib/syncConflictTypes.js';

const state: { rows: SyncConflictRow[]; refreshCount: number } = { rows: [], refreshCount: 0 };

vi.mock('../hooks/useUnresolvedSyncConflicts.js', () => ({
  useUnresolvedSyncConflicts: (signedIn: boolean) => ({
    rows: signedIn ? state.rows : [],
    count: signedIn ? state.rows.length : 0,
    refresh: async () => {
      state.refreshCount += 1;
    },
  }),
}));

import { CloudSyncConflictsSection } from './CloudSyncConflictsSection.js';

function row(id: number, overrides: Partial<SyncConflictRow> = {}): SyncConflictRow {
  return {
    id,
    meetingId: `m${id}`,
    tableName: 'transcript_document',
    localVersion: 1,
    remoteVersion: 2,
    observedAt: 1_700_000_000_000,
    meetingTitle: `Meeting ${id}`,
    ...overrides,
  };
}

let host: HTMLDivElement;
let root: Root | null = null;

function render(signedIn = true) {
  root = createRoot(host);
  act(() => {
    root?.render(
      <MemoryRouter>
        <CloudSyncConflictsSection signedIn={signedIn} />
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

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  invokeCalls.length = 0;
  state.rows = [];
  state.refreshCount = 0;
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host.remove();
  document.body.innerHTML = '';
});

describe('CloudSyncConflictsSection', () => {
  it('renders nothing when signed out or when there are no conflicts', () => {
    state.rows = [row(1)];
    render(false);
    expect(document.getElementById('cloud-sync-conflicts')).toBeNull();
    act(() => root?.unmount());
    state.rows = [];
    render(true);
    expect(document.getElementById('cloud-sync-conflicts')).toBeNull();
  });

  it('a single conflict shows the singular heading and no bulk actions', () => {
    state.rows = [row(1)];
    render();
    expect(document.body.textContent).toContain('1 session needs your decision');
    expect(buttonsByText('Keep all on this device')).toHaveLength(0);
  });

  it('groups multiple conflicts of one meeting into one entity row', () => {
    state.rows = [
      row(1, { meetingId: 'mA', meetingTitle: 'Weekly sync' }),
      row(2, { meetingId: 'mA', meetingTitle: 'Weekly sync' }),
      row(3, { meetingId: 'mB', meetingTitle: 'Design review' }),
    ];
    render();
    const items = document.querySelectorAll('#cloud-sync-conflicts ul li');
    expect(items).toHaveLength(2);
    expect(document.body.textContent).toContain('2 transcript conflicts');
    expect(document.body.textContent).toContain('Design review');
  });

  it('bulk resolve from the callout dispatches every row and refreshes', async () => {
    state.rows = [row(1, { meetingId: 'mA' }), row(2, { meetingId: 'mB' })];
    render();
    await click(buttonsByText('Keep all on this device')[0]);
    const resolves = invokeCalls.filter((call) => call.cmd === 'resolve_meeting_conflict');
    expect(resolves.map((call) => (call.args as { conflict_id: number }).conflict_id)).toEqual([
      1, 2,
    ]);
    expect(
      resolves.every((call) => (call.args as { resolution: string }).resolution === 'keep_local')
    ).toBe(true);
    expect(state.refreshCount).toBeGreaterThan(0);
  });

  it('a non-meeting conflict group has no session link', () => {
    state.rows = [
      row(9, {
        meetingId: null,
        tableName: 'voice_profile',
        rowKey: 'vp-9',
        entityTitle: 'Desk Mic',
      }),
    ];
    render();
    expect(document.body.textContent).toContain('Desk Mic');
    expect(document.querySelector('#cloud-sync-conflicts a[href^="/sessions/"]')).toBeNull();
  });

  it('"Review all conflicts…" opens the shared resolution dialog', async () => {
    state.rows = [row(1)];
    render();
    expect(document.querySelector('dialog')).toBeNull();
    await click(buttonsByText('Review all conflicts…')[0]);
    expect(document.querySelector('dialog')).not.toBeNull();
    expect(document.body.textContent).toContain('Resolve sync conflict');
  });
});
