import { useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';
import { APP_NAME } from '../lib/brand.js';

interface Props {
  initialSettings: Settings;
  onComplete: (settings: Settings) => void;
}

type Step = 'welcome' | 'key';

export function FirstRunWizard({ initialSettings, onComplete }: Props) {
  const [step, setStep] = useState<Step>('welcome');
  const [draft, setDraft] = useState<Settings>(initialSettings);

  return (
    <div className="app-bg flex min-h-screen items-center justify-center px-4 py-10">
      <div className="glass-strong w-full max-w-xl rounded-3xl p-8 shadow-2xl">
        <Header step={step} />

        {step === 'welcome' && <Welcome onNext={() => setStep('key')} />}

        {step === 'key' && (
          <KeyStep
            apiKey={draft.speechmaticsApiKey ?? ''}
            onChange={(v) => setDraft((d) => ({ ...d, speechmaticsApiKey: v || null }))}
            onBack={() => setStep('welcome')}
            onFinish={() =>
              onComplete({
                ...draft,
                transcriptionBackend: 'speechmatics',
                firstRunComplete: true,
              })
            }
          />
        )}
      </div>
    </div>
  );
}

function Header({ step }: { step: Step }) {
  const stepNum = step === 'welcome' ? 1 : 2;
  return (
    <div className="mb-6 flex items-baseline justify-between">
      <h1 className="text-2xl font-semibold tracking-tight text-white">Set up {APP_NAME}</h1>
      <span className="text-[11px] font-medium uppercase tracking-[0.2em] text-white/40">
        Step {stepNum} of 2
      </span>
    </div>
  );
}

function Welcome({ onNext }: { onNext: () => void }) {
  return (
    <div className="flex flex-col gap-5">
      <p className="text-sm leading-relaxed text-white/70">
        {APP_NAME} uses <span className="text-white/90">Speechmatics</span> for live captions and
        speaker labels. Offline transcripts and AI recaps use the engines you configure in Settings
        (Speechmatics batch, AssemblyAI, AssemblyAI&apos;s LLM Gateway, or the bundled sidecar). Add
        your Speechmatics key below — needed for captions even if you prefer AssemblyAI for batch
        later.
      </p>
      <button
        type="button"
        onClick={onNext}
        className="self-end rounded-full bg-gradient-to-r from-indigo-500 to-fuchsia-500 px-6 py-2.5 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl active:scale-[0.98]"
      >
        Continue
      </button>
    </div>
  );
}

function KeyStep({
  apiKey,
  onChange,
  onBack,
  onFinish,
}: {
  apiKey: string;
  onChange: (v: string) => void;
  onBack: () => void;
  onFinish: () => void;
}) {
  const trimmed = apiKey.trim();
  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-base font-medium text-white">Speechmatics API key</h2>
        <p className="mt-1 text-xs text-white/45">
          Stored only on this device. Without it, recording and captions stay disabled.
        </p>
      </div>

      <label className="flex flex-col gap-1.5">
        <span className="text-xs font-medium uppercase tracking-wider text-white/60">API key</span>
        <input
          type="password"
          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm text-white placeholder-white/30 outline-none focus:glass-input-focus"
          placeholder="…"
          value={apiKey}
          onChange={(e) => onChange(e.target.value)}
        />
      </label>

      <div className="flex justify-between gap-2 pt-2">
        <button
          type="button"
          onClick={onBack}
          className="rounded-full px-5 py-2.5 text-sm font-medium text-white/60 transition-colors hover:text-white"
        >
          Back
        </button>
        <button
          type="button"
          onClick={onFinish}
          disabled={!trimmed}
          className="rounded-full bg-gradient-to-r from-indigo-500 to-fuchsia-500 px-6 py-2.5 text-sm font-semibold text-white shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-40"
        >
          Finish setup
        </button>
      </div>
    </div>
  );
}
