import { useCallback, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { ErrorNotice } from '../components/ErrorNotice.js';
import { PageHeader } from '../components/ui/index.js';
import {
  type SessionRow,
  formatDuration,
  formatSessionDate,
  useTrashedSessions,
} from '../hooks/useSessions.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';

export function TrashList() {
  const { sessions, loading, loadError, reload } = useTrashedSessions();
  const navigate = useNavigate();
  const [emptying, setEmptying] = useState(false);
  const [emptyTrashConfirmOpen, setEmptyTrashConfirmOpen] = useState(false);
  const [restoreId, setRestoreId] = useState<string | null>(null);
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [working, setWorking] = useState(false);

  const openSession = useCallback(
    (s: SessionRow) => {
      navigate(`/sessions/${s.id}`, { state: { session: s } });
    },
    [navigate]
  );

  const onRestore = useCallback(
    async (id: string) => {
      setRestoreId(id);
      setWorking(true);
      try {
        const r = await invokeWithFeedback<void>('restore_meeting', { id });
        if (r.ok) await reload();
      } finally {
        setWorking(false);
        setRestoreId(null);
      }
    },
    [reload]
  );

  const onPermaDelete = useCallback(
    async (id: string) => {
      setWorking(true);
      try {
        const r = await invokeWithFeedback<void>('permanently_delete_meeting', { id });
        if (r.ok) {
          setDeleteId(null);
          await reload();
        }
      } finally {
        setWorking(false);
      }
    },
    [reload]
  );

  const onEmptyTrash = useCallback(async () => {
    setEmptying(true);
    try {
      const r = await invokeWithFeedback<number>('empty_trash');
      if (r.ok) {
        setEmptyTrashConfirmOpen(false);
        await reload();
      }
    } finally {
      setEmptying(false);
    }
  }, [reload]);

  return (
    <div className="flex min-h-0 w-full flex-1 flex-col overflow-y-auto px-8 py-8">
      <div className="fade-up mx-auto w-full max-w-2xl space-y-6">
        <PageHeader
          title="Trash"
          subtitle="Sessions stay here for 30 days, then are removed automatically. You can restore them to your library anytime before then."
        />

        {sessions.length > 0 && (
          <div className="flex justify-end">
            <button
              type="button"
              onClick={() => setEmptyTrashConfirmOpen(true)}
              disabled={emptying}
              className="lumen-btn-danger rounded-xl px-4 py-2 text-sm font-medium disabled:opacity-50"
            >
              Empty Trash
            </button>
          </div>
        )}

        {loadError && (
          <ErrorNotice
            key={loadError.reference}
            error={loadError}
            title="Could not load Trash"
            onRetry={() => void reload()}
            retryLabel="Retry loading Trash"
            busy={loading}
          />
        )}
        {loading ? (
          <div className="flex justify-center py-16">
            <span className="lumen-spinner h-8 w-8 border-2" />
          </div>
        ) : sessions.length === 0 && loadError ? null : sessions.length === 0 ? (
          <div
            className="glass rounded-2xl px-6 py-12 text-center text-sm"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            Trash is empty.
          </div>
        ) : (
          <ul className="space-y-3" aria-label="Trashed sessions">
            {sessions.map((s) => {
              const displayTitle = s.title ?? fallbackMeetingTitle(s.id);
              const deletedAt = s.deletedAt ?? 0;
              return (
                <li key={s.id}>
                  <div className="glass flex flex-col gap-3 rounded-2xl p-4 sm:flex-row sm:items-center sm:justify-between">
                    <button
                      type="button"
                      onClick={() => openSession(s)}
                      className="min-w-0 flex-1 text-left transition-opacity hover:opacity-90"
                    >
                      <p
                        className="truncate font-medium"
                        style={{ color: 'var(--lumen-text-primary)' }}
                      >
                        {displayTitle}
                      </p>
                      <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
                        Moved to Trash {deletedAt ? formatSessionDate(deletedAt) : '—'}
                        {s.durationMs != null ? <> · {formatDuration(s.durationMs)}</> : null}
                      </p>
                    </button>
                    <div className="flex shrink-0 flex-wrap gap-2">
                      <button
                        type="button"
                        onClick={() => void onRestore(s.id)}
                        disabled={working && restoreId === s.id}
                        className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                        style={{
                          color: 'var(--lumen-text-primary)',
                          backgroundColor: 'var(--lumen-hover-surface)',
                        }}
                      >
                        {working && restoreId === s.id ? 'Restoring…' : 'Restore'}
                      </button>
                      <button
                        type="button"
                        onClick={() => setDeleteId(s.id)}
                        disabled={working}
                        className="lumen-danger-hover rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                        style={{ color: 'var(--lumen-text-tertiary)' }}
                      >
                        Delete forever
                      </button>
                    </div>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      {emptyTrashConfirmOpen && (
        <dialog
          open
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="empty-trash-title"
          className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center px-4"
          style={{ background: 'var(--lumen-modal-scrim)' }}
          onClick={(e) => {
            if (e.target === e.currentTarget && !emptying) setEmptyTrashConfirmOpen(false);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && !emptying) setEmptyTrashConfirmOpen(false);
          }}
          aria-label="Empty Trash confirmation"
        >
          <div className="lumen-modal-panel max-w-md space-y-3 rounded-2xl">
            <h3 id="empty-trash-title">Empty Trash?</h3>
            <p style={{ color: 'var(--lumen-text-muted)' }}>
              This permanently deletes all {sessions.length}{' '}
              {sessions.length === 1 ? 'session' : 'sessions'} in Trash — recordings, transcripts,
              notes, and recaps. This cannot be undone.
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setEmptyTrashConfirmOpen(false)}
                disabled={emptying}
                className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => void onEmptyTrash()}
                disabled={emptying}
                className="lumen-btn-danger rounded-lg px-3 py-1.5 text-xs font-medium"
              >
                {emptying ? 'Emptying…' : 'Empty Trash'}
              </button>
            </div>
          </div>
        </dialog>
      )}

      {deleteId && (
        <dialog
          open
          className="fixed inset-0 z-[999] m-0 flex h-full w-full items-center justify-center px-4"
          style={{ background: 'var(--lumen-modal-scrim)' }}
          onClick={(e) => {
            if (e.target === e.currentTarget && !working) setDeleteId(null);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && !working) setDeleteId(null);
          }}
          aria-label="Delete permanently confirmation"
        >
          <div className="lumen-modal-panel max-w-md space-y-3 rounded-2xl">
            <h3>Delete permanently?</h3>
            <p style={{ color: 'var(--lumen-text-muted)' }}>
              This removes the recording, transcript, notes, and recap forever. This cannot be
              undone.
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setDeleteId(null)}
                disabled={working}
                className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => void onPermaDelete(deleteId)}
                disabled={working}
                className="lumen-btn-danger rounded-lg px-3 py-1.5 text-xs font-medium"
              >
                {working ? 'Deleting…' : 'Delete forever'}
              </button>
            </div>
          </div>
        </dialog>
      )}
    </div>
  );
}
