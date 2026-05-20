// @vitest-environment happy-dom
/**
 * Regression test for the "daybreak shows dark after reopen" bug.
 *
 * The bug:
 *   1. The user picks `daybreak` in Settings — this writes `Settings.theme`
 *      via `save_settings` and emits `settings-changed`. While the app is
 *      open, `ThemeProvider` picks the event up and applies the theme.
 *   2. The user quits and reopens the app.
 *   3. `public/theme-boot.js` runs first and seeds
 *      `<html data-theme="midnight">` (OS preference fallback).
 *   4. `ThemeProvider` mounts with `initialTheme="system"` and resolves to
 *      whatever the OS prefers — never reading the saved Rust settings.
 *   5. `settings-changed` is only emitted on writes, so nothing ever
 *      switches `<html>` back to `daybreak`.
 *
 * The fix is in `ThemeProvider`: after React commits, it asynchronously
 * calls `get_settings` and applies `Settings.theme` if present and valid.
 *
 * This test pins that contract. If someone later removes the boot fetch
 * or breaks the validation, this test fails.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface InvokeCall {
  cmd: string;
}
const invokeCalls: InvokeCall[] = [];
let nextSettings: { theme: string } | null = { theme: 'daybreak' };
let nextGetSettingsError: unknown = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    invokeCalls.push({ cmd });
    if (cmd === 'get_settings') {
      if (nextGetSettingsError) return Promise.reject(nextGetSettingsError);
      return Promise.resolve(nextSettings);
    }
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

import { ThemeProvider } from './ThemeProvider.js';

let container: HTMLDivElement | null = null;
let root: Root | null = null;

beforeEach(() => {
  invokeCalls.length = 0;
  nextSettings = { theme: 'daybreak' };
  nextGetSettingsError = null;
  document.documentElement.removeAttribute('data-theme');
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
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
  // Two ticks: one for `invoke().then(...)`, one for the subsequent `setState`
  // → `useLayoutEffect` → `applyDocumentTheme` chain.
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe('ThemeProvider boot hydration', () => {
  it('applies the persisted theme from get_settings on mount', async () => {
    nextSettings = { theme: 'daybreak' };

    act(() => {
      root?.render(
        <ThemeProvider initialTheme="system">
          <div />
        </ThemeProvider>
      );
    });

    await flushMicrotasks();

    expect(invokeCalls.some((c) => c.cmd === 'get_settings')).toBe(true);
    expect(document.documentElement.getAttribute('data-theme')).toBe('daybreak');
  });

  it('applies eclipse when saved', async () => {
    nextSettings = { theme: 'eclipse' };

    act(() => {
      root?.render(
        <ThemeProvider initialTheme="system">
          <div />
        </ThemeProvider>
      );
    });

    await flushMicrotasks();

    expect(document.documentElement.getAttribute('data-theme')).toBe('eclipse');
  });

  it('ignores invalid theme payloads instead of crashing', async () => {
    nextSettings = { theme: 'not-a-theme' };

    act(() => {
      root?.render(
        <ThemeProvider initialTheme="system">
          <div />
        </ThemeProvider>
      );
    });

    await flushMicrotasks();

    // Whatever the initialTheme resolved to is fine — the key contract is
    // that we did not blow up and did not write the bogus string verbatim.
    const applied = document.documentElement.getAttribute('data-theme');
    expect(applied).not.toBe('not-a-theme');
    expect(['midnight', 'eclipse', 'daybreak']).toContain(applied);
  });

  it('falls back gracefully when get_settings rejects', async () => {
    nextGetSettingsError = new Error('settings backend not ready');

    act(() => {
      root?.render(
        <ThemeProvider initialTheme="system">
          <div />
        </ThemeProvider>
      );
    });

    await flushMicrotasks();

    // The boot script's resolved attribute (or `initialTheme`) stays in
    // place — we should never crash or strip the attribute.
    const applied = document.documentElement.getAttribute('data-theme');
    expect(['midnight', 'eclipse', 'daybreak']).toContain(applied);
  });
});
