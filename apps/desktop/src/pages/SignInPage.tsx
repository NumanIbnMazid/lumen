import { invoke } from '@tauri-apps/api/core';
import { type CSSProperties, useCallback, useEffect, useRef, useState } from 'react';
import { Link, useNavigate } from 'react-router-dom';

import { LumenMark } from '../components/LumenMark.js';
import { GoogleLogo } from '../components/icons/GoogleLogo.js';
import { recordClientError } from '../lib/clientErrorBuffer.js';
import type { SupabaseAuthStatus } from '../lib/diagnosticsTypes.js';
import { describeUnknownError, isOAuthFlowSupersededError } from '../lib/userFacingError.js';

const primaryCtaStyle: CSSProperties = {
  background:
    'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
  boxShadow: '0 10px 28px -12px var(--lumen-accent-glow)',
};

/**
 * Privacy assurance chips (research: the #1 trust element for a privacy-first
 * recorder — surface what's collected / kept local before asking to sign in).
 * Lumen's real differentiator: recordings + acoustic identity stay on-device.
 */
function PrivacyAssurance() {
  const items = [
    {
      icon: 'M12 2 4 5v6c0 5 3.4 8.3 8 9 4.6-.7 8-4 8-9V5l-8-3z',
      label: 'Recordings stay on this device',
    },
    {
      icon: 'M12 3a4 4 0 0 0-4 4v3a4 4 0 0 0 8 0V7a4 4 0 0 0-4-4zM6 11a6 6 0 0 0 12 0h-1.5a4.5 4.5 0 0 1-9 0H6z',
      label: 'On-device speaker ID',
    },
    {
      icon: 'M12 2 4 5v6c0 5 3.4 8.3 8 9 4.6-.7 8-4 8-9V5l-8-3zm-1 13-3-3 1.4-1.4L11 12.2l4.6-4.6L17 9l-6 6z',
      label: 'Never trained on your data',
    },
  ];
  return (
    <ul className="flex flex-wrap gap-2" aria-label="Privacy assurances">
      {items.map((it) => (
        <li
          key={it.label}
          className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-medium"
          style={{
            background: 'var(--lumen-glass-fill-strong)',
            border: '1px solid var(--lumen-glass-border)',
            color: 'var(--lumen-text-secondary)',
          }}
        >
          <svg
            viewBox="0 0 24 24"
            fill="currentColor"
            className="h-3.5 w-3.5 shrink-0"
            style={{ color: 'var(--lumen-status-success-text)' }}
            aria-hidden="true"
          >
            <path d={it.icon} />
          </svg>
          {it.label}
        </li>
      ))}
    </ul>
  );
}

function SignInHero() {
  return (
    <div
      className="hidden lg:flex lg:w-[42%] lg:flex-col lg:justify-between lg:border-r lg:p-10 xl:p-12"
      style={{ borderColor: 'var(--lumen-glass-border)' }}
    >
      <div className="flex items-center gap-3">
        <LumenMark size="md" />
        <span
          className="text-base font-semibold tracking-tight"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Lumen
        </span>
      </div>
      <div className="space-y-5 max-w-sm">
        <h2
          className="text-3xl font-semibold tracking-tight leading-tight"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Your meetings, synced and secure
        </h2>
        <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Sign in once to back up transcripts, recaps, and notes to the cloud. Audio stays on your
          device - only text syncs when you are online.
        </p>
        <ul className="space-y-2 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          <li className="flex gap-2">
            <span style={{ color: 'var(--lumen-status-success-text)' }} aria-hidden>
              ✓
            </span>
            Access your library on every device
          </li>
        </ul>
      </div>
      <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
        Organization account required
      </p>
    </div>
  );
}

/**
 * Standalone sign-in for cloud library sync. Admin supplies backend configuration; users only
 * choose Google or email/password (Apple sign-in may return in a future release).
 */
export function SignInPage() {
  const navigate = useNavigate();
  const [status, setStatus] = useState<SupabaseAuthStatus | undefined>(undefined);
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [busy, setBusy] = useState(false);
  const [googleOauthBusy, setGoogleOauthBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [showForgot, setShowForgot] = useState(false);
  const [resetBusy, setResetBusy] = useState(false);
  const [resetOk, setResetOk] = useState<string | null>(null);
  const oauthAttemptRef = useRef(0);
  const anyBusy = busy || googleOauthBusy;

  const reportAuthUiError = useCallback((reason: unknown) => {
    if (isOAuthFlowSupersededError(reason)) return;
    const line = reason instanceof Error ? `${reason.name}: ${reason.message}` : String(reason);
    recordClientError(line);
    setErr(describeUnknownError(reason).userMessage);
  }, []);

  const load = useCallback(async () => {
    try {
      const s = await invoke<SupabaseAuthStatus>('get_supabase_auth_status');
      setStatus(s);
    } catch {
      setStatus({ signedIn: false, userId: null, userEmail: null, supabaseUrlConfigured: false });
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const onSignIn = useCallback(async () => {
    setErr(null);
    setBusy(true);
    try {
      const signedIn = await invoke<SupabaseAuthStatus>('supabase_sign_in_with_password', {
        email,
        password,
      });
      setPassword('');
      setStatus(signedIn);
      void invoke('trigger_cloud_sync_now').catch(() => {});
      navigate('/', { replace: true });
    } catch (e) {
      reportAuthUiError(e);
    } finally {
      setBusy(false);
    }
  }, [email, password, navigate, reportAuthUiError]);

  const onGoogleSignIn = useCallback(async () => {
    if (busy) return;
    const attempt = oauthAttemptRef.current + 1;
    oauthAttemptRef.current = attempt;
    setErr(null);
    setGoogleOauthBusy(true);
    try {
      const signedIn = await invoke<SupabaseAuthStatus>('supabase_sign_in_with_oauth', {
        provider: 'google',
      });
      if (attempt !== oauthAttemptRef.current) return;
      setStatus(signedIn);
      void invoke('trigger_cloud_sync_now').catch(() => {});
      navigate('/', { replace: true });
    } catch (e) {
      if (attempt !== oauthAttemptRef.current) return;
      reportAuthUiError(e);
    } finally {
      if (attempt === oauthAttemptRef.current) setGoogleOauthBusy(false);
    }
  }, [busy, navigate, reportAuthUiError]);

  const onSignOut = useCallback(async () => {
    setErr(null);
    setBusy(true);
    try {
      await invoke('supabase_sign_out');
      await load();
    } catch (e) {
      reportAuthUiError(e);
    } finally {
      setBusy(false);
    }
  }, [load, reportAuthUiError]);

  const onForgotSubmit = useCallback(async () => {
    setErr(null);
    setResetOk(null);
    setResetBusy(true);
    try {
      await invoke('supabase_request_password_reset', { email: email.trim() });
      setResetOk('If that address has an account, check your inbox for a reset link.');
      setShowForgot(false);
    } catch (e) {
      reportAuthUiError(e);
    } finally {
      setResetBusy(false);
    }
  }, [email, reportAuthUiError]);

  if (status === undefined) {
    return (
      <div className="flex min-h-[70vh] items-center justify-center px-6">
        <div
          className="flex items-center gap-3 text-sm"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          <span className="lumen-spinner !h-5 !w-5 !border-2" aria-hidden />
          Loading sign-in…
        </div>
      </div>
    );
  }

  if (!status.supabaseUrlConfigured) {
    return (
      <div className="mx-auto max-w-lg space-y-4 px-6 py-12">
        <h1 className="text-xl font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Sign in
        </h1>
        <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Account sign-in is not enabled for this app build. Your administrator can turn on cloud
          access for your organization.
        </p>
        <Link
          to="/"
          className="inline-block text-sm font-medium underline-offset-2 hover:underline"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          ← Back to home
        </Link>
      </div>
    );
  }

  if (status.signedIn) {
    return (
      <div className="mx-auto flex min-h-[70vh] max-w-md flex-col justify-center px-6 py-10">
        <div className="glass rounded-2xl p-8 text-center space-y-5">
          <div
            className="mx-auto flex h-14 w-14 items-center justify-center rounded-2xl text-2xl font-semibold"
            style={{ ...primaryCtaStyle, color: '#fff' }}
          >
            ✓
          </div>
          <div className="space-y-2">
            <h1
              className="text-2xl font-semibold tracking-tight"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              You’re signed in
            </h1>
            <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
              {status.userEmail ?? 'Your cloud account is connected.'}
            </p>
          </div>
          <div className="flex flex-col gap-2 sm:flex-row">
            <Link
              to="/account"
              className="inline-flex flex-1 items-center justify-center rounded-xl border px-4 py-2.5 text-sm font-medium lumen-interactive-hover"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              Profile &amp; security
            </Link>
            <button
              type="button"
              disabled={busy}
              onClick={() => void onSignOut()}
              className="inline-flex flex-1 items-center justify-center rounded-xl border px-4 py-2.5 text-sm font-medium lumen-interactive-hover disabled:opacity-50"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              {busy ? 'Signing out…' : 'Sign out'}
            </button>
          </div>
          {err ? (
            <p className="text-sm" style={{ color: 'var(--lumen-status-live-text)' }}>
              {err}
            </p>
          ) : null}
        </div>
        <Link
          to="/"
          className="mt-6 text-center text-sm font-medium underline-offset-2 hover:underline"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          ← Home
        </Link>
      </div>
    );
  }

  return (
    <div
      className="mx-auto flex min-h-[80vh] max-w-5xl overflow-hidden rounded-none lg:my-6 lg:min-h-[72vh] lg:rounded-3xl lg:border glass"
      style={{ borderColor: 'var(--lumen-glass-border)' }}
    >
      <SignInHero />

      <div className="flex flex-1 flex-col justify-center px-6 py-10 sm:px-10 lg:px-12">
        <div className="mx-auto w-full max-w-md space-y-8">
          <div className="space-y-3 text-center lg:text-left">
            <div className="mx-auto flex items-center justify-center gap-2 lg:mx-0 lg:justify-start">
              <LumenMark size="sm" />
              <span
                className="text-sm font-semibold"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                Cloud sign-in
              </span>
            </div>
            <h1
              className="text-2xl font-semibold tracking-tight sm:text-3xl"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              Welcome back
            </h1>
            <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
              Use your organization account to sync your library. Stuck in the wrong browser? Click
              Google again - Lumen will start a fresh sign-in.
            </p>
          </div>

          <PrivacyAssurance />

          <div className="space-y-5">
            <button
              type="button"
              disabled={busy}
              onClick={() => void onGoogleSignIn()}
              className="flex w-full items-center justify-center gap-3 rounded-xl border px-4 py-3.5 text-sm font-semibold transition-colors lumen-interactive-hover disabled:cursor-not-allowed disabled:opacity-50"
              style={{
                borderColor: 'var(--lumen-glass-border-strong)',
                color: 'var(--lumen-text-primary)',
                background: 'var(--lumen-input-fill)',
              }}
            >
              <GoogleLogo className="h-5 w-5 shrink-0" />
              {googleOauthBusy ? 'Waiting for browser…' : 'Continue with Google'}
            </button>

            <div className="relative py-0.5">
              <div
                className="absolute inset-x-0 top-1/2 h-px"
                style={{ background: 'var(--lumen-glass-border)' }}
              />
              <span
                className="relative mx-auto block w-fit px-3 text-[11px] font-semibold uppercase tracking-wider"
                style={{ color: 'var(--lumen-text-muted)', background: 'var(--lumen-glass-fill)' }}
              >
                or email
              </span>
            </div>

            <div className="space-y-4">
              <label className="flex flex-col gap-1.5">
                <span
                  className="text-xs font-medium uppercase tracking-wider"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  Email
                </span>
                <input
                  type="email"
                  autoComplete="email"
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                />
              </label>
              <label className="flex flex-col gap-1.5">
                <span
                  className="text-xs font-medium uppercase tracking-wider"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  Password
                </span>
                <input
                  type="password"
                  autoComplete="current-password"
                  className="glass-input w-full rounded-xl px-3.5 py-2.5 text-sm outline-none focus:glass-input-focus"
                  style={{ color: 'var(--lumen-text-primary)' }}
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                />
              </label>
              <div className="flex justify-end">
                <button
                  type="button"
                  className="text-xs font-medium underline-offset-2 hover:underline"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                  onClick={() => {
                    setShowForgot((v) => !v);
                    setErr(null);
                    setResetOk(null);
                  }}
                >
                  Forgot password?
                </button>
              </div>
            </div>

            {showForgot ? (
              <div
                className="rounded-xl border px-4 py-3 text-sm space-y-3"
                style={{
                  borderColor: 'var(--lumen-glass-border)',
                  backgroundColor: 'var(--lumen-input-fill)',
                }}
              >
                <p style={{ color: 'var(--lumen-text-secondary)' }}>
                  We will email you a secure link to set a new password.
                </p>
                <button
                  type="button"
                  disabled={resetBusy || !email.trim()}
                  onClick={() => void onForgotSubmit()}
                  className="w-full rounded-xl border px-3 py-2 text-sm font-medium lumen-interactive-hover disabled:opacity-40"
                  style={{
                    borderColor: 'var(--lumen-glass-border)',
                    color: 'var(--lumen-text-primary)',
                  }}
                >
                  {resetBusy ? 'Sending…' : 'Send reset link'}
                </button>
              </div>
            ) : null}

            {err ? (
              <p
                className="text-sm rounded-xl border px-3 py-2"
                style={{
                  color: 'var(--lumen-status-warn-text)',
                  borderColor: 'var(--lumen-status-warn-border)',
                  background: 'var(--lumen-status-warn-bg)',
                }}
              >
                {err}
              </p>
            ) : null}
            {resetOk ? (
              <p className="text-sm" style={{ color: 'var(--lumen-status-success-text)' }}>
                {resetOk}
              </p>
            ) : null}

            <button
              type="button"
              disabled={anyBusy || !email.trim() || !password}
              onClick={() => void onSignIn()}
              className="w-full rounded-xl px-4 py-3.5 text-sm font-semibold text-white transition-all hover:opacity-95 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-40"
              style={primaryCtaStyle}
            >
              {busy ? 'Signing in…' : 'Sign in with email'}
            </button>
          </div>

          <Link
            to="/"
            className="block text-center text-sm font-medium underline-offset-2 hover:underline lg:text-left"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            ← Back to home
          </Link>
        </div>
      </div>
    </div>
  );
}
