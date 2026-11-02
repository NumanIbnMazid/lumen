import type { EntitlementSnapshot } from '@lumen/shared-contracts';
import { invoke } from '@tauri-apps/api/core';
import { type CSSProperties, useCallback, useEffect, useState } from 'react';
import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import type { Settings } from '../hooks/useSettings.js';
import { APP_NAME } from '../lib/brand.js';
import type { SupabaseAuthStatus } from '../lib/diagnosticsTypes.js';
import { formatPlanName, formatPlanStatus } from '../lib/planDisplay.js';
import { describeUnknownError } from '../lib/userFacingError.js';

interface Props {
  initialSettings: Settings;
  onComplete: (settings: Settings) => void | Promise<void>;
  onSignIn?: (settings: Settings) => void | Promise<void>;
}

/** Ordered steps — cloud sign-in optional; managed plans use Lumen cloud keys. */
type Step = 'welcome' | 'cloud' | 'providers' | 'ready';

export function FirstRunWizard({ initialSettings, onComplete, onSignIn }: Props) {
  const [step, setStep] = useState<Step>('welcome');
  const [draft, setDraft] = useState<Settings>(initialSettings);
  const {
    status: cloudStatus,
    loading: cloudLoading,
    refresh,
    refreshing,
  } = useCloudEntitlements();
  const personalSetup =
    !cloudStatus.apiBase &&
    !cloudStatus.managedMode &&
    !['true', '1'].includes(import.meta.env.VITE_LUMEN_MANAGED_RELEASE ?? '');
  const [authStatus, setAuthStatus] = useState<SupabaseAuthStatus | null>(null);
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [cloudBusy, setCloudBusy] = useState(false);
  const [cloudNotice, setCloudNotice] = useState<string | null>(null);
  const [cloudError, setCloudError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    void invoke<SupabaseAuthStatus>('get_supabase_auth_status')
      .then((status) => {
        if (!cancelled) setAuthStatus(status);
      })
      .catch(() => {
        if (!cancelled) {
          setAuthStatus({
            signedIn: false,
            userId: null,
            userEmail: null,
            supabaseUrlConfigured: false,
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const finishCloudSetup = useCallback(
    async (status: SupabaseAuthStatus) => {
      setCloudBusy(true);
      setCloudError(null);
      setCloudNotice('Refreshing your Lumen plan…');
      try {
        if (!status.signedIn) {
          throw new Error('Sign-in did not complete. Try again or continue local-only.');
        }
        const deviceFingerprint = await invoke<string | null>('get_install_device_id');
        if (!deviceFingerprint) {
          throw new Error('This install is still preparing its device id. Try again in a moment.');
        }
        const claim = await invoke<{
          ok: boolean;
          minutes?: number;
          aiCredits?: number;
          reason?: string;
        }>('cloud_claim_trial', { deviceFingerprint });

        if (claim.ok) {
          setCloudNotice(
            `Free trial claimed: ${claim.minutes ?? 0} minutes and ${
              claim.aiCredits ?? 0
            } AI credits.`
          );
        } else if (claim.reason === 'already_claimed') {
          setCloudNotice('Trial already claimed for this account. Refreshing your plan snapshot.');
        } else if (claim.reason === 'has_subscription') {
          setCloudNotice('Active subscription found. Refreshing your plan snapshot.');
        } else {
          throw new Error(
            claim.reason === 'device_used'
              ? 'This device has already used a free trial. Sign in with the subscribed account or continue local-only.'
              : 'Could not claim a trial. Continue local-only or try again.'
          );
        }

        await refresh({ silent: false });
        void invoke('trigger_cloud_sync_now').catch(() => {});
        setStep('ready');
      } catch (e) {
        setCloudError(describeUnknownError(e).userMessage);
      } finally {
        setCloudBusy(false);
      }
    },
    [refresh]
  );

  const signInWithEmail = useCallback(async () => {
    setCloudBusy(true);
    setCloudError(null);
    try {
      const signedIn = await invoke<SupabaseAuthStatus>('supabase_sign_in_with_password', {
        email,
        password,
      });
      setPassword('');
      setAuthStatus(signedIn);
      await finishCloudSetup(signedIn);
    } catch (e) {
      setCloudError(describeUnknownError(e).userMessage);
    } finally {
      setCloudBusy(false);
    }
  }, [email, password, finishCloudSetup]);

  const signInWithGoogle = useCallback(async () => {
    setCloudBusy(true);
    setCloudError(null);
    try {
      const signedIn = await invoke<SupabaseAuthStatus>('supabase_sign_in_with_oauth', {
        provider: 'google',
      });
      setAuthStatus(signedIn);
      await finishCloudSetup(signedIn);
    } catch (e) {
      setCloudError(describeUnknownError(e).userMessage);
    } finally {
      setCloudBusy(false);
    }
  }, [finishCloudSetup]);

  return (
    <div className="app-bg flex min-h-screen items-center justify-center px-4 py-10">
      <div className="glass-strong w-full max-w-xl rounded-3xl p-8 shadow-2xl">
        <Header step={step} />

        {step === 'welcome' && (
          <Welcome onNext={() => setStep(personalSetup ? 'providers' : 'cloud')} />
        )}

        {step === 'providers' && (
          <PersonalProvidersStep
            draft={draft}
            onChange={setDraft}
            onBack={() => setStep('welcome')}
            onNext={() => setStep('ready')}
          />
        )}

        {step === 'cloud' && (
          <CloudStep
            onBack={() => setStep('welcome')}
            onNext={() => setStep('ready')}
            authStatus={authStatus}
            busy={cloudBusy || refreshing}
            notice={cloudNotice}
            error={cloudError}
            email={email}
            password={password}
            onEmailChange={setEmail}
            onPasswordChange={setPassword}
            onSignInWithEmail={signInWithEmail}
            onSignInWithGoogle={signInWithGoogle}
            onRefreshPlan={() => {
              if (authStatus) return finishCloudSetup(authStatus);
            }}
            {...(onSignIn
              ? {
                  onOpenStandaloneSignIn: () =>
                    onSignIn({
                      ...draft,
                      firstRunComplete: true,
                    }),
                }
              : {})}
          />
        )}

        {step === 'ready' && (
          <ReadyStep
            onBack={() => setStep(personalSetup ? 'providers' : 'cloud')}
            personalSetup={personalSetup}
            cloudLoading={cloudLoading || refreshing}
            entitlement={cloudStatus.entitlement}
            snapshotUsable={cloudStatus.snapshotUsable}
            onFinish={() =>
              onComplete({
                ...draft,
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
  const stepNum = step === 'welcome' ? 1 : step === 'ready' ? 3 : 2;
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
        {APP_NAME} records on your machine. Connect your own speech provider for captions, configure
        AI when you need it, and choose whether to back up recordings. Managed accounts are optional
        when your build supports them.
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
  authStatus,
  busy,
  notice,
  error,
  email,
  password,
  onEmailChange,
  onPasswordChange,
  onSignInWithEmail,
  onSignInWithGoogle,
  onRefreshPlan,
  onOpenStandaloneSignIn,
}: {
  onBack: () => void;
  onNext: () => void;
  authStatus: SupabaseAuthStatus | null;
  busy: boolean;
  notice: string | null;
  error: string | null;
  email: string;
  password: string;
  onEmailChange: (value: string) => void;
  onPasswordChange: (value: string) => void;
  onSignInWithEmail: () => void | Promise<void>;
  onSignInWithGoogle: () => void | Promise<void>;
  onRefreshPlan: () => void | Promise<void>;
  onOpenStandaloneSignIn?: () => void | Promise<void>;
}) {
  const signInConfigured = authStatus?.supabaseUrlConfigured ?? true;
  const signedIn = authStatus?.signedIn ?? false;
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
      <div
        className="rounded-2xl border p-4"
        style={{
          borderColor: 'var(--lumen-glass-border)',
          background: 'var(--lumen-input-fill)',
        }}
      >
        {!signInConfigured ? (
          <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
            Cloud sign-in is not enabled for this build yet. Continue local-only, or ask your
            administrator to configure Supabase and the Lumen API.
          </p>
        ) : signedIn ? (
          <div className="space-y-3">
            <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
              Signed in as{' '}
              <strong style={{ color: 'var(--lumen-text-primary)' }}>
                {authStatus?.userEmail ?? 'your Lumen account'}
              </strong>
              . Claim or refresh your trial before finishing setup.
            </p>
            <button
              type="button"
              disabled={busy}
              onClick={() => void onRefreshPlan()}
              className="rounded-full px-5 py-2.5 text-sm font-semibold text-white transition-all hover:opacity-95 active:scale-[0.98] disabled:opacity-50"
              style={primaryCtaStyle}
            >
              {busy ? 'Refreshing plan…' : 'Claim trial & refresh plan'}
            </button>
          </div>
        ) : (
          <div className="space-y-4">
            <button
              type="button"
              disabled={busy}
              onClick={() => void onSignInWithGoogle()}
              className="w-full rounded-xl border px-4 py-3 text-sm font-semibold transition-colors lumen-interactive-hover disabled:opacity-50"
              style={{
                borderColor: 'var(--lumen-glass-border-strong)',
                color: 'var(--lumen-text-primary)',
                background: 'var(--lumen-glass-fill)',
              }}
            >
              {busy ? 'Waiting…' : 'Continue with Google'}
            </button>
            <div className="grid gap-3 sm:grid-cols-2">
              <input
                type="email"
                autoComplete="email"
                value={email}
                onChange={(e) => onEmailChange(e.target.value)}
                placeholder="Email"
                className="glass-input rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                style={{ color: 'var(--lumen-text-primary)' }}
              />
              <input
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(e) => onPasswordChange(e.target.value)}
                placeholder="Password"
                className="glass-input rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                style={{ color: 'var(--lumen-text-primary)' }}
              />
            </div>
            <button
              type="button"
              disabled={busy || !email.trim() || !password}
              onClick={() => void onSignInWithEmail()}
              className="w-full rounded-xl px-4 py-3 text-sm font-semibold text-white transition-all hover:opacity-95 active:scale-[0.99] disabled:opacity-40"
              style={primaryCtaStyle}
            >
              {busy ? 'Signing in…' : 'Sign in, claim trial & refresh plan'}
            </button>
            {onOpenStandaloneSignIn ? (
              <button
                type="button"
                disabled={busy}
                onClick={() => void onOpenStandaloneSignIn()}
                className="w-full text-xs font-medium underline-offset-2 hover:underline disabled:opacity-50"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                Open full sign-in page instead
              </button>
            ) : null}
          </div>
        )}
        {notice ? (
          <p className="mt-3 text-xs" style={{ color: 'var(--lumen-status-success-text)' }}>
            {notice}
          </p>
        ) : null}
        {error ? (
          <p className="mt-3 text-xs" style={{ color: 'var(--lumen-status-warn-text)' }}>
            {error}
          </p>
        ) : null}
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
          onClick={onNext}
          className="rounded-full border px-5 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            color: 'var(--lumen-text-primary)',
          }}
        >
          Stay local for now
        </button>
      </div>
    </div>
  );
}

function ReadyStep({
  onBack,
  onFinish,
  cloudLoading,
  entitlement,
  snapshotUsable,
  personalSetup,
}: {
  onBack: () => void;
  onFinish: () => void;
  cloudLoading: boolean;
  entitlement: EntitlementSnapshot | null;
  snapshotUsable: boolean;
  personalSetup: boolean;
}) {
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
          {personalSetup
            ? 'You can record without an account. Configure AI in Settings → AI & summaries and optional backups in Settings → Storage & backup.'
            : 'You can record locally anytime. Your managed plan applies when you use managed transcription and AI.'}
        </p>
      </div>
      {!personalSetup && cloudLoading ? (
        <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          Refreshing plan snapshot…
        </p>
      ) : !personalSetup && entitlement ? (
        <div
          className="rounded-2xl border p-4 text-sm"
          style={{
            borderColor: snapshotUsable
              ? 'var(--lumen-status-success-border)'
              : 'var(--lumen-status-warn-border)',
            background: snapshotUsable
              ? 'var(--lumen-status-success-bg)'
              : 'var(--lumen-status-warn-bg)',
            color: 'var(--lumen-text-secondary)',
          }}
        >
          <p className="font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
            {formatPlanName(entitlement.planSlug)} · {formatPlanStatus(entitlement.status)}
          </p>
          <p className="mt-1">
            {entitlement.minutesRemaining.toLocaleString()} minutes and{' '}
            {entitlement.aiCreditsRemaining.toLocaleString()} AI credits remaining.
          </p>
          {!snapshotUsable ? (
            <p className="mt-1" style={{ color: 'var(--lumen-status-warn-text)' }}>
              This snapshot is not usable for managed transcription yet. You can finish setup and
              refresh later in Settings → Storage & backup.
            </p>
          ) : null}
        </div>
      ) : (
        <div
          className="rounded-2xl border p-4 text-sm"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            background: 'var(--lumen-input-fill)',
            color: 'var(--lumen-text-secondary)',
          }}
        >
          {personalSetup
            ? 'Your library stays on this device. Adding a speech key enables captions; recording without a key is also supported. Backups are off until you enable them.'
            : 'Local recording selected. You can sign in later from Settings → Storage & backup.'}
        </div>
      )}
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

function PersonalProvidersStep({
  draft,
  onChange,
  onBack,
  onNext,
}: {
  draft: Settings;
  onChange: (settings: Settings) => void;
  onBack: () => void;
  onNext: () => void;
}) {
  const provider = draft.liveTranscriptionBackend ?? 'speechmatics';
  const keyField =
    provider === 'soniox'
      ? 'sonioxApiKey'
      : provider === 'elevenlabs'
        ? 'elevenlabsApiKey'
        : 'speechmaticsApiKey';
  const label =
    provider === 'soniox' ? 'Soniox' : provider === 'elevenlabs' ? 'ElevenLabs' : 'Speechmatics';
  return (
    <div className="flex flex-col gap-5" style={{ color: 'var(--lumen-text-secondary)' }}>
      <div>
        <h2 className="text-base font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          Your transcription provider
        </h2>
        <p className="mt-2 text-sm">
          Add your own API key for live captions, or continue with recording only. Audio is sent to
          the selected provider while captions run. Vendor usage is billed to your account.
        </p>
      </div>
      <label className="flex flex-col gap-2 text-sm">
        Live captions
        <select
          className="glass-input rounded-xl px-3 py-2"
          value={provider}
          onChange={(event) =>
            onChange({
              ...draft,
              liveTranscriptionBackend: event.target.value as Settings['liveTranscriptionBackend'],
            })
          }
        >
          <option value="speechmatics">Speechmatics</option>
          <option value="soniox">Soniox</option>
          <option value="elevenlabs">ElevenLabs</option>
        </select>
      </label>
      <label className="flex flex-col gap-2 text-sm">
        {label} API key (optional)
        <input
          type="password"
          autoComplete="off"
          spellCheck={false}
          className="glass-input rounded-xl px-3 py-2"
          value={draft[keyField] ?? ''}
          onChange={(event) => onChange({ ...draft, [keyField]: event.target.value || null })}
        />
      </label>
      {provider === 'speechmatics' && (
        <label className="flex flex-col gap-2 text-sm">
          Speechmatics region
          <input
            className="glass-input rounded-xl px-3 py-2"
            value={draft.speechmaticsRegion ?? ''}
            placeholder="Use the region supplied with your key"
            onChange={(event) => onChange({ ...draft, speechmaticsRegion: event.target.value })}
          />
        </label>
      )}
      <p className="text-xs">
        Keys stay in this device's local settings and are excluded from backup and sync. Batch
        re-transcription separately requires Speechmatics. AI and backup setup are available in
        Settings.
      </p>
      <div className="flex justify-between gap-2 pt-2">
        <button
          type="button"
          onClick={onBack}
          className="rounded-full px-5 py-2.5 text-sm lumen-interactive-hover"
        >
          Back
        </button>
        <button
          type="button"
          onClick={onNext}
          className="rounded-full px-6 py-2.5 text-sm font-semibold text-white"
          style={primaryCtaStyle}
        >
          {draft[keyField]?.trim() ? 'Continue with this provider' : 'Continue with recording only'}
        </button>
      </div>
    </div>
  );
}
