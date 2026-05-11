import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useLayoutEffect, useState } from 'react';
import {
  type ResolvedTheme,
  type ThemeKey,
  applyDocumentTheme,
  resolvedThemeKey,
} from '../lib/documentTheme.js';
import type { Settings } from './useSettings.js';

export type { ResolvedTheme, ThemeKey } from '../lib/documentTheme.js';

export function useTheme(theme: ThemeKey) {
  const [resolved, setResolved] = useState<ResolvedTheme>(() => resolvedThemeKey(theme));

  useLayoutEffect(() => {
    applyDocumentTheme(theme);
    setResolved(resolvedThemeKey(theme));
  }, [theme]);

  useEffect(() => {
    if (theme !== 'system') return;
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    const handler = () => {
      applyDocumentTheme('system');
      setResolved(resolvedThemeKey('system'));
    };
    mq.addEventListener('change', handler);
    return () => mq.removeEventListener('change', handler);
  }, [theme]);

  return resolved;
}

export function useThemeFromSettings() {
  const [theme, setTheme] = useState<ThemeKey>('system');

  useEffect(() => {
    let unlisten: UnlistenFn | null = null;
    listen<Settings>('settings-changed', (event) => {
      const raw = event.payload?.theme;
      if (typeof raw === 'string' && raw.trim()) {
        setTheme((raw as ThemeKey) || 'system');
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  const applyTheme = useCallback((t: ThemeKey) => {
    setTheme(t);
  }, []);

  return { theme, applyTheme };
}
