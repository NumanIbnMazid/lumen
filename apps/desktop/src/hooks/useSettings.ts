import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

export interface Settings {
  llmProvider: string;
  anthropicApiKey: string | null;
  hfToken: string | null;
  ollamaModel: string;
}

interface UseSettingsReturn {
  settings: Settings | null;
  saving: boolean;
  save: (s: Settings) => Promise<void>;
  reload: () => Promise<void>;
}

export function useSettings(): UseSettingsReturn {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [saving, setSaving] = useState(false);

  const reload = useCallback(async () => {
    const s = await invoke<Settings>('get_settings');
    setSettings(s);
  }, []);

  useEffect(() => {
    reload().catch(console.error);
  }, [reload]);

  const save = useCallback(async (s: Settings) => {
    setSaving(true);
    try {
      await invoke('save_settings', { settings: s });
      setSettings(s);
    } finally {
      setSaving(false);
    }
  }, []);

  return { settings, saving, save, reload };
}
