import { useMemo, useState } from 'react';
import { Link } from 'react-router-dom';

import {
  countConflictSessions,
  useSyncConflictResolution,
} from '../hooks/useSyncConflictResolution.js';
import { useUnresolvedSyncConflicts } from '../hooks/useUnresolvedSyncConflicts.js';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';
import {
  conflictGroupKey,
  conflictRowLabel,
  humanConflictTable,
} from '../lib/syncConflictTypes.js';
import { SyncConflictBulkActions } from './SyncConflictBulkActions.js';
import { SyncConflictResolveDialog } from './SyncConflictResolveDialog.js';

type Props = {
  signedIn: boolean;
};

/**
 * Settings callout when cloud sync is blocked by unresolved edit conflicts.
 * Lists affected sessions and opens the shared resolution dialog.
 */
export function CloudSyncConflictsSection({ signedIn }: Props) {
  const { rows, count, refresh } = useUnresolvedSyncConflicts(signedIn);
  const [dialogOpen, setDialogOpen] = useState(false);
  const { resolveAll, bulkBusy, error, isBusy } = useSyncConflictResolution(async () => {
    await refresh();
  });
  const sessionCount = countConflictSessions(rows);

  const grouped = useMemo(() => {
    const byEntity = new Map<string, typeof rows>();
    for (const row of rows) {
      const key = conflictGroupKey(row);
      const list = byEntity.get(key) ?? [];
      list.push(row);
      byEntity.set(key, list);
    }
    return [...byEntity.entries()];
  }, [rows]);

  if (!signedIn || count === 0) return null;

  return (
    <>
      <section
        id="cloud-sync-conflicts"
        tabIndex={-1}
        className="rounded-2xl border px-4 py-4 space-y-4 scroll-mt-6 outline-none"
        style={{
          borderColor: 'var(--lumen-status-warn-border)',
          backgroundColor: 'var(--lumen-status-warn-bg)',
        }}
        aria-labelledby="cloud-sync-conflicts-heading"
      >
        <div>
          <h3
            id="cloud-sync-conflicts-heading"
            className="text-sm font-semibold"
            style={{ color: 'var(--lumen-status-warn-text)' }}
          >
            {count === 1 ? '1 session needs your decision' : `${count} sessions need your decision`}
          </h3>
          <p
            className="mt-1 text-sm leading-relaxed"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Two devices edited the same session. Cloud sync is paused for those sessions until you
            pick which version to keep.
          </p>
        </div>

        <ol
          className="list-decimal space-y-1 pl-5 text-sm leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          <li>
            {sessionCount >= 2 ? (
              <>
                Choose{' '}
                <strong style={{ color: 'var(--lumen-text-primary)' }}>
                  Keep all on this device
                </strong>
                ,{' '}
                <strong style={{ color: 'var(--lumen-text-primary)' }}>
                  Keep all on other devices
                </strong>
                , or pick per session below.
              </>
            ) : (
              <>
                Choose{' '}
                <strong style={{ color: 'var(--lumen-text-primary)' }}>Keep this device</strong> or{' '}
                <strong style={{ color: 'var(--lumen-text-primary)' }}>Keep other device</strong>.
              </>
            )}
          </li>
          <li>Lumen uploads your choice and sync continues.</li>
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

        {sessionCount >= 2 ? (
          <p className="text-xs font-medium" style={{ color: 'var(--lumen-text-muted)' }}>
            Or resolve one session at a time
          </p>
        ) : null}

        <ul className="space-y-2">
          {grouped.map(([groupKey, entityRows]) => {
            const first = entityRows[0];
            const title = first ? conflictRowLabel(first, fallbackMeetingTitle) : groupKey;
            const meetingId = first?.meetingId ?? null;
            const kind = humanConflictTable(first?.tableName ?? '').toLowerCase();
            return (
              <li
                key={groupKey}
                className="flex flex-col gap-2 rounded-xl border px-3 py-2.5 sm:flex-row sm:items-center sm:justify-between"
                style={{
                  borderColor: 'var(--lumen-popover-border)',
                  backgroundColor: 'var(--lumen-popover-fill)',
                }}
              >
                <div className="min-w-0">
                  <p
                    className="truncate text-sm font-medium"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    {title}
                  </p>
                  <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                    {entityRows.length === 1
                      ? `${kind} conflict`
                      : `${entityRows.length} ${kind} conflicts`}
                  </p>
                </div>
                <div className="flex shrink-0 gap-2">
                  {meetingId ? (
                    <Link
                      to={`/sessions/${meetingId}`}
                      className="rounded-lg border px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
                      style={{
                        borderColor: 'var(--lumen-popover-border)',
                        color: 'var(--lumen-text-primary)',
                      }}
                    >
                      Open session
                    </Link>
                  ) : null}
                  <button
                    type="button"
                    onClick={() => setDialogOpen(true)}
                    className="rounded-lg px-3 py-1.5 text-xs font-semibold text-white"
                    style={{
                      background:
                        'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                    }}
                  >
                    Resolve
                  </button>
                </div>
              </li>
            );
          })}
        </ul>

        <button
          type="button"
          onClick={() => setDialogOpen(true)}
          className="w-full rounded-xl border px-4 py-2.5 text-sm font-semibold lumen-interactive-hover sm:w-auto"
          style={{
            borderColor: 'var(--lumen-popover-border)',
            color: 'var(--lumen-text-primary)',
            backgroundColor: 'var(--lumen-popover-fill)',
          }}
        >
          Review all conflicts…
        </button>
      </section>

      <SyncConflictResolveDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        rows={rows}
        onResolved={async () => {
          await refresh();
        }}
      />
    </>
  );
}
