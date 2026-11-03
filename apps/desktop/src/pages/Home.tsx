import { useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { ErrorNotice } from '../components/ErrorNotice.js';
import { HomeLiveCaptions } from '../components/HomeLiveCaptions.js';
import { TodaysMeetings } from '../components/TodaysMeetings.js';
import { formatRecordingClock } from '../lib/sessionFormat.js';

import { GlassCard, Section, Stat } from '../components/ui/index.js';
import { useRecording, useRecordingStable } from '../hooks/useRecording.js';
import { formatDuration, formatSessionDate, useSessions } from '../hooks/useSessions.js';
import { APP_NAME } from '../lib/brand.js';
import { sessionAudioChip } from '../lib/deviceDisplay.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import { fallbackMeetingTitle } from '../lib/meetingTitle.js';
import { formatVoiceCount } from '../lib/sessionSort.js';

export function Home() {
  const navigate = useNavigate();
  const { error, dismissError } = useRecordingStable();

  return (
    // 32 px of padding on each side is comfortable on a normal window and
    // punishing on a narrow one: at a 375 px viewport it left 263 px for
    // content that wanted 366, so the page grew a horizontal scrollbar and
    // clipped body text mid-word (LUM-0195). Narrow windows are reachable by
    // dragging the window, and 200% zoom halves the usable width, so this is a
    // real state rather than a hypothetical one.
    <div className="flex h-full flex-col overflow-y-auto px-4 pb-14 pt-12 sm:px-8">
      <div className="fade-up mx-auto w-full max-w-5xl space-y-4">
        {error && <ErrorBanner error={error} onDismiss={dismissError} />}

        {/*
          Live captions for the meeting being recorded, collapsed by default
          (LUM-0197). Above the bento grid so that expanding it does not require
          scrolling past the cockpit, and absent entirely when nothing is
          recording — the idle landing surface is byte-for-byte what it was.
        */}
        <HomeLiveCaptions />

        {/* Bento cockpit — an asymmetric grid that puts the one primary action
            in the dominant tile and surrounds it with at-a-glance context. */}
        {/*
          `min-w-0` on the grid children is not cosmetic. A grid item defaults to
          `min-width: auto`, so it refuses to shrink below its content and the
          whole row overflows instead of wrapping — which is why a 375 px window
          clipped the greeting mid-word rather than reflowing it (LUM-0195).
        */}
        <div className="grid gap-4 lg:grid-cols-3">
          {/* Hero tile: greeting + the single primary action. */}
          <GlassCard strong className="min-w-0 lg:col-span-2">
            <div className="flex h-full flex-col justify-between gap-9 p-7">
              <div className="flex items-start gap-4">
                <div
                  className="flex h-14 w-14 shrink-0 items-center justify-center rounded-[1.2rem]"
                  style={{
                    background:
                      'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                    boxShadow: '0 20px 44px -16px var(--lumen-accent-glow)',
                  }}
                >
                  <svg
                    viewBox="0 0 24 24"
                    fill="none"
                    className="h-7 w-7"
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
                <div className="max-w-md space-y-1.5 pt-0.5">
                  <h1
                    className="lumen-display text-3xl"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    {APP_NAME}
                  </h1>
                  <p
                    className="text-[15px] leading-relaxed"
                    style={{ color: 'var(--lumen-text-secondary)' }}
                  >
                    See every meeting clearly. Start a recording and Lumen captures, transcribes,
                    and recaps it — entirely on this device.
                  </p>
                </div>
              </div>
              <div>
                <HomeRecordCta />
              </div>
            </div>
          </GlassCard>

          {/* Speaker library stats. */}
          <VoicesLibraryOverviewCard />

          {/* LUM-0259: today's calendar. Renders nothing when no calendar is
              subscribed, so this costs an empty card to nobody. */}
          <div className="min-w-0 lg:col-span-2">
            <TodaysMeetings />
          </div>

          {/* Recent sessions — wide supporting tile. */}
          <div className="min-w-0 lg:col-span-2">
            <RecentSessions onNavigate={() => navigate('/sessions')} />
          </div>

          {/* Insights — forthcoming. */}
          <ComingSoonCard
            title="Insights"
            description="Meeting analytics and trends across your sessions."
          />
        </div>
      </div>
    </div>
  );
}

/** The single primary action on the landing (research: one primary per surface). */
function HomeRecordCta() {
  const { status, elapsedMs, meetingId, start } = useRecording();

  const openPulse = (id: string) =>
    void invokeWithFeedback<void>('open_pulse_window', { meeting_id: id, meetingId: id });

  const resumeOrStart = async () => {
    const mid = await invokeWithFeedback<string | null>('get_active_meeting_id');
    const activeId = mid.ok ? mid.data : null;
    if (activeId) {
      openPulse(activeId);
      return;
    }
    await start();
  };

  if (status === 'recording' || status === 'paused') {
    const live = status === 'recording';
    return (
      <button
        type="button"
        onClick={() => openPulse(meetingId ?? '')}
        className="lumen-btn-primary group flex items-center gap-3 rounded-2xl px-5 py-3 text-sm font-semibold transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]"
        style={{
          color: live ? 'var(--lumen-status-live-text)' : 'var(--lumen-status-warn-text)',
          backgroundColor: live ? 'var(--lumen-status-live-bg)' : 'var(--lumen-status-warn-bg)',
          border: `1px solid ${live ? 'var(--lumen-status-live-border)' : 'var(--lumen-status-warn-border)'}`,
        }}
      >
        <span className="relative flex h-2.5 w-2.5 shrink-0">
          {live && (
            <span
              className="absolute inset-0 animate-ping rounded-full opacity-75"
              style={{ backgroundColor: 'var(--lumen-status-live-text)' }}
            />
          )}
          <span
            className="relative h-2.5 w-2.5 rounded-full"
            style={{
              backgroundColor: live
                ? 'var(--lumen-status-live-text)'
                : 'var(--lumen-status-warn-text)',
            }}
          />
        </span>
        {live ? 'Recording' : 'Paused'} ·{' '}
        <span className="lumen-tabular-nums">{formatRecordingClock(elapsedMs)}</span>
        <span style={{ color: 'var(--lumen-text-tertiary)' }}>· Open live</span>
      </button>
    );
  }

  const busy = status === 'stopping';
  return (
    <button
      type="button"
      disabled={busy}
      onClick={() => void resumeOrStart()}
      title="Start a new recording (⌘N)"
      className="lumen-btn-primary flex items-center gap-2.5 rounded-2xl px-6 py-3.5 text-sm font-semibold text-white disabled:cursor-not-allowed disabled:opacity-60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]"
      style={{
        background:
          'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
        boxShadow: '0 16px 34px -14px var(--lumen-accent-glow)',
      }}
    >
      <svg viewBox="0 0 24 24" fill="currentColor" className="h-4 w-4 shrink-0" aria-hidden="true">
        <circle cx="12" cy="12" r="9" />
      </svg>
      {busy ? 'Please wait…' : 'Start recording'}
    </button>
  );
}

function ErrorBanner({ error, onDismiss }: { error: string; onDismiss: () => void }) {
  return (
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
        className="mt-0.5 h-4 w-4 shrink-0"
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
        onClick={onDismiss}
        className="lumen-interactive-hover shrink-0 rounded-md opacity-60 transition-opacity hover:opacity-100"
        style={{ color: 'var(--lumen-status-live-text)' }}
        aria-label="Dismiss"
      >
        <svg viewBox="0 0 16 16" fill="currentColor" className="h-3.5 w-3.5" aria-hidden="true">
          <path d="M3.72 3.72a.75.75 0 0 1 1.06 0L8 6.94l3.22-3.22a.75.75 0 1 1 1.06 1.06L9.06 8l3.22 3.22a.75.75 0 1 1-1.06 1.06L8 9.06l-3.22 3.22a.75.75 0 0 1-1.06-1.06L6.94 8 3.72 4.78a.75.75 0 0 1 0-1.06z" />
        </svg>
      </button>
    </div>
  );
}

/** Exported for the bounded-library regression; Home remains its only product caller. */
export function RecentSessions({ onNavigate }: { onNavigate: () => void }) {
  const {
    sessions: recent,
    totalCount,
    loading,
    loadError,
    reload,
  } = useSessions({
    page: 1,
    pageSize: 5,
    sort: 'newest',
  });
  const navigate = useNavigate();

  return (
    <Section
      title="Recent sessions"
      actions={
        totalCount > 0 ? (
          <button
            type="button"
            onClick={onNavigate}
            className="text-xs transition-colors hover:underline"
            style={{ color: 'var(--lumen-text-tertiary)' }}
          >
            View all →
          </button>
        ) : null
      }
    >
      {loadError && (
        <ErrorNotice
          key={loadError.reference}
          error={loadError}
          title="Could not load recent recordings"
          onRetry={() => void reload()}
          retryLabel="Retry loading recordings"
          busy={loading}
        />
      )}
      {loading ? (
        <GlassCard>
          <div className="animate-pulse px-5 py-8">
            <div
              className="h-4 w-36 rounded-md"
              style={{ backgroundColor: 'var(--lumen-hover-surface)' }}
            />
          </div>
        </GlassCard>
      ) : recent.length === 0 && loadError ? null : recent.length === 0 ? (
        <GlassCard>
          <p className="px-5 py-8 text-center text-sm" style={{ color: 'var(--lumen-text-muted)' }}>
            Your recordings will appear here.
          </p>
        </GlassCard>
      ) : (
        <GlassCard>
          <div className="divide-y divide-[color:var(--lumen-glass-border)]">
            {recent.map((s) => {
              const chip = sessionAudioChip(s);
              return (
                <button
                  key={s.id}
                  type="button"
                  onClick={() => navigate(`/sessions/${s.id}`, { state: { session: s } })}
                  className="lumen-interactive-hover flex w-full items-center justify-between gap-3 px-5 py-3.5 text-left transition-colors first:rounded-t-2xl last:rounded-b-2xl"
                >
                  <span
                    className="min-w-0 flex-1 truncate text-sm font-medium"
                    style={{ color: 'var(--lumen-text-primary)' }}
                  >
                    {s.title ?? fallbackMeetingTitle(s.id)}
                  </span>
                  {/*
                    The title and the metadata columns are separated visually by
                    flex layout and by nothing at all in the markup, so the
                    accessible name came out as "Weekly product sync4 voices32:00"
                    and a screen reader read the meeting title into the voice
                    count (LUM-0194). Invisible separators; no layout change.
                  */}
                  <span className="sr-only">, </span>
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
                      {formatVoiceCount(s.speakerCount) && (
                        <span className="lumen-tabular-nums">
                          {formatVoiceCount(s.speakerCount)}
                        </span>
                      )}
                      {formatVoiceCount(s.speakerCount) && <span className="sr-only">, </span>}
                      {s.durationMs != null && (
                        <span className="lumen-tabular-nums">{formatDuration(s.durationMs)}</span>
                      )}
                      {s.durationMs != null && <span className="sr-only">, </span>}
                      {/*
                        On a narrow window the metadata cluster refused to give
                        ground and squeezed the meeting title down to a single
                        letter — the least important field winning against the
                        one the user is actually scanning for (LUM-0195). The
                        date is the first thing worth dropping visually; it stays
                        in the accessible name so nothing is lost to assistive
                        technology.
                      */}
                      <span className="hidden sm:inline">{formatSessionDate(s.createdAt)}</span>
                      <span className="sr-only sm:hidden">{formatSessionDate(s.createdAt)}</span>
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
        </GlassCard>
      )}
    </Section>
  );
}

function ComingSoonCard({ title, description }: { title: string; description: string }) {
  return (
    <GlassCard>
      <div className="space-y-2 p-5">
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
    </GlassCard>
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
    <GlassCard
      interactive
      onClick={() => navigate('/voices-library')}
      ariaLabel="Open Voices Library"
    >
      <div className="p-5">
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
          <div className="mt-3 grid grid-cols-2 gap-2">
            <Stat label="Profiles" value={String(stats.profiles)} />
            <Stat label="Sessions" value={String(stats.sessions)} />
            <Stat label="Segments" value={String(stats.segments)} />
            <Stat label="Speaking" value={formatDuration(stats.speakingMs)} />
          </div>
        )}
      </div>
    </GlassCard>
  );
}
