import { useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { useRecordingStable } from '../hooks/useRecording.js';
import { formatDuration, formatSessionDate, useSessions } from '../hooks/useSessions.js';
import { APP_NAME } from '../lib/brand.js';
import { sessionAudioChip } from '../lib/deviceDisplay.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';

export function Home() {
  const navigate = useNavigate();
  const { error, dismissError } = useRecordingStable();

  return (
    <div className="flex h-full flex-col items-center justify-center px-8 pb-12 overflow-y-auto">
      <div className="fade-up w-full max-w-2xl space-y-10">
        {/* Error banner */}
        {error && (
          <div
            className="flex items-start gap-3 rounded-xl border px-4 py-3 text-sm"
            style={{
              background: 'var(--lumen-status-live-bg)',
              borderColor: 'var(--lumen-status-live-border)',
              color: 'var(--lumen-status-live-text)',
            }}
          >
            <svg
              viewBox="0 0 20 20"
              fill="currentColor"
              className="h-4 w-4 shrink-0 mt-0.5"
              aria-hidden="true"
            >
              <path
                fillRule="evenodd"
                d="M18 10a8 8 0 11-16 0 8 8 0 0116 0zm-8-5a.75.75 0 01.75.75v4.5a.75.75 0 01-1.5 0v-4.5A.75.75 0 0110 5zm0 10a1 1 0 100-2 1 1 0 000 2z"
                clipRule="evenodd"
              />
            </svg>
            <span className="flex-1 leading-relaxed">{error}</span>
            <button
              type="button"
              onClick={dismissError}
              className="shrink-0 opacity-60 hover:opacity-100 transition-opacity lumen-interactive-hover rounded-md"
              style={{ color: 'var(--lumen-status-live-text)' }}
              aria-label="Dismiss"
            >
              <svg
                viewBox="0 0 16 16"
                fill="currentColor"
                className="h-3.5 w-3.5"
                aria-hidden="true"
              >
                <path d="M3.72 3.72a.75.75 0 0 1 1.06 0L8 6.94l3.22-3.22a.75.75 0 1 1 1.06 1.06L9.06 8l3.22 3.22a.75.75 0 1 1-1.06 1.06L8 9.06l-3.22 3.22a.75.75 0 0 1-1.06-1.06L6.94 8 3.72 4.78a.75.75 0 0 1 0-1.06z" />
              </svg>
            </button>
          </div>
        )}

        {/* Hero */}
        <div className="text-center space-y-4">
          <div
            className="mx-auto flex h-16 w-16 items-center justify-center rounded-2xl"
            style={{
              background:
                'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
              boxShadow: '0 18px 38px -14px var(--lumen-accent-glow)',
            }}
          >
            <svg
              viewBox="0 0 24 24"
              fill="none"
              className="h-8 w-8"
              style={{ color: 'white' }}
              aria-hidden="true"
            >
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
              {APP_NAME}
            </h1>
            <p className="mt-2 text-base" style={{ color: 'var(--lumen-text-secondary)' }}>
              See every meeting clearly.
            </p>
          </div>
        </div>

        {/* Recent recordings strip */}
        <RecentSessions onNavigate={() => navigate('/sessions')} />

        {/* Coming-soon cards */}
        <div className="grid grid-cols-2 gap-4">
          <ComingSoonCard
            title="Insights"
            description="Meeting analytics and trends across your sessions."
          />
          <VoicesLibraryOverviewCard />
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
          <div
            className="h-4 w-36 rounded-md"
            style={{ backgroundColor: 'var(--lumen-hover-surface)' }}
          />
        </div>
      ) : recent.length === 0 ? (
        <div className="glass rounded-2xl px-5 py-8 text-center">
          <p className="text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            Your first recording is one click away.
          </p>
        </div>
      ) : (
        <div className="glass rounded-2xl divide-y divide-[color:var(--lumen-glass-border)]">
          {recent.map((s) => {
            const chip = sessionAudioChip(s);
            return (
              <button
                key={s.id}
                type="button"
                onClick={() => navigate(`/sessions/${s.id}`, { state: { session: s } })}
                className="flex w-full items-center justify-between gap-3 px-5 py-3.5 text-left transition-colors lumen-interactive-hover first:rounded-t-2xl last:rounded-b-2xl"
              >
                <span
                  className="min-w-0 flex-1 truncate text-sm font-medium"
                  style={{ color: 'var(--lumen-text-primary)' }}
                >
                  {s.title ?? fallbackMeetingTitle(s.id)}
                </span>
                <div className="flex shrink-0 items-center gap-2 text-xs">
                  {chip ? (
                    <span
                      className="lumen-pill lumen-pill-info max-w-[7rem] truncate px-2 py-0.5 text-[10px]"
                      title={chip.title}
                    >
                      {chip.short}
                    </span>
                  ) : null}
                  <div
                    className="flex shrink-0 items-center gap-2.5"
                    style={{ color: 'var(--lumen-text-tertiary)' }}
                  >
                    {s.speakerCount != null && s.speakerCount > 0 && (
                      <span className="lumen-tabular-nums">
                        {s.speakerCount} {s.speakerCount === 1 ? 'voice' : 'voices'}
                      </span>
                    )}
                    {s.durationMs != null && (
                      <span className="lumen-tabular-nums">{formatDuration(s.durationMs)}</span>
                    )}
                    <span>{formatSessionDate(s.createdAt)}</span>
                  </div>
                </div>
              </button>
            );
          })}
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

interface VoiceLibraryProfile {
  id: string;
  name: string;
  sessionsAttended: number;
  totalSegments: number;
  totalSpeakingMs: number;
  firstSeenAt: number | null;
  lastSeenAt: number | null;
}

function VoicesLibraryOverviewCard() {
  const navigate = useNavigate();
  const [profiles, setProfiles] = useState<VoiceLibraryProfile[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    void (async () => {
      const r = await invokeWithFeedback<VoiceLibraryProfile[]>('list_voice_library_profiles');
      if (cancelled) return;
      if (r.ok) setProfiles(r.data ?? []);
      else setProfiles([]);
      setLoading(false);
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const stats = useMemo(
    () => ({
      profiles: profiles.length,
      sessions: profiles.reduce((sum, p) => sum + p.sessionsAttended, 0),
      segments: profiles.reduce((sum, p) => sum + p.totalSegments, 0),
      speakingMs: profiles.reduce((sum, p) => sum + p.totalSpeakingMs, 0),
    }),
    [profiles]
  );

  return (
    <button
      type="button"
      onClick={() => navigate('/voices-library')}
      className="glass w-full rounded-2xl p-5 text-left transition-colors lumen-interactive-hover"
    >
      <div className="flex items-center justify-between">
        <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Voices Library
        </h3>
        <span className="text-[11px]" style={{ color: 'var(--lumen-text-tertiary)' }}>
          Open →
        </span>
      </div>
      {loading ? (
        <p className="mt-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          Loading voices stats…
        </p>
      ) : profiles.length === 0 ? (
        <p className="mt-2 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          No speaker profiles yet. Rename speakers in transcripts to build this library.
        </p>
      ) : (
        <div className="mt-2 grid grid-cols-2 gap-2 text-[11px]">
          <Stat label="Profiles" value={String(stats.profiles)} />
          <Stat label="Sessions linked" value={String(stats.sessions)} />
          <Stat label="Segments linked" value={String(stats.segments)} />
          <Stat label="Total speaking" value={formatDuration(stats.speakingMs)} />
        </div>
      )}
    </button>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div
      className="rounded-md px-2 py-1.5"
      style={{ background: 'var(--lumen-glass-fill-strong)' }}
    >
      <p className="text-[10px]" style={{ color: 'var(--lumen-text-tertiary)' }}>
        {label}
      </p>
      <p className="text-[11px] font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
        {value}
      </p>
    </div>
  );
}
