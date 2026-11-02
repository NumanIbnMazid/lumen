// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const authFixture = vi.hoisted(() => ({ configured: true }));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === 'get_supabase_auth_status') {
      return Promise.resolve({
        signedIn: false,
        userId: null,
        userEmail: null,
        supabaseUrlConfigured: authFixture.configured,
      });
    }
    if (cmd === 'get_sync_status_summary') {
      return Promise.resolve({
        status: 'signed_out',
        authHealth: 'signed_out',
        remoteHealth: 'reachable',
        queueHealth: 'clean',
        pendingChanges: 0,
        lastSyncedAtUnixMs: null,
        lastPushedAtUnixMs: null,
        lastPulledAtUnixMs: null,
        signedIn: false,
        userEmail: null,
        message: 'Sign in to back up your sessions to the cloud.',
        recentPushError: null,
        recentPushFailures: [],
        conflictCount: 0,
        cloudSyncPaused: false,
      });
    }
    if (cmd === 'get_diagnostic_info') {
      return Promise.resolve({
        appVersion: '0',
        platform: 'test',
        arch: 'test',
        bundleIdentifier: 'test',
        logDirectory: null,
        primaryLogFileHint: null,
        lastAuthDiagnostic: null,
        blobStorageBackend: 'none',
        syncQueue: {
          totalRows: 0,
          pendingPush: 0,
          inFlight: 0,
          pendingDelete: 0,
          clean: 0,
          pendingPushErrorSamples: [],
        },
        cloudSync: {
          urlConfigured: true,
          authTokenConfigured: false,
          actorUserIdConfigured: false,
          supabaseUrlConfigured: true,
          supabaseSignedIn: false,
          lastRemotePingSucceeded: null,
          lastTursoPingDiagnostic: null,
          syncTickActive: false,
          lastSyncTickCompletedAtUnixMs: null,
          lastSyncTickDurationMs: null,
          maxPushRoundsPerTick: 10,
        },
      });
    }
    return Promise.resolve(undefined);
  }),
}));

import { CloudSyncSettingsPanel } from './CloudSyncSettingsPanel.js';

let container: HTMLDivElement | null = null;
let root: Root | null = null;

beforeEach(() => {
  authFixture.configured = true;
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => {
    root?.unmount();
  });
  if (container?.parentNode) container.parentNode.removeChild(container);
  container = null;
  root = null;
});

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe('CloudSyncSettingsPanel', () => {
  it('shows only optional-service guidance when personal builds have no account backend', async () => {
    authFixture.configured = false;
    act(() => {
      root?.render(
        <MemoryRouter>
          <CloudSyncSettingsPanel />
        </MemoryRouter>
      );
    });
    await flushMicrotasks();
    const text = container?.textContent ?? '';
    expect(text).toContain('Managed account sync is not configured');
    expect(text).toContain('Personal backup above');
    expect(text).not.toContain('Unlock');
    expect(text).not.toContain('Pause sync');
  });

  it('shows sign-in guidance and avoids leaking queue internals', async () => {
    act(() => {
      root?.render(
        <MemoryRouter>
          <CloudSyncSettingsPanel />
        </MemoryRouter>
      );
    });
    await flushMicrotasks();

    const text = container?.textContent ?? '';
    expect(text).toContain('Sign in required');
    // The headline should be the high-level plain-English line, not implementation jargon.
    expect(text).toContain('Sign in to back up your sessions');
    // Power-user terms must never be in the visible (collapsed) summary.
    expect(text).not.toMatch(/pending_push|in_flight|change group/i);
  });
});
