// @vitest-environment happy-dom
import { act, useState } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { ChatgptPlanStatus } from '../hooks/useChatgptPlan.js';
import type { Settings } from '../hooks/useSettings.js';
import { selectedAi } from '../lib/personalAiModels.js';
import { ChatgptPlanSettings } from './ChatgptPlanSettings.js';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
let status: ChatgptPlanStatus;
let latest: Settings;
let initialEffort = 'default';
function Harness() {
  const [settings, setSettings] = useState({
    personalAiProvider: 'chatgpt-plan',
    chatgptPlanModel: '',
    chatgptPlanEffort: initialEffort,
  } as Settings);
  latest = settings;
  return (
    <ChatgptPlanSettings
      settings={settings}
      onChange={(key, value) => setSettings((old) => ({ ...old, [key]: value }))}
    />
  );
}
function button(label: string) {
  return Array.from(host.querySelectorAll('button')).find((item) => item.textContent === label);
}
async function render() {
  await act(async () => root.render(<Harness />));
}
beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
  initialEffort = 'default';
  status = { available: true, activeAccountId: null, accounts: [], pending: false };
  invoke.mockImplementation(async (command: string) => {
    if (command === 'start_chatgpt_plan_sign_in') status = { ...status, pending: true };
    if (command === 'cancel_chatgpt_plan_sign_in') status = { ...status, pending: false };
    return status;
  });
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  invoke.mockReset();
});

it('requires a real connected account as well as a selected model', () => {
  const settings = {
    personalAiProvider: 'chatgpt-plan',
    chatgptPlanModel: 'gpt-6-astra',
    openaiApiKey: 'synthetic-api-key',
  } as Settings;
  expect(selectedAi(settings).configured).toBe(false);
  expect(selectedAi(settings, true).configured).toBe(true);
  expect(selectedAi({ ...settings, chatgptPlanModel: '' }, true).configured).toBe(false);
});

it('starts and cancels browser sign-in without accepting API credentials', async () => {
  await render();
  expect(host.querySelector('input[type="password"]')).toBeNull();
  expect(button('Refresh account models')?.disabled).toBe(true);
  await act(async () => button('Continue with ChatGPT')?.click());
  expect(invoke).toHaveBeenCalledWith('start_chatgpt_plan_sign_in', { accountId: null });
  expect(host.textContent).toContain('Complete sign-in in your browser');
  expect(button('Continue with ChatGPT')).toBeUndefined();
  await act(async () => button('Cancel sign-in')?.click());
  expect(invoke).toHaveBeenCalledWith('cancel_chatgpt_plan_sign_in', undefined);
  expect(host.textContent).toContain('Not connected');
});

it('keeps unavailable protected storage and missing plan permission distinct', async () => {
  status.available = false;
  await render();
  expect(host.textContent).toContain('protected credential storage is not available');
  expect(button('Continue with ChatGPT')).toBeUndefined();
  expect(button('Refresh account models')?.disabled).toBe(true);
});

it('lists only account models and their documented effort choices', async () => {
  status = {
    available: true,
    activeAccountId: 'account-a',
    accounts: [{ id: 'account-a', label: 'Synthetic A', signedIn: true, planEnabled: true }],
    pending: false,
  };
  invoke.mockImplementation(async (command: string) =>
    command === 'list_chatgpt_plan_models'
      ? [
          {
            provider: 'chatgpt-plan',
            id: 'gpt-6-astra',
            label: 'GPT-6 Astra',
            efforts: ['high', 'max'],
          },
        ]
      : status
  );
  await render();
  expect(host.textContent).toContain('Connected: Synthetic A');
  await act(async () => button('Refresh account models')?.click());
  const model = host.querySelector<HTMLSelectElement>('#chatgpt-plan-model');
  act(() => {
    if (model) {
      model.value = 'gpt-6-astra';
      model.dispatchEvent(new Event('change', { bubbles: true }));
    }
  });
  expect(latest.chatgptPlanModel).toBe('gpt-6-astra');
  expect(latest.chatgptPlanEffort).toBe('default');
  const efforts = Array.from(host.querySelectorAll('#chatgpt-plan-effort option')).map((item) =>
    item.getAttribute('value')
  );
  expect(efforts).toEqual(['default', 'high', 'max']);
  expect(efforts).not.toContain('ultra');
  expect(invoke).toHaveBeenCalledWith('list_chatgpt_plan_models', {
    expectedAccountId: 'account-a',
  });
});

it('discards a model response from the previous account', async () => {
  status = {
    available: true,
    activeAccountId: 'account-a',
    accounts: ['a', 'b'].map((id) => ({
      id: `account-${id}`,
      label: `Synthetic ${id}`,
      signedIn: true,
      planEnabled: true,
    })),
    pending: false,
  };
  let resolveModels: (value: unknown) => void = () => {};
  invoke.mockImplementation(async (command: string, args?: { accountId: string }) => {
    if (command === 'list_chatgpt_plan_models')
      return new Promise((resolve) => {
        resolveModels = resolve;
      });
    if (command === 'select_chatgpt_plan_account')
      status = { ...status, activeAccountId: args?.accountId ?? null };
    return status;
  });
  await render();
  await act(async () => button('Refresh account models')?.click());
  const account = host.querySelector<HTMLSelectElement>('#chatgpt-plan-account');
  await act(async () => {
    if (account) {
      account.value = 'account-b';
      account.dispatchEvent(new Event('change', { bubbles: true }));
    }
  });
  await act(async () =>
    resolveModels([{ id: 'previous-account-only', label: 'Previous model', efforts: [] }])
  );
  expect(host.textContent).toContain('Connected: Synthetic b');
  expect(host.textContent).not.toContain('Previous model');
  expect(host.querySelector<HTMLSelectElement>('#chatgpt-plan-model')?.disabled).toBe(true);
});

it('offers reauthorization when identity sign-in has no plan permission', async () => {
  status = {
    available: true,
    activeAccountId: 'account-a',
    accounts: [{ id: 'account-a', label: 'Synthetic A', signedIn: true, planEnabled: false }],
    pending: false,
  };
  await render();
  expect(host.textContent).toContain('plan permission is not enabled');
  expect(button('Refresh account models')?.disabled).toBe(true);
  await act(async () => button('Continue with ChatGPT')?.click());
  expect(invoke).toHaveBeenCalledWith('start_chatgpt_plan_sign_in', { accountId: 'account-a' });
});

it('keeps a saved unsupported effort visible as unverified instead of showing a blank selection', async () => {
  initialEffort = 'ultra';
  await render();
  const effort = host.querySelector<HTMLSelectElement>('#chatgpt-plan-effort');
  expect(effort?.value).toBe('ultra');
  expect(effort?.selectedOptions[0]?.textContent).toBe('Saved effort · ultra (unverified)');
  expect(effort?.disabled).toBe(true);
});
