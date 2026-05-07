import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ThemePicker } from '../components/ThemePicker.js';
import { WhisperModelPicker } from '../components/WhisperModelPicker.js';
import type { ModelName } from '../hooks/useModels.js';
import { type Settings, type SummaryCustomTemplate, useSettings } from '../hooks/useSettings.js';
import type { ThemeKey } from '../hooks/useTheme.js';
import { SUMMARY_BUILTIN_TEMPLATE_OPTIONS } from '../lib/summaryBuiltinTemplates.js';

interface AudioDeviceInfo {
  name: string;
  isDefault: boolean;
}

export function SettingsPage() {
  const { settings, saving, save } = useSettings();
  const [form, setForm] = useState<Settings | null>(null);
  const [asrBackend, setAsrBackend] = useState<'metal' | 'cpu' | null>(null);
  const [audioDevices, setAudioDevices] = useState<AudioDeviceInfo[]>([]);
  const [screenRecordingGranted, setScreenRecordingGranted] = useState<boolean | null>(null);
  const [activeTranscriptionBackend, setActiveTranscriptionBackend] = useState<string | null>(null);
  const lastSavedRef = useRef<string>('');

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

  const activeBackendLabel =
    activeTranscriptionBackend === 'voxtral'
      ? 'Voxtral'
      : activeTranscriptionBackend === 'speechmatics'
        ? 'Speechmatics'
        : activeTranscriptionBackend === 'whisper'
          ? 'Whisper'
          : 'None (idle)';

  const whisperModel = form?.whisperModel;
  useEffect(() => {
    if (!whisperModel) return;
    invoke<{ backend: string; modelReady: boolean }>('get_asr_info', {
      model: whisperModel,
    })
      .then((info) => setAsrBackend(info.backend as 'metal' | 'cpu'))
      .catch(() => {});
  }, [whisperModel]);

  useEffect(() => {
    if (settings && !form)
      setForm({
        ...settings,
        summaryCustomTemplates: settings.summaryCustomTemplates ?? [],
      });
  }, [settings, form]);

  useEffect(() => {
    if (!settings) return;
    lastSavedRef.current = JSON.stringify(settings);
  }, [settings]);

  const set = useCallback(<K extends keyof Settings>(key: K, value: Settings[K]) => {
    setForm((f) => (f ? { ...f, [key]: value } : f));
  }, []);

  useEffect(() => {
    if (!form || !settings) return;
    const next = JSON.stringify(form);
    if (!next || next === lastSavedRef.current) return;

    const timer = setTimeout(() => {
      void save(form).then(() => {
        lastSavedRef.current = JSON.stringify(form);
      });
    }, 260);

    return () => clearTimeout(timer);
  }, [form, save, settings]);

  if (!form) return null;

  const patchCustomTemplate = (
    id: string,
    patch: Partial<Pick<SummaryCustomTemplate, 'name' | 'instructions'>>
  ) => {
    setForm((f) =>
      !f
        ? f
        : {
            ...f,
            summaryCustomTemplates: (f.summaryCustomTemplates ?? []).map((t) =>
              t.id === id ? { ...t, ...patch } : t
            ),
          }
    );
  };

  const removeCustomTemplate = (id: string) => {
    setForm((f) => {
      if (!f) return f;
      const nextTemplates = (f.summaryCustomTemplates ?? []).filter((t) => t.id !== id);
      let summaryTemplate = f.summaryTemplate;
      if (`custom:${id}` === summaryTemplate) {
        summaryTemplate = 'meeting';
      }
      return { ...f, summaryCustomTemplates: nextTemplates, summaryTemplate };
    });
  };

  const addCustomTemplate = () => {
    setForm((f) => {
      if (!f) return f;
      const tid = crypto.randomUUID();
      return {
        ...f,
        summaryCustomTemplates: [
          ...(f.summaryCustomTemplates ?? []),
          { id: tid, name: 'New template', instructions: '' },
        ],
      };
    });
  };

  return (
    <div className="h-full overflow-y-auto px-8 py-8">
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

        <div className="space-y-8">
          {/* ── Appearance ──────────────────────────────────────────────── */}
          <Section title="Appearance">
            <Field label="Theme">
              <ThemePicker
                value={(form.theme as ThemeKey) || 'system'}
                onChange={(t) => {
                  set('theme', t);
                  document.documentElement.setAttribute('data-theme', resolveThemeForPreview(t));
                }}
              />
            </Field>
          </Section>

          {/* ── Voice & Capture ─────────────────────────────────────────── */}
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
                  <p className="font-medium text-amber-100">Screen Recording permission required</p>
                  <p className="mt-1 text-amber-200/80">
                    Open{' '}
                    <span className="font-medium">
                      System Settings → Privacy &amp; Security → Screen &amp; System Audio Recording
                    </span>
                    , enable Lumen, then quit &amp; relaunch.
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

          {/* ── Transcription ────────────────────────────────────────────── */}
          <Section title="Transcription">
            <Field
              label="Backend"
              hint="Whisper = local · Voxtral = Mistral cloud · Speechmatics = real-time"
            >
              <select
                className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                style={{ color: 'var(--lumen-text-primary)' }}
                value={form.transcriptionBackend}
                onChange={(e) => set('transcriptionBackend', e.target.value)}
              >
                <option value="whisper">Whisper (local, Metal-accelerated)</option>
                <option value="voxtral">Voxtral (Mistral AI cloud)</option>
                <option value="speechmatics">Speechmatics (real-time streaming)</option>
              </select>
              <p className="mt-1 text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
                Active runtime backend:{' '}
                <span style={{ color: 'var(--lumen-text-secondary)' }}>{activeBackendLabel}</span>
              </p>
            </Field>

            {form.transcriptionBackend === 'whisper' && (
              <>
                <Field label="Whisper Model" hint="Bigger = better accuracy, slower">
                  <WhisperModelPicker
                    value={form.whisperModel as ModelName}
                    onChange={(name) => set('whisperModel', name)}
                  />
                  {asrBackend && (
                    <p
                      className="mt-1 flex items-center gap-1.5 text-[11px]"
                      style={{ color: 'var(--lumen-text-muted)' }}
                    >
                      <span
                        className={`h-1.5 w-1.5 rounded-full ${
                          asrBackend === 'metal' ? 'bg-emerald-400' : 'bg-white/30'
                        }`}
                      />
                      ASR engine:{' '}
                      <span className={asrBackend === 'metal' ? 'text-emerald-300/80' : ''}>
                        {asrBackend === 'metal' ? 'Metal (GPU)' : 'CPU'}
                      </span>
                    </p>
                  )}
                </Field>

                <Field label="Language" hint="Leave on Auto for multilingual detection">
                  <select
                    className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                    style={{ color: 'var(--lumen-text-primary)' }}
                    value={form.transcriptionLanguage}
                    onChange={(e) => set('transcriptionLanguage', e.target.value)}
                  >
                    <option value="auto">Auto-detect</option>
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
              </>
            )}

            {form.transcriptionBackend === 'voxtral' && (
              <Field
                label="Mistral API Key"
                hint="Charged at $0.003 / min of audio · also used for summaries if Mistral is your LLM"
              >
                <input
                  type="password"
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  placeholder="…"
                  value={form.mistralApiKey ?? ''}
                  onChange={(e) => set('mistralApiKey', e.target.value || null)}
                />
              </Field>
            )}

            {form.transcriptionBackend === 'speechmatics' && (
              <>
                <Field label="Speechmatics API Key" hint="Real-time streaming · ~$0.004 / min">
                  <input
                    type="password"
                    className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                    style={{ color: 'var(--lumen-text-primary)' }}
                    placeholder="…"
                    value={form.speechmaticsApiKey ?? ''}
                    onChange={(e) => set('speechmaticsApiKey', e.target.value || null)}
                  />
                </Field>

                <Field label="Language" hint="Primary spoken language">
                  <select
                    className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                    style={{ color: 'var(--lumen-text-primary)' }}
                    value={form.transcriptionLanguage}
                    onChange={(e) => set('transcriptionLanguage', e.target.value)}
                  >
                    <option value="auto">Auto-detect (English)</option>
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
                  <p className="mt-1 text-[10px]" style={{ color: 'var(--lumen-text-muted)' }}>
                    Mixed-language code-switching is not yet supported — one language at a time.
                  </p>
                </Field>
              </>
            )}

            <Field
              label="Speaker Match Sensitivity"
              hint="Higher values reduce false matches but may miss known voices"
            >
              <div className="space-y-2">
                <input
                  type="range"
                  min={0.6}
                  max={0.95}
                  step={0.01}
                  value={form.speakerMatchThreshold}
                  onChange={(e) => set('speakerMatchThreshold', Number(e.target.value))}
                  className="w-full"
                />
                <div
                  className="text-[11px] tabular-nums"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  Auto-match threshold: {form.speakerMatchThreshold.toFixed(2)}
                </div>
              </div>
            </Field>
          </Section>

          {/* ── Intelligence ─────────────────────────────────────────────── */}
          <Section title="Intelligence">
            <Field label="LLM Provider" hint="Used for meeting summaries">
              <select
                className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                style={{ color: 'var(--lumen-text-primary)' }}
                value={form.llmProvider}
                onChange={(e) => set('llmProvider', e.target.value)}
              >
                <option value="claude">Claude (Anthropic)</option>
                <option value="openai">ChatGPT (OpenAI)</option>
                <option value="gemini">Gemini (Google AI)</option>
                <option value="mistral">Mistral (cloud)</option>
                <option value="ollama">Ollama (local)</option>
              </select>
            </Field>

            {form.llmProvider === 'claude' && (
              <Field label="Anthropic API Key">
                <input
                  type="password"
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  placeholder="sk-ant-…"
                  value={form.anthropicApiKey ?? ''}
                  onChange={(e) => set('anthropicApiKey', e.target.value || null)}
                />
              </Field>
            )}

            {form.llmProvider === 'openai' && (
              <Field
                label="OpenAI API Key"
                hint="Used only on this device · stored in ~/.lumen/config.json"
              >
                <input
                  type="password"
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  placeholder="sk-…"
                  value={form.openaiApiKey ?? ''}
                  onChange={(e) => set('openaiApiKey', e.target.value || null)}
                />
              </Field>
            )}

            {form.llmProvider === 'gemini' && (
              <Field label="Google AI API Key" hint="Gemini · from Google AI Studio">
                <input
                  type="password"
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  placeholder="AI…"
                  value={form.googleApiKey ?? ''}
                  onChange={(e) => set('googleApiKey', e.target.value || null)}
                />
              </Field>
            )}

            {form.llmProvider === 'mistral' && (
              <Field
                label="Mistral API Key"
                hint="Same field as Transcription → Voxtral if you use both"
              >
                <input
                  type="password"
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  placeholder="…"
                  value={form.mistralApiKey ?? ''}
                  onChange={(e) => set('mistralApiKey', e.target.value || null)}
                />
              </Field>
            )}

            {form.llmProvider === 'ollama' && (
              <>
                <Field label="Ollama host" hint="HTTP base URL for your local server">
                  <input
                    type="text"
                    className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                    style={{ color: 'var(--lumen-text-primary)' }}
                    placeholder="http://127.0.0.1:11434"
                    value={form.ollamaHost}
                    onChange={(e) => set('ollamaHost', e.target.value)}
                  />
                </Field>
                <Field label="Ollama Model">
                  <input
                    type="text"
                    className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                    style={{ color: 'var(--lumen-text-primary)' }}
                    placeholder="llama3.2"
                    value={form.ollamaModel}
                    onChange={(e) => set('ollamaModel', e.target.value)}
                  />
                </Field>
              </>
            )}

            <Field
              label="Custom recap templates"
              hint="Describe structure, tone, and audience — the sidecar treats these as plain-text guidance."
            >
              <div className="space-y-3">
                {(form.summaryCustomTemplates ?? []).map((t) => (
                  <div
                    key={t.id}
                    className="rounded-xl border px-3 py-3"
                    style={{
                      borderColor: 'var(--lumen-glass-border)',
                      background: 'var(--lumen-glass-fill)',
                    }}
                  >
                    <div className="mb-2 flex flex-wrap gap-2">
                      <input
                        type="text"
                        className="glass-input min-w-[140px] flex-1 rounded-lg px-2.5 py-2 text-sm outline-none focus:glass-input-focus"
                        style={{ color: 'var(--lumen-text-primary)' }}
                        placeholder="Display name"
                        value={t.name}
                        onChange={(e) => patchCustomTemplate(t.id, { name: e.target.value })}
                      />
                      <button
                        type="button"
                        className="rounded-lg px-2.5 py-2 text-xs text-rose-300/90 hover:bg-white/[0.06]"
                        onClick={() => removeCustomTemplate(t.id)}
                      >
                        Remove
                      </button>
                    </div>
                    <textarea
                      className="glass-input min-h-[92px] w-full resize-y rounded-lg px-2.5 py-2 text-sm outline-none focus:glass-input-focus"
                      style={{ color: 'var(--lumen-text-primary)' }}
                      placeholder="e.g. Sections: Context, Risks, Next steps. Tone: terse; audience: CTO."
                      value={t.instructions}
                      onChange={(e) => patchCustomTemplate(t.id, { instructions: e.target.value })}
                    />
                  </div>
                ))}
                <button
                  type="button"
                  className="rounded-lg border border-white/15 px-3 py-2 text-xs font-medium hover:bg-white/[0.06]"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                  onClick={addCustomTemplate}
                >
                  Add template
                </button>
              </div>
            </Field>

            <Field
              label="Default summary template"
              hint="Used when a meeting ends and for Regenerate in the Summary tab"
            >
              <select
                className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                style={{ color: 'var(--lumen-text-primary)' }}
                value={form.summaryTemplate}
                onChange={(e) => set('summaryTemplate', e.target.value)}
              >
                {SUMMARY_BUILTIN_TEMPLATE_OPTIONS.map((o) => (
                  <option key={o.id} value={o.id}>
                    {o.label}
                  </option>
                ))}
                {(form.summaryCustomTemplates ?? []).map((t) => (
                  <option key={t.id} value={`custom:${t.id}`}>
                    {t.name.trim() ? t.name.trim() : 'Custom template'}
                  </option>
                ))}
              </select>
            </Field>

            <Field label="Summary language" hint="ISO language for generated prose">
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

            <Field label="Summary detail level">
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

            <Field
              label="Extra summary instructions"
              hint="Appended to every summary prompt (tone, audience, must-include items)"
            >
              <textarea
                className="glass-input min-h-[88px] w-full resize-y rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                style={{ color: 'var(--lumen-text-primary)' }}
                placeholder="e.g. Use bullet lists for decisions. Audience: executive team."
                value={form.summaryExtraInstructions}
                onChange={(e) => set('summaryExtraInstructions', e.target.value)}
              />
            </Field>

            <Field
              label="Hugging Face token"
              hint="Optional · enables cloud speaker diarization (pyannote) after a meeting"
            >
              <input
                type="password"
                className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm placeholder-white/30 outline-none focus:glass-input-focus"
                style={{ color: 'var(--lumen-text-primary)' }}
                placeholder="hf_…"
                value={form.hfToken ?? ''}
                onChange={(e) => set('hfToken', e.target.value || null)}
              />
              <p
                className="mt-1 text-[10px] leading-snug"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Not used for transcription or LLM summaries. Lumen can still label speakers from the
                recording without this; the token only unlocks the optional pyannote diarization
                step.
              </p>
            </Field>
          </Section>

          <div className="pb-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
            {saving ? 'Saving changes…' : 'Changes are auto-saved.'}
          </div>
        </div>
      </div>
    </div>
  );
}

function resolveThemeForPreview(theme: ThemeKey): 'midnight' | 'eclipse' | 'daybreak' {
  if (theme === 'system') {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'midnight' : 'daybreak';
  }
  return theme;
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="space-y-4">
      <h2
        className="text-xs font-semibold uppercase tracking-wider"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        {title}
      </h2>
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
  children: React.ReactNode;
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
