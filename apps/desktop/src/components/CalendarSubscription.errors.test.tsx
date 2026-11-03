// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { Simulate } from 'react-dom/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { CalendarSubscription } from './CalendarSubscription.js';
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), log: vi.fn(async () => {}) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/plugin-log', () => ({ error: mocks.log }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
let savedUrl: string;
let verifyFails: boolean;
beforeEach(() => {
  host = document.createElement('div');
  root = createRoot(host);
  savedUrl = '';
  verifyFails = false;
  mocks.log.mockClear();
  mocks.invoke.mockReset().mockImplementation(async (command, args) => {
    if (command === 'get_calendar_url') return savedUrl;
    if (command === 'set_calendar_url') {
      savedUrl = args.url;
      return;
    }
    if (command === 'list_todays_events') {
      if (verifyFails) throw new Error('network unavailable SYNTHETIC_PRIVATE_CALENDAR_LINK');
      return [];
    }
  });
});
afterEach(() => act(() => root.unmount()));
async function render() {
  await act(async () => root.render(<CalendarSubscription />));
}
async function submit(url: string) {
  const input = host.querySelector('input') as HTMLInputElement;
  await act(async () =>
    Simulate.change(input, { target: { value: url } } as unknown as Parameters<
      typeof Simulate.change
    >[1])
  );
  await act(async () =>
    host
      .querySelector('form')
      ?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
  );
}
it('distinguishes saving from checking and retries only verification after a successful write', async () => {
  await render();
  verifyFails = true;
  await submit('https://calendar.example.invalid/synthetic.ics');
  expect(savedUrl).toBe('https://calendar.example.invalid/synthetic.ics');
  expect(host.textContent).toContain('Calendar link saved, but Lumen could not verify it');
  expect(host.textContent).not.toContain('SYNTHETIC_PRIVATE_CALENDAR_LINK');
  verifyFails = false;
  await act(async () =>
    [...host.querySelectorAll('button')]
      .find((button) => button.textContent === 'Retry calendar check')
      ?.click()
  );
  expect(host.textContent).toContain('Connected — 0 meetings today');
  expect(host.querySelector('[role="alert"]')).toBeNull();
  expect(
    mocks.invoke.mock.calls.filter(([command]) => command === 'set_calendar_url')
  ).toHaveLength(1);
  expect(
    mocks.invoke.mock.calls.filter(([command]) => command === 'list_todays_events')
  ).toHaveLength(2);
});
it('does not announce a saved calendar or verify it when saving fails', async () => {
  await render();
  mocks.invoke.mockRejectedValueOnce(
    new Error('permission denied SYNTHETIC_PRIVATE_CALENDAR_LINK')
  );
  await submit('https://calendar.example.invalid/synthetic.ics');
  expect(savedUrl).toBe('');
  expect(host.textContent).not.toContain('Calendar link saved');
  expect(host.textContent).not.toContain('SYNTHETIC_PRIVATE_CALENDAR_LINK');
  expect(host.querySelector('[role="alert"]')).not.toBeNull();
  expect(mocks.invoke.mock.calls.some(([command]) => command === 'list_todays_events')).toBe(false);
});
it('does not fetch a removed calendar', async () => {
  savedUrl = 'https://calendar.example.invalid/synthetic.ics';
  await render();
  await submit('');
  expect(host.textContent).toContain('Calendar removed');
  expect(mocks.invoke.mock.calls.some(([command]) => command === 'list_todays_events')).toBe(false);
});
