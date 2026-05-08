import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

export interface SummaryCustomTemplate {
  id: string;
  name: string;
  icon: string;
  createdBy: 'you' | 'lumen';
  sessionContext: string;
  sections: {
    id: string;
    title: string;
    details: string;
  }[];
  instructions: string;
}

export interface Settings {
  /** Monotonic revision used for optimistic settings writes */
  configRevision: number;
  llmProvider: string;
  anthropicApiKey: string | null;
  /** OpenAI key when llmProvider is openai */
  openaiApiKey: string | null;
  /** Google AI (Gemini) key when llmProvider is gemini */
  googleApiKey: string | null;
  /** Groq API key when llmProvider is groq */
  groqApiKey: string | null;
  /** OpenRouter API key when llmProvider is openrouter */
  openrouterApiKey: string | null;
  hfToken: string | null;
  ollamaModel: string;
  /** Ollama HTTP base URL, e.g. http://127.0.0.1:11434 */
  ollamaHost: string;
  /** OpenRouter router/model id, e.g. openrouter/free or openrouter/auto */
  openrouterModel: string;
  /** Default template id for auto-generated summaries */
  summaryTemplate: string;
  /** Saved under Settings → Intelligence; referenced as `custom:<id>` in summaryTemplate */
  summaryCustomTemplates: SummaryCustomTemplate[];
  summaryOutputLanguage: string;
  summaryDetailLevel: string;
  summaryExtraInstructions: string;
  /** ISO 639-1 code (e.g. "en", "bn") or "auto" for Whisper auto-detect. */
  transcriptionLanguage: string;
  /** Short Whisper model name: "tiny" | "base" | "small" | "medium" | "large-v3". */
  whisperModel: string;
  /** False until the user has finished the first-run wizard. */
  firstRunComplete: boolean;
  /** Active transcription backend: "whisper" (default) | "voxtral". */
  transcriptionBackend: string;
  /** Mistral API key — Voxtral transcription and/or summaries when Mistral LLM is selected. */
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

  const normalizeSettings = useCallback((s: Settings): Settings => {
    const normalizedTemplates = Array.isArray(s.summaryCustomTemplates)
      ? s.summaryCustomTemplates.map((t) => ({
          id: t.id,
          name: t.name ?? '',
          icon: t.icon ?? 'document-text',
          createdBy: (t.createdBy === 'lumen' ? 'lumen' : 'you') as 'you' | 'lumen',
          sessionContext: t.sessionContext ?? '',
          sections: Array.isArray(t.sections)
            ? t.sections.map((sec, idx) => ({
                id: sec.id ?? `${t.id}-sec-${idx}`,
                title: sec.title ?? '',
                details: sec.details ?? '',
              }))
            : [],
          instructions: t.instructions ?? '',
        }))
      : [];
    return {
      ...s,
      configRevision: Number.isFinite(s.configRevision) ? s.configRevision : 0,
      summaryCustomTemplates: normalizedTemplates,
    };
  }, []);

  const reload = useCallback(async () => {
    const s = await invoke<Settings>('get_settings');
    setSettings(normalizeSettings(s));
  }, [normalizeSettings]);

  useEffect(() => {
    reload().catch(console.error);
  }, [reload]);

  const save = useCallback(
    async (s: Settings) => {
      setSaving(true);
      try {
        const saved = await invoke<Settings>('save_settings', { settings: s });
        setSettings(normalizeSettings(saved));
      } catch (e) {
        const msg = String(e).toLowerCase();
        if (msg.includes('stale settings revision')) {
          const latest = await invoke<Settings>('get_settings');
          setSettings(normalizeSettings(latest));
          return;
        }
        throw e;
      } finally {
        setSaving(false);
      }
    },
    [normalizeSettings]
  );

  return { settings, saving, save, reload };
}
