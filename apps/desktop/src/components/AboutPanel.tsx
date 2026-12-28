import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

import { APP_NAME, REPOSITORY_URL } from '../lib/brand.js';
import type { DiagnosticInfo } from '../lib/diagnosticsTypes.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

const LICENSE_URL = `${REPOSITORY_URL}/blob/main/LICENSE`;

type UpdateStatus = {
  includePrereleases: boolean | null;
  revision: number;
} & (
  | { kind: 'disabled' | 'checking' | 'current' }
  | { kind: 'downloading' | 'ready' | 'error'; detail: string }
);

function UpdateControls() {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const next = await invoke<UpdateStatus>('get_app_update_status');
        if (closed) return;
        setStatus((previous) =>
          previous && next && previous.revision > next.revision ? previous : next
        );
        if (next && next.kind !== 'disabled') {
          timer = setTimeout(refresh, 3000);
        }
      } catch {
        if (!closed) setStatus(null);
      }
    }
    void refresh();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, []);

  if (!status || status.kind === 'disabled') return null;
  const messages = {
    checking: 'Checking for updates…',
    current: 'You have the latest release.',
    downloading: 'Downloading a signed update…',
    ready: 'The update will install when you quit Lumen after your meeting.',
    error: status.kind === 'error' ? status.detail : '',
  };
  return (
    <section className="glass space-y-2 rounded-2xl p-5">
      <h3 className="text-sm font-semibold">Automatic updates</h3>
      {typeof status.includePrereleases === 'boolean' && (
        <label className="flex items-start gap-2 text-sm">
          <input
            type="checkbox"
            className="mt-1"
            checked={status.includePrereleases}
            disabled={saving}
            onChange={async (event) => {
              const include = event.currentTarget.checked;
              setSaving(true);
              try {
                const result = await invokeWithFeedback<UpdateStatus>(
                  'set_app_update_prereleases',
                  { include }
                );
                if (result.ok) setStatus(result.data);
              } finally {
                setSaving(false);
              }
            }}
          />
          <span>
            Include prereleases
            <span className="block text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
              Also download published test versions from GitHub. Changing this checks for updates
              now.
            </span>
          </span>
        </label>
      )}
      <output className="block text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
        {status.kind === 'ready' && `Version ${status.detail} is ready. `}
        {messages[status.kind]}
      </output>
      {(status.kind === 'current' || status.kind === 'error') && (
        <button
          type="button"
          className="lumen-interactive-hover rounded-xl border px-3 py-2 text-sm"
          style={{ borderColor: 'var(--lumen-glass-border)' }}
          onClick={() => {
            setStatus({ ...status, kind: 'checking' });
            void invokeWithFeedback('check_for_app_update');
          }}
        >
          Check for updates
        </button>
      )}
    </section>
  );
}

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

      <UpdateControls />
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
