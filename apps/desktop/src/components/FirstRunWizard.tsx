import { type CSSProperties, useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';
import { APP_NAME } from '../lib/brand.js';

interface Props {
  initialSettings: Settings;
  onComplete: (settings: Settings) => void | Promise<void>;
  onSignIn?: (settings: Settings) => void | Promise<void>;
}

/** Ordered steps — cloud sign-in optional; managed plans use Lumen cloud keys. */
type Step = 'welcome' | 'cloud' | 'ready';

export function FirstRunWizard({ initialSettings, onComplete, onSignIn }: Props) {
  const [step, setStep] = useState<Step>('welcome');
  const [draft, _setDraft] = useState<Settings>(initialSettings);

  return (
    <div className="app-bg flex min-h-screen items-center justify-center px-4 py-10">
      <div className="glass-strong w-full max-w-xl rounded-3xl p-8 shadow-2xl">
        <Header step={step} />

        {step === 'welcome' && <Welcome onNext={() => setStep('cloud')} />}

        {step === 'cloud' && (
          <CloudStep
            onBack={() => setStep('welcome')}
            onNext={() => setStep('ready')}
            {...(onSignIn
              ? {
                  onSignIn: () =>
                    onSignIn({
                      ...draft,
                      transcriptionBackend: 'speechmatics',
                      firstRunComplete: true,
                    }),
                }
              : {})}
          />
        )}

        {step === 'ready' && (
          <ReadyStep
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
        {APP_NAME} records meetings on your machine with optional cloud sync and managed AI
        transcription when you sign in with a Lumen plan. Next you can choose cloud sync; then
        finish setup.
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
function CloudStep({
  onBack,
  onNext,
  onSignIn,
}: {
  onBack: () => void;
  onNext: () => void;
  onSignIn?: () => void | Promise<void>;
}) {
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
            Sign in now
          </strong>{' '}
          — connect your Lumen account, refresh your plan snapshot, and use managed transcription
          without pasting vendor API keys.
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
          className="rounded-full border px-5 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            color: 'var(--lumen-text-primary)',
          }}
        >
          Stay local for now
        </button>
        {onSignIn ? (
          <button
            type="button"
            onClick={() => void onSignIn()}
            className="rounded-full px-6 py-2.5 text-sm font-semibold text-white transition-all hover:opacity-95 active:scale-[0.98]"
            style={primaryCtaStyle}
          >
            Sign in now
          </button>
        ) : null}
      </div>
    </div>
  );
}

function ReadyStep({ onBack, onFinish }: { onBack: () => void; onFinish: () => void }) {
  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-base font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          You&apos;re ready
        </h2>
        <p
          className="mt-2 text-sm leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Sign in under Settings → Cloud & sync to use your Lumen plan (managed transcription and
          AI). You can record locally anytime; live captions require sign-in when{' '}
          <code className="text-xs">LUMEN_API_URL</code> is configured.
        </p>
      </div>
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
          className="rounded-full px-6 py-2.5 text-sm font-semibold text-white transition-all hover:opacity-95 active:scale-[0.98]"
          style={primaryCtaStyle}
        >
          Finish setup
        </button>
      </div>
    </div>
  );
}
