import { useEffect, useMemo, useState } from 'react';
import { Link } from 'react-router-dom';

import { useSupabaseAuth } from '../hooks/useSupabaseAuth.js';
import { describeSyncStatus, useSyncStatus } from '../hooks/useSyncStatus.js';
import {
  CLOUD_SYNC_CONFLICTS_SETTINGS_LINK,
  TRANSCRIPT_BACKUP_SETTINGS_LINK,
} from '../lib/settingsNavigation.js';

type IndicatorMode = 'hidden' | 'sign_in' | 'paused' | 'progress' | 'warn' | 'unavailable';

function resolveMode(
  summary: ReturnType<typeof useSyncStatus>,
  auth: ReturnType<typeof useSupabaseAuth>
): IndicatorMode {
  if (auth !== undefined && !auth.supabaseUrlConfigured) return 'hidden';
  if (summary === null || auth === undefined) return 'progress';
  if (summary.status === 'unavailable') return 'unavailable';
  if (summary.status === 'disabled') return 'hidden';
  if (summary.status === 'signed_out' || !auth.signedIn) return 'sign_in';
  if (summary.cloudSyncPaused) return 'paused';
  if (summary.status === 'synced') return 'hidden';
  if (describeSyncStatus(summary).action === 'transcript_backup') return 'warn';
  if (summary.status === 'syncing' || summary.status === 'pending') return 'progress';
  if (summary.status === 'conflict' || summary.status === 'offline') return 'warn';
  return 'hidden';
}

function CloudIcon({ mode }: { mode: IndicatorMode }) {
  const stroke = 'currentColor';
  const common = {
    width: 14,
    height: 14,
    viewBox: '0 0 24 24',
    fill: 'none',
    stroke,
    strokeWidth: 2,
    strokeLinecap: 'round' as const,
    strokeLinejoin: 'round' as const,
    'aria-hidden': true,
  };
  if (mode === 'paused') {
    return (
      <svg {...common}>
        <title>Cloud sync paused</title>
        <path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" />
        <path d="M9 12h2v5H9zM13 12h2v5h-2z" />
      </svg>
    );
  }
  if (mode === 'sign_in') {
    return (
      <svg {...common}>
        <title>Sign in to cloud</title>
        <path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" />
        <path d="M12 11v6M9 14h6" />
      </svg>
    );
  }
  return (
    <svg {...common}>
      <title>Cloud sync</title>
      <path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" />
    </svg>
  );
}

/**
 * Compact cloud control in the main window header. Opens Storage & backup settings; shows only when
 * the user should notice sync (sign-in, pause, activity, or errors) — steady "saved" stays hidden.
 */
export function CloudSyncActivityIndicator() {
  const summary = useSyncStatus();
  const auth = useSupabaseAuth();
  const mode = useMemo(() => resolveMode(summary, auth), [summary, auth]);
  const [visibleMode, setVisibleMode] = useState<IndicatorMode>(mode);

  // Avoid flicker when status flaps syncing ↔ saved for a fraction of a second.
  useEffect(() => {
    if (mode === 'hidden') {
      const t = window.setTimeout(() => setVisibleMode('hidden'), 600);
      return () => window.clearTimeout(t);
    }
    setVisibleMode(mode);
    return undefined;
  }, [mode]);

  if (auth?.supabaseUrlConfigured === false || visibleMode === 'hidden') return null;

  const { headline, detail, action } = describeSyncStatus(summary);
  const title =
    visibleMode === 'sign_in'
      ? 'Sign in to back up your library'
      : visibleMode === 'paused'
        ? 'Cloud sync is paused — open settings'
        : action === 'transcript_backup'
          ? `${headline}. ${detail}`
          : (summary?.message ?? headline);

  const color =
    visibleMode === 'warn' || visibleMode === 'unavailable'
      ? 'var(--lumen-status-warn-text)'
      : visibleMode === 'sign_in'
        ? 'var(--lumen-text-muted)'
        : visibleMode === 'paused'
          ? 'var(--lumen-text-secondary)'
          : 'var(--lumen-status-info-text)';

  const label =
    visibleMode === 'sign_in'
      ? 'Sign in'
      : visibleMode === 'paused'
        ? 'Paused'
        : summary?.status === 'conflict'
          ? 'Review conflicts'
          : visibleMode === 'progress'
            ? headline.length > 28
              ? 'Syncing…'
              : headline
            : headline;

  const settingsLink =
    summary?.status === 'conflict'
      ? CLOUD_SYNC_CONFLICTS_SETTINGS_LINK
      : action === 'transcript_backup' && visibleMode === 'warn'
        ? TRANSCRIPT_BACKUP_SETTINGS_LINK
        : { pathname: '/settings', search: '?tab=cloudSync' };

  return (
    <Link
      to={settingsLink}
      className="absolute right-3 top-3 z-20 flex max-w-[min(14rem,42vw)] items-center gap-2 rounded-full border px-2.5 py-1 text-[11px] font-medium glass lumen-interactive-hover"
      style={{
        borderColor: 'var(--lumen-glass-border)',
        color,
      }}
      title={title}
      aria-label={title}
    >
      {visibleMode === 'progress' ? (
        <span className="lumen-spinner !h-3.5 !w-3.5 !border-2 shrink-0" aria-hidden />
      ) : (
        <span className="shrink-0" style={{ color }}>
          <CloudIcon mode={visibleMode} />
        </span>
      )}
      <span className="truncate" style={{ color }}>
        {label}
      </span>
    </Link>
  );
}
