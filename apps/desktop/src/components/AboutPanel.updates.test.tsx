// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { AboutPanel } from './AboutPanel.js';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

it('can switch from a staged prerelease back to stable releases', async () => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const ready = { kind: 'ready', detail: '1.0.3', includePrereleases: true, revision: 0 };
  invoke.mockImplementation(async (cmd) => {
    if (cmd === 'get_app_update_status') return ready;
    if (cmd === 'set_app_update_prereleases') {
      return { kind: 'checking', includePrereleases: false, revision: 1 };
    }
    return null;
  });
  const host = document.createElement('div');
  const root = createRoot(host);
  try {
    await act(async () => root.render(<AboutPanel />));
    const checkbox = host.querySelector<HTMLInputElement>('input[type="checkbox"]');
    expect(checkbox?.checked).toBe(true);
    await act(async () => checkbox?.click());
    expect(invoke).toHaveBeenCalledWith('set_app_update_prereleases', { include: false });
    expect(checkbox?.checked).toBe(false);
    expect(host.querySelector('output')?.textContent).toContain('Checking');
  } finally {
    act(() => root.unmount());
    vi.resetAllMocks();
  }
});

it('rechecks for a release and explains when the downloaded update will install', async () => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  let ready = false;
  invoke.mockImplementation(async (cmd) => {
    if (cmd === 'check_for_app_update') ready = true;
    if (cmd === 'get_app_update_status') {
      return ready ? { kind: 'ready', detail: '1.2.3' } : { kind: 'current' };
    }
    return null;
  });
  const host = document.createElement('div');
  const root = createRoot(host);
  try {
    await act(async () => root.render(<AboutPanel />));
    expect(host.querySelector('output')?.textContent).toContain('latest release');
    const button = [...host.querySelectorAll('button')].find(
      (b) => b.textContent === 'Check for updates'
    );
    expect(button).toBeDefined();
    await act(async () => button?.click());
    expect(invoke).toHaveBeenCalledWith('check_for_app_update', undefined);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3000);
    });
    expect(host.querySelector('output')?.textContent).toContain('Version 1.2.3 is ready');
    expect(host.querySelector('output')?.textContent).toContain('when you quit');
  } finally {
    act(() => root.unmount());
    vi.useRealTimers();
    vi.resetAllMocks();
  }
});
