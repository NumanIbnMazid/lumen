import { invoke } from '@tauri-apps/api/core';
import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useEffect, useLayoutEffect, useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';
import {
  type Appearance,
  DEFAULT_APPEARANCE,
  type ThemeKey,
  applyDocumentAppearance,
  clampTransparency,
  isAccentKey,
  isGlassLevel,
} from '../lib/documentTheme.js';

interface Props {
  initialTheme: ThemeKey;
  children: React.ReactNode;
}

const VALID_THEMES: readonly ThemeKey[] = [
  'system',
  'midnight',
  'eclipse',
  'daybreak',
  'aurora',
] as const;

function isThemeKey(raw: unknown): raw is ThemeKey {
  return typeof raw === 'string' && (VALID_THEMES as readonly string[]).includes(raw);
}

/** Extract the appearance bundle from a Settings payload, tolerating older
 * payloads that predate the configurable-appearance fields. */
function appearanceFromSettings(s: Partial<Settings> | undefined, prev: Appearance): Appearance {
  return {
    theme: isThemeKey(s?.theme) ? s.theme : prev.theme,
    glassLevel: isGlassLevel(s?.glassLevel) ? s.glassLevel : prev.glassLevel,
    panelTransparency:
      s?.panelTransparency !== undefined
        ? clampTransparency(s.panelTransparency)
        : prev.panelTransparency,
    accent: isAccentKey(s?.accent) ? s.accent : prev.accent,
  };
}

/**
 * Applies the persisted appearance (theme + glass level + transparency +
 * accent) to every webview (Main, Pulse, overlay).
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
 *      `Settings` from Rust and switch to the saved appearance. Without
 *      this, re-opening the app after choosing "daybreak" on a dark-OS
 *      machine rendered "midnight" forever.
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
  const [appearance, setAppearance] = useState<Appearance>({
    ...DEFAULT_APPEARANCE,
    theme: initialTheme,
  });

  useLayoutEffect(() => {
    applyDocumentAppearance(appearance);
  }, [appearance]);

  useEffect(() => {
    if (appearance.theme === 'system') {
      const mq = window.matchMedia('(prefers-color-scheme: dark)');
      const handler = () => applyDocumentAppearance(appearance);
      mq.addEventListener('change', handler);
      return () => mq.removeEventListener('change', handler);
    }
  }, [appearance]);

  useEffect(() => {
    let cancelled = false;
    invoke<Settings>('get_settings')
      .then((s) => {
        if (cancelled) return;
        setAppearance((prev) => appearanceFromSettings(s, prev));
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
      setAppearance((prev) => appearanceFromSettings(event.payload, prev));
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  return <>{children}</>;
}
