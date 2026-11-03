import { useRecording } from '../hooks/useRecording.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

interface Props {
  collapsed?: boolean;
}

export function SparkButton({ collapsed = false }: Props) {
  const { status, elapsedMs, meetingId, start, stop, error } = useRecording();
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

  if (error && (status === 'recording' || status === 'paused')) {
    return (
      <button
        type="button"
        aria-label="Stop recording"
        title="Stop the active recording"
        onClick={() => void stop()}
        className="lumen-btn-danger w-full rounded-xl px-3 py-2.5 text-sm font-medium"
      >
        {collapsed ? 'Stop' : 'Stop recording'}
      </button>
    );
  }

  if (status === 'recording') {
    return (
      <button
        type="button"
        aria-label="Open Pulse"
        onClick={() =>
          void invokeWithFeedback<void>('open_pulse_window', {
            meeting_id: meetingId ?? '',
            meetingId: meetingId ?? '',
          })
        }
        className={[
          'group flex items-center gap-2.5 rounded-xl px-3 py-2.5 text-sm font-medium transition-all',
          collapsed ? 'justify-center' : 'w-full',
        ].join(' ')}
        style={{
          color: 'var(--lumen-status-live-text)',
          backgroundColor: 'var(--lumen-status-live-bg)',
          border: '1px solid var(--lumen-status-live-border)',
        }}
      >
        <span className="relative flex h-2 w-2 shrink-0">
          <span
            className="absolute inset-0 animate-ping rounded-full opacity-75"
            style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
          />
          <span
            className="relative h-2 w-2 rounded-full"
            style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
          />
        </span>
        {!collapsed && (
          <span className="truncate">
            Recording •{' '}
            <span className="lumen-tabular-nums">
              {mins}:{secs}
            </span>
          </span>
        )}
      </button>
    );
  }

  if (status === 'paused') {
    return (
      <button
        type="button"
        aria-label="Open Pulse"
        onClick={() =>
          void invokeWithFeedback<void>('open_pulse_window', {
            meeting_id: meetingId ?? '',
            meetingId: meetingId ?? '',
          })
        }
        className={[
          'group flex items-center gap-2.5 rounded-xl px-3 py-2.5 text-sm font-medium transition-all',
          collapsed ? 'justify-center' : 'w-full',
        ].join(' ')}
        style={{
          color: 'var(--lumen-status-warn-text)',
          backgroundColor: 'var(--lumen-status-warn-bg)',
          border: '1px solid var(--lumen-status-warn-border)',
        }}
      >
        <span
          className="h-2 w-2 rounded-full shrink-0"
          style={{ backgroundColor: 'var(--lumen-status-warn-text)' }}
        />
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
      aria-label="Start recording"
      onClick={() => void resumeOrStart()}
      className={[
        'lumen-btn-primary group relative overflow-hidden rounded-xl px-3 py-2.5 text-sm font-semibold text-white',
        collapsed ? 'h-10 w-10 p-0 flex items-center justify-center rounded-full' : 'w-full',
      ].join(' ')}
      style={{
        background:
          'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
        boxShadow: '0 10px 24px -12px var(--lumen-accent-glow)',
      }}
    >
      <span className="relative z-10 flex items-center justify-center gap-2">
        {/* Universal “record” glyph — solid circle (same metaphor as voice memo / camera REC). */}
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          className={[collapsed ? 'h-5 w-5' : 'h-4 w-4', 'shrink-0'].join(' ')}
          aria-hidden="true"
        >
          <circle cx="12" cy="12" r="9" />
        </svg>
        {!collapsed && <span>Record</span>}
      </span>
      <div className="absolute inset-0 bg-gradient-to-r from-white/0 via-white/10 to-white/0 opacity-0 transition-opacity group-hover:opacity-100" />
    </button>
  );
}
