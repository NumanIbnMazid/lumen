import { useCallback, useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { useRecording } from '../hooks/useRecording.js';
import { useSession } from '../hooks/useSessions.js';
import { MANAGED_SIGNIN_REQUIRED_MESSAGE } from '../lib/userFacingError.js';
import { LiveTranscript } from './LiveTranscript.js';
import { SystemAudioNotice } from './SystemAudioNotice.js';

/**
 * Session-scoped memory for the disclosure. Deliberately `sessionStorage`, not
 * `localStorage`: the choice should survive navigating away and back inside
 * one run of the app, and the app should open collapsed again next launch
 * (LUM-0197).
 *
 * The value has to carry three states, not two. "The user has never touched
 * this control" and "the user explicitly closed it" both used to read the
 * same way: `getItem(EXPANDED_KEY) === '1'` treats a missing key and an
 * explicit `'0'` identically, both `false`. That was fine while the default
 * was a flat, unconditional "collapsed" (LUM-0197). It stops being fine once
 * the default is conditional on recording (2026-08-12 decision): a recording
 * starting later in the same session has to know whether it is still allowed
 * to open itself on its own, and that is exactly the fact a two-valued read
 * cannot carry. So the read below returns `boolean | null`: `null` means no
 * explicit choice has been recorded yet this session, and the
 * auto-open-while-recording behaviour in the component gets to decide;
 * `true`/`false` means the user clicked, and that value is authoritative for
 * the rest of the session no matter what recording does next — starts,
 * stops, or starts again.
 */
const EXPANDED_KEY = 'lumen.home.liveCaptions.expanded';

function readStoredChoice(): boolean | null {
  try {
    const raw = window.sessionStorage.getItem(EXPANDED_KEY);
    if (raw === '1') return true;
    if (raw === '0') return false;
    return null;
  } catch {
    // Private-mode / disabled storage: treat it as no explicit choice, same
    // as a fresh session, rather than taking the whole landing surface down
    // with it. The auto-open-while-recording behaviour still works for this
    // mount; it just cannot survive a remount without a working store.
    return null;
  }
}

function writeStoredChoice(expanded: boolean): void {
  try {
    window.sessionStorage.setItem(EXPANDED_KEY, expanded ? '1' : '0');
  } catch {
    /* not worth surfacing — the session simply forgets */
  }
}

/**
 * Live captions on the main window (LUM-0197): open automatically while a
 * meeting is recording, collapsed the rest of the time.
 *
 * LUM-0197 shipped this collapsed everywhere, on purpose: a calm landing
 * surface, with Pulse kept as the one dedicated always-on transcript view.
 * That reasoning is unchanged for every screen where nothing is being
 * recorded — this component still renders nothing at all then (see the early
 * return below), so the landing surface is exactly as calm as it was.
 *
 * What changed, decided by the owner on 2026-08-12 after testing the shipped
 * behaviour and reporting the live experience as "not smooth and not user
 * friendly": while a meeting is actually recording, needing an extra click to
 * find your own live transcript was the friction. So the panel now opens
 * itself the moment a recording starts, without touching Pulse's role or
 * reopening any other case LUM-0197 already settled. This is deliberately
 * *not* "always expanded" — that was tried and reverted the same day, because
 * it reversed an owner decision on a guess rather than on this narrower,
 * owner-approved scope.
 *
 * The rule that matters most: whatever the user does with the toggle is their
 * answer for the rest of the session. Closing it mid-recording must not have
 * it spring back open on the next render, the next transcript update, or a
 * later recording in the same session — a panel that keeps reopening after
 * being told to close is worse than one that never opens at all.
 */
export function HomeLiveCaptions() {
  const {
    status,
    meetingId: activeMeetingId,
    liveCaptionsWarning,
    systemAudioWarning,
    dismissSystemAudioWarning,
  } = useRecording();
  // Stop clears the active recorder ID before the audio is saved. Keep the
  // caption subscription scoped to that finishing meeting until its terminal
  // result, while a new active recording always takes precedence.
  const [finishingMeetingId, setFinishingMeetingId] = useState(activeMeetingId);
  const meetingId = activeMeetingId ?? finishingMeetingId;
  const { recordingPhase, loading: sessionLoading } = useSession(meetingId ?? undefined);
  useEffect(() => {
    if (activeMeetingId) setFinishingMeetingId(activeMeetingId);
  }, [activeMeetingId]);
  useEffect(() => {
    if (
      !activeMeetingId &&
      !sessionLoading &&
      (recordingPhase === 'saved' || recordingPhase === 'failed')
    ) {
      setFinishingMeetingId(null);
    }
  }, [activeMeetingId, sessionLoading, recordingPhase]);
  const [explicitChoice, setExplicitChoice] = useState<boolean | null>(readStoredChoice);

  const toggle = useCallback(() => {
    setExplicitChoice((previousChoice) => {
      const next = !(previousChoice ?? true);
      writeStoredChoice(next);
      return next;
    });
  }, []);

  const capturing =
    recordingPhase === 'recording' ||
    recordingPhase === 'paused' ||
    recordingPhase === 'finalizing';
  if (!capturing || !meetingId) return null;

  // No explicit choice recorded yet this session: default to expanded. This
  // line only runs while `capturing` is true — the early return above already
  // ruled out the idle case — so "no opinion yet" plus "a recording is under
  // way" together mean the panel opens itself. Once the user has clicked
  // once, `explicitChoice` holds a real boolean and wins outright; recording
  // stopping and starting again does not touch it again this session.
  const expanded = explicitChoice ?? true;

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
        // Only while the panel exists — it is not rendered while collapsed
        // (see below), so pointing aria-controls at it unconditionally would
        // target nothing whenever the user has explicitly closed the panel.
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
          {blockedReason
            ? 'Captions off'
            : recordingPhase === 'paused'
              ? 'Captions paused'
              : recordingPhase === 'finalizing'
                ? 'Saving recording…'
                : 'Live captions'}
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
      {/*
        LUM-0270: outside the disclosure on purpose. A meeting that can hear
        nobody but you has to be visible whether or not the reader has this
        panel open — it is the reason the panel underneath is empty, and
        hiding the explanation behind the same collapse that hides the symptom
        is how a 39-minute mic-only recording went unnoticed.
      */}
      {systemAudioWarning ? (
        <div className="px-5 pb-3">
          <SystemAudioNotice reason={systemAudioWarning} onDismiss={dismissSystemAudioWarning} />
        </div>
      ) : null}

      <output className="sr-only">
        {blockedReason ? `Live captions are off. ${blockedReason}` : ''}
        {systemAudioWarning
          ? ' Only your microphone is being recorded. Other people in this meeting will not be transcribed.'
          : ''}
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
            <div className="m-auto flex max-w-md flex-col items-center gap-3 px-4 py-6 text-center">
              <p
                className="text-sm leading-relaxed"
                style={{ color: 'var(--lumen-status-warn-text)' }}
              >
                {blockedReason}
              </p>
              {/* LUM-0236: the one precondition this refusal can currently name —
                  managed cloud configured, no session active — gets a route to
                  the tab that already explains it, not just the sentence. */}
              {blockedReason === MANAGED_SIGNIN_REQUIRED_MESSAGE && (
                <Link
                  to={{ pathname: '/settings', search: '?tab=cloudSync' }}
                  className="lumen-interactive-hover rounded-lg px-3 py-1.5 text-sm font-medium"
                  style={{
                    color: 'var(--lumen-text-primary)',
                    border: '1px solid var(--lumen-glass-border)',
                  }}
                >
                  Go to Storage & backup
                </Link>
              )}
            </div>
          ) : (
            <LiveTranscript
              meetingId={meetingId}
              isActive
              recordingPhase={recordingPhase}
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
