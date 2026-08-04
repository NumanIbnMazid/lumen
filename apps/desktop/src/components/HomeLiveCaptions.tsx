import { useCallback, useState } from 'react';
import { useRecording } from '../hooks/useRecording.js';
import { LiveTranscript } from './LiveTranscript.js';

/**
 * Session-scoped memory for the disclosure. Deliberately `sessionStorage`, not
 * `localStorage`: the ticket asks for the choice to survive navigating away and
 * back inside one run of the app, and for the app to open collapsed again next
 * launch (LUM-0197).
 */
const EXPANDED_KEY = 'lumen.home.liveCaptions.expanded';

function readStoredExpanded(): boolean {
  try {
    return window.sessionStorage.getItem(EXPANDED_KEY) === '1';
  } catch {
    // Private-mode / disabled storage: fall back to the collapsed default
    // rather than taking the whole landing surface down with it.
    return false;
  }
}

function writeStoredExpanded(expanded: boolean): void {
  try {
    window.sessionStorage.setItem(EXPANDED_KEY, expanded ? '1' : '0');
  } catch {
    /* not worth surfacing — the session simply forgets */
  }
}

/**
 * Live captions on the main window, collapsed by default (LUM-0197).
 *
 * Before this existed, a meeting being recorded was visible in the main window
 * only as a timer: every word lived in the separate Pulse window, so a user who
 * had closed or lost Pulse had no way to watch their own transcript without
 * hunting for another window.
 *
 * Collapsed is the default on purpose. Pulse remains the dedicated always-on
 * view and the landing surface stays calm; this is the escape hatch, one click
 * away, not a second home for the transcript.
 */
export function HomeLiveCaptions() {
  const { status, meetingId, liveCaptionsWarning } = useRecording();
  const [expanded, setExpanded] = useState(readStoredExpanded);

  const toggle = useCallback(() => {
    setExpanded((previous) => {
      const next = !previous;
      writeStoredExpanded(next);
      return next;
    });
  }, []);

  const capturing = status === 'recording' || status === 'paused';
  if (!capturing || !meetingId) return null;

  // The backend can refuse the stream outright — no plan, no minutes, no
  // vendor. Observed in the running app: with `subscription_inactive` returned
  // at second zero, this pane sat on "Listening… first words appear after ~2 s
  // of speech" for the whole meeting while Pulse, two windows away, correctly
  // said captions were off and why. Reusing the transcript component brought
  // its optimistic empty state along with it (LUM-0174, LUM-0197).
  const blockedReason = liveCaptionsWarning?.trim() || null;
  const live = status === 'recording' && !blockedReason;

  return (
    <section
      className="glass min-w-0 overflow-hidden rounded-3xl"
      aria-label="Live captions"
      data-testid="home-live-captions"
    >
      <button
        type="button"
        onClick={toggle}
        aria-expanded={expanded}
        // Only while the panel exists. Collapsed is the default state, and the
        // panel is not rendered then, so an unconditional aria-controls points
        // at nothing for most of this control's life.
        {...(expanded ? { 'aria-controls': 'home-live-captions-panel' } : {})}
        className="flex w-full items-center gap-3 px-5 py-3.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color-mix(in_srgb,var(--lumen-accent-from)_55%,transparent)]"
      >
        <span className="relative flex h-2.5 w-2.5 shrink-0" aria-hidden="true">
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
        <span
          className="min-w-0 flex-1 truncate text-sm font-semibold"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          {blockedReason ? 'Captions off' : 'Live captions'}
        </span>
        {/*
          Adjacent spans concatenate into one accessible name with nothing
          between them — "Captions offWhy". The same defect was fixed twice
          already on this page (LUM-0194); a separator is the fix each time.
        */}
        <span className="sr-only">, </span>
        <span className="text-xs font-medium" style={{ color: 'var(--lumen-text-tertiary)' }}>
          {expanded ? 'Hide' : blockedReason ? 'Why' : 'Show'}
        </span>
        <svg
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={['h-4 w-4 shrink-0 transition-transform', expanded ? 'rotate-180' : ''].join(
            ' '
          )}
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          <path
            d="M6 9l6 6 6-6"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </button>

      {/*
        Mounted only while expanded. `LiveTranscript` subscribes to the shared
        transcript store and drives its own poll; keeping it mounted behind a
        collapsed header would pay for a stream nobody is reading.
      */}
      {/*
        The state change has to reach somebody who is not watching this corner
        of the screen. Pulse has an assertive announcer for exactly this; the
        main window is the surface for people who do not have Pulse open, and
        had no announcement path for its own most important state (WCAG 4.1.3).
        `<output>` rather than a span with role and aria-live: it carries both
        implicitly, and polite is right here — this is important, but not worth
        cutting across whatever the reader is in the middle of.
      */}
      <output className="sr-only">
        {blockedReason ? `Live captions are off. ${blockedReason}` : ''}
      </output>

      {expanded && (
        <div
          id="home-live-captions-panel"
          // Proportional first, with a floor and a ceiling. Observed in the
          // real app on a 2560×1359 window: the landing content ends barely
          // past the halfway mark and the rest of the window is empty, so a
          // fixed 26rem cap would show six lines while 700 px sat unused
          // underneath. The floor keeps it readable when the window is short.
          className={[
            'flex min-h-0 flex-col border-t px-2 pb-2',
            blockedReason ? '' : 'h-[clamp(14rem,52vh,44rem)]',
          ].join(' ')}
          style={{ borderColor: 'var(--lumen-glass-border)' }}
        >
          {blockedReason ? (
            <p
              className="m-auto max-w-md px-4 py-6 text-center text-sm leading-relaxed"
              style={{ color: 'var(--lumen-status-warn-text)' }}
            >
              {blockedReason}
            </p>
          ) : (
            <LiveTranscript
              meetingId={meetingId}
              isActive
              isFollowingLiveRecording
              layout="column-fill"
              compactChrome
            />
          )}
        </div>
      )}
    </section>
  );
}
