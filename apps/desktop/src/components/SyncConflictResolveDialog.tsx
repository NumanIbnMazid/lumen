import { createPortal } from 'react-dom';
import { Link } from 'react-router-dom';

import {
  countConflictSessions,
  useSyncConflictResolution,
} from '../hooks/useSyncConflictResolution.js';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';
import { type SyncConflictRow, conflictRowLabel } from '../lib/syncConflictTypes.js';
import { SyncConflictBulkActions } from './SyncConflictBulkActions.js';

export type { SyncConflictRow };

function formatObservedAt(unixMs: number): string {
  try {
    return new Date(unixMs).toLocaleString();
  } catch {
    return '—';
  }
}

function humanTableName(tableName: string): string {
  if (tableName === 'transcript_document') return 'Transcript';
  return tableName.replace(/_/g, ' ');
}

type Props = {
  open: boolean;
  onClose: () => void;
  rows: SyncConflictRow[];
  onResolved?: () => void | Promise<void>;
  /** When set, shown in the dialog header (e.g. session title). */
  contextTitle?: string;
};

export function SyncConflictResolveDialog({
  open,
  onClose,
  rows,
  onResolved,
  contextTitle,
}: Props) {
  const { resolveOne, resolveAll, resolvingId, bulkBusy, error, isBusy } =
    useSyncConflictResolution(onResolved);
  const sessionCount = countConflictSessions(rows);

  if (!open || rows.length === 0 || typeof document === 'undefined') return null;

  return createPortal(
    <dialog
      open
      className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center px-4 sm:px-6"
      style={{
        background: 'var(--lumen-modal-scrim)',
        border: 'none',
        maxWidth: 'none',
        maxHeight: 'none',
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape') onClose();
      }}
      aria-labelledby="sync-conflict-dialog-title"
    >
      <div
        className="relative flex max-h-[min(90vh,640px)] w-full max-w-lg flex-col overflow-hidden rounded-2xl lumen-popover-panel shadow-2xl"
        role="document"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => e.stopPropagation()}
      >
        <header
          className="shrink-0 border-b px-5 py-4"
          style={{ borderColor: 'var(--lumen-popover-border)' }}
        >
          <div className="flex items-start justify-between gap-3">
            <div>
              <h2
                id="sync-conflict-dialog-title"
                className="text-base font-semibold"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                Resolve sync conflict
              </h2>
              {contextTitle ? (
                <p className="mt-0.5 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
                  {contextTitle}
                </p>
              ) : null}
            </div>
            <button
              type="button"
              onClick={onClose}
              className="shrink-0 rounded-lg px-2 py-1 text-xs lumen-interactive-hover"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Close
            </button>
          </div>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4 space-y-4">
          <div
            className="rounded-xl border px-3.5 py-3 text-sm leading-relaxed"
            style={{
              borderColor: 'var(--lumen-status-info-border)',
              backgroundColor: 'var(--lumen-status-info-bg)',
              color: 'var(--lumen-status-info-text)',
            }}
          >
            <p className="font-medium">What happened</p>
            <p className="mt-1">
              This session was edited on two devices at the same time. Lumen paused cloud sync so
              nothing is overwritten silently.
            </p>
          </div>

          <ol
            className="list-decimal space-y-1.5 pl-5 text-sm leading-relaxed"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            <li>Compare the options below — there is no side-by-side diff yet.</li>
            <li>
              <strong style={{ color: 'var(--lumen-text-primary)' }}>Keep this device</strong> —
              keeps the transcript as it is on this computer and uploads it.
            </li>
            <li>
              <strong style={{ color: 'var(--lumen-text-primary)' }}>Keep other device</strong> —
              replaces this session&apos;s transcript with the version from your other device.
            </li>
            <li>Sync resumes automatically after you choose.</li>
          </ol>

          <SyncConflictBulkActions
            sessionCount={sessionCount}
            conflictCount={rows.length}
            busy={bulkBusy}
            disabled={isBusy}
            onResolveAll={(resolution) => void resolveAll(rows, resolution)}
          />

          {error ? (
            <p
              className="rounded-lg border px-3 py-2 text-xs"
              style={{
                borderColor: 'var(--lumen-status-warn-border)',
                backgroundColor: 'var(--lumen-status-warn-bg)',
                color: 'var(--lumen-status-warn-text)',
              }}
              role="alert"
            >
              {error}
            </p>
          ) : null}

          {sessionCount >= 2 || rows.length >= 2 ? (
            <p
              className="text-xs font-medium uppercase tracking-wide"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Or choose per session
            </p>
          ) : null}

          <ul className="space-y-3">
            {rows.map((row) => {
              const title = row.meetingId
                ? row.meetingTitle?.trim() || contextTitle || fallbackMeetingTitle(row.meetingId)
                : conflictRowLabel(row, fallbackMeetingTitle);
              return (
                <li
                  key={row.id}
                  className="rounded-xl border px-3.5 py-3 space-y-3"
                  style={{
                    borderColor: 'var(--lumen-popover-border)',
                    backgroundColor: 'var(--lumen-input-fill)',
                  }}
                >
                  <div className="flex flex-col gap-1 sm:flex-row sm:items-start sm:justify-between">
                    <div>
                      <p
                        className="text-sm font-medium"
                        style={{ color: 'var(--lumen-text-primary)' }}
                      >
                        {title}
                      </p>
                      <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                        {humanTableName(row.tableName)} · this device v{row.localVersion} · cloud v
                        {row.remoteVersion} · {formatObservedAt(row.observedAt)}
                      </p>
                    </div>
                    {row.meetingId ? (
                      <Link
                        to={`/sessions/${row.meetingId}`}
                        className="text-xs font-medium underline underline-offset-2 shrink-0"
                        style={{ color: 'var(--lumen-status-info-text)' }}
                        onClick={onClose}
                      >
                        Open session
                      </Link>
                    ) : null}
                  </div>
                  <div className="flex flex-col gap-2 sm:flex-row">
                    <button
                      type="button"
                      onClick={() => void resolveOne(row.id, 'keep_local')}
                      disabled={isBusy}
                      className="flex-1 rounded-lg px-3 py-2.5 text-sm font-semibold text-white disabled:opacity-60"
                      style={{
                        background:
                          'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                      }}
                    >
                      {resolvingId === row.id && bulkBusy === null
                        ? 'Applying…'
                        : 'Keep this device'}
                    </button>
                    <button
                      type="button"
                      onClick={() => void resolveOne(row.id, 'keep_remote')}
                      disabled={isBusy}
                      className="flex-1 rounded-lg border px-3 py-2.5 text-sm font-medium lumen-interactive-hover disabled:opacity-60"
                      style={{
                        borderColor: 'var(--lumen-popover-border)',
                        color: 'var(--lumen-text-primary)',
                      }}
                    >
                      Keep other device
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </div>
      </div>
    </dialog>,
    document.body
  );
}
