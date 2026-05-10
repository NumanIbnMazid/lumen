import { useRecording } from '../hooks/useRecording.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

interface Props {
  collapsed?: boolean;
}

export function SparkButton({ collapsed = false }: Props) {
  const { status, elapsedMs, meetingId, start } = useRecording();
  const resumeOrStart = async () => {
    const mid = await invokeWithFeedback<string | null>('get_active_meeting_id');
    const activeId = mid.ok ? mid.data : null;
    if (activeId) {
      await invokeWithFeedback<void>('open_pulse_window', {
        meeting_id: activeId,
        meetingId: activeId,
      });
      return;
    }
    await start();
  };

  const mins = Math.floor(elapsedMs / 60000)
    .toString()
    .padStart(2, '0');
  const secs = Math.floor((elapsedMs % 60000) / 1000)
    .toString()
    .padStart(2, '0');

  if (status === 'stopping') {
    return (
      <div
        className={[
          'flex items-center gap-2.5 rounded-xl px-3 py-2.5 text-sm font-medium',
          'opacity-60',
          collapsed ? 'justify-center' : 'w-full',
        ].join(' ')}
        style={{
          color: 'var(--lumen-text-muted)',
          background: 'var(--lumen-glass-fill)',
        }}
      >
        <span
          className="h-2 w-2 rounded-full shrink-0"
          style={{ background: 'var(--lumen-text-muted)' }}
        />
        {!collapsed && <span className="truncate">Stopping…</span>}
      </div>
    );
  }

  if (status === 'recording') {
    return (
      <button
        type="button"
        title="Recording in progress — click to open Pulse"
        onClick={() =>
          void invokeWithFeedback<void>('open_pulse_window', {
            meeting_id: meetingId ?? '',
            meetingId: meetingId ?? '',
          })
        }
        className={[
          'group flex items-center gap-2.5 rounded-xl px-3 py-2.5 text-sm font-medium transition-all',
          'bg-rose-500/10 hover:bg-rose-500/20',
          collapsed ? 'justify-center' : 'w-full',
        ].join(' ')}
        style={{ color: 'var(--lumen-rec)' }}
      >
        <span className="relative flex h-2 w-2 shrink-0">
          <span className="absolute inset-0 animate-ping rounded-full bg-rose-400 opacity-75" />
          <span className="relative h-2 w-2 rounded-full bg-rose-400" />
        </span>
        {!collapsed && (
          <span className="truncate">
            Recording • {mins}:{secs}
          </span>
        )}
      </button>
    );
  }

  if (status === 'paused') {
    return (
      <button
        type="button"
        title="Paused — click to open Pulse"
        onClick={() =>
          void invokeWithFeedback<void>('open_pulse_window', {
            meeting_id: meetingId ?? '',
            meetingId: meetingId ?? '',
          })
        }
        className={[
          'group flex items-center gap-2.5 rounded-xl px-3 py-2.5 text-sm font-medium transition-all',
          'bg-amber-500/10 hover:bg-amber-500/20',
          collapsed ? 'justify-center' : 'w-full',
        ].join(' ')}
        style={{ color: 'var(--lumen-warning)' }}
      >
        <span className="h-2 w-2 rounded-full bg-amber-400 shrink-0" />
        {!collapsed && (
          <span className="truncate">
            Paused • {mins}:{secs}
          </span>
        )}
      </button>
    );
  }

  return (
    <button
      type="button"
      title="Record — start a new recording (⌘N)"
      onClick={() => void resumeOrStart()}
      className={[
        'group relative overflow-hidden rounded-xl px-3 py-2.5 text-sm font-semibold text-white',
        'bg-gradient-to-r from-indigo-500 via-violet-500 to-fuchsia-500',
        'shadow-lg shadow-indigo-500/30 transition-all hover:shadow-xl active:scale-[0.98]',
        collapsed ? 'w-10 h-10 p-0 flex items-center justify-center rounded-full' : 'w-full',
      ].join(' ')}
    >
      <span className="relative z-10 flex items-center justify-center gap-2">
        <svg
          viewBox="0 0 20 20"
          fill="currentColor"
          className="h-4 w-4 shrink-0"
          aria-hidden="true"
        >
          <path
            fillRule="evenodd"
            d="M11.3 1.046A1 1 0 0112 2v5h4a1 1 0 01.82 1.573l-7 10A1 1 0 018 18v-5H4a1 1 0 01-.82-1.573l7-10a1 1 0 011.12-.38z"
            clipRule="evenodd"
          />
        </svg>
        {!collapsed && <span>Record</span>}
      </span>
      <div className="absolute inset-0 bg-gradient-to-r from-white/0 via-white/10 to-white/0 opacity-0 transition-opacity group-hover:opacity-100" />
    </button>
  );
}
