import { useNavigate } from 'react-router-dom';
import { SparkButton } from '../components/SparkButton.js';
import { useRecording } from '../hooks/useRecording.js';
import { formatDuration, formatSessionDate, useSessions } from '../hooks/useSessions.js';

export function Home() {
  const navigate = useNavigate();
  const { status } = useRecording();
  const isActive = status === 'recording' || status === 'paused';

  return (
    <div className="flex h-full flex-col items-center justify-center px-8 pb-12 overflow-y-auto">
      <div className="fade-up w-full max-w-2xl space-y-10">
        {/* Hero */}
        <div className="text-center space-y-4">
          <div className="mx-auto flex h-16 w-16 items-center justify-center rounded-2xl bg-gradient-to-br from-indigo-400 to-fuchsia-500 shadow-2xl shadow-indigo-500/40">
            <svg viewBox="0 0 24 24" fill="none" className="h-8 w-8 text-white" aria-hidden="true">
              <path
                d="M12 3v2m0 14v2m9-9h-2M5 12H3m15.364-6.364l-1.414 1.414M6.05 17.95l-1.414 1.414m0-13.728l1.414 1.414m11.314 11.314l1.414 1.414"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
              />
            </svg>
          </div>
          <div>
            <h1
              className="text-3xl font-bold tracking-tight"
              style={{ color: 'var(--lumen-text-primary)' }}
            >
              Lumen
            </h1>
            <p className="mt-2 text-base" style={{ color: 'var(--lumen-text-secondary)' }}>
              See every meeting clearly.
            </p>
          </div>
          {!isActive && (
            <div className="mx-auto w-48">
              <SparkButton />
            </div>
          )}
        </div>

        {/* Recent sessions strip */}
        <RecentSessions onNavigate={() => navigate('/sessions')} />

        {/* Coming-soon cards */}
        <div className="grid grid-cols-2 gap-4">
          <ComingSoonCard
            title="Insights"
            description="Meeting analytics and trends across your sessions."
          />
          <ComingSoonCard
            title="Voices Library"
            description="Identify recurring speakers across all your sessions."
          />
        </div>
      </div>
    </div>
  );
}

function RecentSessions({ onNavigate }: { onNavigate: () => void }) {
  const { sessions, loading } = useSessions();
  const navigate = useNavigate();
  const recent = sessions.slice(0, 5);

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <h2
          className="text-sm font-semibold uppercase tracking-wider"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          Recent Sessions
        </h2>
        {sessions.length > 0 && (
          <button
            type="button"
            onClick={onNavigate}
            className="text-xs transition-colors hover:underline"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            View all →
          </button>
        )}
      </div>

      {loading ? (
        <div className="glass rounded-2xl px-5 py-8 animate-pulse">
          <div className="h-4 w-36 rounded-md bg-white/[0.06]" />
        </div>
      ) : recent.length === 0 ? (
        <div className="glass rounded-2xl px-5 py-8 text-center">
          <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            Your first session is one Spark away.
          </p>
        </div>
      ) : (
        <div className="glass rounded-2xl divide-y divide-white/[0.04]">
          {recent.map((s) => (
            <button
              key={s.id}
              type="button"
              onClick={() => navigate(`/sessions/${s.id}`)}
              className="flex w-full items-center justify-between px-5 py-3.5 text-left transition-colors hover:bg-white/[0.04] first:rounded-t-2xl last:rounded-b-2xl"
            >
              <span
                className="truncate text-sm font-medium"
                style={{ color: 'var(--lumen-text-primary)' }}
              >
                {s.title ?? `Session ${s.id.slice(0, 6)}`}
              </span>
              <div
                className="ml-4 shrink-0 flex items-center gap-2.5 text-xs"
                style={{ color: 'var(--lumen-text-tertiary)' }}
              >
                {s.durationMs != null && <span>{formatDuration(s.durationMs)}</span>}
                <span>{formatSessionDate(s.createdAt)}</span>
              </div>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function ComingSoonCard({ title, description }: { title: string; description: string }) {
  return (
    <div className="glass rounded-2xl p-5 space-y-2">
      <p
        className="text-[10px] font-semibold uppercase tracking-widest"
        style={{ color: 'var(--lumen-text-muted)' }}
      >
        Coming soon
      </p>
      <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
        {title}
      </h3>
      <p className="text-xs leading-relaxed" style={{ color: 'var(--lumen-text-secondary)' }}>
        {description}
      </p>
    </div>
  );
}
