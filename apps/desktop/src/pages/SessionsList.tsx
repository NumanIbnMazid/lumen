import { invoke } from '@tauri-apps/api/core';
import { useCallback, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { SparkButton } from '../components/SparkButton.js';
import {
  type SessionRow,
  formatDuration,
  formatSessionDate,
  useSessions,
} from '../hooks/useSessions.js';

export function SessionsList() {
  const { sessions, loading, activeMeetingId, reload } = useSessions();
  const navigate = useNavigate();

  return (
    <div className="flex h-full flex-col px-8 py-8 overflow-y-auto">
      <div className="fade-up space-y-6">
        {/* Header */}
        <div className="flex items-center justify-between">
          <div>
            <h1
              className="text-2xl font-bold tracking-tight"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              Recordings
            </h1>
            <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
              {sessions.length > 0
                ? `${sessions.length} recording${sessions.length === 1 ? '' : 's'}`
                : 'All your recordings'}
            </p>
          </div>
          <div className="w-32">
            <SparkButton />
          </div>
        </div>

        {/* List */}
        {loading ? (
          <SessionsSkeleton />
        ) : sessions.length === 0 ? (
          <EmptyState />
        ) : (
          <div className="space-y-2">
            {/* Live row pinned at top */}
            {activeMeetingId && (
              <LiveRow onClick={() => navigate(`/sessions/${activeMeetingId}`)} />
            )}
            {sessions.map((s) => (
              <SessionCard
                key={s.id}
                session={s}
                isActive={s.id === activeMeetingId}
                onClick={() => navigate(`/sessions/${s.id}`)}
                onRename={reload}
                onDelete={reload}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

function LiveRow({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="w-full text-left glass rounded-2xl px-5 py-4 transition-all hover:bg-white/[0.04] active:scale-[0.995] ring-1 ring-rose-500/30"
    >
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-3">
          <span className="relative flex h-2 w-2">
            <span className="absolute inset-0 animate-ping rounded-full bg-rose-400 opacity-75" />
            <span className="relative h-2 w-2 rounded-full bg-rose-400" />
          </span>
          <span className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
            Live recording in progress
          </span>
        </div>
        <span className="text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
          Jump to session →
        </span>
      </div>
    </button>
  );
}

function SessionCard({
  session,
  isActive,
  onClick,
  onRename,
  onDelete,
}: {
  session: SessionRow;
  isActive: boolean;
  onClick: () => void;
  onRename: () => void;
  onDelete: () => void;
}) {
  const [renaming, setRenaming] = useState(false);
  const [renameValue, setRenameValue] = useState('');
  const [confirming, setConfirming] = useState(false);

  const displayTitle = session.title ?? `Recording ${session.id.slice(0, 6)}`;

  const startRename = useCallback(
    (e: React.MouseEvent) => {
      e.stopPropagation();
      setRenameValue(displayTitle);
      setRenaming(true);
    },
    [displayTitle]
  );

  const submitRename = useCallback(async () => {
    if (!renameValue.trim()) {
      setRenaming(false);
      return;
    }
    await invoke('rename_meeting', { id: session.id, title: renameValue.trim() }).catch(() => {});
    setRenaming(false);
    onRename();
  }, [renameValue, session.id, onRename]);

  const confirmDelete = useCallback(
    async (e: React.MouseEvent) => {
      e.stopPropagation();
      if (!confirming) {
        setConfirming(true);
        setTimeout(() => setConfirming(false), 3000);
        return;
      }
      await invoke('delete_meeting', { id: session.id }).catch(() => {});
      onDelete();
    },
    [confirming, session.id, onDelete]
  );

  const statusPill = isActive ? (
    <span className="rounded-full bg-rose-500/15 px-2 py-0.5 text-[10px] font-medium text-rose-300">
      Live
    </span>
  ) : session.status === 'done' ? (
    <span className="rounded-full bg-emerald-500/10 px-2 py-0.5 text-[10px] font-medium text-emerald-400">
      Done
    </span>
  ) : (
    <span
      className="rounded-full bg-white/[0.08] px-2 py-0.5 text-[10px] font-medium"
      style={{ color: 'var(--lumen-text-tertiary)' }}
    >
      {session.status}
    </span>
  );

  return (
    <div className="group glass rounded-2xl transition-all active:scale-[0.995] relative overflow-hidden">
      {!renaming && (
        <button
          type="button"
          onClick={onClick}
          className="absolute inset-0 hover:bg-white/[0.04] transition-colors"
          aria-label={`Open recording ${displayTitle}`}
        />
      )}
      <div className="relative z-10 px-5 py-4 flex items-start justify-between gap-4">
        <div className="flex-1 min-w-0">
          {renaming ? (
            <input
              // biome-ignore lint/a11y/noAutofocus: user triggered inline rename, focus is expected
              autoFocus
              type="text"
              value={renameValue}
              onChange={(e) => setRenameValue(e.target.value)}
              onBlur={() => void submitRename()}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void submitRename();
                if (e.key === 'Escape') setRenaming(false);
                e.stopPropagation();
              }}
              onClick={(e) => e.stopPropagation()}
              className="glass-input w-full rounded-lg px-2 py-0.5 text-sm font-medium outline-none focus:glass-input-focus"
              style={{ color: 'var(--lumen-text-primary)' }}
            />
          ) : (
            <p
              className="truncate text-sm font-medium"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              {displayTitle}
            </p>
          )}
          <div
            className="mt-1 flex items-center gap-2.5 text-xs"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            <span>{formatSessionDate(session.createdAt)}</span>
            {session.durationMs != null && (
              <>
                <span>·</span>
                <span>{formatDuration(session.durationMs)}</span>
              </>
            )}
            {session.segmentCount > 0 && (
              <>
                <span>·</span>
                <span>{session.segmentCount} segments</span>
              </>
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {statusPill}
          <button
            type="button"
            onClick={startRename}
            title="Rename"
            className="rounded-lg p-1 opacity-0 transition-opacity group-hover:opacity-100 hover:bg-white/[0.08]"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            <svg viewBox="0 0 16 16" fill="none" className="h-3.5 w-3.5" aria-hidden="true">
              <path
                d="M11.013 1.427a1.75 1.75 0 012.474 0l.086.086a1.75 1.75 0 010 2.474l-8.61 8.61a.75.75 0 01-.38.21l-3 .75a.75.75 0 01-.916-.915l.75-3a.75.75 0 01.21-.38l8.61-8.61z"
                stroke="currentColor"
                strokeWidth="1.2"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          </button>
          <button
            type="button"
            onClick={confirmDelete}
            title={confirming ? 'Click again to confirm delete' : 'Delete'}
            className={[
              'rounded-lg p-1 opacity-0 transition-all group-hover:opacity-100 hover:bg-white/[0.08]',
              confirming ? 'opacity-100 text-rose-400' : '',
            ].join(' ')}
            style={confirming ? {} : { color: 'var(--lumen-text-tertiary)' }}
          >
            <svg viewBox="0 0 16 16" fill="none" className="h-3.5 w-3.5" aria-hidden="true">
              <path
                d="M6.5 1.75a.25.25 0 01.25-.25h2.5a.25.25 0 01.25.25V3h-3V1.75zm4.5 0V3h2.25a.75.75 0 010 1.5H2.75a.75.75 0 010-1.5H5V1.75C5 .784 5.784 0 6.75 0h2.5C10.216 0 11 .784 11 1.75zM4.496 6.675a.75.75 0 10-1.492.15l.66 6.6A1.75 1.75 0 005.41 15h5.178a1.75 1.75 0 001.746-1.577l.66-6.6a.75.75 0 00-1.492-.149l-.66 6.6a.25.25 0 01-.249.226H5.41a.25.25 0 01-.249-.226l-.66-6.6z"
                fill="currentColor"
              />
            </svg>
          </button>
        </div>
      </div>
    </div>
  );
}

function SessionsSkeleton() {
  return (
    <div className="space-y-2">
      {[1, 2, 3].map((i) => (
        <div key={i} className="glass rounded-2xl px-5 py-4 animate-pulse">
          <div className="h-4 w-48 rounded-md bg-white/[0.06]" />
          <div className="mt-2 h-3 w-32 rounded-md bg-white/[0.04]" />
        </div>
      ))}
    </div>
  );
}

function EmptyState() {
  return (
    <div className="glass rounded-2xl px-8 py-16 text-center space-y-4">
      <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-full bg-white/[0.06]">
        <svg
          viewBox="0 0 20 20"
          fill="currentColor"
          className="h-5 w-5"
          style={{ color: 'var(--lumen-text-tertiary)' }}
          aria-hidden="true"
        >
          <path
            fillRule="evenodd"
            d="M2 4.75A.75.75 0 012.75 4h14.5a.75.75 0 010 1.5H2.75A.75.75 0 012 4.75zm0 10.5a.75.75 0 01.75-.75h7.5a.75.75 0 010 1.5h-7.5a.75.75 0 01-.75-.75zM2 10a.75.75 0 01.75-.75h14.5a.75.75 0 010 1.5H2.75A.75.75 0 012 10z"
            clipRule="evenodd"
          />
        </svg>
      </div>
      <div>
        <p className="text-sm font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
          No recordings yet
        </p>
        <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
          Start a new recording to get started.
        </p>
      </div>
    </div>
  );
}
