import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
} from 'react';
import { normalizeRecapTemplateId } from '../lib/summaryTemplateCatalog.js';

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
    /** Optional bucket for LLM instructions and template UI (e.g. "Overview & snapshot"). */
    group?: string;
  }[];
  instructions: string;
}

export interface Settings {
  /** Monotonic revision used for optimistic settings writes */
  configRevision: number;
  /** claude | openai | groq | openrouter | gemini | mistral */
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
  /** ISO 639-1 code (e.g. "en", "bn") or "auto" for language auto-detect. */
  transcriptionLanguage: string;
  /** Legacy setting retained for backward config compatibility. */
  whisperModel: string;
  /** False until the user has finished the first-run wizard. */
  firstRunComplete: boolean;
  /**
   * Post-session transcript engine (offline, after recording). Live captions remain Speechmatics-only.
   * `speechmatics` | `assemblyai`.
   */
  transcriptionBackend: string;
  assemblyAiApiKey: string | null;
  /** `sidecar_llm` | `assemblyai_llm_gateway` — how recap text is produced. */
  recapSummarizer: string;
  assemblyAiLlmGatewayModel: string;
  assemblyAiLlmGatewayRegion: string;
  /** AssemblyAI pre-recorded `speech_models` (priority order); default Universal-2. */
  assemblyAiSpeechModels: string[];
  /** Mistral AI API key — Voxtral transcription and/or summaries when Mistral LLM is selected. */
  mistralApiKey: string | null;
  /** Speechmatics API key — required when transcriptionBackend is "speechmatics". */
  speechmaticsApiKey: string | null;
  /** Portal region slug (eu2, eu1, us1, …). Must match where the API key was issued. */
  speechmaticsRegion: string;
  /** Legacy setting retained for backward config compatibility. */
  deepgramApiKey: string | null;
  /** Microphone input device name. null = system default. */
  micDevice: string | null;
  /** Capture system audio (meeting participants, video audio) via the
   *  platform-native loopback API — no extra software required. */
  captureSystemAudio: boolean;
  /** UI theme. "system" follows the OS preference. */
  theme: string;
  /** Minimum similarity (0..1) for automatic speaker profile matching. */
  speakerMatchThreshold: number;
  /** Absolute path for encrypted recordings; empty uses ~/.lumen/recordings */
  recordingsDirectory: string;
}

interface UseSettingsReturn {
  settings: Settings | null;
  saving: boolean;
  /** Persists settings; returns normalized payload on success (updates context). Retries once on stale revision. */
  save: (s: Settings) => Promise<Settings>;
  reload: () => Promise<void>;
}

const SettingsContext = createContext<UseSettingsReturn | null>(null);

function normalizeAssemblyAiSpeechModelsInbound(raw: unknown): string[] {
  const fallback = ['universal-2'];
  if (!Array.isArray(raw)) return fallback;
  const out = raw
    .map((x) => (typeof x === 'string' ? x.trim() : ''))
    .filter((x) => x.length > 0)
    .slice(0, 12);
  return out.length === 0 ? fallback : out;
}

/** Voice-slider range 0.6 .. 0.95; heals hand-edited `config.json` (e.g. string numbers). */
function clampSpeakerThreshold(n: number): number {
  const lo = 0.6;
  const hi = 0.95;
  if (!Number.isFinite(n)) return 0.82;
  return Math.min(hi, Math.max(lo, n));
}

function parseSpeakerThreshold(raw: unknown): number {
  let n: number;
  if (typeof raw === 'number') n = raw;
  else if (typeof raw === 'string') n = Number.parseFloat(raw);
  else n = Number.NaN;
  return clampSpeakerThreshold(n);
}

export function normalizeSettingsInbound(s: Settings): Settings {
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
            group: typeof sec.group === 'string' ? sec.group : '',
          }))
        : [],
      instructions: t.instructions ?? '',
    });
  }
  const region =
    typeof s.speechmaticsRegion === 'string' && s.speechmaticsRegion.trim()
      ? s.speechmaticsRegion.trim().toLowerCase()
      : 'eu2';
  const recapSum =
    typeof s.recapSummarizer === 'string' &&
    (s.recapSummarizer === 'sidecar_llm' || s.recapSummarizer === 'assemblyai_llm_gateway')
      ? s.recapSummarizer
      : 'assemblyai_llm_gateway';
  const tbRaw =
    typeof s.transcriptionBackend === 'string' ? s.transcriptionBackend.trim().toLowerCase() : '';
  const transcriptionBackend = tbRaw === 'assemblyai' ? 'assemblyai' : 'speechmatics';

  return {
    ...s,
    transcriptionBackend,
    recapSummarizer: recapSum,
    assemblyAiApiKey: s.assemblyAiApiKey ?? null,
    assemblyAiLlmGatewayModel:
      typeof s.assemblyAiLlmGatewayModel === 'string' && s.assemblyAiLlmGatewayModel.trim()
        ? s.assemblyAiLlmGatewayModel.trim()
        : 'gemini-2.5-flash-lite',
    assemblyAiLlmGatewayRegion: (() => {
      const r =
        typeof s.assemblyAiLlmGatewayRegion === 'string'
          ? s.assemblyAiLlmGatewayRegion.trim().toLowerCase()
          : '';
      return r === 'eu' ? 'eu' : 'us';
    })(),
    assemblyAiSpeechModels: normalizeAssemblyAiSpeechModelsInbound(
      'assemblyAiSpeechModels' in s
        ? (s as { assemblyAiSpeechModels?: unknown }).assemblyAiSpeechModels
        : undefined
    ),
    speakerMatchThreshold: parseSpeakerThreshold(s.speakerMatchThreshold),
    captureSystemAudio: Boolean(s.captureSystemAudio),
    summaryTemplate: normalizeRecapTemplateId(s.summaryTemplate ?? 'meeting'),
    speechmaticsRegion: region,
    recordingsDirectory:
      'recordingsDirectory' in s && typeof s.recordingsDirectory === 'string'
        ? s.recordingsDirectory
        : '',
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

  // Other webview windows (e.g. Pulse) persist settings via `save_settings`; Rust emits
  // `settings-changed` so every window reloads from disk and stays in sync.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen('settings-changed', () => {
      reload().catch(console.error);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [reload]);

  const save = useCallback(async (s: Settings): Promise<Settings> => {
    setSaving(true);
    try {
      const attempt = async (payload: Settings) => {
        const raw = await invoke<Settings>('save_settings', { settings: payload });
        return normalizeSettingsInbound(raw);
      };

      try {
        const norm = await attempt(s);
        setSettings(norm);
        return norm;
      } catch (e) {
        const msg = String(e).toLowerCase();
        if (!msg.includes('stale settings revision')) throw e;

        const latest = normalizeSettingsInbound(await invoke<Settings>('get_settings'));
        setSettings(latest);
        // Merge server revision so this write wins once (fixes autosave races with other windows / rapid edits).
        const merged: Settings = { ...s, configRevision: latest.configRevision };
        const norm = await attempt(merged);
        setSettings(norm);
        return norm;
      }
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
