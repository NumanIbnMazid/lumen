import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useState } from 'react';
import type { Settings } from './useSettings.js';

export type ThemeKey = 'system' | 'midnight' | 'eclipse' | 'daybreak';
export type ResolvedTheme = 'midnight' | 'eclipse' | 'daybreak';

function resolveTheme(theme: ThemeKey, prefersDark: boolean): ResolvedTheme {
  if (theme === 'system') {
    return prefersDark ? 'midnight' : 'daybreak';
  }
  return theme;
}

export function useTheme(theme: ThemeKey) {
  const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
  const [resolved, setResolved] = useState<ResolvedTheme>(() => resolveTheme(theme, prefersDark));

  useEffect(() => {
    setResolved(resolveTheme(theme, window.matchMedia('(prefers-color-scheme: dark)').matches));

    if (theme !== 'system') return;

    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    const handler = (e: MediaQueryListEvent) => {
      setResolved(e.matches ? 'midnight' : 'daybreak');
    };
    mq.addEventListener('change', handler);
    return () => mq.removeEventListener('change', handler);
  }, [theme]);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', resolved);
  }, [resolved]);

  return resolved;
}

export function useThemeFromSettings() {
  const [theme, setTheme] = useState<ThemeKey>('system');

  useEffect(() => {
    let unlisten: UnlistenFn | null = null;
    listen<Settings>('settings-changed', ({ payload }) => {
      setTheme((payload.theme as ThemeKey) || 'system');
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
