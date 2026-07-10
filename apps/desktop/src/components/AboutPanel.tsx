import { useCallback, useEffect, useState } from 'react';

import { APP_NAME, REPOSITORY_URL } from '../lib/brand.js';
import type { DiagnosticInfo } from '../lib/diagnosticsTypes.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

const LICENSE_URL = `${REPOSITORY_URL}/blob/main/LICENSE`;

export function AboutPanel() {
  const [info, setInfo] = useState<DiagnosticInfo | null>(null);
  const [loading, setLoading] = useState(true);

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

  const openUrl = useCallback((url: string) => {
    void invokeWithFeedback<void>('open_external_url', { url });
  }, []);

  return (
    <div className="space-y-8">
      <section>
        <h2 className="text-base font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          About {APP_NAME}
        </h2>
        <p
          className="mt-1 text-sm leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Local-first meeting companion: encrypted recordings, live captions, batch transcription,
          and AI recaps. Local recordings stay on this device; managed plans process transcription
          and AI requests through Lumen cloud and its vendor processors, while BYOK/local-only
          installs use only the providers you configure.
        </p>
      </section>

      {loading ? (
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading…
        </p>
      ) : info ? (
        <section className="glass rounded-2xl p-5 space-y-4">
          <div className="flex flex-col gap-1">
            <span
              className="text-[10px] font-semibold uppercase tracking-wider"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Version
            </span>
            <span
              className="text-2xl font-bold tabular-nums tracking-tight"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              {info.appVersion}
            </span>
          </div>
          <dl className="grid gap-2 text-xs sm:grid-cols-[140px_1fr]">
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Platform</dt>
            <dd style={{ color: 'var(--lumen-text-primary)' }}>
              {info.platform} ({info.arch})
            </dd>
            <dt style={{ color: 'var(--lumen-text-muted)' }}>Bundle identifier</dt>
            <dd className="break-all font-mono" style={{ color: 'var(--lumen-text-secondary)' }}>
              {info.bundleIdentifier}
            </dd>
          </dl>
          <p className="text-[11px] leading-snug" style={{ color: 'var(--lumen-text-muted)' }}>
            This matches the version embedded in the native binary (
            <code className="font-mono text-[10px]">CARGO_PKG_VERSION</code>) and is included
            automatically when you copy a diagnostic report from the Help tab.
          </p>
        </section>
      ) : (
        <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Could not load version information.
        </p>
      )}

      <section className="flex flex-wrap gap-3">
        <button
          type="button"
          onClick={() => openUrl(REPOSITORY_URL)}
          className="rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            color: 'var(--lumen-text-primary)',
          }}
        >
          GitHub repository
        </button>
        <button
          type="button"
          onClick={() => openUrl(`${REPOSITORY_URL}/releases`)}
          className="lumen-interactive-hover rounded-xl px-4 py-2.5 text-sm font-medium"
          style={{
            color: 'var(--lumen-text-primary)',
            background:
              'linear-gradient(to right, color-mix(in srgb, var(--lumen-accent-from) 28%, transparent), color-mix(in srgb, var(--lumen-accent-to) 18%, transparent))',
          }}
        >
          Downloads & release notes
        </button>
        <button
          type="button"
          onClick={() => openUrl(LICENSE_URL)}
          className="rounded-xl border px-4 py-2.5 text-sm font-medium transition-colors lumen-interactive-hover"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            color: 'var(--lumen-text-primary)',
          }}
        >
          License
        </button>
      </section>
    </div>
  );
}
