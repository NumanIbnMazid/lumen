import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  Component,
  type ErrorInfo,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import { RecapTemplatePicker } from '../components/RecapTemplatePicker.js';
import { SummaryTemplateManagerModal } from '../components/SummaryTemplateManagerModal.js';
import { ThemePicker } from '../components/ThemePicker.js';
import { type Settings, normalizeSettingsInbound, useSettings } from '../hooks/useSettings.js';
import type { ThemeKey } from '../hooks/useTheme.js';
import { APP_NAME } from '../lib/brand.js';

/** Offline AssemblyAI `speech_models` — order matters for routing fallback. */
const ASM_AI_TRANSCRIPTION_MODELS: Record<
  'balanced' | 'accurate' | 'legacyNano',
  readonly string[]
> = {
  balanced: ['universal-2'],
  accurate: ['universal-3-pro', 'universal-2'],
  legacyNano: ['nano'],
};

function slugifyModelList(models: readonly string[]): string[] {
  return models.map((s) => s.trim().toLowerCase()).filter((s) => s.length > 0);
}

function listsEqualInsensitiveOrder(a: readonly string[], b: readonly string[]): boolean {
  const aa = slugifyModelList(a);
  const bb = slugifyModelList(b);
  if (aa.length !== bb.length) return false;
  for (let i = 0; i < aa.length; i++) if (aa[i] !== bb[i]) return false;
  return true;
}

type AsmTranscriptionPreset = keyof typeof ASM_AI_TRANSCRIPTION_MODELS | 'custom';

function assemblyTranscriptionPreset(models: unknown): AsmTranscriptionPreset {
  if (!Array.isArray(models)) return 'balanced';
  if (listsEqualInsensitiveOrder(models, ASM_AI_TRANSCRIPTION_MODELS.balanced)) return 'balanced';
  if (listsEqualInsensitiveOrder(models, ASM_AI_TRANSCRIPTION_MODELS.accurate)) return 'accurate';
  if (listsEqualInsensitiveOrder(models, ASM_AI_TRANSCRIPTION_MODELS.legacyNano))
    return 'legacyNano';
  return 'custom';
}

function safeSpeakerThreshold(n: unknown): number {
  const x = typeof n === 'number' ? n : Number.parseFloat(String(n ?? ''));
  if (!Number.isFinite(x)) return 0.82;
  return Math.min(0.95, Math.max(0.6, x));
}

type SettingsErrorBoundaryState = { error: Error | null };

class SettingsErrorBoundary extends Component<{ children: ReactNode }, SettingsErrorBoundaryState> {
  override state: SettingsErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): SettingsErrorBoundaryState {
    return { error };
  }

  override componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('[lumen] Settings page error:', error, info.componentStack);
  }

  override render() {
    if (this.state.error) {
      return (
        <div className="flex min-h-[50vh] flex-col gap-4 px-8 py-10">
          <p className="text-base font-medium text-rose-200">Settings couldn’t load</p>
          <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-xl bg-black/50 p-4 text-xs text-rose-100/90">
            {this.state.error.message}
          </pre>
          <button
            type="button"
            className="self-start rounded-lg bg-white/10 px-4 py-2 text-sm text-white hover:bg-white/15"
            onClick={() => this.setState({ error: null })}
          >
            Try again
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

interface AudioDeviceInfo {
  name: string;
  isDefault: boolean;
}

type SettingsTabId = 'general' | 'transcription' | 'recap';

const SETTINGS_TABS: { id: SettingsTabId; label: string; hint: string }[] = [
  { id: 'general', label: 'General', hint: 'Theme, mic, system audio' },
  { id: 'transcription', label: 'Transcription', hint: 'Providers, keys, language' },
  { id: 'recap', label: 'Recap', hint: 'AI recap engine & defaults' },
];

export function SettingsPage() {
  const { settings, saving, save } = useSettings();
  const [form, setForm] = useState<Settings | null>(null);
  const [activeTab, setActiveTab] = useState<SettingsTabId>('general');
  const [audioDevices, setAudioDevices] = useState<AudioDeviceInfo[]>([]);
  const [screenRecordingGranted, setScreenRecordingGranted] = useState<boolean | null>(null);
  const [activeTranscriptionBackend, setActiveTranscriptionBackend] = useState<string | null>(null);
  const [templateModalOpen, setTemplateModalOpen] = useState(false);
  const [templateModalCreate, setTemplateModalCreate] = useState(false);
  const lastSavedRef = useRef<string>('');
  /** Always latest form for debounced save (avoids persisting a stale snapshot). */
  const formRef = useRef<Settings | null>(null);
  formRef.current = form;

  useEffect(() => {
    invoke<AudioDeviceInfo[]>('list_audio_input_devices')
      .then(setAudioDevices)
      .catch(() => {});
    invoke<boolean>('check_screen_recording_permission')
      .then(setScreenRecordingGranted)
      .catch(() => setScreenRecordingGranted(null));
  }, []);

  useEffect(() => {
    let unlistenFn: (() => void) | null = null;

    const syncActiveBackend = () => {
      invoke<string | null>('get_active_transcription_backend')
        .then((backend) => setActiveTranscriptionBackend(backend ?? null))
        .catch(() => setActiveTranscriptionBackend(null));
    };

    syncActiveBackend();
    listen<string>('transcription-backend-changed', ({ payload }) => {
      setActiveTranscriptionBackend(payload ?? null);
    }).then((fn) => {
      unlistenFn = fn;
    });

    // Fallback sync in case this window misses an event.
    const timer = setInterval(syncActiveBackend, 1200);
    return () => {
      unlistenFn?.();
      clearInterval(timer);
    };
  }, []);

  const activeBackendEffective = activeTranscriptionBackend ?? '';
  const activeBackendLabel =
    activeBackendEffective === 'speechmatics' ? 'Speechmatics' : 'None (idle)';

  useEffect(() => {
    if (!settings || form) return;
    try {
      const normalized = normalizeSettingsInbound({
        ...settings,
        summaryCustomTemplates: settings.summaryCustomTemplates ?? [],
      });
      try {
        lastSavedRef.current = JSON.stringify(normalized);
      } catch {
        lastSavedRef.current = '';
      }
      setForm(normalized);
    } catch (e) {
      console.error('[lumen] normalize settings failed:', e);
      void invoke<Settings>('get_settings')
        .then((raw) => {
          const normalized = normalizeSettingsInbound({
            ...raw,
            summaryCustomTemplates: raw.summaryCustomTemplates ?? [],
          });
          try {
            lastSavedRef.current = JSON.stringify(normalized);
          } catch {
            lastSavedRef.current = '';
          }
          setForm(normalized);
        })
        .catch((err) => console.error('[lumen] settings reload after normalize failed:', err));
    }
  }, [settings, form]);

  const set = useCallback(<K extends keyof Settings>(key: K, value: Settings[K]) => {
    setForm((f) => (f ? { ...f, [key]: value } : f));
  }, []);

  useEffect(() => {
    if (!form) return;
    let serialized: string;
    try {
      serialized = JSON.stringify(form);
    } catch (e) {
      console.error('[lumen] settings form serialize failed:', e);
      return;
    }
    if (!serialized || serialized === lastSavedRef.current) return;

    const timer = window.setTimeout(() => {
      const payload = formRef.current;
      if (!payload) return;
      let snap: string;
      try {
        snap = JSON.stringify(payload);
      } catch (e) {
        console.error('[lumen] settings autosave serialize failed:', e);
        return;
      }
      if (snap === lastSavedRef.current) return;

      void save(payload)
        .then((saved) => {
          setForm((current) => {
            if (!current) return current;
            const merged = { ...current, configRevision: saved.configRevision };
            try {
              lastSavedRef.current = JSON.stringify(merged);
            } catch {
              lastSavedRef.current = '';
            }
            return merged;
          });
        })
        .catch((err) => {
          console.error('[lumen] settings autosave failed:', err);
        });
    }, 420);

    return () => window.clearTimeout(timer);
  }, [form, save]);

  if (!form) {
    return (
      <div className="flex min-h-[40vh] flex-col items-center justify-center px-8 py-12">
        <p className="text-sm text-white/60">Loading settings…</p>
      </div>
    );
  }

  const speakerSlider = safeSpeakerThreshold(form.speakerMatchThreshold);

  return (
    <SettingsErrorBoundary>
      <div className="flex min-h-0 w-full flex-1 flex-col overflow-y-auto px-8 py-8">
        <div className="fade-up mx-auto max-w-xl space-y-8">
          <div>
            <h1
              className="text-2xl font-bold tracking-tight"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              Settings
            </h1>
            <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
              Stored at ~/.lumen/config.json
            </p>
          </div>

          <nav
            className="flex flex-wrap gap-1 border-b pb-0"
            style={{ borderColor: 'var(--lumen-glass-border, rgba(255,255,255,0.08))' }}
            aria-label="Settings sections"
          >
            {SETTINGS_TABS.map((tab) => {
              const selected = activeTab === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  title={tab.hint}
                  onClick={() => setActiveTab(tab.id)}
                  className={[
                    '-mb-px rounded-t-lg px-3.5 py-2 text-sm font-medium transition-colors',
                    selected
                      ? 'border border-b-0 bg-[var(--lumen-glass-fill,rgba(255,255,255,0.06))]'
                      : 'border border-transparent text-[var(--lumen-text-muted)] hover:text-[var(--lumen-text-secondary)]',
                  ].join(' ')}
                  style={
                    selected
                      ? {
                          color: 'var(--lumen-text-primary)',
                          borderColor: 'var(--lumen-glass-border, rgba(255,255,255,0.12))',
                        }
                      : undefined
                  }
                >
                  {tab.label}
                </button>
              );
            })}
          </nav>

          <div className="mt-6 space-y-8">
            {activeTab === 'general' ? (
              <>
                <Section title="Appearance">
                  <Field label="Theme">
                    <ThemePicker
                      value={(form.theme as ThemeKey) || 'system'}
                      onChange={(t) => {
                        set('theme', t);
                        document.documentElement.setAttribute(
                          'data-theme',
                          resolveThemeForPreview(t)
                        );
                      }}
                    />
                  </Field>
                </Section>

                <Section title="Voice & Capture">
                  <Field label="Microphone" hint="Input device for your voice">
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.micDevice ?? ''}
                      onChange={(e) => set('micDevice', e.target.value || null)}
                    >
                      <option value="">System Default</option>
                      {audioDevices.map((d) => (
                        <option key={d.name} value={d.name}>
                          {d.name}
                          {d.isDefault ? ' (default)' : ''}
                        </option>
                      ))}
                    </select>
                  </Field>

                  <Field label="System Audio" hint="Capture meeting audio from other participants">
                    <label
                      className="flex cursor-pointer items-start gap-2.5 rounded-xl px-3.5 py-2.5"
                      style={{ background: 'var(--lumen-glass-fill)' }}
                    >
                      <input
                        type="checkbox"
                        checked={form.captureSystemAudio}
                        onChange={(e) => {
                          const next = e.target.checked;
                          set('captureSystemAudio', next);
                          if (next && screenRecordingGranted === false) {
                            invoke<boolean>('request_screen_recording_permission')
                              .then(setScreenRecordingGranted)
                              .catch(() => {});
                          }
                        }}
                        className="mt-0.5 h-4 w-4 cursor-pointer accent-indigo-400"
                      />
                      <span className="flex flex-col gap-0.5">
                        <span className="text-sm" style={{ color: 'var(--lumen-text-primary)' }}>
                          Also capture what the system is playing
                        </span>
                        <span
                          className="text-[10px] leading-snug"
                          style={{ color: 'var(--lumen-text-muted)' }}
                        >
                          Records meeting participants' voices, video audio, etc. No extra software
                          needed.
                        </span>
                      </span>
                    </label>
                    {form.captureSystemAudio && screenRecordingGranted === false && (
                      <div className="mt-2 rounded-xl bg-amber-500/10 px-3 py-2 text-[11px] leading-snug text-amber-200/90">
                        <p className="font-medium text-amber-100">
                          Screen Recording permission required
                        </p>
                        <p className="mt-1 text-amber-200/80">
                          Open{' '}
                          <span className="font-medium">
                            System Settings → Privacy &amp; Security → Screen &amp; System Audio
                            Recording
                          </span>
                          , enable {APP_NAME}, then quit &amp; relaunch.
                        </p>
                        <button
                          type="button"
                          onClick={() => {
                            invoke<boolean>('request_screen_recording_permission')
                              .then(setScreenRecordingGranted)
                              .catch(() => {});
                          }}
                          className="mt-1.5 text-amber-100 underline underline-offset-2 hover:text-white"
                        >
                          Open permission prompt
                        </button>
                      </div>
                    )}
                  </Field>
                </Section>
              </>
            ) : null}

            {activeTab === 'transcription' ? (
              <>
                <Section
                  title="Transcription"
                  description="Speechmatics powers live captions. After recording stops, the transcript uses the batch engine you choose below."
                >
                  <Field label="Transcription provider" hint="Runs after recording stops">
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.transcriptionBackend}
                      onChange={(e) => set('transcriptionBackend', e.target.value)}
                    >
                      <option value="speechmatics">Speechmatics batch</option>
                      <option value="assemblyai">AssemblyAI</option>
                    </select>
                  </Field>

                  <Field label="Spoken language" hint="Speechmatics live uses this when not Auto">
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.transcriptionLanguage}
                      onChange={(e) => set('transcriptionLanguage', e.target.value)}
                    >
                      <option value="auto">Auto</option>
                      <option value="en">English</option>
                      <option value="bn">Bengali (বাংলা)</option>
                      <option value="hi">Hindi (हिन्दी)</option>
                      <option value="es">Spanish</option>
                      <option value="fr">French</option>
                      <option value="de">German</option>
                      <option value="ja">Japanese</option>
                      <option value="zh">Chinese (Mandarin)</option>
                      <option value="ar">Arabic</option>
                      <option value="pt">Portuguese</option>
                      <option value="ru">Russian</option>
                    </select>
                  </Field>

                  <p
                    className="-mt-3 text-[11px] leading-snug"
                    style={{ color: 'var(--lumen-text-muted)' }}
                  >
                    Live captions remain <strong className="font-medium">Speechmatics</strong>; add
                    a Speechmatics API key below even when batch transcription uses AssemblyAI.
                  </p>
                </Section>

                <Section
                  title="Speechmatics"
                  description="Live WebSocket captions and Speechmatics batch jobs share this key. Regions are scoped to your Speechmatics portal."
                >
                  <Field
                    label="API key"
                    hint="WebSocket captions + Speechmatics batch when it’s the batch provider"
                  >
                    <input
                      type="password"
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      placeholder="…"
                      value={form.speechmaticsApiKey ?? ''}
                      onChange={(e) => set('speechmaticsApiKey', e.target.value || null)}
                    />
                    <p className="mt-1 text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
                      Live caption backend:{' '}
                      <span style={{ color: 'var(--lumen-text-secondary)' }}>
                        {activeBackendLabel}
                      </span>
                    </p>
                  </Field>

                  <Field
                    label="Portal region"
                    hint="Must match API key issuance (wrong region → HTTP 401)"
                  >
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.speechmaticsRegion || 'eu2'}
                      onChange={(e) => set('speechmaticsRegion', e.target.value)}
                    >
                      <option value="eu2">EU West (eu2)</option>
                      <option value="eu1">EU (eu1)</option>
                      <option value="us1">US (us1)</option>
                      <option value="us2">US (us2)</option>
                      <option value="uk">UK (uk)</option>
                      <option value="au1">Australia (au1)</option>
                    </select>
                  </Field>

                  <Field
                    label="Speaker match sensitivity"
                    hint="Voice library auto-match (cosine similarity)"
                  >
                    <div className="space-y-2">
                      <input
                        type="range"
                        min={0.6}
                        max={0.95}
                        step={0.01}
                        value={speakerSlider}
                        onChange={(e) => set('speakerMatchThreshold', Number(e.target.value))}
                        className="w-full"
                      />
                      <div
                        className="text-[11px] tabular-nums"
                        style={{ color: 'var(--lumen-text-muted)' }}
                      >
                        Auto-match threshold: {speakerSlider.toFixed(2)}
                      </div>
                    </div>
                  </Field>
                </Section>

                <Section
                  title="AssemblyAI"
                  description="Used when Transcription provider is AssemblyAI, and for LLM Gateway when Recap uses Gateway."
                >
                  <Field
                    label="API key"
                    hint="Unified key for transcripts and recap gateway requests"
                  >
                    <input
                      type="password"
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      placeholder="…"
                      value={form.assemblyAiApiKey ?? ''}
                      onChange={(e) => set('assemblyAiApiKey', e.target.value || null)}
                    />
                  </Field>

                  <Field
                    label="Transcription models"
                    hint="AssemblyAI speech_models routing order (see AssemblyAI docs)."
                  >
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={assemblyTranscriptionPreset(form.assemblyAiSpeechModels ?? [])}
                      onChange={(e) => {
                        const choice = e.target.value as AsmTranscriptionPreset;
                        if (choice === 'custom') return;
                        const next =
                          choice === 'balanced'
                            ? [...ASM_AI_TRANSCRIPTION_MODELS.balanced]
                            : choice === 'accurate'
                              ? [...ASM_AI_TRANSCRIPTION_MODELS.accurate]
                              : [...ASM_AI_TRANSCRIPTION_MODELS.legacyNano];
                        set('assemblyAiSpeechModels', next);
                      }}
                    >
                      <option value="balanced">
                        Universal-2 — fast / balanced (
                        {ASM_AI_TRANSCRIPTION_MODELS.balanced.join(', ')})
                      </option>
                      <option value="accurate">
                        Universal-3 Pro → Universal-2 cascade (accuracy-first)
                      </option>
                      <option value="legacyNano">nano (legacy compat only)</option>
                      {assemblyTranscriptionPreset(form.assemblyAiSpeechModels ?? []) ===
                      'custom' ? (
                        <option value="custom">
                          Custom [{slugifyModelList(form.assemblyAiSpeechModels ?? []).join(', ')}]
                        </option>
                      ) : null}
                    </select>
                    {assemblyTranscriptionPreset(form.assemblyAiSpeechModels ?? []) === 'custom' ? (
                      <p
                        className="mt-1 text-[11px] leading-snug"
                        style={{ color: 'var(--lumen-text-muted)' }}
                      >
                        This profile doesn&apos;t match a built-in preset. Pick a preset above to
                        overwrite, or edit <code className="font-mono">assemblyAiSpeechModels</code>{' '}
                        in your config JSON.
                      </p>
                    ) : null}
                  </Field>
                </Section>
              </>
            ) : null}

            {activeTab === 'recap' ? (
              <>
                <Section
                  title="Recap engine"
                  description='First recap after recording uses defaults below plus "Recap defaults". Regenerate uses the Session Recap tab (template, language, detail). Recap prose never runs on Speechmatics servers.'
                >
                  <Field
                    label="Recap provider"
                    hint="Sidecar uses packaged HTTP + your Intelligence LLM keys; Gateway uses AssemblyAI"
                  >
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.recapSummarizer}
                      onChange={(e) => set('recapSummarizer', e.target.value)}
                    >
                      <option value="assemblyai_llm_gateway">AssemblyAI LLM Gateway</option>
                      <option value="sidecar_llm">Sidecar LLM (/summarize)</option>
                    </select>
                  </Field>

                  {form.recapSummarizer === 'assemblyai_llm_gateway' ? (
                    <>
                      <Field
                        label="LLM Gateway model"
                        hint='AssemblyAI model slug (fast default "gemini-2.5-flash-lite"); check AssemblyAI docs for current ids'
                      >
                        <input
                          type="text"
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.assemblyAiLlmGatewayModel}
                          onChange={(e) => set('assemblyAiLlmGatewayModel', e.target.value)}
                        />
                      </Field>
                      <Field label="LLM Gateway region" hint="API host locality">
                        <select
                          className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                          style={{ color: 'var(--lumen-text-primary)' }}
                          value={form.assemblyAiLlmGatewayRegion}
                          onChange={(e) => set('assemblyAiLlmGatewayRegion', e.target.value)}
                        >
                          <option value="us">United States</option>
                          <option value="eu">European Union</option>
                        </select>
                      </Field>
                    </>
                  ) : (
                    <p
                      className="-mt-1 text-[11px] leading-snug"
                      style={{ color: 'var(--lumen-text-muted)' }}
                    >
                      Requires the bundled sidecar running. Configure Intelligence &amp; LLM keys in{' '}
                      <code className="font-mono">~/.lumen/config.json</code> via this app&apos;s
                      persisted settings schema — requests go to{' '}
                      <code className="font-mono">/summarize</code> with recap controls.
                    </p>
                  )}
                </Section>

                <Section
                  title="First recap defaults"
                  description="Used only for the first automatic recap after you stop recording until you trigger Regenerate — then the Recap tab’s template, language, and detail controls apply."
                >
                  <Field
                    label="Recap template"
                    hint="Default vs Personal — same searchable picker as on the session Recap tab"
                  >
                    <RecapTemplatePicker
                      variant="settings"
                      summaryCustomTemplates={form.summaryCustomTemplates ?? []}
                      value={form.summaryTemplate || 'meeting'}
                      onChange={(id) => set('summaryTemplate', id)}
                      onManageTemplates={(mode) => {
                        setTemplateModalCreate(mode === 'create');
                        setTemplateModalOpen(true);
                      }}
                    />
                  </Field>

                  <Field label="Recap prose language" hint="ISO language target for recap text">
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.summaryOutputLanguage}
                      onChange={(e) => set('summaryOutputLanguage', e.target.value)}
                    >
                      <option value="en">English</option>
                      <option value="es">Español</option>
                      <option value="fr">Français</option>
                      <option value="de">Deutsch</option>
                      <option value="bn">বাংলা</option>
                      <option value="hi">हिन्दी</option>
                      <option value="ja">日本語</option>
                      <option value="zh">中文</option>
                      <option value="pt">Português</option>
                      <option value="ar">العربية</option>
                      <option value="ru">Русский</option>
                    </select>
                  </Field>

                  <Field label="Recap length" hint="Brief vs detailed structured recap prompts">
                    <select
                      className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      value={form.summaryDetailLevel}
                      onChange={(e) => set('summaryDetailLevel', e.target.value)}
                    >
                      <option value="concise">Concise</option>
                      <option value="standard">Standard</option>
                      <option value="detailed">Detailed</option>
                    </select>
                  </Field>
                </Section>
              </>
            ) : null}

            <div className="pb-2 pt-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
              {saving ? 'Saving changes…' : 'Changes are auto-saved when you pause typing.'}
            </div>
          </div>
        </div>
        {form ? (
          <SummaryTemplateManagerModal
            open={templateModalOpen}
            startCreate={templateModalCreate}
            onClose={() => {
              setTemplateModalOpen(false);
              setTemplateModalCreate(false);
            }}
            settings={form}
            save={save}
            onApplyTemplate={(id) => {
              set('summaryTemplate', id);
              setTemplateModalOpen(false);
              setTemplateModalCreate(false);
            }}
          />
        ) : null}
      </div>
    </SettingsErrorBoundary>
  );
}

function resolveThemeForPreview(theme: ThemeKey): 'midnight' | 'eclipse' | 'daybreak' {
  if (theme === 'system') {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'midnight' : 'daybreak';
  }
  return theme;
}

function Section({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: ReactNode;
}) {
  return (
    <div className="space-y-4">
      <div>
        <h2
          className="text-xs font-semibold uppercase tracking-wider"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          {title}
        </h2>
        {description ? (
          <p
            className="mt-1 max-w-prose text-[11px] leading-snug"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            {description}
          </p>
        ) : null}
      </div>
      <div className="glass rounded-2xl p-5 space-y-5">{children}</div>
    </div>
  );
}

function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1.5">
      <span className="flex items-baseline justify-between">
        <span
          className="text-xs font-medium uppercase tracking-wider"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          {label}
        </span>
        {hint && (
          <span className="text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
            {hint}
          </span>
        )}
      </span>
      {children}
    </div>
  );
}
