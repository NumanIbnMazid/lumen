// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Settings } from '../hooks/useSettings.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

const refreshMock = vi.fn();
const mode = vi.hoisted(() => ({ personal: false }));

vi.mock('../hooks/useCloudEntitlements.js', () => ({
  useCloudEntitlements: () => ({
    status: {
      managedMode: !mode.personal,
      entitlement: {
        userId: 'user_1',
        planSlug: 'trial',
        planRevisionId: 'rev_trial_1',
        status: 'trialing',
        includedMinutes: 60,
        minutesUsed: 0,
        minutesRemaining: 60,
        aiCredits: 200,
        aiCreditsUsed: 0,
        aiCreditsRemaining: 200,
        concurrencyLimit: 1,
        features: {
          aiAssistant: true,
          batchReprocess: false,
          cloudSync: true,
          export: true,
          teamAdmin: false,
        },
        periodEnd: Date.now() + 86_400_000,
        issuedAt: Date.now(),
        expiresAt: Date.now() + 86_400_000,
      },
      config: null,
      snapshotUsable: true,
      apiBase: mode.personal ? null : 'https://api.lumen.test',
      accountPortalUrl: null,
    },
    loading: false,
    refreshStatus: { phase: 'idle', message: null, finishedAt: null },
    refreshing: false,
    reload: vi.fn(),
    refresh: refreshMock,
    entitlement: null,
    usable: true,
    warnMinutes: false,
    warnCredits: false,
    minutesPct: 0,
    creditsPct: 0,
  }),
}));

import { invoke } from '@tauri-apps/api/core';
import { FirstRunWizard } from './FirstRunWizard.js';

let container: HTMLDivElement | null = null;
let root: Root | null = null;

const initialSettings = {
  configRevision: 1,
  firstRunComplete: false,
  transcriptionBackend: 'speechmatics',
} as Settings;

beforeEach(() => {
  mode.personal = false;
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  vi.mocked(invoke).mockReset();
  refreshMock.mockReset();
  refreshMock.mockResolvedValue(undefined);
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

function setInputValue(el: HTMLInputElement, value: string): void {
  const proto = window.HTMLInputElement.prototype;
  const desc = Object.getOwnPropertyDescriptor(proto, 'value');
  desc?.set?.call(el, value);
  el.dispatchEvent(new Event('input', { bubbles: true }));
}

function button(label: string): HTMLButtonElement {
  const found = [...(container?.querySelectorAll('button') ?? [])].find((b) =>
    b.textContent?.includes(label)
  );
  expect(found).toBeTruthy();
  return found as HTMLButtonElement;
}

describe('FirstRunWizard', () => {
  it('embeds email sign-in, trial claim, and plan refresh before finish', async () => {
    const onComplete = vi.fn();
    vi.mocked(invoke).mockImplementation((cmd: string, payload?: unknown) => {
      if (cmd === 'get_supabase_auth_status') {
        return Promise.resolve({
          signedIn: false,
          userId: null,
          userEmail: null,
          supabaseUrlConfigured: true,
        });
      }
      if (cmd === 'supabase_sign_in_with_password') {
        expect(payload).toEqual({ email: 'new@lumen.test', password: 'secret' });
        return Promise.resolve({
          signedIn: true,
          userId: 'user_1',
          userEmail: 'new@lumen.test',
          supabaseUrlConfigured: true,
        });
      }
      if (cmd === 'get_install_device_id') return Promise.resolve('install-device-1');
      if (cmd === 'cloud_claim_trial') {
        expect(payload).toEqual({ deviceFingerprint: 'install-device-1' });
        return Promise.resolve({ ok: true, minutes: 60, aiCredits: 200 });
      }
      if (cmd === 'trigger_cloud_sync_now') return Promise.resolve(undefined);
      return Promise.resolve(undefined);
    });

    await act(async () => {
      root?.render(<FirstRunWizard initialSettings={initialSettings} onComplete={onComplete} />);
    });
    await flushMicrotasks();

    await act(async () => {
      button('Continue').click();
    });

    const emailInput = container?.querySelector('input[type="email"]') as HTMLInputElement;
    const passwordInput = container?.querySelector('input[type="password"]') as HTMLInputElement;
    await act(async () => {
      setInputValue(emailInput, 'new@lumen.test');
      setInputValue(passwordInput, 'secret');
    });

    await act(async () => {
      button('Sign in, claim trial').click();
      await Promise.resolve();
    });
    await flushMicrotasks();

    expect(refreshMock).toHaveBeenCalledWith({ silent: false });
    expect(container?.textContent).toContain('Free trial · trialing');
    expect(container?.textContent).toContain('60 minutes');

    await act(async () => {
      button('Finish setup').click();
    });

    expect(onComplete).toHaveBeenCalledWith(
      expect.objectContaining({
        firstRunComplete: true,
        transcriptionBackend: 'speechmatics',
      })
    );
  });
  it('lets a personal user configure Soniox without a managed sign-in', async () => {
    mode.personal = true;
    const onComplete = vi.fn();
    vi.mocked(invoke).mockResolvedValue({ signedIn: false, supabaseUrlConfigured: false });
    await act(async () => {
      root?.render(<FirstRunWizard initialSettings={initialSettings} onComplete={onComplete} />);
    });
    await act(async () => {
      button('Continue').click();
    });
    const select = container?.querySelector('select') as HTMLSelectElement;
    await act(async () => {
      select.value = 'soniox';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    const input = container?.querySelector('input[type="password"]') as HTMLInputElement;
    await act(async () => {
      setInputValue(input, 'synthetic-soniox-key');
    });
    await act(async () => {
      button('Continue with this provider').click();
    });
    expect(container?.textContent).toContain('Backups are off');
    expect(container?.textContent).not.toContain('60 minutes');
    await act(async () => {
      button('Finish setup').click();
    });
    expect(onComplete).toHaveBeenCalledWith(
      expect.objectContaining({
        liveTranscriptionBackend: 'soniox',
        sonioxApiKey: 'synthetic-soniox-key',
        firstRunComplete: true,
      })
    );
    expect(
      vi.mocked(invoke).mock.calls.every(([command]) => command === 'get_supabase_auth_status')
    ).toBe(true);
  });

  it('allows recording-only personal setup and preserves existing transcription preferences', async () => {
    mode.personal = true;
    const onComplete = vi.fn();
    vi.mocked(invoke).mockResolvedValue({ signedIn: false, supabaseUrlConfigured: false });
    await act(async () => {
      root?.render(
        <FirstRunWizard
          initialSettings={{
            ...initialSettings,
            transcriptionBackend: 'existing-selection',
            liveTranscriptionBackend: 'elevenlabs',
          }}
          onComplete={onComplete}
        />
      );
    });
    await act(async () => {
      button('Continue').click();
    });
    await act(async () => {
      button('Continue with recording only').click();
    });
    await act(async () => {
      button('Finish setup').click();
    });
    expect(onComplete).toHaveBeenCalledWith(
      expect.objectContaining({
        transcriptionBackend: 'existing-selection',
        liveTranscriptionBackend: 'elevenlabs',
        firstRunComplete: true,
      })
    );
  });
});
