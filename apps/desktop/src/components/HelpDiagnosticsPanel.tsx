import { useCallback, useEffect, useState } from 'react';

import { getRecentClientErrors } from '../lib/clientErrorBuffer.js';
import type {
  CloudSyncDiagnostics,
  DiagnosticInfo,
  SyncQueuePeekRow,
} from '../lib/diagnosticsTypes.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

const ISSUES_URL = 'https://github.com/NumanIbnMazid/lumen/issues/new?labels=bug&template=blank';

/** One-line remote status for Help (no secrets). */
function formatCloudSyncRemoteUi(cloud: CloudSyncDiagnostics): string {
  if (!cloud.urlConfigured) return 'Off';
  if (!cloud.authTokenConfigured) return 'URL set · auth missing';
  if (cloud.syncTickActive) return 'Sync run active…';
  if (cloud.lastRemotePingSucceeded === null) return 'Pending…';
  return cloud.lastRemotePingSucceeded ? 'Reachable' : 'Unreachable';
}

/** Verbose remote / ping lines for the copied diagnostic bundle (no secrets). */
function formatCloudSyncForReport(cloud: CloudSyncDiagnostics): string {
  if (!cloud.urlConfigured) {
    return 'n/a — LUMEN_CLOUD_SYNC_URL not set (remote checks off; see .env.example)';
  }
  if (!cloud.authTokenConfigured) {
    return 'n/a — no Turso bearer (Supabase sign-in, stored refresh, or LUMEN_CLOUD_SYNC_AUTH_TOKEN)';
  }
  if (cloud.lastRemotePingSucceeded === null) {
    return 'not yet — background tick runs about every 2 min while the app is open';
  }
  return cloud.lastRemotePingSucceeded ? 'ok' : 'failed';
}

export function HelpDiagnosticsPanel() {
  const [info, setInfo] = useState<DiagnosticInfo | null>(null);
  const [loading, setLoading] = useState(true);
  const [copied, setCopied] = useState(false);
  const [peekRows, setPeekRows] = useState<SyncQueuePeekRow[] | null>(null);
  const [peekLoading, setPeekLoading] = useState(false);
  const [peekLoadFailed, setPeekLoadFailed] = useState(false);

  const load = useCallback(async (mode: 'initial' | 'refresh' = 'initial') => {
    if (mode === 'initial') {
      setLoading(true);
      setPeekRows(null);
      setPeekLoadFailed(false);
    }
    const r = await invokeWithFeedback<DiagnosticInfo>('get_diagnostic_info');
    if (r.ok) {
      setInfo(r.data);
    } else {
      setInfo(null);
    }
    if (mode === 'initial') {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load('initial');
  }, [load]);

  const loadPeekSample = useCallback(async () => {
    if (!info) return;
    setPeekLoading(true);
    setPeekLoadFailed(false);
    const r = await invokeWithFeedback<SyncQueuePeekRow[]>('peek_sync_queue', { limit: 50 });
    setPeekLoading(false);
    if (r.ok) {
      setPeekRows(r.data);
    } else {
      setPeekRows(null);
      setPeekLoadFailed(true);
    }
  }, [info]);

  const buildReport = useCallback(() => {
    const lines: string[] = [
      '=== Lumen diagnostic bundle ===',
      '',
      `App version: ${info?.appVersion ?? 'unknown'}`,
      `Platform: ${info?.platform ?? '?'} (${info?.arch ?? '?'})`,
      `Bundle id: ${info?.bundleIdentifier ?? '?'}`,
      `Log directory: ${info?.logDirectory ?? '(unknown)'}`,
      `Primary log file (hint): ${info?.primaryLogFileHint ?? '(see folder)'}`,
      '',
      '--- Auth / storage hints ---',
      `Last cloud sign-in diagnostic: ${info?.lastAuthDiagnostic ?? 'none'}`,
      `Blob storage backend: ${info?.blobStorageBackend ?? '?'}`,
      '',
      '--- Local sync queue ---',
      `Total sync_state rows: ${info?.syncQueue.totalRows ?? '?'}`,
      `  pending_push: ${info?.syncQueue.pendingPush ?? '?'}`,
      `  in_flight: ${info?.syncQueue.inFlight ?? '?'}`,
      `  pending_delete: ${info?.syncQueue.pendingDelete ?? '?'}`,
      `  clean: ${info?.syncQueue.clean ?? '?'}`,
      `  pending_push error samples: ${(info?.syncQueue.pendingPushErrorSamples ?? []).join(' | ') || 'none'}`,
      '',
      '--- Remote DB (env) ---',
      `LUMEN_CLOUD_SYNC_URL set: ${info?.cloudSync.urlConfigured ?? '?'}`,
      `Turso bearer available: ${info?.cloudSync.authTokenConfigured ?? '?'}`,
      `Non-empty sync user id: ${info?.cloudSync.actorUserIdConfigured ?? '?'}`,
      `LUMEN_SUPABASE_URL + ANON configured: ${info?.cloudSync.supabaseUrlConfigured ?? '?'}`,
      `Supabase signed in (memory): ${info?.cloudSync.supabaseSignedIn ?? '?'}`,
      `Sync tick active: ${info?.cloudSync.syncTickActive ?? '?'}`,
      `Last sync tick completed (unix ms): ${info?.cloudSync.lastSyncTickCompletedAtUnixMs ?? 'none'}`,
      `Last sync tick duration ms: ${info?.cloudSync.lastSyncTickDurationMs ?? 'none'}`,
      `Max push batches / tick (LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS): ${info?.cloudSync.maxPushRoundsPerTick ?? '?'}`,
      `Remote / Turso: ${info?.cloudSync ? formatCloudSyncForReport(info.cloudSync) : '?'}`,
      `Last Turso ping diagnostic: ${info?.cloudSync.lastTursoPingDiagnostic ?? 'none'}`,
      '',
    ];
    if (peekRows && peekRows.length > 0) {
      lines.push('--- sync_state sample (up to 50 rows) ---');
      for (const row of peekRows) {
        lines.push(`${row.tableName}\t${row.rowId}\t${row.state}`);
      }
      lines.push('');
    }
    lines.push(
      '--- Recent UI errors (buffer) ---',
      getRecentClientErrors(),
      '',
      '--- User notes ---'
    );
    lines.push('(Describe what you were doing when the problem occurred)', '');
    return lines.join('\n');
  }, [info, peekRows]);

  const copyDiagnostics = useCallback(async () => {
    try {
      await navigator.clipboard.writeText(buildReport());
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2500);
    } catch {
      setCopied(false);
    }
  }, [buildReport]);

  const openIssues = useCallback(() => {
    void invokeWithFeedback<void>('open_external_url', { url: ISSUES_URL });
  }, []);

  const revealLogFolder = useCallback(() => {
    void invokeWithFeedback<void>('reveal_log_folder');
  }, []);

  return (
    <div className="space-y-8">
      <section>
        <h2 className="text-base font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Report a problem
        </h2>
        <p
          className="mt-1 text-sm leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Session logs are written under your OS app logs folder (see below). Copy diagnostics to
          paste into a GitHub issue or email; include what you were doing when something broke.
        </p>
      </section>

      {loading ? (
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading…
        </p>
      ) : info ? (
        <section className="glass rounded-2xl p-5 space-y-3 text-sm">
          <dl className="grid gap-2 text-xs sm:grid-cols-[140px_1fr]">
            <dt style={{ color: 'var(--lumen-text-muted)' }}>App version</dt>
            <dd style={{ color: 'var(--lumen-text-primary)' }}>{info.appVersion}</dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Platform</dt>
            <dd style={{ color: 'var(--lumen-text-primary)' }}>
              {info.platform} / {info.arch}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Log folder</dt>
            <dd className="break-all font-mono" style={{ color: 'var(--lumen-text-secondary)' }}>
              {info.logDirectory ?? '—'}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Typical log file</dt>
            <dd className="break-all font-mono" style={{ color: 'var(--lumen-text-secondary)' }}>
              {info.primaryLogFileHint ?? 'lumen.log (rotated when large)'}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Blob storage</dt>
            <dd
              className="break-all font-mono text-[11px]"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              {info.blobStorageBackend}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Last cloud sign-in diagnostic</dt>
            <dd
              className="break-words font-mono text-[11px] leading-snug whitespace-pre-wrap"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              {info.lastAuthDiagnostic ?? '—'}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Sync queue</dt>
            <dd style={{ color: 'var(--lumen-text-secondary)' }}>
              {info.syncQueue.pendingPush} waiting to upload · {info.syncQueue.inFlight} in flight
              (brief) · {info.syncQueue.totalRows} rows · tick{' '}
              {info.cloudSync.syncTickActive ? 'active' : 'not running'}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Remote DB</dt>
            <dd style={{ color: 'var(--lumen-text-secondary)' }}>
              {formatCloudSyncRemoteUi(info.cloudSync)}
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Push batches / tick</dt>
            <dd style={{ color: 'var(--lumen-text-secondary)' }}>
              {info.cloudSync.maxPushRoundsPerTick} (env LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS, 1–200)
            </dd>
          </dl>
          <div
            className="border-t pt-3 space-y-2"
            style={{ borderColor: 'var(--lumen-glass-border)' }}
          >
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => void load('refresh')}
                className="rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors lumen-interactive-hover"
                style={{
                  borderColor: 'var(--lumen-glass-border)',
                  color: 'var(--lumen-text-secondary)',
                }}
              >
                Refresh diagnostics
              </button>
              <button
                type="button"
                onClick={() => void loadPeekSample()}
                disabled={peekLoading}
                className="rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors lumen-interactive-hover disabled:opacity-50"
                style={{
                  borderColor: 'var(--lumen-glass-border)',
                  color: 'var(--lumen-text-secondary)',
                }}
              >
                {peekLoading ? 'Loading…' : 'Load sync queue sample'}
              </button>
              {peekRows !== null ? (
                <button
                  type="button"
                  onClick={() => {
                    setPeekRows(null);
                    setPeekLoadFailed(false);
                  }}
                  className="text-xs underline-offset-2 hover:underline"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Clear sample
                </button>
              ) : null}
            </div>
            <p className="text-[11px] leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
              Optional: sample local <code className="font-mono text-[10px]">sync_state</code> for
              the copied report.
            </p>
            {peekRows !== null && peekRows.length > 0 ? (
              <div
                className="max-h-48 overflow-auto rounded-lg border text-[11px] font-mono"
                style={{
                  borderColor: 'var(--lumen-glass-border)',
                  background: 'var(--lumen-input-fill)',
                  color: 'var(--lumen-text-secondary)',
                }}
              >
                <table className="w-full border-collapse text-left">
                  <thead>
                    <tr style={{ borderBottom: '1px solid var(--lumen-glass-border)' }}>
                      <th
                        className="px-2 py-1 font-medium"
                        style={{ color: 'var(--lumen-text-muted)' }}
                      >
                        table
                      </th>
                      <th
                        className="px-2 py-1 font-medium"
                        style={{ color: 'var(--lumen-text-muted)' }}
                      >
                        row id
                      </th>
                      <th
                        className="px-2 py-1 font-medium"
                        style={{ color: 'var(--lumen-text-muted)' }}
                      >
                        state
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {peekRows.map((row) => (
                      <tr
                        key={`${row.tableName}:${row.rowId}:${row.state}`}
                        style={{ borderTop: '1px solid var(--lumen-glass-border)' }}
                      >
                        <td className="px-2 py-1 align-top whitespace-nowrap">{row.tableName}</td>
                        <td className="px-2 py-1 align-top break-all">{row.rowId}</td>
                        <td className="px-2 py-1 align-top whitespace-nowrap">{row.state}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : peekLoadFailed ? (
              <p className="text-xs" style={{ color: 'var(--lumen-status-live-text)' }}>
                Could not load sync queue sample. Try again or check the error dialog.
              </p>
            ) : peekRows !== null ? (
              <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                No rows in sync_state (queue is empty).
              </p>
            ) : null}
          </div>
        </section>
      ) : (
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Could not load diagnostics. If a dialog appeared, use Copy details when reporting the
          issue.
        </p>
      )}

      <section className="flex flex-wrap gap-3">
        <button
          type="button"
          onClick={() => void copyDiagnostics()}
          className="rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
          style={{
            borderColor: 'var(--lumen-glass-border-strong)',
            background: 'var(--lumen-glass-fill)',
            color: 'var(--lumen-text-primary)',
          }}
        >
          {copied ? 'Copied' : 'Copy diagnostic report'}
        </button>
        <button
          type="button"
          onClick={() => void revealLogFolder()}
          disabled={!info?.logDirectory}
          className="rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover disabled:cursor-not-allowed disabled:opacity-40"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            color: 'var(--lumen-text-secondary)',
          }}
          title="Opens this folder in Finder / File Explorer / file manager"
        >
          Open log folder
        </button>
        <button
          type="button"
          onClick={() => void openIssues()}
          className="rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            color: 'var(--lumen-text-secondary)',
          }}
        >
          Open GitHub issue
        </button>
      </section>

      <section>
        <h3 className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          Finding log files
        </h3>
        <p className="mt-2 text-xs leading-relaxed" style={{ color: 'var(--lumen-text-muted)' }}>
          The log folder path above is resolved for this install (dev vs packaged builds can
          differ). Use{' '}
          <strong style={{ color: 'var(--lumen-text-secondary)' }}>Open log folder</strong> to
          reveal it in your file manager — look for{' '}
          <code className="font-mono text-[11px]">lumen.log</code> and rotated{' '}
          <code className="font-mono text-[11px]">lumen.*.log</code> files.
        </p>
      </section>
    </div>
  );
}
