import { invoke } from '@tauri-apps/api/core';
import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
} from 'react';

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
  /** Built-in template id for auto-generated summaries */
  summaryTemplate: string;
  /** Saved under Settings → Intelligence; referenced as `custom:<id>` in summaryTemplate */
  summaryCustomTemplates: SummaryCustomTemplate[];
  /** Recap template persistence generation; used for one-time migrations in the desktop app. */
  summaryTemplateStoreVersion?: number | null;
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
  /** Mistral AI API key — Voxtral transcription and/or summaries when Mistral LLM is selected. */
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

const SettingsContext = createContext<UseSettingsReturn | null>(null);

function normalizeSettingsInbound(s: Settings): Settings {
  const SYS_PREFIX = 'sys-';
  const normalizedTemplates: SummaryCustomTemplate[] = [];
  const seenIds = new Set<string>();
  for (const t of Array.isArray(s.summaryCustomTemplates) ? s.summaryCustomTemplates : []) {
    const tid = typeof t.id === 'string' ? t.id.trim() : '';
    if (!tid || tid.startsWith(SYS_PREFIX) || seenIds.has(tid)) continue;
    seenIds.add(tid);
    normalizedTemplates.push({
      id: tid,
      name: t.name ?? '',
      icon: t.icon ?? 'document-text',
      createdBy: (t.createdBy === 'lumen' ? 'lumen' : 'you') as 'you' | 'lumen',
      sessionContext: t.sessionContext ?? '',
      sections: Array.isArray(t.sections)
        ? t.sections.map((sec, idx) => ({
            id: sec.id ?? `${tid}-sec-${idx}`,
            title: sec.title ?? '',
            details: sec.details ?? '',
          }))
        : [],
      instructions: t.instructions ?? '',
    });
  }
  return {
    ...s,
    configRevision: Number.isFinite(s.configRevision) ? s.configRevision : 0,
    summaryCustomTemplates: normalizedTemplates,
    summaryTemplateStoreVersion:
      s.summaryTemplateStoreVersion == null ? null : Number(s.summaryTemplateStoreVersion),
  };
}

/** One shared desktop settings store — avoids repeating `get_settings` in every pane (e.g. Summary tab). */
export function SettingsProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [saving, setSaving] = useState(false);

  const reload = useCallback(async () => {
    const s = await invoke<Settings>('get_settings');
    setSettings(normalizeSettingsInbound(s));
  }, []);

  useEffect(() => {
    reload().catch(console.error);
  }, [reload]);

  const save = useCallback(async (s: Settings) => {
    setSaving(true);
    try {
      const saved = await invoke<Settings>('save_settings', { settings: s });
      setSettings(normalizeSettingsInbound(saved));
    } catch (e) {
      const msg = String(e).toLowerCase();
      if (msg.includes('stale settings revision')) {
        const latest = await invoke<Settings>('get_settings');
        setSettings(normalizeSettingsInbound(latest));
        return;
      }
      throw e;
    } finally {
      setSaving(false);
    }
  }, []);

  const value = useMemo(
    (): UseSettingsReturn => ({
      settings,
      saving,
      save,
      reload,
    }),
    [settings, saving, save, reload]
  );

  return <SettingsContext.Provider value={value}>{children}</SettingsContext.Provider>;
}

export function useSettings(): UseSettingsReturn {
  const ctx = useContext(SettingsContext);
  if (!ctx) {
    throw new Error('useSettings must be used within SettingsProvider');
  }
  return ctx;
}
