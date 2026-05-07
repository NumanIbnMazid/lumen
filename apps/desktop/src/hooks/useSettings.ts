import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

export interface Settings {
  llmProvider: string;
  anthropicApiKey: string | null;
  hfToken: string | null;
  ollamaModel: string;
  /** ISO 639-1 code (e.g. "en", "bn") or "auto" for Whisper auto-detect. */
  transcriptionLanguage: string;
  /** Short Whisper model name: "tiny" | "base" | "small" | "medium" | "large-v3". */
  whisperModel: string;
  /** False until the user has finished the first-run wizard. */
  firstRunComplete: boolean;
  /** Active transcription backend: "whisper" (default) | "voxtral". */
  transcriptionBackend: string;
  /** Mistral AI API key — required when transcriptionBackend is "voxtral". */
  mistralApiKey: string | null;
  /** Speechmatics API key — required when transcriptionBackend is "speechmatics". */
  speechmaticsApiKey: string | null;
  /** Microphone input device name. null = system default. */
  micDevice: string | null;
  /** Capture system audio (meeting participants, video audio) via the
   *  platform-native loopback API — no extra software required. */
  captureSystemAudio: boolean;
  /** UI theme. "system" follows the OS preference. */
  theme: string;
  /** Minimum similarity (0..1) for automatic speaker profile matching. */
  speakerMatchThreshold: number;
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
