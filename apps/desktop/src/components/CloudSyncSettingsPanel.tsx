import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { actionErrorMessage } from '../lib/actionErrorMessage.js';
import { describeUnknownError } from '../lib/userFacingError.js';

import { usePolling } from '../hooks/usePolling.js';
import { useSupabaseAuth } from '../hooks/useSupabaseAuth.js';
import {
  describeSyncStatus,
  refreshSyncStatus,
  refreshSyncStatusNow,
  useSyncStatus,
} from '../hooks/useSyncStatus.js';
import type { DiagnosticInfo, SyncStatusSummary } from '../lib/diagnosticsTypes.js';
import { TRANSCRIPT_BACKUP_SETTINGS_LINK } from '../lib/settingsNavigation.js';
import { TimeoutError, withTimeout } from '../lib/withTimeout.js';
import { CloudSyncConflictsSection } from './CloudSyncConflictsSection.js';
import { PlanUsagePanel } from './PlanUsagePanel.js';
import { TranscriptBackupSection } from './TranscriptBackupSection.js';
import { VoiceprintSyncSection } from './VoiceprintSyncSection.js';

// #5: bound every user-triggered Tauri command so a hung Rust call (e.g. a stalled
// remote round-trip) can't wedge the panel in a busy state forever.
const ACTION_TIMEOUT_MS = 15_000;
// #2: how long to keep an optimistic pause value if the summary never catches up.
const PAUSE_RECONCILE_MS = 6_000;

function Spinner({ className }: { className?: string }) {
  return <span className={['lumen-spinner', className].filter(Boolean).join(' ')} aria-hidden />;
}

function statusDotColor(s: SyncStatusSummary | null): string {
  if (!s) return 'var(--lumen-text-muted)';
  if (describeSyncStatus(s).tone === 'warn') return 'var(--lumen-status-warn-text)';
  switch (s.status) {
    case 'synced':
      return 'var(--lumen-status-success-text)';
    case 'syncing':
    case 'pending':
      return 'var(--lumen-status-info-text)';
    case 'offline':
      return 'var(--lumen-status-warn-text)';
    case 'signed_out':
    case 'conflict':
      return 'var(--lumen-status-warn-text)';
    case 'unavailable':
      return 'var(--lumen-text-muted)';
    default:
      return 'var(--lumen-text-muted)';
  }
}

/**
 * Settings tab: cloud sync status, sign-in, and a manual catch-up button. The headline is one
 * of five plain-English states (see `describeSyncStatus`). Implementation details live in the
 * collapsed "Show technical details" disclosure — those are only meaningful to support /
 * developers, not end users.
 */
export function CloudSyncSettingsPanel() {
  const summary = useSyncStatus();
  const auth = useSupabaseAuth();
  const [techDetails, setTechDetails] = useState<DiagnosticInfo | null>(null);
  const [techOpen, setTechOpen] = useState(false);
  const [syncBusy, setSyncBusy] = useState(false);
  const [authBusy, setAuthBusy] = useState(false);
  const [pauseBusy, setPauseBusy] = useState(false);
  const [pauseOptimistic, setPauseOptimistic] = useState<boolean | null>(null);
  const busy = syncBusy || authBusy || pauseBusy;
  const [err, setErr] = useState<string | null>(null);
  const [lastAction, setLastAction] = useState<string | null>(null);

  const cloudSyncPaused = pauseOptimistic ?? summary?.cloudSyncPaused ?? false;

  // #2: hold the optimistic pause value until the real summary catches up — so the
  // checkbox never flickers back to the stale value between the write and the status
  // refresh, and survives a dropped refresh (the periodic poll reconciles it). A
  // safety timeout clears it so a silently-failed backend toggle can't pin a wrong
  // value forever (falls back to whatever the summary reports).
  useEffect(() => {
    if (pauseOptimistic === null) return;
    if (summary?.cloudSyncPaused === pauseOptimistic) {
      setPauseOptimistic(null);
      return;
    }
    const t = setTimeout(() => setPauseOptimistic(null), PAUSE_RECONCILE_MS);
    return () => clearTimeout(t);
  }, [summary?.cloudSyncPaused, pauseOptimistic]);

  const loadTech = useCallback(async () => {
    try {
      const d = await invoke<DiagnosticInfo>('get_diagnostic_info');
      setTechDetails(d);
    } catch {
      setTechDetails(null);
    }
  }, []);

  // Only refresh the technical-details panel while the disclosure is expanded;
  // pause when the window is hidden / offline so we don't churn IPC in the
  // background.
  usePolling(loadTech, techOpen, 5000, { pauseWhenHidden: true, pauseWhenOffline: true });

  const onSyncNow = useCallback(async () => {
    setErr(null);
    setLastAction(null);
    setSyncBusy(true);
    const before = summary?.lastSyncedAtUnixMs ?? null;
    try {
      await withTimeout(invoke('trigger_cloud_sync_now'), ACTION_TIMEOUT_MS, 'Sync');
      const after = await withTimeout(refreshSyncStatusNow(), ACTION_TIMEOUT_MS, 'Status refresh');
      setLastAction(
        after?.lastSyncedAtUnixMs !== before
          ? 'Sync run complete.'
          : 'Sync requested. Will retry if it did not complete.'
      );
    } catch (e) {
      // A timeout doesn't mean sync failed — the command keeps running; just
      // re-enable the controls (finally) and tell the user instead of wedging.
      if (e instanceof TimeoutError) {
        setLastAction(
          'Sync is taking longer than expected — it will keep running in the background.'
        );
      } else {
        setErr(actionErrorMessage(e, 'trigger_cloud_sync_now'));
      }
    } finally {
      setSyncBusy(false);
    }
  }, [summary?.lastSyncedAtUnixMs]);

  const onTogglePause = useCallback(async () => {
    if (pauseBusy) return;
    const next = !cloudSyncPaused;
    setErr(null);
    setPauseOptimistic(next);
    setPauseBusy(true);
    try {
      await withTimeout(
        invoke('set_sync_pause_state', { paused: next }),
        ACTION_TIMEOUT_MS,
        'Pause'
      );
      // Keep the optimistic value — the effect above clears it once the summary
      // reflects it (no flicker). Do NOT null it here.
      refreshSyncStatus();
    } catch (e) {
      // Revert the optimistic toggle on failure/timeout (back to the real summary).
      setPauseOptimistic(null);
      if (e instanceof TimeoutError) {
        setErr('Pausing cloud sync is taking longer than expected. Please try again.');
      } else {
        setErr(actionErrorMessage(e, 'set_sync_pause_state'));
      }
    } finally {
      setPauseBusy(false);
    }
  }, [cloudSyncPaused, pauseBusy]);

  const onSignOut = useCallback(async () => {
    setErr(null);
    setLastAction(null);
    setAuthBusy(true);
    try {
      await withTimeout(invoke('supabase_sign_out'), ACTION_TIMEOUT_MS, 'Sign out');
    } catch (e) {
      if (e instanceof TimeoutError) {
        setErr('Sign out is taking longer than expected. Please try again.');
      } else {
        setErr(actionErrorMessage(e, 'supabase_sign_out'));
      }
    } finally {
      setAuthBusy(false);
    }
  }, []);

  if (auth === undefined) {
    return (
      <div className="space-y-4">
        <h2 className="text-lg font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Cloud library sync
        </h2>
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading…
        </p>
      </div>
    );
  }

  if (!auth.supabaseUrlConfigured) {
    return (
      <div className="space-y-4">
        <h2 className="text-lg font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Cloud library sync
        </h2>
        <div className="glass rounded-2xl p-5">
          <p className="text-sm leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
            Managed account sync is not configured for this install. Your working library stays on
            this device. Use Personal backup above to save portable copies to your own storage.
          </p>
        </div>
      </div>
    );
  }

  const { headline, detail, tone, action } = describeSyncStatus(summary);
  const backupLocked = action === 'transcript_backup';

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
          Your sessions stay in sync across devices automatically when you’re signed in and online.
          Audio files always stay on the device that recorded them — only transcripts, notes, and
          recaps travel to the cloud.
        </p>
      </div>

      {auth.supabaseUrlConfigured && !auth.signedIn ? (
        <div
          className="rounded-2xl border px-4 py-3 text-sm leading-relaxed"
          style={{
            borderColor: 'var(--lumen-status-info-border)',
            backgroundColor: 'var(--lumen-status-info-bg)',
            color: 'var(--lumen-status-info-text)',
          }}
        >
          <strong className="font-medium">Sign in required.</strong> Cloud sync only runs while
          you’re signed in.{' '}
          <Link to="/sign-in" className="font-medium underline underline-offset-2">
            Sign in
          </Link>{' '}
          to back up your library.
        </div>
      ) : null}

      <div className="glass rounded-2xl p-5 space-y-5">
        <div className="flex items-start gap-3">
          {tone === 'progress' ? (
            <Spinner className="!h-4 !w-4 !border-2 mt-1" />
          ) : (
            <span
              className="mt-1 inline-block h-3 w-3 shrink-0 rounded-full ring-2"
              style={{
                backgroundColor: statusDotColor(summary),
                boxShadow: '0 0 0 2px var(--lumen-glass-fill-strong)',
              }}
              aria-hidden
            />
          )}
          <div className="min-w-0 flex-1">
            <p
              className="text-sm font-semibold"
              style={{
                color:
                  tone === 'warn' ? 'var(--lumen-status-warn-text)' : 'var(--lumen-text-primary)',
              }}
            >
              {headline}
            </p>
            {detail ? (
              <p className="mt-0.5 text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
                {detail}
              </p>
            ) : null}
            {backupLocked ? (
              <Link
                to={TRANSCRIPT_BACKUP_SETTINGS_LINK}
                className="mt-2 inline-block text-xs font-medium underline underline-offset-2"
                style={{ color: 'var(--lumen-status-warn-text)' }}
              >
                Open Transcript backup
              </Link>
            ) : null}
          </div>
        </div>

        {auth.signedIn ? (
          <dl className="grid gap-2 text-sm sm:grid-cols-[140px_1fr]">
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Signed in as</dt>
            <dd style={{ color: 'var(--lumen-text-primary)' }} className="break-words">
              {auth.userEmail?.trim() || 'Your account'}
            </dd>
          </dl>
        ) : null}

        <label className={`flex items-center gap-2 text-sm ${pauseBusy ? 'opacity-60' : ''}`}>
          <input
            type="checkbox"
            checked={cloudSyncPaused}
            disabled={pauseBusy || !auth.signedIn}
            onChange={() => void onTogglePause()}
          />
          <span style={{ color: 'var(--lumen-text-secondary)' }}>
            {pauseBusy ? 'Updating…' : 'Pause cloud sync'}
          </span>
        </label>

        <CloudSyncConflictsSection signedIn={!!auth.signedIn} />
        <TranscriptBackupSection />
        <VoiceprintSyncSection />

        {summary?.recentPushError && !backupLocked ? (
          <div
            className="rounded-xl border px-3 py-2.5 text-xs leading-relaxed"
            style={{
              borderColor: 'var(--lumen-status-warn-border)',
              backgroundColor: 'var(--lumen-status-warn-bg)',
              color: 'var(--lumen-status-warn-text)',
            }}
          >
            <strong className="font-medium">Last sync error</strong>
            <p className="mt-1 break-words font-mono text-[11px] leading-snug">
              {
                describeUnknownError(summary.recentPushError, { command: 'trigger_cloud_sync_now' })
                  .userMessage
              }
            </p>
            {summary.recentPushError.toLowerCase().includes('edit conflict') ||
            (summary.conflictCount ?? 0) > 0 ? (
              <p className="mt-2 leading-snug">
                <a
                  href="#cloud-sync-conflicts"
                  className="font-medium underline underline-offset-2"
                  style={{ color: 'var(--lumen-status-warn-text)' }}
                >
                  Resolve conflicts above
                </a>{' '}
                — pick which device&apos;s transcript to keep, then sync continues automatically.
              </p>
            ) : (
              <p className="mt-1 leading-snug" style={{ color: 'var(--lumen-text-tertiary)' }}>
                Lumen keeps retrying — recent errors are kept so you can see what's blocking sync.
                If this persists, check Help → Diagnostics or your cloud config.
              </p>
            )}
          </div>
        ) : null}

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
            title="Force an immediate sync. Useful after a long offline period; Lumen syncs automatically as you work."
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

        {auth.signedIn ? <PlanUsagePanel /> : null}

        {lastAction ? (
          <p
            className="text-sm leading-relaxed rounded-xl border px-3 py-2.5"
            style={{
              borderColor: 'var(--lumen-glass-border)',
              backgroundColor: 'var(--lumen-input-fill)',
              color: 'var(--lumen-text-secondary)',
            }}
          >
            {lastAction}
          </p>
        ) : null}

        {err ? (
          <p className="text-sm" style={{ color: 'var(--lumen-status-live-text)' }}>
            {err}
          </p>
        ) : null}
      </div>

      <details
        className="rounded-2xl border px-4 py-3 text-sm"
        style={{
          borderColor: 'var(--lumen-glass-border)',
          backgroundColor: 'var(--lumen-glass-fill)',
          color: 'var(--lumen-text-secondary)',
        }}
        onToggle={(e) => setTechOpen((e.target as HTMLDetailsElement).open)}
      >
        <summary
          className="cursor-pointer text-xs font-semibold uppercase tracking-wider"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          Show technical details
        </summary>
        <div className="mt-3 space-y-2 text-xs leading-relaxed">
          <p style={{ color: 'var(--lumen-text-muted)' }}>
            These numbers describe the local change queue and the last cloud round-trip. They are
            normally irrelevant to using Lumen — included here for troubleshooting and bug reports.
          </p>
          <dl
            className="grid gap-2 sm:grid-cols-[180px_1fr]"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Outstanding changes</dt>
            <dd className="tabular-nums">
              {summary?.pendingChanges ?? '—'} (queue rows still being uploaded)
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Last successful sync</dt>
            <dd>
              {summary?.lastSyncedAtUnixMs
                ? new Date(summary.lastSyncedAtUnixMs).toLocaleString()
                : 'not yet'}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Remote URL configured</dt>
            <dd>{techDetails ? (techDetails.cloudSync.urlConfigured ? 'yes' : 'no') : '—'}</dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Last ping</dt>
            <dd>
              {techDetails
                ? techDetails.cloudSync.lastRemotePingSucceeded === true
                  ? 'ok'
                  : techDetails.cloudSync.lastRemotePingSucceeded === false
                    ? 'failed'
                    : 'pending'
                : '—'}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Active queue rows</dt>
            <dd className="tabular-nums">
              {techDetails
                ? techDetails.syncQueue.pendingPush + techDetails.syncQueue.inFlight
                : '—'}{' '}
              (pending + in-flight)
            </dd>
            {techDetails && techDetails.syncQueue.clean > 0 ? (
              <>
                <dt style={{ color: 'var(--lumen-text-muted)' }}>Legacy completed rows</dt>
                <dd className="tabular-nums">
                  {techDetails.syncQueue.clean} (cleared on the next sync or app restart)
                </dd>
              </>
            ) : null}
          </dl>
          {techDetails?.cloudSync.lastTursoPingDiagnostic ? (
            <p
              className="rounded-xl border px-3 py-2 font-mono text-[11px]"
              style={{
                borderColor: 'var(--lumen-status-warn-border)',
                backgroundColor: 'var(--lumen-status-warn-bg)',
                color: 'var(--lumen-status-warn-text)',
              }}
            >
              {
                describeUnknownError(techDetails.cloudSync.lastTursoPingDiagnostic, {
                  command: 'trigger_cloud_sync_now',
                }).userMessage
              }
            </p>
          ) : null}
        </div>
      </details>
    </div>
  );
}
