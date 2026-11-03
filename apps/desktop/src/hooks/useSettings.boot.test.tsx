// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { AppBootShell } from '../components/AppBootShell.js';
import {
  type Settings,
  SettingsProvider,
  normalizeSettingsInbound,
  useSettings,
} from './useSettings.js';
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), log: vi.fn(async () => {}) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/plugin-log', () => ({ error: mocks.log }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let store: ReturnType<typeof useSettings>;
let root: Root;
let host: HTMLDivElement;
const PRIVATE = 'SYNTHETIC_PRIVATE_BOOT_FAILURE';
const settings = normalizeSettingsInbound({ theme: 'daybreak', configRevision: 2 } as Settings);
function Probe() {
  store = useSettings();
  return store.settings ? (
    <p>Ready</p>
  ) : (
    <AppBootShell error={store.loadError} onRetry={() => void store.retryLoad()} />
  );
}
async function render() {
  await act(async () =>
    root.render(
      <SettingsProvider>
        <Probe />
      </SettingsProvider>
    )
  );
}
beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.log.mockClear();
  host = document.createElement('div');
  root = createRoot(host);
});
afterEach(() => act(() => root.unmount()));
it('shows a terminal boot failure and retries without replacing unknown settings with defaults', async () => {
  mocks.invoke.mockRejectedValue(new Error(PRIVATE));
  await render();
  expect(store.settings).toBeNull();
  expect(store.loadError).not.toBeNull();
  expect(host.textContent).toContain('Lumen could not load your settings');
  expect(host.textContent).not.toContain(PRIVATE);
  expect(host.textContent).not.toContain('Starting app');
  expect(mocks.log).toHaveBeenCalledTimes(1);
  mocks.invoke.mockResolvedValue(settings);
  await act(async () => host.querySelector('button')?.click());
  expect(store.settings?.theme).toBe('daybreak');
  expect(store.loadError).toBeNull();
  expect(host.textContent).toBe('Ready');
  expect(mocks.invoke.mock.calls.every(([command]) => command !== 'save_settings')).toBe(true);
});
it.each(['get_settings_boot', 'get_settings'])(
  'allows startup when only %s succeeds',
  async (success) => {
    mocks.invoke.mockImplementation((command: string) =>
      command === success ? Promise.resolve(settings) : Promise.reject(new Error(PRIVATE))
    );
    await render();
    expect(store.settings).not.toBeNull();
    expect(store.loadError).toBeNull();
    expect(host.textContent).toBe('Ready');
  }
);
it('does not replace full settings with a late boot snapshot', async () => {
  let finishBoot!: (value: Settings) => void;
  mocks.invoke.mockImplementation((command: string) =>
    command === 'get_settings_boot'
      ? new Promise((resolve) => {
          finishBoot = resolve;
        })
      : Promise.resolve(settings)
  );
  await render();
  expect(store.settings?.configRevision).toBe(2);
  await act(async () => finishBoot({ ...settings, configRevision: 1, theme: 'midnight' }));
  expect(store.settings?.configRevision).toBe(2);
  expect(store.settings?.theme).toBe('daybreak');
});

it('accepts a valid boot snapshot when the full read returns malformed data first', async () => {
  let finishBoot!: (value: Settings) => void;
  mocks.invoke.mockImplementation((command: string) =>
    command === 'get_settings_boot'
      ? new Promise((resolve) => {
          finishBoot = resolve;
        })
      : Promise.resolve(null)
  );
  await render();
  await act(async () => finishBoot(settings));
  expect(store.settings?.theme).toBe('daybreak');
  expect(store.loadError).toBeNull();
});
