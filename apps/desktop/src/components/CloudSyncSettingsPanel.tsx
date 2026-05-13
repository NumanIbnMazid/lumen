import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Link } from 'react-router-dom';

import type {
  CloudSyncDiagnostics,
  DiagnosticInfo,
  SupabaseAuthStatus,
} from '../lib/diagnosticsTypes.js';
import { describeUnknownError } from '../lib/userFacingError.js';

function Spinner({ className }: { className?: string }) {
  return <span className={['lumen-spinner', className].filter(Boolean).join(' ')} aria-hidden />;
}

function buildManualSyncSummary(d: DiagnosticInfo): string {
  const outstanding = d.syncQueue.pendingPush + d.syncQueue.inFlight;
  const ping = d.cloudSync.lastRemotePingSucceeded;
  if (!d.cloudSync.urlConfigured) {
    return 'Cloud sync URL is not configured, so nothing was sent.';
  }
  if (!d.cloudSync.authTokenConfigured) {
    return `No cloud credentials yet. ${outstanding} change group(s) stay on this device until you sign in or your admin sets a token.`;
  }
  if (ping === false) {
    return `The cloud database did not respond. ${outstanding} change group(s) remain queued until the connection works.`;
  }
  if (ping === null) {
    return 'Remote reachability is not known yet. Keep the app open, or try Sync again in a moment.';
  }
  if (outstanding === 0) {
    return 'The cloud responded and your upload queue is empty.';
  }
  return `The cloud responded; ${outstanding} change group(s) are still in the local upload queue. Run Sync now again later or wait for the background timer.`;
}

function formatLastSyncRunLine(cloud: CloudSyncDiagnostics | undefined): string | null {
  const t = cloud?.lastSyncTickCompletedAtUnixMs;
  if (t == null || t <= 0) return null;
  const dur = cloud?.lastSyncTickDurationMs;
  const agoMs = Date.now() - t;
  let ago: string;
  if (agoMs < 8000) ago = 'just now';
  else if (agoMs < 60_000) ago = `${Math.round(agoMs / 1000)}s ago`;
  else if (agoMs < 3_600_000) ago = `${Math.round(agoMs / 60_000)}m ago`;
  else ago = `${Math.round(agoMs / 3_600_000)}h ago`;
  const durPart =
    dur != null && dur >= 1000
      ? `${(dur / 1000).toFixed(1)}s`
      : dur != null && dur > 0
        ? `${dur}ms`
        : null;
  return durPart ? `Last full sync (${durPart}) · ${ago}` : `Last full sync · ${ago}`;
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
  const [lastManualSummary, setLastManualSummary] = useState<string | null>(null);
  /** True while Sign out / Sync now is awaiting the backend — skip interval polls to reduce noise. */
  const busyBlockingPollRef = useRef(false);
  const pendingBeforeManualSyncRef = useRef<number | null>(null);
  /** Latest diagnostics for Sync now (callback must not close over a stale `diag`). */
  const diagRef = useRef<DiagnosticInfo | null>(null);
  diagRef.current = diag;

  const refresh = useCallback(async () => {
    try {
      const [a, d] = await Promise.all([
        invoke<SupabaseAuthStatus>('get_supabase_auth_status'),
        invoke<DiagnosticInfo>('get_diagnostic_info'),
      ]);
      setAuth(a);
      // Always apply the live `sync_queue` snapshot. Freezing counts while `syncTickActive` made
      // "Waiting to upload" look stuck for entire runs (claims move rows to `in_flight` before clean).
      setDiag(d);
    } catch {
      setAuth({ signedIn: false, userId: null, userEmail: null, supabaseUrlConfigured: false });
      setDiag(null);
    }
  }, []);

  const tickActive = Boolean(diag?.cloudSync.syncTickActive);
  useEffect(() => {
    void refresh();
    const ms = tickActive ? 400 : 2500;
    const t = window.setInterval(() => {
      if (busyBlockingPollRef.current) return;
      void refresh();
    }, ms);
    return () => window.clearInterval(t);
  }, [refresh, tickActive]);

  const reach = useMemo(() => remoteReachability(diag), [diag]);
  const sync = diag?.syncQueue;
  const cloud = diag?.cloudSync;
  const syncingNow = Boolean(cloud?.syncTickActive);
  const outstandingUploads = useMemo(
    () => (sync != null ? sync.pendingPush + sync.inFlight : null),
    [sync]
  );
  const lastRunLine = useMemo(() => formatLastSyncRunLine(cloud), [cloud]);

  const onSyncNow = useCallback(async () => {
    setErr(null);
    setLastManualSummary(null);
    const q = diagRef.current?.syncQueue;
    pendingBeforeManualSyncRef.current = q != null ? q.pendingPush + q.inFlight : null;
    busyBlockingPollRef.current = true;
    setBusy(true);
    try {
      await invoke('trigger_cloud_sync_now');
      const [a, d] = await Promise.all([
        invoke<SupabaseAuthStatus>('get_supabase_auth_status'),
        invoke<DiagnosticInfo>('get_diagnostic_info'),
      ]);
      setAuth(a);
      setDiag(d);
      const outstandingBefore = pendingBeforeManualSyncRef.current;
      const outstandingAfter = d.syncQueue.pendingPush + d.syncQueue.inFlight;
      let summary = buildManualSyncSummary(d);
      if (
        outstandingBefore != null &&
        d.cloudSync.lastRemotePingSucceeded === true &&
        outstandingAfter >= outstandingBefore - 10
      ) {
        summary +=
          ' The queue barely moved after a successful cloud ping; uploads may be failing (see app logs or Help → Diagnostics).';
      }
      setLastManualSummary(summary);
    } catch (e) {
      setErr(describeUnknownError(e).userMessage);
    } finally {
      busyBlockingPollRef.current = false;
      setBusy(false);
    }
  }, []);

  const onSignOut = useCallback(async () => {
    setErr(null);
    setLastManualSummary(null);
    busyBlockingPollRef.current = true;
    setBusy(true);
    try {
      await invoke('supabase_sign_out');
      await refresh();
    } catch (e) {
      setErr(describeUnknownError(e).userMessage);
    } finally {
      busyBlockingPollRef.current = false;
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
                  <span
                    className="lumen-pill lumen-pill-neutral max-w-[min(20rem,55vw)] truncate text-xs font-medium"
                    title={lastRunLine ?? undefined}
                  >
                    {lastRunLine ?? 'Ready'}
                  </span>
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
                {outstandingUploads != null ? (
                  <>
                    <span
                      className="font-medium tabular-nums"
                      style={{ color: 'var(--lumen-text-primary)' }}
                    >
                      {outstandingUploads}
                    </span>{' '}
                    change group(s) not yet marked clean on this device (
                    <span className="tabular-nums">{sync?.pendingPush ?? '—'}</span> queued,{' '}
                    <span className="tabular-nums">{sync?.inFlight ?? 0}</span> in flight)
                  </>
                ) : (
                  '—'
                )}
              </dd>
              <dt style={{ color: 'var(--lumen-text-muted)' }}>Queued only</dt>
              <dd className="tabular-nums" style={{ color: 'var(--lumen-text-secondary)' }}>
                {sync?.pendingPush ?? '—'} in{' '}
                <code className="font-mono text-[10px]">pending_push</code>
              </dd>
              <dt style={{ color: 'var(--lumen-text-muted)' }}>In flight only</dt>
              <dd className="tabular-nums" style={{ color: 'var(--lumen-text-secondary)' }}>
                {sync?.inFlight ?? 0} in <code className="font-mono text-[10px]">in_flight</code>
              </dd>
              <dt style={{ color: 'var(--lumen-text-muted)' }}>Up to date</dt>
              <dd style={{ color: 'var(--lumen-text-secondary)' }}>{sync?.clean ?? '—'} groups</dd>
              <dt style={{ color: 'var(--lumen-text-muted)' }}>Queue size</dt>
              <dd style={{ color: 'var(--lumen-text-secondary)' }}>
                {sync?.totalRows ?? '—'} total
              </dd>
              <dt
                style={{ color: 'var(--lumen-text-muted)' }}
                title="Environment variable LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS (1–200). Each batch uploads up to 50 queued change groups."
              >
                Upload batches / run
              </dt>
              <dd style={{ color: 'var(--lumen-text-secondary)' }}>
                {cloud?.maxPushRoundsPerTick ?? '—'} (default 40; set in .env for this install)
              </dd>
            </dl>

            {(cloud?.lastTursoPingDiagnostic?.trim() ?? '').length > 0 ? (
              <div
                className="text-xs leading-relaxed rounded-xl border px-3 py-2.5"
                style={{
                  borderColor: 'var(--lumen-status-warn-border)',
                  backgroundColor: 'var(--lumen-status-warn-bg)',
                  color: 'var(--lumen-status-warn-text)',
                }}
              >
                <strong className="font-medium">Turso / connectivity</strong>
                <p className="mt-1">{cloud?.lastTursoPingDiagnostic}</p>
              </div>
            ) : null}
            {(sync?.pendingPushErrorSamples?.length ?? 0) > 0 ? (
              <div
                className="text-xs leading-relaxed rounded-xl border px-3 py-2.5"
                style={{
                  borderColor: 'var(--lumen-glass-border)',
                  backgroundColor: 'var(--lumen-input-fill)',
                  color: 'var(--lumen-text-secondary)',
                }}
              >
                <strong className="font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
                  Recent upload errors (from your queue)
                </strong>
                <ul className="mt-1.5 list-disc pl-4 space-y-1.5">
                  {(sync?.pendingPushErrorSamples ?? []).map((msg, i) => (
                    <li
                      key={`${i}-${msg.slice(0, 48)}`}
                      className="break-words font-mono text-[11px]"
                    >
                      {msg}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}

            <p
              className="text-[11px] leading-relaxed"
              style={{ color: 'var(--lumen-text-tertiary)' }}
            >
              The headline total is <code className="font-mono text-[10px]">pending_push</code> +{' '}
              <code className="font-mono text-[10px]">in_flight</code>. It drops when uploads finish
              and rows become <code className="font-mono text-[10px]">clean</code>. If the cloud
              rejects an upload, rows return to{' '}
              <code className="font-mono text-[10px]">pending_push</code> and the total may stay
              flat until the error is fixed (see logs or Help → Diagnostics).
            </p>
            {auth.signedIn &&
            outstandingUploads != null &&
            outstandingUploads > 0 &&
            cloud?.lastRemotePingSucceeded !== true ? (
              <p
                className="text-xs leading-relaxed"
                style={{ color: 'var(--lumen-status-warn-text)' }}
              >
                The cloud has not confirmed reachability with your current credentials, so uploads
                may not be running. Check Remote library status and sign-in, then try Sync now
                again.
              </p>
            ) : null}

            <p className="text-[11px] leading-snug" style={{ color: 'var(--lumen-text-muted)' }}>
              {lastRunLine ? (
                <>
                  {lastRunLine}. Each run uploads up to{' '}
                  <strong className="font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
                    {cloud?.maxPushRoundsPerTick ?? 40}
                  </strong>{' '}
                  batches (50 change groups each), then pulls twice. Raise the cap with{' '}
                  <code
                    className="font-mono text-[10px]"
                    style={{ color: 'var(--lumen-text-tertiary)' }}
                  >
                    LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS
                  </code>{' '}
                  in your environment if you need faster catch-up on large libraries.
                </>
              ) : (
                <>
                  The header cloud badge shows{' '}
                  <strong className="font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
                    Syncing
                  </strong>{' '}
                  while a run is active, and{' '}
                  <strong className="font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
                    To upload
                  </strong>{' '}
                  when you have queued changes. Background sync also runs about every two minutes.
                </>
              )}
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
                {busy ? 'Syncing…' : 'Sync now'}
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

            {lastManualSummary ? (
              <p
                className="text-sm leading-relaxed rounded-xl border px-3 py-2.5"
                style={{
                  borderColor: 'var(--lumen-glass-border)',
                  backgroundColor: 'var(--lumen-input-fill)',
                  color: 'var(--lumen-text-secondary)',
                }}
              >
                {lastManualSummary}
              </p>
            ) : null}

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
