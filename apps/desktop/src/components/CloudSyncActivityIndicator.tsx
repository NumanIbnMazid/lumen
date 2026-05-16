import { Link } from 'react-router-dom';

import { describeSyncStatus, useSyncStatus } from '../hooks/useSyncStatus.js';

/**
 * Small unobtrusive pill in the top-right of the main window when cloud sync is mid-flight or
 * has queued changes. Hidden in the steady "everything saved" state — the goal is "the user
 * shouldn't have to think about sync" not "constant status chrome".
 */
export function CloudSyncActivityIndicator() {
  const summary = useSyncStatus();
  if (summary === null) {
    return (
      <output
        className="pointer-events-none absolute right-3 top-3 z-20 flex items-center gap-2 rounded-full border px-2.5 py-1 text-[11px] font-medium glass"
        aria-live="polite"
        aria-busy="true"
        style={{
          borderColor: 'var(--lumen-glass-border)',
          color: 'var(--lumen-text-muted)',
        }}
        title="Loading sync status"
      >
        <span className="lumen-spinner !h-3 !w-3 !border-2" aria-hidden />
        <span>…</span>
      </output>
    );
  }
  if (summary.status === 'unavailable') {
    const { headline } = describeSyncStatus(summary);
    return (
      <Link
        to="/settings"
        className="absolute right-3 top-3 z-20 flex items-center gap-2 rounded-full border px-2.5 py-1 text-[11px] font-medium glass lumen-interactive-hover"
        style={{
          borderColor: 'var(--lumen-glass-border)',
          color: 'var(--lumen-status-warn-text)',
        }}
        title={summary.message ?? headline}
      >
        {headline}
      </Link>
    );
  }
  if (summary.status === 'disabled') return null;
  if (summary.status === 'signed_out') {
    return (
      <Link
        to="/sign-in"
        className="absolute right-3 top-3 z-20 rounded-full border px-2.5 py-1 text-[11px] font-medium glass lumen-interactive-hover"
        style={{
          borderColor: 'var(--lumen-glass-border)',
          color: 'var(--lumen-text-muted)',
        }}
      >
        Cloud paused
      </Link>
    );
  }
  if (summary.status === 'synced') return null;

  const { headline, tone } = describeSyncStatus(summary);
  const isProgress = tone === 'progress';
  const color =
    tone === 'progress'
      ? 'var(--lumen-status-info-text)'
      : tone === 'warn'
        ? 'var(--lumen-status-warn-text)'
        : 'var(--lumen-text-secondary)';

  return (
    <output
      className="pointer-events-none absolute right-3 top-3 z-20 flex items-center gap-2 rounded-full border px-2.5 py-1 text-[11px] font-medium glass"
      style={{
        borderColor: 'var(--lumen-glass-border)',
        color: 'var(--lumen-text-secondary)',
      }}
      title={summary.message ?? headline}
      aria-live="polite"
    >
      {isProgress ? (
        <span className="lumen-spinner !h-3 !w-3 !border-2" aria-hidden />
      ) : (
        <span
          className="h-2 w-2 shrink-0 rounded-full"
          style={{ backgroundColor: color }}
          aria-hidden
        />
      )}
      <span style={{ color }}>{headline}</span>
    </output>
  );
}
