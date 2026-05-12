import { useCallback, useEffect, useState } from 'react';

import { getRecentClientErrors } from '../lib/clientErrorBuffer.js';
import type { DiagnosticInfo } from '../lib/diagnosticsTypes.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

const ISSUES_URL = 'https://github.com/NumanIbnMazid/lumen/issues/new?labels=bug&template=blank';

export function HelpDiagnosticsPanel() {
  const [info, setInfo] = useState<DiagnosticInfo | null>(null);
  const [loading, setLoading] = useState(true);
  const [copied, setCopied] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    const r = await invokeWithFeedback<DiagnosticInfo>('get_diagnostic_info');
    if (r.ok) setInfo(r.data);
    else setInfo(null);
    setLoading(false);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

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
      '--- Cloud sync queue (local, brief 0014) ---',
      `Total sync_state rows: ${info?.syncQueue.totalRows ?? '?'}`,
      `  pending_push: ${info?.syncQueue.pendingPush ?? '?'}`,
      `  in_flight: ${info?.syncQueue.inFlight ?? '?'}`,
      `  pending_delete: ${info?.syncQueue.pendingDelete ?? '?'}`,
      `  clean: ${info?.syncQueue.clean ?? '?'}`,
      '',
      '--- Recent UI errors (buffer) ---',
      getRecentClientErrors(),
      '',
      '--- User notes ---',
      '(Describe what you were doing when the problem occurred)',
      '',
    ];
    return lines.join('\n');
  }, [info]);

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
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Sync queue (local)</dt>
            <dd style={{ color: 'var(--lumen-text-secondary)' }}>
              {info.syncQueue.pendingPush} pending_push · {info.syncQueue.inFlight} in_flight ·{' '}
              {info.syncQueue.totalRows} rows total
            </dd>
          </dl>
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
