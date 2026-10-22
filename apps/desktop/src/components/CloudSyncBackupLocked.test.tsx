// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { SyncStatusSummary } from '../lib/diagnosticsTypes.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const mocked = vi.hoisted(() => ({ summary: null as SyncStatusSummary | null, invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocked.invoke }));
vi.mock('../hooks/useSyncStatus.js', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../hooks/useSyncStatus.js')>()),
  useSyncStatus: () => mocked.summary,
}));
vi.mock('../hooks/useSupabaseAuth.js', () => ({
  useSupabaseAuth: () => ({ signedIn: true, supabaseUrlConfigured: true }),
}));
vi.mock('./CloudSyncConflictsSection.js', () => ({ CloudSyncConflictsSection: () => null }));
vi.mock('./VoiceprintSyncSection.js', () => ({ VoiceprintSyncSection: () => null }));
vi.mock('./PlanUsagePanel.js', () => ({ PlanUsagePanel: () => null }));

import { CloudSyncActivityIndicator } from './CloudSyncActivityIndicator.js';
import { CloudSyncSettingsPanel } from './CloudSyncSettingsPanel.js';

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  mocked.summary = {
    status: 'pending',
    authHealth: 'signed_in',
    remoteHealth: 'reachable',
    queueHealth: 'pending',
    pendingChanges: 9,
    lastSyncedAtUnixMs: null,
    lastPushedAtUnixMs: null,
    lastPulledAtUnixMs: null,
    signedIn: true,
    userEmail: null,
    message: 'transcript backup is locked on this device',
    recentPushError: 'transcript backup is locked on this device',
    recentPushFailures: [],
    conflictCount: 0,
    cloudSyncPaused: false,
  };
  mocked.invoke.mockReset().mockResolvedValue({
    syncConfigured: true,
    keyPresent: false,
    escrowSet: true,
    escrowSetAtMs: null,
    recordingsStayOnDevice: true,
    minPassphraseChars: 10,
  });
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});
async function render(element: React.ReactNode) {
  await act(async () => root.render(<MemoryRouter>{element}</MemoryRouter>));
}

describe('locked backup sync controls', () => {
  it('shows a recovery link without a progress spinner in the header', async () => {
    await render(<CloudSyncActivityIndicator />);
    expect(host.textContent).toContain('Unlock transcript backup');
    expect(host.querySelector('.lumen-spinner')).toBeNull();
    expect(host.querySelector('a')?.getAttribute('href')).toBe(
      '/settings?tab=cloudSync#transcript-backup'
    );
  });

  it('keeps the existing owner-operated recovery controls accessible from settings', async () => {
    await render(<CloudSyncSettingsPanel />);
    expect(host.textContent).toContain('Unlock transcript backup');
    expect(host.querySelector('.lumen-spinner')).toBeNull();
    expect(host.textContent).not.toContain('Lumen keeps retrying');
    const link = [...host.querySelectorAll('a')].find(
      (a) => a.textContent === 'Open Transcript backup'
    );
    expect(link?.getAttribute('href')).toBe('/settings?tab=cloudSync#transcript-backup');
    const section = host.querySelector<HTMLElement>('#transcript-backup');
    expect(section?.tabIndex).toBe(-1);
    expect(section?.textContent).toContain('Unlock');
    expect(mocked.invoke.mock.calls.map(([cmd]) => cmd)).toEqual(['get_transcript_backup_state']);
  });

  it('retains ordinary pending progress and removes the recovery action once synced', async () => {
    if (!mocked.summary) throw new Error('missing fixture');
    mocked.summary = { ...mocked.summary, recentPushError: 'database is locked', message: null };
    await render(<CloudSyncActivityIndicator />);
    expect(host.querySelector('.lumen-spinner')).not.toBeNull();
    expect(host.querySelector('a')?.hash).toBe('');
    mocked.summary = { ...mocked.summary, status: 'synced', pendingChanges: 0 };
    await render(<CloudSyncSettingsPanel />);
    expect(host.textContent).not.toContain('Unlock transcript backup');
    expect(host.textContent).not.toContain('Open Transcript backup');
  });

  it.each(['offline', 'conflict', 'signed_out'] as const)(
    'keeps %s ahead of recovery',
    async (status) => {
      if (!mocked.summary) throw new Error('missing fixture');
      mocked.summary = { ...mocked.summary, status };
      await render(<CloudSyncActivityIndicator />);
      expect(host.textContent).not.toContain('Unlock transcript backup');
      expect(host.querySelector('a')?.hash).not.toBe('#transcript-backup');
      expect(host.querySelector('.lumen-spinner')).toBeNull();
    }
  );
});
