import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';
import type { ThemeKey } from '../hooks/useTheme.js';

interface Props {
  initialTheme: ThemeKey;
  children: React.ReactNode;
}

function resolveTheme(theme: ThemeKey): 'midnight' | 'eclipse' | 'daybreak' {
  if (theme !== 'system') return theme;
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'midnight' : 'daybreak';
}

export function ThemeProvider({ initialTheme, children }: Props) {
  const [theme, setTheme] = useState<ThemeKey>(initialTheme);

  // Resolve and apply theme to <html data-theme="…">
  useEffect(() => {
    const apply = (t: ThemeKey) => {
      document.documentElement.setAttribute('data-theme', resolveTheme(t));
    };
    apply(theme);

    if (theme === 'system') {
      const mq = window.matchMedia('(prefers-color-scheme: dark)');
      const handler = () => apply('system');
      mq.addEventListener('change', handler);
      return () => mq.removeEventListener('change', handler);
    }
  }, [theme]);

  // Listen for settings-changed events (cross-window sync)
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

  return <>{children}</>;
}
