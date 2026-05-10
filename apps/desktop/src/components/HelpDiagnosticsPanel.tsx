import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

import { getRecentClientErrors } from '../lib/clientErrorBuffer.js';
import type { DiagnosticInfo } from '../lib/diagnosticsTypes.js';

const ISSUES_URL = 'https://github.com/NumanIbnMazid/lumen/issues/new?labels=bug&template=blank';

export function HelpDiagnosticsPanel() {
  const [info, setInfo] = useState<DiagnosticInfo | null>(null);
  const [loadErr, setLoadErr] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const load = useCallback(async () => {
    try {
      const row = await invoke<DiagnosticInfo>('get_diagnostic_info');
      setInfo(row);
      setLoadErr(null);
    } catch (e) {
      setLoadErr(String(e));
      setInfo(null);
    }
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
    void invoke('open_external_url', { url: ISSUES_URL }).catch(() => {});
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

      {loadErr ? (
        <p className="text-sm text-rose-300">{loadErr}</p>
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
          </dl>
        </section>
      ) : (
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading…
        </p>
      )}

      <section className="flex flex-wrap gap-3">
        <button
          type="button"
          onClick={() => void copyDiagnostics()}
          className="rounded-xl bg-gradient-to-r from-indigo-500/30 to-fuchsia-500/20 px-4 py-2.5 text-sm font-medium"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          {copied ? 'Copied' : 'Copy diagnostic report'}
        </button>
        <button
          type="button"
          onClick={() => void openIssues()}
          className="rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors hover:bg-white/[0.06]"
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
          Log files (standard locations)
        </h3>
        <ul
          className="mt-2 list-disc space-y-1 pl-5 text-xs leading-relaxed"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          <li>
            <strong className="font-medium text-[var(--lumen-text-secondary)]">macOS:</strong>{' '}
            <code className="font-mono">~/Library/Logs/app.lumen.desktop/logs/</code>
          </li>
          <li>
            <strong className="font-medium text-[var(--lumen-text-secondary)]">Windows:</strong>{' '}
            <code className="font-mono">%LOCALAPPDATA%\app.lumen.desktop\logs\</code>
          </li>
          <li>
            <strong className="font-medium text-[var(--lumen-text-secondary)]">Linux:</strong>{' '}
            <code className="font-mono">~/.local/share/app.lumen.desktop/logs/</code>
          </li>
        </ul>
      </section>
    </div>
  );
}
