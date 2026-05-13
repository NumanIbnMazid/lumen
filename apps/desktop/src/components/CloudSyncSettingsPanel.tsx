import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Link } from 'react-router-dom';

import type { DiagnosticInfo, SupabaseAuthStatus } from '../lib/diagnosticsTypes.js';

function Spinner({ className }: { className?: string }) {
  return <span className={['lumen-spinner', className].filter(Boolean).join(' ')} aria-hidden />;
}

type Reachability = 'unknown' | 'ok' | 'warn' | 'error';

function remoteReachability(info: DiagnosticInfo | null): Reachability {
  if (!info) return 'unknown';
  const c = info.cloudSync;
  if (!c.urlConfigured) return 'warn';
  if (!c.authTokenConfigured) return 'error';
  if (c.lastRemotePingSucceeded === true) return 'ok';
  if (c.lastRemotePingSucceeded === false) return 'error';
  return 'warn';
}

function ReachabilityDot({ state }: { state: Reachability }) {
  const color =
    state === 'ok'
      ? 'var(--lumen-status-success-text)'
      : state === 'warn'
        ? 'var(--lumen-status-warn-text)'
        : state === 'error'
          ? 'var(--lumen-status-live-text)'
          : 'var(--lumen-text-muted)';
  return (
    <span
      className="inline-block h-2.5 w-2.5 shrink-0 rounded-full ring-2"
      style={{
        backgroundColor: color,
        boxShadow: '0 0 0 2px var(--lumen-glass-fill-strong)',
      }}
      title={
        state === 'ok'
          ? 'Cloud database responded recently'
          : state === 'warn'
            ? 'Waiting for first check, or sign-in needed'
            : state === 'error'
              ? 'Cannot reach cloud database'
              : 'Loading status'
      }
      aria-hidden
    />
  );
}

/**
 * Settings tab: cloud library sync status, remote reachability, and sign-in shortcuts.
 */
export function CloudSyncSettingsPanel() {
  const [auth, setAuth] = useState<SupabaseAuthStatus | undefined>(undefined);
  const [diag, setDiag] = useState<DiagnosticInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [a, d] = await Promise.all([
        invoke<SupabaseAuthStatus>('get_supabase_auth_status'),
        invoke<DiagnosticInfo>('get_diagnostic_info'),
      ]);
      setAuth(a);
      setDiag(d);
    } catch {
      setAuth({ signedIn: false, userId: null, userEmail: null, supabaseUrlConfigured: false });
      setDiag(null);
    }
  }, []);

  useEffect(() => {
    void refresh();
    const t = window.setInterval(() => void refresh(), 2500);
    return () => window.clearInterval(t);
  }, [refresh]);

  const reach = useMemo(() => remoteReachability(diag), [diag]);
  const sync = diag?.syncQueue;
  const cloud = diag?.cloudSync;
  const syncingNow = Boolean(cloud?.syncTickActive);

  const onSyncNow = useCallback(async () => {
    setErr(null);
    setBusy(true);
    try {
      await invoke('trigger_cloud_sync_now');
      await refresh();
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }, [refresh]);

  const onSignOut = useCallback(async () => {
    setErr(null);
    setBusy(true);
    try {
      await invoke('supabase_sign_out');
      await refresh();
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }, [refresh]);

  return (
    <div className="space-y-8">
      <div>
        <h2 className="text-lg font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Cloud library sync
        </h2>
        <p
          className="mt-1 max-w-prose text-sm leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Your sessions can stay in sync across devices when you are signed in and online. Library
          data is sent through your organization&apos;s cloud database — not through this screen.
        </p>
      </div>

      {auth === undefined ? (
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading…
        </p>
      ) : !auth.supabaseUrlConfigured ? (
        <div className="glass rounded-2xl p-5">
          <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
            Cloud sign-in is not enabled for this build. Your administrator can turn on Supabase for
            your organization.
          </p>
        </div>
      ) : (
        <>
          {!auth.signedIn ? (
            <div
              className="rounded-2xl border px-4 py-3 text-sm leading-relaxed"
              style={{
                borderColor: 'var(--lumen-status-info-border)',
                backgroundColor: 'var(--lumen-status-info-bg)',
                color: 'var(--lumen-status-info-text)',
              }}
            >
              <strong className="font-medium">Sign in required.</strong> Cloud sync only runs when
              you are signed in with your organization account. Use{' '}
              <Link to="/sign-in" className="font-medium underline underline-offset-2">
                Sign in
              </Link>{' '}
              or the account menu in the sidebar.
            </div>
          ) : null}

          <div className="glass rounded-2xl p-5 space-y-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2.5 min-w-0">
                <ReachabilityDot state={reach} />
                <div className="min-w-0">
                  <p
                    className="text-xs font-semibold uppercase tracking-wider"
                    style={{ color: 'var(--lumen-text-tertiary)' }}
                  >
                    Remote library
                  </p>
                  <p
                    className="text-sm font-medium truncate"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    {reach === 'ok'
                      ? 'Reachable'
                      : reach === 'warn'
                        ? 'Checking or limited'
                        : reach === 'error'
                          ? 'Not reachable'
                          : 'Unknown'}
                  </p>
                </div>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                {syncingNow ? (
                  <span className="lumen-pill lumen-pill-live inline-flex items-center gap-1.5 text-xs font-medium">
                    <Spinner className="!h-3 !w-3 !border-2" />
                    Syncing
                  </span>
                ) : (
                  <span className="lumen-pill lumen-pill-neutral text-xs font-medium">Idle</span>
                )}
              </div>
            </div>

            <dl className="grid gap-3 text-sm sm:grid-cols-[minmax(0,160px)_1fr]">
              <dt style={{ color: 'var(--lumen-text-muted)' }}>Account</dt>
              <dd style={{ color: 'var(--lumen-text-primary)' }} className="break-words">
                {auth.signedIn ? (
                  <>
                    {auth.userEmail ?? 'Signed in'}
                    {auth.userId ? (
                      <span
                        className="mt-1 block font-mono text-xs"
                        style={{ color: 'var(--lumen-text-tertiary)' }}
                      >
                        {auth.userId}
                      </span>
                    ) : null}
                  </>
                ) : (
                  <span style={{ color: 'var(--lumen-text-muted)' }}>Not signed in</span>
                )}
              </dd>
              <dt style={{ color: 'var(--lumen-text-muted)' }}>Waiting to upload</dt>
              <dd style={{ color: 'var(--lumen-text-secondary)' }}>
                {sync?.pendingPush ?? '—'} change group(s) queued locally
              </dd>
              <dt style={{ color: 'var(--lumen-text-muted)' }}>In progress</dt>
              <dd style={{ color: 'var(--lumen-text-secondary)' }}>
                {sync?.inFlight ?? 0} (usually brief while rows are sent)
              </dd>
              <dt style={{ color: 'var(--lumen-text-muted)' }}>Up to date</dt>
              <dd style={{ color: 'var(--lumen-text-secondary)' }}>{sync?.clean ?? '—'} groups</dd>
              <dt style={{ color: 'var(--lumen-text-muted)' }}>Queue size</dt>
              <dd style={{ color: 'var(--lumen-text-secondary)' }}>
                {sync?.totalRows ?? '—'} total
              </dd>
            </dl>

            <p className="text-[11px] leading-snug" style={{ color: 'var(--lumen-text-muted)' }}>
              &quot;In progress&quot; is often zero because uploads finish quickly. Watch the{' '}
              <strong className="font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
                Syncing
              </strong>{' '}
              badge and the cloud icon in the main window while a sync run is active.
            </p>

            <div className="flex flex-wrap gap-2 pt-1">
              <button
                type="button"
                disabled={busy || !auth.signedIn}
                onClick={() => void onSyncNow()}
                className="rounded-xl px-4 py-2.5 text-sm font-semibold text-white transition-all hover:opacity-95 disabled:cursor-not-allowed disabled:opacity-40"
                style={{
                  background:
                    'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                  boxShadow: '0 8px 22px -10px var(--lumen-accent-glow)',
                }}
              >
                {busy ? 'Starting…' : 'Sync now'}
              </button>
              {auth.signedIn ? (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void onSignOut()}
                  className="rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover disabled:opacity-50"
                  style={{
                    borderColor: 'var(--lumen-glass-border)',
                    color: 'var(--lumen-text-primary)',
                  }}
                >
                  Sign out
                </button>
              ) : (
                <Link
                  to="/sign-in"
                  className="inline-flex items-center rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
                  style={{
                    borderColor: 'var(--lumen-glass-border)',
                    color: 'var(--lumen-text-primary)',
                  }}
                >
                  Sign in
                </Link>
              )}
              <Link
                to="/account"
                className="inline-flex items-center rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
                style={{
                  borderColor: 'var(--lumen-glass-border)',
                  color: 'var(--lumen-text-primary)',
                }}
              >
                Profile &amp; security
              </Link>
            </div>

            {err ? (
              <p className="text-sm" style={{ color: 'var(--lumen-status-live-text)' }}>
                {err}
              </p>
            ) : null}
          </div>
        </>
      )}
    </div>
  );
}
