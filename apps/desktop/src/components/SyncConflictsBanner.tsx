/**
 * Session-scoped sync conflict banner — shown on Session detail when this
 * meeting has unresolved `sync_conflict` rows.
 */

import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

import { SyncConflictResolveDialog, type SyncConflictRow } from './SyncConflictResolveDialog.js';

interface Props {
  meetingId: string | null;
  /** Session title for the resolution dialog header. */
  meetingTitle?: string | null;
}

const POLL_INTERVAL_MS = 8_000;

export function SyncConflictsBanner({ meetingId, meetingTitle }: Props) {
  const [rows, setRows] = useState<SyncConflictRow[]>([]);
  const [dialogOpen, setDialogOpen] = useState(false);

  const refresh = useCallback(async () => {
    if (!meetingId) {
      setRows([]);
      return;
    }
    try {
      const result = await invoke<SyncConflictRow[]>('list_meeting_conflicts', {
        meeting_id: meetingId,
        meetingId,
      });
      setRows(result ?? []);
    } catch {
      setRows([]);
    }
  }, [meetingId]);

  useEffect(() => {
    if (!meetingId) return undefined;
    void refresh();
    const id = window.setInterval(refresh, POLL_INTERVAL_MS);
    return () => window.clearInterval(id);
  }, [meetingId, refresh]);

  useEffect(() => {
    if (rows.length === 0) setDialogOpen(false);
  }, [rows.length]);

  const onResolved = useCallback(() => {
    void refresh();
  }, [refresh]);

  if (rows.length === 0) {
    return null;
  }

  return (
    <>
      <output
        className="mb-3 flex flex-col gap-2 rounded-xl border px-3.5 py-3 text-sm sm:flex-row sm:items-center sm:justify-between"
        style={{
          borderColor: 'var(--lumen-status-warn-border)',
          backgroundColor: 'var(--lumen-status-warn-bg)',
          color: 'var(--lumen-status-warn-text)',
        }}
        aria-live="polite"
      >
        <div className="space-y-1">
          <p className="flex items-center gap-2 font-medium">
            <svg
              className="h-4 w-4 shrink-0"
              viewBox="0 0 20 20"
              fill="currentColor"
              aria-hidden="true"
            >
              <path
                fillRule="evenodd"
                d="M8.485 2.495c.673-1.167 2.357-1.167 3.03 0l6.28 10.875c.673 1.167-.17 2.625-1.516 2.625H3.72c-1.347 0-2.189-1.458-1.515-2.625L8.485 2.495zM10 6a.75.75 0 01.75.75v3.5a.75.75 0 01-1.5 0v-3.5A.75.75 0 0110 6zm0 8a1 1 0 100-2 1 1 0 000 2z"
                clipRule="evenodd"
              />
            </svg>
            Sync paused — choose which edit to keep
          </p>
          <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
            This session was edited on another device too. Pick{' '}
            <strong style={{ color: 'var(--lumen-text-primary)' }}>this device</strong> or{' '}
            <strong style={{ color: 'var(--lumen-text-primary)' }}>the other device</strong> so
            cloud backup can continue.
          </p>
        </div>
        <button
          type="button"
          onClick={() => setDialogOpen(true)}
          className="shrink-0 rounded-lg px-3 py-2 text-xs font-semibold text-white"
          style={{
            background:
              'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
          }}
        >
          Resolve now
        </button>
      </output>

      <SyncConflictResolveDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        rows={rows}
        onResolved={onResolved}
        {...(meetingTitle != null ? { contextTitle: meetingTitle } : {})}
      />
    </>
  );
}
