// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { SettingsSaveStatus } from '../components/SettingsSaveStatus.js';
import { selectedAi } from '../lib/personalAiModels.js';
import {
  type Settings,
  SettingsProvider,
  normalizeSettingsInbound,
  useSettings,
} from './useSettings.js';

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let store: ReturnType<typeof useSettings>;
let persisted: Settings;
let host: HTMLDivElement;
let root: ReturnType<typeof createRoot>;
function Probe() {
  store = useSettings();
  return <SettingsSaveStatus />;
}
beforeEach(async () => {
  vi.useFakeTimers();
  persisted = normalizeSettingsInbound({
    configRevision: 1,
    theme: 'midnight',
    personalAiProvider: 'claude-code',
    claudeCodePath: 'claude',
    claudeCodeEnabled: true,
    claudeCodeEffort: 'low',
  } as Settings);
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === 'save_settings') {
      persisted = { ...args.settings, configRevision: persisted.configRevision + 1 };
      return persisted;
    }
    if (command === 'list_audio_input_devices') return [];
    return persisted;
  });
  host = document.createElement('div');
  root = createRoot(host);
  await act(async () =>
    root.render(
      <SettingsProvider>
        <Probe />
      </SettingsProvider>
    )
  );
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
  mocks.invoke.mockReset();
});
it('flushes a queued choice immediately, retaining a configured Claude connection', async () => {
  act(() => store.queueSave({ ...persisted, claudeCodeEffort: 'max' }, persisted));
  await act(async () => store.flushQueuedSave());
  expect(persisted.claudeCodeEffort).toBe('max');
  if (!store.settings) throw new Error('Settings missing');
  expect(selectedAi(store.settings).configured).toBe(true);
  expect(store.autosavePending).toBe(false);
});
it('serializes edits made during an older save without marking the newer draft saved', async () => {
  let finish: (value: Settings) => void = () => {};
  const original = mocks.invoke.getMockImplementation();
  if (!original) throw new Error('Mock implementation missing');
  mocks.invoke.mockImplementation((command, args) => {
    if (command === 'save_settings' && args.settings.claudeCodeEffort === 'high')
      return new Promise<Settings>((resolve) => {
        finish = resolve;
      });
    return original(command, args);
  });
  const high = { ...persisted, claudeCodeEffort: 'high' };
  act(() => store.queueSave(high, persisted));
  let pending: Promise<void>;
  await act(async () => {
    pending = store.flushQueuedSave();
  });
  act(() => store.queueSave({ ...high, claudeCodeEffort: 'max' }, high));
  expect(mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'save_settings')).toHaveLength(1);
  await act(async () => {
    finish({ ...high, configRevision: 2 });
    await pending;
  });
  expect(mocks.invoke).toHaveBeenLastCalledWith('save_settings', {
    settings: expect.objectContaining({ claudeCodeEffort: 'max', configRevision: 2 }),
  });
  expect(store.settings?.claudeCodeEffort).toBe('max');
  expect(store.autosavePending).toBe(false);
});
it('retains failed drafts and shows a safe retry action on any route', async () => {
  const original = mocks.invoke.getMockImplementation();
  if (!original) throw new Error('Mock implementation missing');
  let failed = false;
  mocks.invoke.mockImplementation((command, args) => {
    if (command === 'save_settings' && !failed) {
      failed = true;
      return Promise.reject('synthetic private error body');
    }
    return original(command, args);
  });
  act(() => store.queueSave({ ...persisted, claudeCodeEffort: 'max' }, persisted));
  await act(async () => store.flushQueuedSave());
  expect(host.textContent).toContain('Settings could not be saved');
  expect(host.textContent).not.toContain('synthetic private');
  expect(store.pendingSettings?.claudeCodeEffort).toBe('max');
  await act(async () => host.querySelector('button')?.click());
  expect(store.settings?.claudeCodeEffort).toBe('max');
  expect(host.querySelector('[role="alert"]')).toBeNull();
});
it('retries stale revisions without replacing unrelated settings from another window', async () => {
  const original = mocks.invoke.getMockImplementation();
  if (!original) throw new Error('Mock implementation missing');
  let failed = false;
  mocks.invoke.mockImplementation((command, args) => {
    if (command === 'save_settings' && !failed) {
      failed = true;
      persisted = { ...persisted, configRevision: 2, theme: 'daybreak' };
      return Promise.reject('stale settings revision');
    }
    return original(command, args);
  });
  await act(async () => store.save({ ...persisted, claudeCodeEffort: 'max' }));
  expect(store.settings?.theme).toBe('daybreak');
  expect(store.settings?.claudeCodeEffort).toBe('max');
});

it('preserves a direct-save reversal while its previous write is in flight', async () => {
  let finish: (value: Settings) => void = () => {};
  const original = mocks.invoke.getMockImplementation();
  if (!original) throw new Error('Mock implementation missing');
  let held = false;
  mocks.invoke.mockImplementation((command, args) => {
    if (command === 'save_settings' && !held) {
      held = true;
      return new Promise<Settings>((resolve) => {
        finish = resolve;
      });
    }
    return original(command, args);
  });
  const initial = persisted;
  const changed = { ...initial, claudeCodeEffort: 'high' };
  let first: Promise<Settings>;
  let revert: Promise<Settings>;
  await act(async () => {
    first = store.save(changed);
  });
  await act(async () => {
    revert = store.save(initial);
  });
  await act(async () => {
    finish({ ...changed, configRevision: 2 });
    await first;
    await revert;
  });
  expect(store.settings?.claudeCodeEffort).toBe('low');
});

it('retains requested values when an earlier direct save fails', async () => {
  let fail: () => void = () => {};
  const original = mocks.invoke.getMockImplementation();
  if (!original) throw new Error('Mock implementation missing');
  let held = false;
  mocks.invoke.mockImplementation((command, args) => {
    if (command === 'save_settings' && !held) {
      held = true;
      return new Promise((_, reject) => {
        fail = () => reject('synthetic failure');
      });
    }
    return original(command, args);
  });
  const changed = { ...persisted, claudeCodeEffort: 'high' };
  let first: Promise<Settings | null>;
  let second: Promise<Settings>;
  await act(async () => {
    first = store.save(changed).catch(() => null);
  });
  await act(async () => {
    second = store.save({ ...changed, theme: 'daybreak' });
  });
  await act(async () => {
    fail();
    await first;
    await second;
  });
  expect(store.settings?.claudeCodeEffort).toBe('high');
  expect(store.settings?.theme).toBe('daybreak');
});
it('applies an autosave field patch without reversing a separate pending direct edit', async () => {
  let finish: (value: Settings) => void = () => {};
  const original = mocks.invoke.getMockImplementation();
  if (!original) throw new Error('Mock implementation missing');
  let held = false;
  mocks.invoke.mockImplementation((command, args) => {
    if (command === 'save_settings' && !held) {
      held = true;
      return new Promise<Settings>((resolve) => {
        finish = resolve;
      });
    }
    return original(command, args);
  });
  const initial = persisted;
  const changed = { ...initial, claudeCodeEffort: 'high' };
  let first: Promise<Settings>;
  let queued: Promise<void>;
  await act(async () => {
    first = store.save(changed);
  });
  act(() => store.queueSave({ ...initial, theme: 'daybreak' }, initial));
  await act(async () => {
    queued = store.flushQueuedSave();
  });
  await act(async () => {
    finish({ ...changed, configRevision: 2 });
    await first;
    await queued;
  });
  expect(store.settings?.claudeCodeEffort).toBe('high');
  expect(store.settings?.theme).toBe('daybreak');
});
