import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { reportAppError } from '../lib/globalErrorHandlers.js';
import { normalizeRecapTemplateId } from '../lib/summaryTemplateCatalog.js';
import type { UserFacingError } from '../lib/userFacingError.js';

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

export interface CloudAccountProfile {
  displayName: string;
  /** ISO `YYYY-MM-DD` when set. */
  dateOfBirth: string;
  profession: string;
  organization: string;
  jobTitle: string;
  avatarFileName: string | null;
}

export type PersonalAiProvider =
  | 'assemblyai'
  | 'openai'
  | 'anthropic'
  | 'claude-code'
  | 'chatgpt-plan';

export interface Settings {
  /** Monotonic revision used for optimistic settings writes */
  configRevision: number;
  /** Legacy field from the now-removed pyannote sidecar. Kept for back-compat
   * deserialisation of existing config.json files; not read by the app. */
  hfToken: string | null;
  /** Built-in template id for auto-generated summaries */
  summaryTemplate: string;
  /** Saved recap templates; referenced as `custom:<id>` in summaryTemplate */
  summaryCustomTemplates: SummaryCustomTemplate[];
  /** Recap template persistence generation; used for one-time migrations in the desktop app. */
  summaryTemplateStoreVersion?: number | null;
  summaryOutputLanguage: string;
  summaryDetailLevel: string;
  summaryExtraInstructions: string;
  /** ISO 639-1 code (e.g. "en", "bn") or "auto" for language handling. */
  transcriptionLanguage: string;
  /** False until the user has finished the first-run wizard. */
  firstRunComplete: boolean;
  /** Post-session batch transcription — Speechmatics only. */
  transcriptionBackend: string;
  /** AssemblyAI API key — recap via LLM Gateway. */
  assemblyAiApiKey: string | null;
  assemblyAiLlmGatewayModel: string;
  assemblyAiLlmGatewayRegion: string;
  /** Local provider selection and credentials. Never included in cloud preferences. */
  personalAiProvider?: PersonalAiProvider;
  openaiApiKey?: string | null;
  openaiModel?: string;
  openaiEffort?: string;
  anthropicApiKey?: string | null;
  anthropicModel?: string;
  anthropicEffort?: string;
  anthropicWorkspaceId?: string;
  claudeCodePath?: string;
  claudeCodeEnabled?: boolean;
  claudeCodeModel?: string;
  claudeCodeEffort?: string;
  chatgptPlanModel?: string;
  chatgptPlanEffort?: string;
  /** Speechmatics API key — live captions and batch transcription. */
  speechmaticsApiKey: string | null;
  /** Portal region slug (eu2, eu1, us1, …). Must match where the API key was issued. */
  speechmaticsRegion: string;
  /**
   * Live streaming STT backend for **live captions**: `speechmatics` (default)
   * or `soniox`. Distinct from `transcriptionBackend` (post-session batch). The
   * BYO-key path dispatches on this; the managed-cloud path stays Speechmatics.
   */
  liveTranscriptionBackend: 'speechmatics' | 'soniox' | 'elevenlabs';
  /** Soniox API key — live captions when `liveTranscriptionBackend = soniox`. */
  sonioxApiKey: string | null;
  /** ElevenLabs API key — live captions when `liveTranscriptionBackend = elevenlabs`. */
  elevenlabsApiKey: string | null;
  /**
   * Live caption mode → Speechmatics `operating_point`.
   *
   * - `enhanced` (default): Lumen's long-standing value. Produces stable, well-segmented
   *   partials that read smoothly as they grow. Recommended.
   * - `standard`: lower-cost model with marginally faster final output. Partials retract
   *   wording more often, which can read as lag even when the bytes arrive earlier.
   */
  liveCaptionMode: 'standard' | 'enhanced';
  /**
   * Batch transcription mode → Speechmatics `operating_point` for post-meeting refinement.
   *
   * - `enhanced` (default): higher-quality transcription, better speaker diarization.
   * - `standard`: faster batch processing with slightly lower quality.
   */
  batchTranscriptionMode: 'standard' | 'enhanced';
  /** BYOK/local mode only: automatically run post-meeting batch STT after stop
   * when no live transcript exists. Managed mode uses signed admin config. */
  postMeetingBatchEnabled: boolean;
  /**
   * Speechmatics realtime `max_delay` — lower = snappier captions, higher = smoother
   * phrasing with less partial retraction.
   *
   * **Deprecated, no UI**. Kept on disk for backward compatibility; the runtime
   * value is derived from [`liveTranscriptMode`].
   */
  liveTranscriptMaxDelay: 0.7 | 2;
  /**
   * Quality preset for live transcription — Speed / Balanced / Accuracy.
   * - `speed` (default): low-latency captions, matches the prior hard-coded behaviour.
   * - `balanced`: longer finalisation budget for cleaner wording.
   * - `accuracy`: longest budget + flexible mode for the most accurate transcription.
   */
  liveTranscriptMode: 'speed' | 'balanced' | 'accuracy';
  /** When uplink backlog grows, jump captions to near-live speech. */
  liveTranscriptSkipToLiveEnabled: boolean;
  /** Max seconds of audio queued for Speechmatics uplink. */
  liveTranscriptUplinkMaxSeconds: number;
  /** Start skip-to-live when backlog exceeds this many seconds. */
  liveTranscriptSkipToLiveAfterSeconds: number;
  /** Trailing audio to keep after skip-to-live (ms). */
  liveTranscriptSkipToLiveKeepMs: number;
  /** Microphone input device name. null = system default. */
  micDevice: string | null;
  /** Capture system audio (meeting participants, video audio) via the
   *  platform-native loopback API — no extra software required. */
  captureSystemAudio: boolean;
  /** When system audio is on, start Lumen's local mic muted so meeting-app mute
   *  does not still record private speech. */
  meetingMutePrivacyEnabled: boolean;
  /** UI theme. "system" follows the OS preference. */
  theme: string;
  /** Liquid-glass material intensity: "off" | "subtle" | "standard" | "prominent". */
  glassLevel: string;
  /** Panel transparency 0-100 (0 = solid, 100 = clearest). Default 50. */
  panelTransparency: number;
  /** Accent palette preset: "iris" | "horizon" | "ember" | "meadow" | "mono". */
  accent: string;
  /** Minimum similarity (0..1) for automatic speaker profile matching. */
  speakerMatchThreshold: number;
  /** Cap on distinct non-enrolled speakers diarization may detect per session (2..20). */
  maxSpeakers: number;
  /** Absolute path for encrypted recordings; empty uses ~/.lumen/recordings */
  recordingsDirectory: string;
  /** Local profile fields for the signed-in account (shown in Account). */
  cloudAccountProfile: CloudAccountProfile;
  /** AI Assistant chat model slug for the AssemblyAI LLM Gateway. Default: gemini-2.5-flash-lite */
  chatModel: string;
}

interface UseSettingsReturn {
  settings: Settings | null;
  loadError: UserFacingError | null;
  retryLoad: () => Promise<void>;
  saving: boolean;
  /** Persists settings; returns normalized payload on success (updates context). Retries once on stale revision. */
  save: (s: Settings) => Promise<Settings>;
  reload: () => Promise<void>;
  queueSave: (s: Settings, previous?: Settings) => void;
  pendingSettings: Settings | null;
  flushQueuedSave: () => Promise<void>;
  autosavePending: boolean;
  saveError: string | null;
}

const SettingsContext = createContext<UseSettingsReturn | null>(null);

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

function parseMaxSpeakers(raw: unknown): number {
  let n: number;
  if (typeof raw === 'number') n = raw;
  else if (typeof raw === 'string') n = Number.parseInt(raw, 10);
  else n = Number.NaN;
  if (!Number.isFinite(n)) return 10;
  return Math.min(20, Math.max(2, Math.round(n)));
}

function defaultCloudAccountProfile(): CloudAccountProfile {
  return {
    displayName: '',
    dateOfBirth: '',
    profession: '',
    organization: '',
    jobTitle: '',
    avatarFileName: null,
  };
}

function normalizeCloudAccountProfile(raw: unknown): CloudAccountProfile {
  const d = defaultCloudAccountProfile();
  if (!raw || typeof raw !== 'object') return d;
  const o = raw as Record<string, unknown>;
  return {
    displayName: typeof o.displayName === 'string' ? o.displayName : d.displayName,
    dateOfBirth: typeof o.dateOfBirth === 'string' ? o.dateOfBirth : d.dateOfBirth,
    profession: typeof o.profession === 'string' ? o.profession : d.profession,
    organization: typeof o.organization === 'string' ? o.organization : d.organization,
    jobTitle: typeof o.jobTitle === 'string' ? o.jobTitle : d.jobTitle,
    avatarFileName:
      o.avatarFileName === null || o.avatarFileName === undefined
        ? null
        : typeof o.avatarFileName === 'string'
          ? o.avatarFileName
          : d.avatarFileName,
  };
}

export function normalizeSettingsInbound(s: Settings): Settings {
  const SYS_PREFIX = 'sys-';
  const normalizedTemplates: SummaryCustomTemplate[] = [];
  const seenIds = new Set<string>();
  for (const t of Array.isArray(s.summaryCustomTemplates) ? s.summaryCustomTemplates : []) {
    const tid = typeof t.id === 'string' ? t.id.trim() : '';
    if (!tid || tid.startsWith(SYS_PREFIX)) continue;
    if (tid.startsWith('default-edit:')) continue;
    if (seenIds.has(tid)) continue;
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
      : 'eu1';
  const liveTranscriptionBackend: 'speechmatics' | 'soniox' | 'elevenlabs' = (() => {
    const raw =
      typeof s.liveTranscriptionBackend === 'string'
        ? s.liveTranscriptionBackend.trim().toLowerCase()
        : '';
    return raw === 'soniox' || raw === 'elevenlabs' ? raw : 'speechmatics';
  })();
  const liveCaptionMode: 'standard' | 'enhanced' =
    typeof s.liveCaptionMode === 'string' && s.liveCaptionMode.trim().toLowerCase() === 'standard'
      ? 'standard'
      : 'enhanced';
  const batchTranscriptionMode: 'standard' | 'enhanced' =
    typeof s.batchTranscriptionMode === 'string' &&
    s.batchTranscriptionMode.trim().toLowerCase() === 'standard'
      ? 'standard'
      : 'enhanced';
  const liveTranscriptMaxDelay: 0.7 | 2 = Number(s.liveTranscriptMaxDelay) >= 1.5 ? 2 : 0.7;
  const liveTranscriptMode: 'speed' | 'balanced' | 'accuracy' = (() => {
    const raw =
      typeof s.liveTranscriptMode === 'string' ? s.liveTranscriptMode.trim().toLowerCase() : '';
    // LUM-0244: the out-of-box preset is `speed`, matching the backend
    // default (`ipc/settings.rs`); `accuracy` stays selectable.
    return raw === 'speed' || raw === 'balanced' || raw === 'accuracy' ? raw : 'speed';
  })();
  const uplinkMaxRaw = Number(s.liveTranscriptUplinkMaxSeconds);
  const liveTranscriptUplinkMaxSeconds =
    Number.isFinite(uplinkMaxRaw) && uplinkMaxRaw > 0
      ? Math.min(10, Math.max(0.5, uplinkMaxRaw))
      : 2;
  const skipAfterRaw = Number(s.liveTranscriptSkipToLiveAfterSeconds);
  const liveTranscriptSkipToLiveAfterSeconds =
    Number.isFinite(skipAfterRaw) && skipAfterRaw > 0
      ? Math.min(5, Math.max(0.2, skipAfterRaw))
      : 1;
  const keepRaw = Number(s.liveTranscriptSkipToLiveKeepMs);
  const liveTranscriptSkipToLiveKeepMs =
    Number.isFinite(keepRaw) && keepRaw > 0
      ? Math.min(2000, Math.max(100, Math.round(keepRaw)))
      : 300;

  return {
    ...s,
    transcriptionBackend: 'speechmatics',
    assemblyAiApiKey: s.assemblyAiApiKey ?? null,
    hfToken: s.hfToken ?? null,
    assemblyAiLlmGatewayModel:
      typeof s.assemblyAiLlmGatewayModel === 'string' && s.assemblyAiLlmGatewayModel.trim()
        ? s.assemblyAiLlmGatewayModel.trim()
        : 'gpt-5-nano',
    assemblyAiLlmGatewayRegion: (() => {
      const r =
        typeof s.assemblyAiLlmGatewayRegion === 'string'
          ? s.assemblyAiLlmGatewayRegion.trim().toLowerCase()
          : '';
      return r === 'eu' ? 'eu' : 'us';
    })(),
    speakerMatchThreshold: parseSpeakerThreshold(s.speakerMatchThreshold),
    maxSpeakers: parseMaxSpeakers(s.maxSpeakers),
    captureSystemAudio: Boolean(s.captureSystemAudio),
    // Off by default: a recording that silently starts muted reads as a
    // recording that is not working, and the words lost before somebody
    // notices are unrecoverable. Muting is one click away; unspoken audio is
    // not. A config that already carries a choice keeps it.
    meetingMutePrivacyEnabled:
      s.meetingMutePrivacyEnabled !== undefined ? Boolean(s.meetingMutePrivacyEnabled) : false,
    summaryTemplate: normalizeRecapTemplateId(s.summaryTemplate ?? 'smart_recap'),
    speechmaticsRegion: region,
    liveTranscriptionBackend,
    sonioxApiKey: s.sonioxApiKey ?? null,
    elevenlabsApiKey: s.elevenlabsApiKey ?? null,
    liveCaptionMode,
    batchTranscriptionMode,
    postMeetingBatchEnabled: Boolean(s.postMeetingBatchEnabled),
    liveTranscriptMaxDelay,
    liveTranscriptMode,
    liveTranscriptSkipToLiveEnabled:
      s.liveTranscriptSkipToLiveEnabled !== undefined
        ? Boolean(s.liveTranscriptSkipToLiveEnabled)
        : false,
    liveTranscriptUplinkMaxSeconds,
    liveTranscriptSkipToLiveAfterSeconds,
    liveTranscriptSkipToLiveKeepMs,
    recordingsDirectory:
      'recordingsDirectory' in s && typeof s.recordingsDirectory === 'string'
        ? s.recordingsDirectory
        : '',
    configRevision: Number.isFinite(s.configRevision) ? s.configRevision : 0,
    summaryCustomTemplates: normalizedTemplates,
    summaryTemplateStoreVersion:
      s.summaryTemplateStoreVersion == null ? null : Number(s.summaryTemplateStoreVersion),
    cloudAccountProfile: normalizeCloudAccountProfile(
      (s as { cloudAccountProfile?: unknown }).cloudAccountProfile
    ),
    chatModel:
      typeof (s as { chatModel?: unknown }).chatModel === 'string' &&
      (s as { chatModel?: unknown }).chatModel
        ? ((s as { chatModel?: unknown }).chatModel as string).trim()
        : 'gemini-2.5-flash-lite',
  };
}

/** One shared desktop settings store — avoids repeating `get_settings` in every pane (e.g. Summary tab). */
export function SettingsProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [loadError, setLoadError] = useState<UserFacingError | null>(null);
  const loadEpoch = useRef(0);
  const [saving, setSaving] = useState(false);
  const [autosavePending, setAutosavePending] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [pendingSettings, setPendingSettings] = useState<Settings | null>(null);
  const settingsRef = useRef<Settings | null>(null);
  const writes = useRef(Promise.resolve());
  const writeCount = useRef(0);
  const projected = useRef<Settings | null>(null);
  const queued = useRef<Partial<Settings> | null>(null);
  const queueTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const draining = useRef<Promise<void> | null>(null);
  const accept = useCallback((next: Settings) => {
    settingsRef.current = next;
    setSettings(next);
    setLoadError(null);
  }, []);

  const reload = useCallback(async () => {
    const s = await invoke<Settings>('get_settings');
    accept(normalizeSettingsInbound(s));
  }, [accept]);

  const retryLoad = useCallback(async () => {
    const epoch = ++loadEpoch.current;
    setLoadError(null);
    let fullLoaded = false;
    const results = await Promise.allSettled([
      invoke<Settings>('get_settings_boot').then((boot) => {
        if (epoch === loadEpoch.current && !fullLoaded) accept(normalizeSettingsInbound(boot));
      }),
      invoke<Settings>('get_settings').then((full) => {
        if (epoch !== loadEpoch.current) return;
        const normalized = normalizeSettingsInbound(full);
        fullLoaded = true;
        accept(normalized);
      }),
    ]);
    if (epoch !== loadEpoch.current || settingsRef.current !== null) return;
    const failed = results[1];
    if (failed?.status === 'rejected') {
      setLoadError(reportAppError(failed.reason, { command: 'get_settings' }));
    }
  }, [accept]);

  useEffect(() => {
    void retryLoad();
    return () => {
      ++loadEpoch.current;
    };
  }, [retryLoad]);

  // Other webview windows (e.g. Pulse) persist settings via `save_settings`; Rust emits
  // `settings-changed` so every window reloads from disk and stays in sync.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen('settings-changed', () => {
      reload().catch((error) => reportAppError(error, { command: 'get_settings' }));
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [reload]);

  const persistEdits = useCallback(
    (edits: Partial<Settings>, fallback?: Settings): Promise<Settings> => {
      projected.current = {
        ...(projected.current ?? settingsRef.current ?? fallback),
        ...edits,
      } as Settings;
      writeCount.current++;
      setSaving(true);
      const result = writes.current.then(async () => {
        const attempt = async (latest: Settings) =>
          normalizeSettingsInbound(
            await invoke<Settings>('save_settings', {
              settings: { ...latest, ...edits, configRevision: latest.configRevision },
            })
          );
        try {
          let norm: Settings;
          try {
            const latest = settingsRef.current ?? fallback;
            if (!latest) throw new Error('Settings have not loaded yet.');
            norm = await attempt(latest);
          } catch (error) {
            if (!String(error).toLowerCase().includes('stale settings revision')) throw error;
            const latest = normalizeSettingsInbound(await invoke<Settings>('get_settings'));
            norm = await attempt(latest);
          }
          accept(norm);
          return norm;
        } finally {
          writeCount.current--;
          if (writeCount.current === 0) projected.current = null;
          setSaving(writeCount.current > 0);
        }
      });
      writes.current = result.then(
        () => {},
        () => {}
      );
      return result;
    },
    [accept]
  );

  const save = useCallback(
    (s: Settings): Promise<Settings> => {
      const base = settingsRef.current;
      const pending = projected.current ?? base;
      // Include reversals of queued writes as well as edits to persisted values.
      // A failed predecessor must not erase values still requested by a later save.
      const edits = Object.fromEntries(
        Object.entries(s).filter(
          ([key, value]) =>
            key !== 'configRevision' &&
            (!base ||
              !pending ||
              JSON.stringify(value) !== JSON.stringify(base[key as keyof Settings]) ||
              JSON.stringify(value) !== JSON.stringify(pending[key as keyof Settings]))
        )
      );
      return persistEdits(edits, s);
    },
    [persistEdits]
  );

  const flushQueuedSave = useCallback((): Promise<void> => {
    if (queueTimer.current) clearTimeout(queueTimer.current);
    queueTimer.current = null;
    if (draining.current) return draining.current;
    const drain = async () => {
      setSaveError(null);
      while (queued.current) {
        const payload = queued.current;
        queued.current = null;
        try {
          await persistEdits(payload);
        } catch {
          // Keep the latest draft in memory across routes; never put credentials in an error.
          queued.current = { ...payload, ...(queued.current ?? {}) };
          setSaveError(
            'Settings could not be saved. Your pending changes are kept while Lumen stays open. Retry before closing the app.'
          );
          break;
        }
      }
      setAutosavePending(queued.current !== null);
      setPendingSettings(
        queued.current ? ({ ...settingsRef.current, ...queued.current } as Settings) : null
      );
    };
    draining.current = drain().finally(() => {
      draining.current = null;
    });
    return draining.current;
  }, [persistEdits]);

  const queueSave = useCallback(
    (s: Settings, previous?: Settings) => {
      const base = previous ?? settingsRef.current;
      const edits = Object.fromEntries(
        Object.entries(s).filter(
          ([key, value]) =>
            key !== 'configRevision' &&
            (!base || JSON.stringify(value) !== JSON.stringify(base[key as keyof Settings]))
        )
      );
      queued.current = { ...queued.current, ...edits };
      setPendingSettings({
        ...(projected.current ?? settingsRef.current),
        ...queued.current,
      } as Settings);
      setAutosavePending(true);
      if (queueTimer.current) clearTimeout(queueTimer.current);
      queueTimer.current = setTimeout(() => {
        void flushQueuedSave();
      }, 420);
    },
    [flushQueuedSave]
  );

  useEffect(
    () => () => {
      if (queueTimer.current) clearTimeout(queueTimer.current);
    },
    []
  );

  // Drop a saved mic name that no longer exists on this machine (e.g. after hardware change).
  useEffect(() => {
    const saved = settings?.micDevice?.trim() ?? '';
    if (!settings || !saved) return;
    let cancelled = false;
    void invoke<{ name: string }[]>('list_audio_input_devices').then((devices) => {
      if (cancelled) return;
      if (devices.some((d) => d.name === saved)) return;
      void save({ ...settings, micDevice: null }).catch((error) =>
        reportAppError(error, { command: 'save_settings' })
      );
    });
    return () => {
      cancelled = true;
    };
  }, [settings, save]);

  const value = useMemo(
    (): UseSettingsReturn => ({
      settings,
      loadError,
      retryLoad,
      saving,
      save,
      reload,
      queueSave,
      flushQueuedSave,
      autosavePending,
      saveError,
      pendingSettings,
    }),
    [
      settings,
      loadError,
      retryLoad,
      saving,
      save,
      reload,
      queueSave,
      flushQueuedSave,
      autosavePending,
      saveError,
      pendingSettings,
    ]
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
