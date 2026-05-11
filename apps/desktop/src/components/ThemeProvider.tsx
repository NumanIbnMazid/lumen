import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useEffect, useLayoutEffect, useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';
import { type ThemeKey, applyDocumentTheme } from '../lib/documentTheme.js';

interface Props {
  initialTheme: ThemeKey;
  children: React.ReactNode;
}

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

  return <>{children}</>;
}
