// @vitest-environment happy-dom
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import type { Settings } from '../hooks/useSettings.js';
import { PersonalAiModelPicker } from './PersonalAiModelPicker.js';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const host = document.createElement('div');
let root = createRoot(host);
let latest: Settings;
function Harness({ initial }: { initial: Settings }) {
  const [settings, setSettings] = useState(initial);
  latest = settings;
  return (
    <PersonalAiModelPicker
      settings={settings}
      onChange={(key, value) => setSettings((old) => ({ ...old, [key]: value }))}
    />
  );
}
afterEach(() => {
  act(() => root.unmount());
  root = createRoot(host);
  invoke.mockReset();
});
const base = {
  personalAiProvider: 'openai',
  openaiModel: 'gpt-6-astra',
  openaiEffort: 'max',
  openaiApiKey: 'synthetic',
} as Settings;
it('offers verified efforts without inventing Ultra and resets effort when the model changes', () => {
  act(() => root.render(<Harness initial={base} />));
  expect(
    Array.from(host.querySelectorAll('select option'), (option) => option.getAttribute('value'))
  ).toEqual(['default', 'low', 'medium', 'high', 'xhigh', 'max']);
  const input = host.querySelector('input');
  act(() => {
    if (input) {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(
        input,
        'future-model'
      );
      input.dispatchEvent(new Event('input', { bubbles: true }));
    }
  });
  expect(latest.openaiModel).toBe('future-model');
  expect(latest.openaiEffort).toBe('default');
  expect(host.querySelectorAll('select option')).toHaveLength(1);
  expect(host.textContent).toContain('not verified account access');
});
it('uses the exact selected account for an explicit catalog lookup, without inference', async () => {
  invoke.mockResolvedValue([
    { provider: 'openai', id: 'future-model', label: 'Future', efforts: [] },
  ]);
  act(() => root.render(<Harness initial={base} />));
  await act(async () => host.querySelector('button')?.click());
  expect(invoke).toHaveBeenCalledWith('list_personal_ai_models', {
    provider: 'openai',
    apiKey: 'synthetic',
    workspace: '',
  });
  expect(host.textContent).toContain('Provider catalog: 1 models');
  expect(latest.openaiModel).toBe('gpt-6-astra');
});
it('labels catalog failures and retains suggestions', async () => {
  invoke.mockRejectedValue(new Error('private vendor response'));
  act(() => root.render(<Harness initial={base} />));
  await act(async () => host.querySelector('button')?.click());
  expect(host.querySelector('[role="alert"]')?.textContent).toContain('Could not refresh models');
  expect(host.textContent).not.toContain('private vendor');
  expect(host.textContent).toContain('Suggested models');
});

it('clears a catalog and ignores a late result when the account changes', async () => {
  let finish: (value: unknown) => void = () => {};
  invoke.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      })
  );
  act(() => root.render(<PersonalAiModelPicker settings={base} onChange={() => {}} />));
  await act(async () => host.querySelector('button')?.click());
  act(() =>
    root.render(
      <PersonalAiModelPicker
        settings={{ ...base, openaiApiKey: 'another-synthetic-account' }}
        onChange={() => {}}
      />
    )
  );
  await act(async () =>
    finish([{ provider: 'openai', id: 'old-account-model', label: 'Old account', efforts: [] }])
  );
  expect(host.textContent).toContain('Suggested models');
  expect(host.querySelector('option[value="old-account-model"]')).toBeNull();
});
it('can discover models before a new account has chosen one', () => {
  act(() =>
    root.render(
      <PersonalAiModelPicker settings={{ ...base, openaiModel: '' }} onChange={() => {}} />
    )
  );
  expect(host.querySelector('button')?.disabled).toBe(false);
});

it('distinguishes migrated GPT-5 low effort from an explicit provider default', () => {
  act(() =>
    root.render(
      <Harness initial={{ ...base, openaiModel: 'gpt-5-mini-2025-08-07', openaiEffort: '' }} />
    )
  );
  expect(host.querySelector('select')?.value).toBe('legacy');
  expect(host.textContent).toContain('Previous setting (low)');
  act(() => {
    const select = host.querySelector('select');
    if (select) {
      select.value = 'default';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    }
  });
  expect(latest.openaiEffort).toBe('default');
});
