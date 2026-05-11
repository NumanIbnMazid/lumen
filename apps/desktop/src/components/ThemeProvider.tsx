import { invoke } from '@tauri-apps/api/core';
import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useEffect, useLayoutEffect, useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';
import { type ThemeKey, applyDocumentTheme } from '../lib/documentTheme.js';

interface Props {
  initialTheme: ThemeKey;
  children: React.ReactNode;
}

const VALID_THEMES: readonly ThemeKey[] = ['system', 'midnight', 'eclipse', 'daybreak'] as const;

function isThemeKey(raw: unknown): raw is ThemeKey {
  return typeof raw === 'string' && (VALID_THEMES as readonly string[]).includes(raw);
}

/**
 * Applies the persisted user theme to every webview (Main, Pulse, overlay).
 *
 * Boot order:
 *   1. `public/theme-boot.js` already wrote a `data-theme` attribute on
 *      `<html>` derived from the OS preference, so the very first paint is
 *      never unstyled. That's an OS-based fallback only — it does not know
 *      the user's saved choice yet.
 *   2. We mount with `initialTheme="system"` so React's first render
 *      matches the boot script's resolved attribute (no flash from a
 *      mismatched default).
 *   3. As soon as React commits, we asynchronously fetch the persisted
 *      `Settings.theme` from Rust and switch to it. This is the part that
 *      was previously missing — without it, re-opening the app after
 *      choosing "daybreak" on a dark-OS machine left the UI rendered as
 *      "midnight" forever, because the only path that propagated a saved
 *      theme was the `settings-changed` event which is emitted on write,
 *      not on boot.
 *   4. We also keep listening to `settings-changed` so a change made in
 *      another webview (e.g. the Settings page in Main) syncs into Pulse
 *      and the overlay without a reload.
 *
 * Important: the boot fetch is intentionally non-blocking. Awaiting
 * `get_settings` in `main.tsx` used to block first paint of every
 * webview, including Pulse — on Windows that compounded with the
 * heartbeat + transcription startup and left the new Pulse webview
 * stuck on a white, unresponsive shell.
 */
export function ThemeProvider({ initialTheme, children }: Props) {
  const [theme, setTheme] = useState<ThemeKey>(initialTheme);

  useLayoutEffect(() => {
    applyDocumentTheme(theme);
  }, [theme]);

  useEffect(() => {
    if (theme === 'system') {
      const mq = window.matchMedia('(prefers-color-scheme: dark)');
      const handler = () => applyDocumentTheme('system');
      mq.addEventListener('change', handler);
      return () => mq.removeEventListener('change', handler);
    }
  }, [theme]);

  useEffect(() => {
    let cancelled = false;
    invoke<Settings>('get_settings')
      .then((s) => {
        if (cancelled) return;
        const raw = s?.theme;
        if (isThemeKey(raw)) setTheme(raw);
      })
      .catch(() => {
        // Swallow — Rust may not be ready yet (e.g. early webview boot).
        // We keep whatever the boot script applied; `settings-changed`
        // below will still sync the next user-initiated change.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let unlisten: UnlistenFn | null = null;
    listen<Settings>('settings-changed', (event) => {
      const raw = event.payload?.theme;
      if (isThemeKey(raw)) setTheme(raw);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  return <>{children}</>;
}
