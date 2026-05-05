import { useCallback, useEffect, useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';

interface Props {
  initial: Settings;
  saving: boolean;
  onSave: (s: Settings) => void;
  onClose: () => void;
}

export function SettingsModal({ initial, saving, onSave, onClose }: Props) {
  const [form, setForm] = useState<Settings>(initial);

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
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60">
      <div className="w-full max-w-md rounded-xl bg-neutral-800 p-6 shadow-2xl">
        <h2 className="mb-4 text-lg font-semibold text-white">Settings</h2>

        <form onSubmit={handleSubmit} className="flex flex-col gap-4">
          <label className="flex flex-col gap-1 text-sm text-white/70">
            LLM Provider
            <select
              className="rounded bg-neutral-700 px-3 py-2 text-white"
              value={form.llmProvider}
              onChange={(e) => set('llmProvider', e.target.value)}
            >
              <option value="claude">Claude (Anthropic)</option>
              <option value="ollama">Ollama (local)</option>
            </select>
          </label>

          {form.llmProvider === 'claude' && (
            <label className="flex flex-col gap-1 text-sm text-white/70">
              Anthropic API Key
              <input
                type="password"
                className="rounded bg-neutral-700 px-3 py-2 font-mono text-white"
                placeholder="sk-ant-…"
                value={form.anthropicApiKey ?? ''}
                onChange={(e) => set('anthropicApiKey', e.target.value || null)}
              />
            </label>
          )}

          {form.llmProvider === 'ollama' && (
            <label className="flex flex-col gap-1 text-sm text-white/70">
              Ollama Model
              <input
                type="text"
                className="rounded bg-neutral-700 px-3 py-2 font-mono text-white"
                placeholder="llama3.2"
                value={form.ollamaModel}
                onChange={(e) => set('ollamaModel', e.target.value)}
              />
            </label>
          )}

          <label className="flex flex-col gap-1 text-sm text-white/70">
            HuggingFace Token (for speaker diarization)
            <input
              type="password"
              className="rounded bg-neutral-700 px-3 py-2 font-mono text-white"
              placeholder="hf_…"
              value={form.hfToken ?? ''}
              onChange={(e) => set('hfToken', e.target.value || null)}
            />
          </label>

          <div className="mt-2 flex justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded px-4 py-2 text-sm text-white/60 hover:text-white"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saving}
              className="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              {saving ? 'Saving…' : 'Save'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
