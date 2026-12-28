// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { Link, MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { type Settings, SettingsProvider, normalizeSettingsInbound } from '../hooks/useSettings.js';
import { PersonalChat } from './PersonalChat.js';
import { SettingsPage } from './Settings.js';
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), authConfigured: false }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/plugin-log', () => ({ error: async () => {} }));
vi.mock('../hooks/useCloudEntitlements.js', () => ({
  useCloudEntitlements: () => ({ loading: false, status: { managedMode: false, apiBase: null } }),
}));
vi.mock('../hooks/useSupabaseAuth.js', () => ({
  useSupabaseAuth: () => ({ supabaseUrlConfigured: mocks.authConfigured, signedIn: false }),
}));
vi.mock('../components/HelpDiagnosticsPanel.js', () => ({ HelpDiagnosticsPanel: () => null }));
vi.mock('../components/SummaryTemplateManagerModal.js', () => ({
  SummaryTemplateManagerModal: () => null,
}));
vi.mock('../components/ThemePicker.js', () => ({ ThemePicker: () => null }));
vi.mock('../components/AppearancePanel.js', () => ({
  AccentPicker: () => null,
  GlassLevelControl: () => null,
  TransparencySlider: () => null,
}));
vi.mock('../components/ManagedConfigPanel.js', () => ({ ManagedConfigPanel: () => null }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let persisted: Settings;
let host: HTMLDivElement;
let root: ReturnType<typeof createRoot>;
function Location() {
  return <output data-location>{useLocation().search}</output>;
}
beforeEach(() => {
  vi.useFakeTimers();
  mocks.authConfigured = false;
  persisted = normalizeSettingsInbound({
    configRevision: 1,
    theme: 'midnight',
    personalAiProvider: 'claude-code',
    claudeCodePath: 'claude',
    claudeCodeEnabled: true,
    claudeCodeModel: 'claude-opus-5-5',
    claudeCodeEffort: 'low',
  } as Settings);
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === 'save_settings') {
      persisted = { ...args.settings, configRevision: persisted.configRevision + 1 };
      return persisted;
    }
    if (command === 'get_settings' || command === 'get_settings_boot') return persisted;
    if (command === 'list_audio_input_devices' || command === 'list_devices') return [];
    if (command === 'get_personal_backup_status' || command === 'get_personal_backup_storage') {
      throw new Error('Synthetic backup data unavailable');
    }
    return null;
  });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
async function render(path: string | undefined, entry = '/settings?tab=recap') {
  const { claudeCodePath: _previousPath, ...withoutPath } = persisted;
  persisted = path === undefined ? withoutPath : { ...withoutPath, claudeCodePath: path };
  await act(async () =>
    root.render(
      <SettingsProvider>
        <MemoryRouter initialEntries={[entry]}>
          <Location />
          <Link to="/chat">Go to chat</Link>
          <Routes>
            <Route path="/settings" element={<SettingsPage />} />
            <Route path="/chat" element={<PersonalChat />} />
          </Routes>
        </MemoryRouter>
      </SettingsProvider>
    )
  );
}
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
  mocks.invoke.mockReset();
});
function tab(name: string) {
  return Array.from(host.querySelectorAll<HTMLButtonElement>('[role="tab"]')).find(
    (button) => button.textContent === name
  );
}
it('shows personal backup for an old Devices link without mounting the managed panels', async () => {
  await render(undefined, '/settings?tab=devices');
  expect(tab('Devices')).toBeUndefined();
  expect(tab('Storage & backup')?.getAttribute('aria-selected')).toBe('true');
  expect(host.querySelector('[aria-label="Recordings folder path"]')).not.toBeNull();
  expect(host.textContent).not.toContain('Cloud library sync');
  expect(mocks.invoke).not.toHaveBeenCalledWith('list_devices');
});

it('retains registered Devices and cloud sync for a configured sync-only deployment', async () => {
  mocks.authConfigured = true;
  await render(undefined, '/settings?tab=devices');
  expect(tab('Devices')?.getAttribute('aria-selected')).toBe('true');
  expect(mocks.invoke).toHaveBeenCalledWith('list_devices');
  await act(async () => tab('Storage & backup')?.click());
  expect(host.textContent).toContain('Cloud library sync');
});

it('moves focus and switches panels with the arrow keys, Home and End', async () => {
  await render(undefined, '/settings?tab=general');
  const press = async (key: string) => {
    await act(async () =>
      document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))
    );
  };
  tab('General')?.focus();
  await press('ArrowRight');
  const storage = tab('Storage & backup');
  expect(document.activeElement).toBe(storage);
  expect(storage?.tabIndex).toBe(0);
  expect(tab('General')?.tabIndex).toBe(-1);
  const activePanel = host.querySelector('[role="tabpanel"]:not([hidden])');
  expect(activePanel?.id).toBe(storage?.getAttribute('aria-controls'));
  expect(activePanel?.getAttribute('aria-labelledby')).toBe(storage?.id);
  await press('End');
  expect(document.activeElement).toBe(tab('Help'));
  await press('Home');
  expect(document.activeElement).toBe(tab('General'));
  await press('ArrowLeft');
  expect(document.activeElement).toBe(tab('Help'));
  expect(tab('Help')?.getAttribute('aria-selected')).toBe('true');
});

it('activates Help links after entering through an AI settings deep link and changing tabs', async () => {
  await render('claude');
  await act(async () => tab('General')?.click());
  expect(host.querySelector('[data-location]')?.textContent).toBe('?tab=general');
  await act(async () => tab('Help')?.click());
  expect(host.querySelector('[data-location]')?.textContent).toBe('?tab=help');
  const link = Array.from(host.querySelectorAll('a')).find(
    (a) => a.textContent === 'Open AI & summaries'
  );
  expect(link).toBeDefined();
  await act(async () => link?.click());
  expect(tab('AI & summaries')?.getAttribute('aria-selected')).toBe('true');
  expect(host.querySelector('[data-location]')?.textContent).toBe('?tab=recap');
});
it.each([undefined, 'claude'])(
  'persists max when navigating with CLI path %s, with no debounce wait',
  async (path) => {
    await render(path);
    let finish: () => void = () => {};
    const original = mocks.invoke.getMockImplementation();
    if (!original) throw new Error('Mock implementation missing');
    mocks.invoke.mockImplementation((command, args) => {
      if (command === 'save_settings')
        return new Promise((resolve) => {
          finish = () => {
            persisted = { ...args.settings, configRevision: 2 };
            resolve(persisted);
          };
        });
      return original(command, args);
    });
    const effort = Array.from(host.querySelectorAll('select')).find((select) =>
      select.id.endsWith('-effort')
    );
    if (!effort) throw new Error('Effort picker missing');
    act(() => {
      effort.value = 'max';
      effort.dispatchEvent(new Event('change', { bubbles: true }));
    });
    await act(async () =>
      Array.from(host.querySelectorAll('a'))
        .find((a) => a.textContent === 'Go to chat')
        ?.click()
    );
    expect(host.textContent).toContain('Saving settings');
    expect(host.querySelector('textarea')?.disabled).toBe(true);
    await act(async () => finish());
    expect(host.querySelector('textarea')?.disabled).toBe(false);
    expect(persisted.claudeCodeEffort).toBe('max');
    expect(host.textContent).toContain('Requested effort: max');
    expect(host.textContent).toContain('Configured, access checked on send');
    expect(host.textContent).not.toContain('Disconnected');
  }
);
