import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';
import type { ModelName } from '../hooks/useModels.js';
import type { Settings } from '../hooks/useSettings.js';
import { WhisperModelPicker } from './WhisperModelPicker.js';

interface AudioDeviceInfo {
  name: string;
  isDefault: boolean;
}

interface Props {
  initial: Settings;
  saving: boolean;
  onSave: (s: Settings) => void;
  onClose: () => void;
}

export function SettingsModal({ initial, saving, onSave, onClose }: Props) {
  const [form, setForm] = useState<Settings>(initial);
  const [asrBackend, setAsrBackend] = useState<'metal' | 'cpu' | null>(null);
  const [audioDevices, setAudioDevices] = useState<AudioDeviceInfo[]>([]);
  const [screenRecordingGranted, setScreenRecordingGranted] = useState<boolean | null>(null);

  useEffect(() => {
    invoke<AudioDeviceInfo[]>('list_audio_input_devices')
      .then(setAudioDevices)
      .catch(() => {});
    invoke<boolean>('check_screen_recording_permission')
      .then(setScreenRecordingGranted)
      .catch(() => setScreenRecordingGranted(null));
  }, []);

  useEffect(() => {
    invoke<{ backend: string; modelReady: boolean }>('get_asr_info', {
      model: form.whisperModel,
    })
      .then((info) => setAsrBackend(info.backend as 'metal' | 'cpu'))
      .catch(() => {});
  }, [form.whisperModel]);

  useEffect(() => {
    setForm(initial);
  }, [initial]);

  const set = useCallback(<K extends keyof Settings>(key: K, value: Settings[K]) => {
    setForm((f) => ({ ...f, [key]: value }));
  }, []);

  const handleSubmit = useCallback(
    (e: React.FormEvent) => {
      e.preventDefault();
      onSave(form);
    },
    [form, onSave]
  );

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4">
      <button
        type="button"
        aria-label="Close settings"
        onClick={onClose}
        className="absolute inset-0 bg-black/60 backdrop-blur-md"
      />
      <div
        className="glass-strong fade-up relative w-full max-w-md rounded-3xl p-7"
        // biome-ignore lint/a11y/useSemanticElements: dialog role is appropriate here
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
      >
        <div className="mb-6 flex items-start justify-between">
          <div>
            <h2 id="settings-title" className="text-xl font-semibold text-white">
              Settings
            </h2>
            <p className="mt-1 text-xs text-white/40">Stored at ~/.lumen/config.json</p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close"
            className="rounded-full p-1.5 text-white/40 transition-colors hover:bg-white/10 hover:text-white"
          >
            <svg viewBox="0 0 24 24" fill="none" className="h-4 w-4" aria-hidden="true">
              <path
                d="M6 18L18 6M6 6l12 12"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
              />
            </svg>
          </button>
        </div>

        <form onSubmit={handleSubmit} className="flex flex-col gap-5">
          {/* ── Transcription ─────────────────────────────────────────── */}
          <Field
            label="Transcription Backend"
            hint="Whisper = local · Voxtral = Mistral cloud · Speechmatics = real-time stream"
          >
            <select
              className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm text-white outline-none focus:glass-input-focus"
              value={form.transcriptionBackend}
              onChange={(e) => set('transcriptionBackend', e.target.value)}
            >
              <option value="whisper">Whisper (local, Metal-accelerated)</option>
              <option value="voxtral">Voxtral (Mistral AI cloud)</option>
              <option value="speechmatics">Speechmatics (real-time streaming)</option>
            </select>
          </Field>

          {form.transcriptionBackend === 'whisper' && (
            <Field label="Whisper Model" hint="Bigger = better accuracy, slower">
              <WhisperModelPicker
                value={form.whisperModel as ModelName}
                onChange={(name) => set('whisperModel', name)}
              />
              {asrBackend && (
                <p className="mt-1 flex items-center gap-1.5 text-[11px] text-white/40">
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
          )}

          {form.transcriptionBackend === 'voxtral' && (
            <Field label="Mistral API Key" hint="Charged at $0.003 / min of audio">
              <input
                type="password"
                className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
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
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
                  placeholder="…"
                  value={form.speechmaticsApiKey ?? ''}
                  onChange={(e) => set('speechmaticsApiKey', e.target.value || null)}
                />
              </Field>

              <Field label="Transcription Language" hint="Pick your primary spoken language">
                <select
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm text-white outline-none focus:glass-input-focus"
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
                <p className="mt-1 text-[10px] text-white/30">
                  Mixed-language (code-switching) is not yet supported by the Speechmatics real-time
                  API — one language at a time.
                </p>
              </Field>
            </>
          )}

          {/* Language selection for Whisper and Voxtral is deferred.
              See docs/12-FUTURE_IMPROVEMENTS.md for details. */}

          {/* ── Audio Sources ──────────────────────────────────────────── */}
          <Field label="Microphone" hint="Input device for your voice">
            <select
              className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm text-white outline-none focus:glass-input-focus"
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
            <label className="flex cursor-pointer items-start gap-2.5 rounded-xl bg-white/[0.04] px-3.5 py-2.5">
              <input
                type="checkbox"
                checked={form.captureSystemAudio}
                onChange={(e) => {
                  const next = e.target.checked;
                  set('captureSystemAudio', next);
                  // Trigger the macOS permission prompt the moment the user
                  // opts in, so they don't discover it's missing only after
                  // recording has already failed.
                  if (next && screenRecordingGranted === false) {
                    invoke<boolean>('request_screen_recording_permission')
                      .then(setScreenRecordingGranted)
                      .catch(() => {});
                  }
                }}
                className="mt-0.5 h-4 w-4 cursor-pointer accent-indigo-400"
              />
              <span className="flex flex-col gap-0.5">
                <span className="text-sm text-white">Also capture what the system is playing</span>
                <span className="text-[10px] leading-snug text-white/40">
                  Records meeting participants' voices, video audio, etc. — no extra software
                  needed. macOS will request the "Screen &amp; System Audio Recording" permission on
                  first use.
                </span>
              </span>
            </label>
            {form.captureSystemAudio && screenRecordingGranted === false && (
              <div className="mt-2 rounded-xl bg-amber-500/10 px-3 py-2 text-[11px] leading-snug text-amber-200/90">
                <p className="font-medium text-amber-100">
                  Screen Recording permission required
                </p>
                <p className="mt-1 text-amber-200/80">
                  macOS hasn't granted Lumen permission to capture system audio. Open{' '}
                  <span className="font-medium">
                    System Settings → Privacy &amp; Security → Screen &amp; System Audio Recording
                  </span>
                  , enable Lumen, then quit &amp; relaunch the app.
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

          {/* ── Summaries ─────────────────────────────────────────────── */}
          <Field label="LLM Provider" hint="Used for meeting summaries">
            <select
              className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm text-white outline-none focus:glass-input-focus"
              value={form.llmProvider}
              onChange={(e) => set('llmProvider', e.target.value)}
            >
              <option value="claude">Claude (Anthropic)</option>
              <option value="ollama">Ollama (local)</option>
            </select>
          </Field>

          {form.llmProvider === 'claude' && (
            <Field label="Anthropic API Key">
              <input
                type="password"
                className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
                placeholder="sk-ant-…"
                value={form.anthropicApiKey ?? ''}
                onChange={(e) => set('anthropicApiKey', e.target.value || null)}
              />
            </Field>
          )}

          {form.llmProvider === 'ollama' && (
            <Field label="Ollama Model">
              <input
                type="text"
                className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
                placeholder="llama3.2"
                value={form.ollamaModel}
                onChange={(e) => set('ollamaModel', e.target.value)}
              />
            </Field>
          )}

          {/* ── Diarization ───────────────────────────────────────────── */}
          <Field label="HuggingFace Token" hint="Required for speaker diarization">
            <input
              type="password"
              className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
              placeholder="hf_…"
              value={form.hfToken ?? ''}
              onChange={(e) => set('hfToken', e.target.value || null)}
            />
          </Field>

          <div className="mt-2 flex justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-full px-5 py-2.5 text-sm font-medium text-white/60 transition-colors hover:text-white"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saving}
              className="rounded-full bg-gradient-to-r from-indigo-500 to-fuchsia-500 px-6 py-2.5 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl hover:shadow-indigo-500/40 active:scale-[0.98] disabled:opacity-50"
            >
              {saving ? 'Saving…' : 'Save'}
            </button>
          </div>
        </form>
      </div>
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
    // biome-ignore lint/a11y/noLabelWithoutControl: input is passed via children
    <label className="flex flex-col gap-1.5">
      <span className="flex items-baseline justify-between">
        <span className="text-xs font-medium uppercase tracking-wider text-white/60">{label}</span>
        {hint && <span className="text-[10px] text-white/30">{hint}</span>}
      </span>
      {children}
    </label>
  );
}
