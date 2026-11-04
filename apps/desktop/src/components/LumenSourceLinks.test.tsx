import { isTauri } from '@tauri-apps/api/core';
// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { Link, MemoryRouter, useLocation } from 'react-router-dom';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
vi.mock('@tauri-apps/api/core', () => ({ isTauri: vi.fn(() => false) }));
import { getCurrent, onOpenUrl } from '@tauri-apps/plugin-deep-link';
import { LumenSourceLinks } from './LumenSourceLinks.js';
vi.mock('@tauri-apps/plugin-deep-link', () => ({ getCurrent: vi.fn(), onOpenUrl: vi.fn() }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const id = '00000000-0000-4000-8000-000000000001';
let container: HTMLDivElement;
let root: Root;
let receive: ((urls: string[]) => void) | undefined;
const stop = vi.fn();
function Location() {
  const location = useLocation();
  return (
    <output>
      {location.pathname}
      {location.search}
    </output>
  );
}
async function mount() {
  await act(async () => {
    root.render(
      <MemoryRouter>
        <LumenSourceLinks />
        <Location />
        <Link to="/automations">Automations</Link>
      </MemoryRouter>
    );
  });
}
beforeEach(() => {
  vi.mocked(getCurrent).mockReset().mockResolvedValue(null);
  vi.mocked(onOpenUrl)
    .mockReset()
    .mockImplementation(async (handler) => {
      receive = handler;
      return stop;
    });
  stop.mockReset();
  receive = undefined;
  vi.mocked(isTauri).mockReturnValue(false);
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});
afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
});
it('opens the exact startup source without running a mutation', async () => {
  vi.mocked(getCurrent).mockResolvedValue([`lumen://meeting/${id}?t=42000`]);
  await mount();
  expect(container.querySelector('output')?.textContent).toBe(`/sessions/${id}/echo?t=42000`);
});
it('does not replay a startup source when the user leaves the meeting', async () => {
  vi.mocked(getCurrent).mockResolvedValue([`lumen://meeting/${id}`]);
  await mount();
  expect(container.querySelector('output')?.textContent).toBe(`/sessions/${id}`);
  await act(async () => container.querySelector('a')?.click());
  expect(container.querySelector('output')?.textContent).toBe('/automations');
  expect(getCurrent).toHaveBeenCalledOnce();
  expect(onOpenUrl).toHaveBeenCalledOnce();
  await act(async () => receive?.([`lumen://meeting/${id}?t=1000`]));
  expect(container.querySelector('output')?.textContent).toBe(`/sessions/${id}/echo?t=1000`);
});
it('keeps a new warm link when an older startup lookup finishes later', async () => {
  let complete: ((value: string[]) => void) | undefined;
  vi.mocked(getCurrent).mockImplementation(
    () =>
      new Promise((resolve) => {
        complete = resolve;
      })
  );
  await mount();
  await act(async () => {
    receive?.([`lumen://meeting/${id}?t=2000`]);
  });
  await act(async () => {
    complete?.([`lumen://meeting/${id}?t=1000`]);
  });
  expect(container.querySelector('output')?.textContent).toBe(`/sessions/${id}/echo?t=2000`);
});
it('refuses malformed navigation and keeps the current page', async () => {
  await mount();
  await act(async () => {
    receive?.([`lumen://meeting/${id}?t=1&token=secret`]);
  });
  expect(container.querySelector('output')?.textContent).toBe('/');
  expect(container.querySelector('[role="alert"]')?.textContent).toContain(
    'This meeting link is invalid'
  );
  expect(container.textContent).not.toContain('token=secret');
});
it('releases a listener that finishes subscribing after unmount', async () => {
  let finish: ((value: () => void) => void) | undefined;
  vi.mocked(onOpenUrl).mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      })
  );
  await mount();
  await act(async () => root.render(<div />));
  await act(async () => {
    finish?.(stop);
  });
  expect(stop).toHaveBeenCalledOnce();
  expect(getCurrent).not.toHaveBeenCalled();
});

it('reports unavailable native transport without revealing the raw failure', async () => {
  vi.mocked(isTauri).mockReturnValue(true);
  vi.mocked(onOpenUrl).mockRejectedValue(new Error('private native detail'));
  await mount();
  expect(container.querySelector('[role="alert"]')?.textContent).toContain(
    'Meeting links are unavailable'
  );
  expect(container.textContent).not.toContain('private native detail');
});
