// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === 'get_supabase_auth_status') {
      return Promise.resolve({
        signedIn: false,
        userId: null,
        userEmail: null,
        supabaseUrlConfigured: true,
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
          maxPushRoundsPerTick: 40,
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
  it('shows sign-in guidance when not signed in', async () => {
    act(() => {
      root?.render(
        <MemoryRouter>
          <CloudSyncSettingsPanel />
        </MemoryRouter>
      );
    });
    await flushMicrotasks();

    expect(container?.textContent).toContain('Sign in required');
    expect(container?.textContent).toContain('Remote library');
  });
});
