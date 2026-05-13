import { type CSSProperties, useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';
import { APP_NAME } from '../lib/brand.js';

interface Props {
  initialSettings: Settings;
  onComplete: (settings: Settings) => void;
}

/** Ordered steps (brief 0014 §A.4 — cloud choice before transcription key entry). */
type Step = 'welcome' | 'cloud' | 'speechmatics';

export function FirstRunWizard({ initialSettings, onComplete }: Props) {
  const [step, setStep] = useState<Step>('welcome');
  const [draft, setDraft] = useState<Settings>(initialSettings);

  return (
    <div className="app-bg flex min-h-screen items-center justify-center px-4 py-10">
      <div className="glass-strong w-full max-w-xl rounded-3xl p-8 shadow-2xl">
        <Header step={step} />

        {step === 'welcome' && <Welcome onNext={() => setStep('cloud')} />}

        {step === 'cloud' && (
          <CloudStep onBack={() => setStep('welcome')} onNext={() => setStep('speechmatics')} />
        )}

        {step === 'speechmatics' && (
          <SpeechmaticsKeyStep
            apiKey={draft.speechmaticsApiKey ?? ''}
            onChange={(v) => setDraft((d) => ({ ...d, speechmaticsApiKey: v || null }))}
            onBack={() => setStep('cloud')}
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
  const stepNum = step === 'welcome' ? 1 : step === 'cloud' ? 2 : 3;
  return (
    <div className="mb-6 flex items-baseline justify-between gap-4">
      <h1
        className="text-2xl font-semibold tracking-tight"
        style={{ color: 'var(--lumen-text-primary)' }}
      >
        Set up {APP_NAME}
      </h1>
      <span
        className="shrink-0 text-[11px] font-medium uppercase tracking-[0.2em]"
        style={{ color: 'var(--lumen-text-muted)' }}
      >
        Step {stepNum} of 3
      </span>
    </div>
  );
}

const primaryCtaStyle: CSSProperties = {
  background:
    'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
  boxShadow: '0 10px 28px -12px var(--lumen-accent-glow)',
};

function Welcome({ onNext }: { onNext: () => void }) {
  return (
    <div className="flex flex-col gap-5">
      <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
        {APP_NAME} uses <span style={{ color: 'var(--lumen-text-primary)' }}>Speechmatics</span> for
        live captions, speaker labels, and offline batch transcription. Session recaps use{' '}
        <span style={{ color: 'var(--lumen-text-primary)' }}>AssemblyAI</span>&apos;s LLM Gateway —
        add that API key in Settings after setup. Next is optional cloud sync; then your
        Speechmatics key.
      </p>
      <button
        type="button"
        onClick={onNext}
        className="self-end rounded-full px-6 py-2.5 text-sm font-semibold text-white transition-all hover:opacity-95 active:scale-[0.98]"
        style={primaryCtaStyle}
      >
        Continue
      </button>
    </div>
  );
}

/** Brief 0014 §A.4 — local-first; cloud is optional after deploy enables it and you sign in. */
function CloudStep({ onBack, onNext }: { onBack: () => void; onNext: () => void }) {
  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-base font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          Cloud library (optional)
        </h2>
        <p className="mt-1 text-xs leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
          Stay fully local, or sync across devices once your organization turns on cloud access and
          you sign in from{' '}
          <strong className="font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
            Account
          </strong>{' '}
          (sidebar). Nothing uploads until you are signed in and online.
        </p>
      </div>
      <ul
        className="list-disc space-y-1.5 pl-5 text-xs leading-relaxed"
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        <li>
          <strong className="font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
            Local only
          </strong>{' '}
          — skip cloud for now; your sessions stay on this device.
        </li>
        <li>
          <strong className="font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
            Cloud later
          </strong>{' '}
          — open Account and sign in when your administrator has enabled sync for your build.
        </li>
      </ul>
      <div className="flex justify-between gap-2 pt-2">
        <button
          type="button"
          onClick={onBack}
          className="rounded-full px-5 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          Back
        </button>
        <button
          type="button"
          onClick={onNext}
          className="rounded-full px-6 py-2.5 text-sm font-semibold text-white transition-all hover:opacity-95 active:scale-[0.98]"
          style={primaryCtaStyle}
        >
          Continue
        </button>
      </div>
    </div>
  );
}

function SpeechmaticsKeyStep({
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
        <h2 className="text-base font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          Speechmatics API key
        </h2>
        <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          Stored only on this device. Without it, recording and captions stay disabled.
        </p>
      </div>

      <label className="flex flex-col gap-1.5">
        <span
          className="text-xs font-medium uppercase tracking-wider"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          API key
        </span>
        <input
          type="password"
          className="glass-input w-full rounded-xl px-3.5 py-2.5 font-mono text-sm outline-none focus:glass-input-focus placeholder:opacity-40"
          style={{
            color: 'var(--lumen-text-primary)',
            caretColor: 'var(--lumen-input-border-focus)',
          }}
          placeholder="…"
          value={apiKey}
          onChange={(e) => onChange(e.target.value)}
        />
      </label>

      <div className="flex justify-between gap-2 pt-2">
        <button
          type="button"
          onClick={onBack}
          className="rounded-full px-5 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          Back
        </button>
        <button
          type="button"
          onClick={onFinish}
          disabled={!trimmed}
          className="rounded-full px-6 py-2.5 text-sm font-semibold text-white transition-all hover:opacity-95 active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-40"
          style={primaryCtaStyle}
        >
          Finish setup
        </button>
      </div>
    </div>
  );
}
