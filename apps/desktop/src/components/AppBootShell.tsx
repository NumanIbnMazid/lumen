import { useEffect, useState } from 'react';

import type { UserFacingError } from '../lib/userFacingError.js';
import { ErrorNotice } from './ErrorNotice.js';
import { LumenMark } from './LumenMark.js';

const STEPS = ['Loading your preferences…', 'Preparing your workspace…', 'Almost ready…'] as const;

/** Full-screen startup shell — shown while settings hydrate or before React replaces `#boot-loader`. */
export function AppBootShell({
  error,
  onRetry,
}: { error?: UserFacingError | null; onRetry?: () => void }) {
  const theme = document.documentElement.dataset.theme;
  const isLight = theme === 'daybreak';
  const [step, setStep] = useState(0);

  useEffect(() => {
    if (error) return;
    const id = window.setInterval(() => {
      setStep((s) => (s + 1) % STEPS.length);
    }, 2200);
    return () => window.clearInterval(id);
  }, [error]);

  if (error) {
    return (
      <div
        className="flex min-h-screen items-center justify-center px-6"
        style={{ background: 'var(--lumen-bg-deep)', color: 'var(--lumen-text-primary)' }}
      >
        <div className="w-full max-w-xl">
          <ErrorNotice
            key={error.reference}
            error={error}
            title="Lumen could not load your settings"
            onRetry={onRetry}
            retryLabel="Retry loading settings"
          />
        </div>
      </div>
    );
  }

  return (
    <div
      className="relative flex min-h-screen flex-col items-center justify-center overflow-hidden px-6"
      style={{
        background: 'var(--lumen-bg-deep, #07070b)',
        color: 'var(--lumen-text-primary, rgba(255,255,255,0.92))',
      }}
      aria-busy="true"
      aria-label="Loading Lumen"
    >
      <div
        className="pointer-events-none absolute inset-0"
        aria-hidden
        style={{
          background: isLight
            ? 'radial-gradient(ellipse 80% 60% at 50% -10%, var(--lumen-bg-aura-1, rgba(99,102,241,0.12)), transparent 70%), radial-gradient(ellipse 60% 50% at 100% 100%, var(--lumen-bg-aura-2, rgba(168,85,247,0.08)), transparent 65%)'
            : 'radial-gradient(ellipse 80% 60% at 50% -10%, var(--lumen-bg-aura-1, rgba(99,102,241,0.18)), transparent 70%), radial-gradient(ellipse 60% 50% at 100% 100%, var(--lumen-bg-aura-2, rgba(168,85,247,0.12)), transparent 65%)',
        }}
      />

      <div
        className="relative flex w-full max-w-sm flex-col items-center gap-7 rounded-2xl px-10 py-9 text-center glass"
        style={{
          borderColor: 'var(--lumen-glass-border-strong)',
          boxShadow: 'var(--lumen-glass-shadow-strong)',
        }}
      >
        <div className="boot-logo-pulse">
          <LumenMark size="lg" />
        </div>

        <div className="flex w-full flex-col items-center space-y-2 text-center">
          <p
            className="text-lg font-semibold tracking-tight"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            Lumen
          </p>
          <p
            key={step}
            className="boot-step-fade text-sm"
            style={{ color: 'var(--lumen-text-secondary)' }}
            aria-live="polite"
          >
            {STEPS[step]}
          </p>
        </div>

        <div className="w-full space-y-3">
          <div
            className="h-1.5 w-full overflow-hidden rounded-full"
            style={{ background: 'var(--lumen-input-fill)' }}
          >
            <div className="boot-progress-bar h-full rounded-full" />
          </div>
          <div className="flex items-center justify-center gap-2">
            <span
              className="lumen-spinner !h-4 !w-4 !border-2"
              role="status"
              aria-label="Loading"
            />
            <span className="text-xs font-medium" style={{ color: 'var(--lumen-text-muted)' }}>
              Starting app
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}
