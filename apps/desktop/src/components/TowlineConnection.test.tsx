import { invoke } from '@tauri-apps/api/core';
// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { TowlineConnection } from './TowlineConnection.js';
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let el: HTMLDivElement;
let root: Root;
const connection = {
  origin: 'https://towline.nim23.com',
  appOrigin: 'https://tasks.example',
  accountId: 'account',
  accountName: 'Test account',
  available: true,
};
beforeEach(() => {
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockResolvedValue(null);
  el = document.createElement('div');
  document.body.append(el);
  root = createRoot(el);
});
afterEach(() => {
  act(() => root.unmount());
  el.remove();
});
async function mount() {
  await act(async () => root.render(<TowlineConnection />));
}
function input(label: string, value: string) {
  const field = el.querySelector(`[aria-label="${label}"]`) as HTMLInputElement;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field, value);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
}
async function click(text: string) {
  const button = [...el.querySelectorAll('button')].find((b) => b.textContent === text);
  expect(button).toBeDefined();
  await act(async () => button?.click());
}
it.each(['daybreak', 'midnight'])(
  'connects explicitly and clears the password in %s',
  async (theme) => {
    document.documentElement.dataset.theme = theme;
    await mount();
    expect(el.querySelector('input[type="password"]')).not.toBeNull();
    input('Towline token', 'synthetic-token');
    input('Towline app origin (optional)', 'https://tasks.example');
    vi.mocked(invoke).mockImplementation(async (command) =>
      command === 'towline_connect' ? connection : null
    );
    await click('Connect Towline');
    expect(invoke).toHaveBeenCalledWith('towline_connect', {
      origin: 'https://towline.nim23.com',
      appOrigin: 'https://tasks.example',
      token: 'synthetic-token',
    });
    expect(el.textContent).toContain('Connected');
    expect(el.querySelector('input[type="password"]')).toBeNull();
    await click('Disconnect Towline');
    expect((el.querySelector('input[type="password"]') as HTMLInputElement).value).toBe('');
  }
);
it('reloads failed setup intent and offers disconnect without exposing raw errors', async () => {
  await mount();
  input('Towline token', 'synthetic-token');
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'towline_connect') throw new Error('secret-raw-error');
    return { ...connection, available: false };
  });
  await click('Connect Towline');
  expect(el.textContent).toContain('Unavailable');
  expect(el.textContent).not.toContain('secret-raw-error');
  expect(
    [...el.querySelectorAll('button')].some((b) => b.textContent === 'Disconnect Towline')
  ).toBe(true);
});
it('rejects non-HTTPS and credential-bearing origins before invoking connect', async () => {
  await mount();
  input('Towline token', 'synthetic-token');
  input('Towline server', 'http://insecure.example');
  await click('Connect Towline');
  expect(vi.mocked(invoke).mock.calls.some(([command]) => command === 'towline_connect')).toBe(
    false
  );
  expect(el.querySelector('[role="alert"]')?.textContent).toContain('HTTPS');
});
it('keeps an existing unavailable connection after failed disconnect and blocks IME connect', async () => {
  await mount();
  input('Towline token', 'synthetic-token');
  const token = el.querySelector('input[type="password"]') as HTMLInputElement;
  const event = new KeyboardEvent('keydown', {
    key: 'Enter',
    isComposing: true,
    bubbles: true,
    cancelable: true,
  });
  await act(async () => {
    token.dispatchEvent(event);
  });
  expect(event.defaultPrevented).toBe(true);
  expect(vi.mocked(invoke).mock.calls.some(([command]) => command === 'towline_connect')).toBe(
    false
  );
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'towline_connect') return { ...connection, available: false };
    throw Error('raw-native-error');
  });
  await click('Connect Towline');
  await click('Disconnect Towline');
  expect(el.textContent).toContain('Unavailable');
  expect(el.textContent).not.toContain('raw-native-error');
  expect(el.querySelector('input[type="password"]')).toBeNull();
});
