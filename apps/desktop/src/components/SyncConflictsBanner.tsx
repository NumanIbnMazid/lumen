/**
 * SyncConflictsBanner — surfaces unresolved cloud-sync conflicts for one
 * meeting and lets the user pick which side wins.
 *
 * The backend's `apply_*_from_remote_pull_conn` path writes a
 * `sync_conflict` row whenever a pull-merge classifier returns
 * `Conflict` (equal row_version + updated_at + different content — see
 * brief 0018 §Phase 6). This component is the user-visible end of
 * Phase 6c: it consumes the `list_meeting_conflicts` / `resolve_meeting_conflict`
 * IPCs to clear them.
 *
 * UX rules:
 *  - When no conflicts → render nothing (no banner, no noise).
 *  - When conflicts > 0 → small amber strip with a count + a "Review"
 *    button that opens an inline modal.
 *  - Each modal row shows table, versions, observed-at and the two
 *    actions: `Keep mine` (resolution: `keep_local`) and
 *    `Keep theirs` (resolution: `keep_remote`). Resolving removes the
 *    row from the list.
 *
 * The polling interval is 8s — conflicts are rare and the modal is the
 * detailed view, so we don't need anything tighter.
 */

import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

interface MeetingConflictRow {
  id: number;
  meetingId: string;
  tableName: string;
  localVersion: number;
  remoteVersion: number;
  observedAt: number;
}

interface Props {
  meetingId: string | null;
}

const POLL_INTERVAL_MS = 8_000;

function formatObservedAt(unixMs: number): string {
  try {
    return new Date(unixMs).toLocaleString();
  } catch {
    return '—';
  }
}

export function SyncConflictsBanner({ meetingId }: Props) {
  const [rows, setRows] = useState<MeetingConflictRow[]>([]);
  const [isOpen, setIsOpen] = useState(false);
  const [resolvingId, setResolvingId] = useState<number | null>(null);

  const refresh = useCallback(async () => {
    if (!meetingId) {
      setRows([]);
      return;
    }
    try {
      const result = await invoke<MeetingConflictRow[]>('list_meeting_conflicts', {
        meeting_id: meetingId,
        meetingId,
      });
      setRows(result);
    } catch {
      // Non-fatal: the IPC failing is treated as "no conflicts to surface
      // right now"; the next poll will retry.
      setRows([]);
    }
  }, [meetingId]);

  useEffect(() => {
    if (!meetingId) return;
    void refresh();
    const id = window.setInterval(refresh, POLL_INTERVAL_MS);
    return () => window.clearInterval(id);
  }, [meetingId, refresh]);

  const resolve = useCallback(
    async (conflictId: number, resolution: 'keep_local' | 'keep_remote') => {
      setResolvingId(conflictId);
      try {
        await invoke('resolve_meeting_conflict', {
          conflict_id: conflictId,
          conflictId,
          resolution,
        });
        setRows((prev) => prev.filter((row) => row.id !== conflictId));
      } catch {
        // Refetch so the UI re-syncs against backend state if the IPC
        // failed unexpectedly (e.g. the row was resolved by another tab).
        void refresh();
      } finally {
        setResolvingId(null);
      }
    },
    [refresh]
  );

  if (rows.length === 0) {
    return null;
  }

  return (
    <>
      <output
        className="mb-3 flex items-center justify-between gap-3 rounded-lg border px-3 py-2 text-[12px]"
        style={{
          borderColor: 'var(--lumen-status-warning-border, rgba(217, 119, 6, 0.6))',
          background: 'var(--lumen-status-warning-bg, rgba(254, 240, 138, 0.18))',
          color: 'var(--lumen-status-warning-text, #b45309)',
        }}
        aria-live="polite"
      >
        <span className="flex items-center gap-2">
          <svg className="h-3.5 w-3.5" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
            <path
              fillRule="evenodd"
              d="M10 1.5l9.5 16h-19L10 1.5zm0 5.75a.75.75 0 00-.75.75v3.5a.75.75 0 001.5 0v-3.5a.75.75 0 00-.75-.75zM10 14a1 1 0 100 2 1 1 0 000-2z"
              clipRule="evenodd"
            />
          </svg>
          {rows.length === 1 ? '1 sync conflict pending' : `${rows.length} sync conflicts pending`}
        </span>
        <button
          type="button"
          onClick={() => setIsOpen(true)}
          className="rounded px-2 py-0.5 text-[11px] font-medium underline-offset-2 hover:underline"
          style={{ color: 'inherit' }}
        >
          Review
        </button>
      </output>

      {isOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center p-6">
          <button
            type="button"
            aria-label="Close sync conflicts dialog"
            className="absolute inset-0 cursor-default bg-black/40"
            onClick={() => setIsOpen(false)}
          />
          <dialog
            open
            className="glass relative max-w-2xl w-full rounded-2xl p-5"
            aria-label="Sync conflicts"
            style={{ position: 'static', border: 'none', background: 'transparent' }}
          >
            <header className="mb-3 flex items-center justify-between">
              <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
                Sync conflicts
              </h2>
              <button
                type="button"
                onClick={() => setIsOpen(false)}
                className="text-[11px] hover:underline"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Close
              </button>
            </header>
            <p className="mb-4 text-[12px]" style={{ color: 'var(--lumen-text-muted)' }}>
              Another device edited the same row at the same version. Pick which side to keep — the
              other side stays in the local backup for inspection.
            </p>
            <ul className="space-y-2">
              {rows.map((row) => (
                <li
                  key={row.id}
                  className="flex flex-col gap-2 rounded-lg border px-3 py-2 sm:flex-row sm:items-center sm:justify-between"
                  style={{
                    borderColor: 'var(--lumen-glass-border)',
                    background: 'var(--lumen-glass-fill)',
                  }}
                >
                  <div className="flex flex-col text-[12px]">
                    <span style={{ color: 'var(--lumen-text-primary)' }}>{row.tableName}</span>
                    <span style={{ color: 'var(--lumen-text-muted)' }}>
                      local v{row.localVersion} · remote v{row.remoteVersion} ·{' '}
                      {formatObservedAt(row.observedAt)}
                    </span>
                  </div>
                  <div className="flex gap-2">
                    <button
                      type="button"
                      onClick={() => resolve(row.id, 'keep_local')}
                      disabled={resolvingId === row.id}
                      className="rounded-md border px-2.5 py-1 text-[11px] font-medium disabled:opacity-60"
                      style={{
                        borderColor: 'var(--lumen-glass-border-strong)',
                        color: 'var(--lumen-text-secondary)',
                      }}
                    >
                      Keep mine
                    </button>
                    <button
                      type="button"
                      onClick={() => resolve(row.id, 'keep_remote')}
                      disabled={resolvingId === row.id}
                      className="rounded-md border px-2.5 py-1 text-[11px] font-medium disabled:opacity-60"
                      style={{
                        borderColor: 'var(--lumen-glass-border-strong)',
                        color: 'var(--lumen-text-secondary)',
                      }}
                    >
                      Keep theirs
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          </dialog>
        </div>
      )}
    </>
  );
}
