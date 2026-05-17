import { invoke } from '@tauri-apps/api/core';
import { type CSSProperties, useCallback, useEffect, useState } from 'react';
import { Link, useNavigate } from 'react-router-dom';

import { recordClientError } from '../lib/clientErrorBuffer.js';
import type { SupabaseAuthStatus } from '../lib/diagnosticsTypes.js';
import { describeUnknownError } from '../lib/userFacingError.js';

const primaryCtaStyle: CSSProperties = {
  background:
    'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
  boxShadow: '0 10px 28px -12px var(--lumen-accent-glow)',
};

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
  const anyBusy = busy || googleOauthBusy;

  const reportAuthUiError = useCallback((reason: unknown) => {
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
    if (busy || googleOauthBusy) return;
    setErr(null);
    setGoogleOauthBusy(true);
    try {
      const signedIn = await invoke<SupabaseAuthStatus>('supabase_sign_in_with_oauth', {
        provider: 'google',
      });
      setStatus(signedIn);
      void invoke('trigger_cloud_sync_now').catch(() => {});
      navigate('/', { replace: true });
    } catch (e) {
      reportAuthUiError(e);
    } finally {
      setGoogleOauthBusy(false);
    }
  }, [busy, googleOauthBusy, navigate, reportAuthUiError]);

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
      <div
        className="mx-auto flex min-h-[40vh] max-w-lg items-center justify-center px-6 py-16 text-sm"
        style={{ color: 'var(--lumen-text-muted)' }}
      >
        <span className="lumen-spinner mr-2" aria-hidden />
        Loading…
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
      <div className="mx-auto max-w-lg space-y-8 px-6 py-10">
        <div className="text-center space-y-2">
          <div
            className="mx-auto flex h-14 w-14 items-center justify-center rounded-2xl text-2xl font-semibold shadow-md"
            style={{
              background:
                'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-to))',
              color: 'var(--lumen-text-primary)',
              boxShadow: '0 12px 32px -14px var(--lumen-accent-glow)',
            }}
            aria-hidden
          >
            ✓
          </div>
          <h1
            className="text-2xl font-semibold tracking-tight"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            You are signed in
          </h1>
          <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
            Your library can sync when you are online. You can fine‑tune your profile under Account.
          </p>
        </div>
        <div className="glass rounded-2xl p-6 space-y-4">
          {status.userEmail ? (
            <p className="text-sm" style={{ color: 'var(--lumen-text-primary)' }}>
              <span
                className="text-xs font-medium uppercase tracking-wider"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Email
              </span>
              <br />
              <span className="break-all">{status.userEmail}</span>
            </p>
          ) : null}
          {status.userId ? (
            <p className="text-sm" style={{ color: 'var(--lumen-text-primary)' }}>
              <span
                className="text-xs font-medium uppercase tracking-wider"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Account id
              </span>
              <br />
              <span
                className="font-mono text-xs break-all"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                {status.userId}
              </span>
            </p>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Link
              to="/account"
              className="inline-flex flex-1 min-w-[8rem] items-center justify-center rounded-xl border px-4 py-2.5 text-sm font-medium lumen-interactive-hover"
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
              className="inline-flex flex-1 min-w-[8rem] items-center justify-center rounded-xl border px-4 py-2.5 text-sm font-medium lumen-interactive-hover disabled:opacity-50"
              style={{
                borderColor: 'var(--lumen-glass-border)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              {busy ? 'Signing out…' : 'Sign out'}
            </button>
          </div>
          {err ? (
            <div className="space-y-1.5 text-sm">
              <p style={{ color: 'var(--lumen-status-live-text)' }}>{err}</p>
              <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
                For technical detail when reporting an issue, use Help → Diagnostics → Copy
                diagnostic report.
              </p>
            </div>
          ) : null}
        </div>
        <div className="flex flex-col gap-3 sm:flex-row sm:justify-between sm:items-center">
          <Link
            to="/"
            className="text-center text-sm font-medium underline-offset-2 hover:underline sm:text-left"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            ← Home
          </Link>
        </div>
      </div>
    );
  }

  return (
    <div className="mx-auto flex max-w-lg flex-col gap-10 px-6 py-10">
      <div className="text-center space-y-3">
        <h1
          className="text-3xl font-semibold tracking-tight"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Welcome back
        </h1>
        <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
          Sign in to sync your library with the cloud when you are online. You need an active
          account from your organization.
        </p>
      </div>

      <div
        className="glass rounded-2xl p-7 space-y-6 shadow-lg"
        style={{ boxShadow: '0 24px 60px -32px var(--lumen-glass-shadow-strong)' }}
      >
        <div className="flex flex-col gap-3">
          <button
            type="button"
            disabled={anyBusy}
            onClick={() => void onGoogleSignIn()}
            className="rounded-xl border px-4 py-3.5 text-sm font-semibold transition-colors lumen-interactive-hover disabled:cursor-not-allowed disabled:opacity-50"
            style={{
              borderColor: 'var(--lumen-glass-border-strong)',
              color: 'var(--lumen-text-primary)',
              background: 'var(--lumen-input-fill)',
            }}
          >
            {googleOauthBusy ? 'Opening browser…' : 'Continue with Google'}
          </button>
        </div>

        <div className="relative py-0.5">
          <div
            className="absolute inset-x-0 top-1/2 h-px"
            style={{ background: 'var(--lumen-glass-border)' }}
          />
          <span
            className="relative mx-auto block w-fit px-3 text-[11px] font-semibold uppercase tracking-wider"
            style={{
              color: 'var(--lumen-text-muted)',
              background: 'var(--lumen-glass-fill)',
            }}
          >
            or use email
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
              We will email you a secure link to set a new password. Use the same email you sign in
              with.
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
          <div className="space-y-1.5 text-sm">
            <p style={{ color: 'var(--lumen-status-live-text)' }}>{err}</p>
            <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
              For technical detail when reporting an issue, use Help → Diagnostics → Copy diagnostic
              report.
            </p>
          </div>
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
          {busy ? 'Signing in…' : 'Sign in'}
        </button>
      </div>

      <Link
        to="/"
        className="text-center text-sm font-medium underline-offset-2 hover:underline"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        ← Back to home
      </Link>
    </div>
  );
}
