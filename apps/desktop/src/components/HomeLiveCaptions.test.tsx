// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const dismissSystemAudioWarning = vi.fn();

const recordingState = {
  status: 'idle' as 'idle' | 'recording' | 'paused' | 'stopping',
  meetingId: null as string | null,
  liveCaptionsWarning: null as string | null,
  systemAudioWarning: null as string | null,
  dismissSystemAudioWarning,
};

vi.mock('../hooks/useSessions.js', () => ({
  useSession: () => ({
    recordingPhase:
      recordingState.status === 'idle'
        ? 'saved'
        : recordingState.status === 'stopping'
          ? 'finalizing'
          : recordingState.status,
  }),
}));

vi.mock('../hooks/useRecording.js', () => ({
  useRecording: () => recordingState,
}));

vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: vi.fn(async () => ({ ok: true, data: false })),
}));

/**
 * Stubbed so this file tests the disclosure, not the transcript stack — and so
 * "did it mount at all?" is answerable, which is the whole point of criterion 2
 * (collapsed must not pay for a stream nobody is reading).
 */
vi.mock('./LiveTranscript.js', () => ({
  LiveTranscript: ({
    meetingId,
    recordingPhase,
  }: { meetingId: string | null; recordingPhase?: string }) => (
    <div data-testid="live-transcript-stub" data-phase={recordingPhase}>
      {meetingId}
    </div>
  ),
}));

const { HomeLiveCaptions } = await import('./HomeLiveCaptions.js');

/**
 * Duplicated rather than imported: the component does not export this key,
 * and it should not have to just to be testable. Its literal value is read
 * from the component, not assumed.
 */
const EXPANDED_KEY = 'lumen.home.liveCaptions.expanded';

let container: HTMLDivElement | null = null;
let root: Root | null = null;

function render() {
  act(() => {
    root?.render(
      <MemoryRouter>
        <HomeLiveCaptions />
      </MemoryRouter>
    );
  });
}

function toggleButton(): HTMLButtonElement {
  const button = container?.querySelector('button');
  if (!button) throw new Error('live captions toggle not rendered');
  return button as HTMLButtonElement;
}

beforeEach(() => {
  window.sessionStorage.clear();
  recordingState.status = 'idle';
  recordingState.meetingId = null;
  recordingState.liveCaptionsWarning = null;
  recordingState.systemAudioWarning = null;
  dismissSystemAudioWarning.mockClear();
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root?.unmount());
  container?.remove();
  container = null;
  root = null;
});

describe('HomeLiveCaptions (LUM-0197)', () => {
  it('is absent when nothing is recording', () => {
    render();
    expect(container?.querySelector('[data-testid="home-live-captions"]')).toBeNull();
  });

  it('is absent while recording without a meeting id', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = null;
    render();
    expect(container?.querySelector('[data-testid="home-live-captions"]')).toBeNull();
  });

  /**
   * 2026-08-12: the owner tested the shipped (collapsed-by-default) surface
   * and reported it as "not smooth and not user friendly" — finding your own
   * live transcript took an extra click every time a recording started. The
   * decision recorded that day narrows the fix to exactly this moment: a
   * fresh session, a recording already under way, no explicit choice made
   * yet. LUM-0197's "collapsed by default" text is now specific to the
   * not-recording case; see `HomeLiveCaptions.tsx`'s doc comment and
   * `readStoredChoice` for the full reasoning.
   */
  it('offers live captions already expanded when mounted mid-recording with no prior choice', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    expect(container?.querySelector('[data-testid="home-live-captions"]')).not.toBeNull();
    expect(toggleButton().getAttribute('aria-expanded')).toBe('true');
    expect(toggleButton().textContent).toContain('Live captions');
    expect(toggleButton().textContent).toContain('Hide');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')?.textContent).toBe(
      'meeting-1'
    );
    expect(container?.querySelector('#home-live-captions-panel')).not.toBeNull();
  });

  /**
   * The scenario the owner actually reported: the panel sits on the calm,
   * collapsed landing surface, and a recording starts while the page stays
   * mounted. `Home.tsx` renders `HomeLiveCaptions` unconditionally, so a real
   * "record" click flips `status` under an already-mounted component — it
   * does not remount it — which is why this re-renders the same root instead
   * of creating a fresh one.
   */
  it('opens itself when a recording begins', () => {
    render();
    expect(container?.querySelector('[data-testid="home-live-captions"]')).toBeNull();

    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    expect(container?.querySelector('[data-testid="home-live-captions"]')).not.toBeNull();
    expect(toggleButton().getAttribute('aria-expanded')).toBe('true');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')?.textContent).toBe(
      'meeting-1'
    );
  });

  it('renders the live transcript for the active meeting once expanded', () => {
    window.sessionStorage.setItem(EXPANDED_KEY, '0');
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    act(() => {
      toggleButton().click();
    });

    expect(toggleButton().getAttribute('aria-expanded')).toBe('true');
    expect(toggleButton().textContent).toContain('Hide');
    const panel = container?.querySelector('#home-live-captions-panel');
    expect(panel).not.toBeNull();
    expect(toggleButton().getAttribute('aria-controls')).toBe('home-live-captions-panel');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')?.textContent).toBe(
      'meeting-1'
    );
  });

  it('collapses again on a second click', () => {
    window.sessionStorage.setItem(EXPANDED_KEY, '0');
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    act(() => toggleButton().click());
    act(() => toggleButton().click());

    expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBeNull();
  });

  it('remembers the expanded choice for the rest of the session', () => {
    window.sessionStorage.setItem(EXPANDED_KEY, '0');
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();
    act(() => toggleButton().click());

    // Navigating away and back remounts the component.
    act(() => root?.unmount());
    root = createRoot(container as HTMLDivElement);
    render();

    expect(toggleButton().getAttribute('aria-expanded')).toBe('true');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).not.toBeNull();
  });

  /**
   * The half of the 2026-08-12 contract that is easy to get wrong: a panel
   * that keeps reopening after the user shut it is worse than one that never
   * opens. This exercises the hardest path — the same mounted instance living
   * through a stop and a brand new recording, exactly how `Home.tsx` actually
   * renders this component (unconditionally, never remounted just because a
   * recording stopped).
   */
  it('stays closed for the rest of the session once the user closes it during a recording, including across a stop and a new start', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();
    expect(toggleButton().getAttribute('aria-expanded')).toBe('true');

    act(() => toggleButton().click());
    expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBeNull();

    // The recording ends. The section disappears (nothing to show), but the
    // component itself is not unmounted.
    recordingState.status = 'idle';
    recordingState.meetingId = null;
    render();
    expect(container?.querySelector('[data-testid="home-live-captions"]')).toBeNull();

    // A later recording starts in the same session.
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-2';
    render();

    expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBeNull();
  });

  /**
   * The other half: an explicit close has to survive not only staying
   * mounted, but a real remount too — leaving and returning to the page, or
   * relaunching straight into a meeting already in progress.
   */
  it('is still collapsed on a fresh mount when the session already recorded an explicit close', () => {
    window.sessionStorage.setItem(EXPANDED_KEY, '0');
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
    expect(toggleButton().textContent).toContain('Show');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBeNull();
    expect(container?.querySelector('#home-live-captions-panel')).toBeNull();
  });

  /**
   * Observed in the running app, not imagined: with the backend returning
   * `subscription_inactive` at second zero, this pane sat on "Listening… first
   * words appear after ~2 s of speech" for a whole meeting, while Pulse — the
   * same app, two windows away — correctly said captions were off and how to
   * turn them on. A surface that reuses the transcript component inherits its
   * optimism unless it is told otherwise.
   */
  it('says captions are off, and why, when the backend refused the stream', () => {
    window.sessionStorage.setItem(EXPANDED_KEY, '0');
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    recordingState.liveCaptionsWarning =
      'Live captions need an active Lumen plan. Claim a free trial or subscribe.';
    render();

    expect(toggleButton().textContent).toContain('Captions off');
    expect(toggleButton().textContent).not.toContain('Live captions');
    expect(toggleButton().textContent).toContain('Why');

    act(() => toggleButton().click());

    const panel = container?.querySelector('#home-live-captions-panel');
    expect(panel?.textContent).toContain('Live captions need an active Lumen plan');
    // The transcript must not be mounted at all: it is the component that
    // claims to be listening, and nothing is going to arrive in it.
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBeNull();
  });

  /**
   * LUM-0236: the one refusal reason `useRecording.ts` can currently type as
   * `not_signed_in` reuses the exact sentence Settings → Transcription already
   * shows for the same precondition (`ManagedConfigPanel.tsx`), and gets a
   * route to that tab instead of leaving the reader to find it themselves.
   */
  it('offers a route to Storage & backup when the block is the sign-in precondition', () => {
    // No explicit choice recorded, so the panel opens itself while recording
    // (LUM-0197's default) — unlike the toggle test above, nothing here needs
    // a click to see the panel.
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    recordingState.liveCaptionsWarning =
      'Sign in under Storage & backup to use live captions, recaps, and the AI Assistant with your Lumen plan. No API keys are required — your subscription covers vendor access.';
    render();

    const panel = container?.querySelector('#home-live-captions-panel');
    const link = panel?.querySelector('a');
    expect(link).not.toBeNull();
    expect(link?.textContent).toContain('Storage & backup');
    expect(link?.getAttribute('href')).toBe('/settings?tab=cloudSync');
  });

  it('does not offer that route for a different refusal reason', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    recordingState.liveCaptionsWarning =
      'Live captions need an active Lumen plan. Claim a free trial or subscribe.';
    render();

    const panel = container?.querySelector('#home-live-captions-panel');
    expect(panel?.querySelector('a')).toBeNull();
  });

  it('shows the transcript normally once the block clears', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    recordingState.liveCaptionsWarning = 'Live captions need an active Lumen plan.';
    render();
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBeNull();

    recordingState.liveCaptionsWarning = null;
    render();

    expect(toggleButton().textContent).toContain('Live captions');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')?.textContent).toBe(
      'meeting-1'
    );
  });

  /**
   * Found by an independent design review, and it is the third time this exact
   * defect has been fixed on this page (LUM-0194): two adjacent spans with
   * nothing between them concatenate into one accessible name.
   */
  it('separates the label from the affordance in the accessible name', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();
    expect(toggleButton().textContent).not.toContain('Live captionsHide');
    expect(toggleButton().textContent).toContain('Live captions, Hide');
  });

  it('does not point aria-controls at a panel that is not rendered', () => {
    window.sessionStorage.setItem(EXPANDED_KEY, '0');
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    // Explicitly collapsed, and the panel does not exist then.
    expect(toggleButton().getAttribute('aria-controls')).toBeNull();
    expect(container?.querySelector('#home-live-captions-panel')).toBeNull();

    act(() => toggleButton().click());

    expect(toggleButton().getAttribute('aria-controls')).toBe('home-live-captions-panel');
    expect(container?.querySelector('#home-live-captions-panel')).not.toBeNull();
  });

  /**
   * WCAG 4.1.3. Pulse has an assertive announcer for this; the main window is
   * the surface for people who do not have Pulse open, and had no announcement
   * path at all for its own most important state.
   */
  it('announces a mid-session transition into captions off', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    // <output> carries role="status" and aria-live="polite" implicitly.
    const liveRegion = () => container?.querySelector('output');
    expect(liveRegion()).not.toBeNull();
    expect(liveRegion()?.textContent?.trim()).toBe('');

    recordingState.liveCaptionsWarning = 'Live captions need an active Lumen plan.';
    render();

    expect(liveRegion()?.textContent).toContain('Live captions are off');
    expect(liveRegion()?.textContent).toContain('need an active Lumen plan');
  });

  /**
   * LUM-0270. A 39-minute meeting was recorded from the microphone alone and
   * the app said nothing; the warning existed in state the whole time with
   * nothing rendering it.
   */
  describe('system-audio warning (LUM-0270)', () => {
    const REASON = 'macOS Screen Recording permission not granted — open System Settings…';

    it('is absent on the healthy path', () => {
      recordingState.status = 'recording';
      recordingState.meetingId = 'meeting-1';
      render();
      expect(container?.querySelector('[data-testid="system-audio-notice"]')).toBeNull();
    });

    it('shows the warning while recording', () => {
      recordingState.status = 'recording';
      recordingState.meetingId = 'meeting-1';
      recordingState.systemAudioWarning = REASON;
      render();
      expect(container?.querySelector('[data-testid="system-audio-notice"]')).not.toBeNull();
      expect(container?.textContent).toContain('Other people in this meeting will not be');
    });

    it('shows it with the captions panel collapsed', () => {
      recordingState.status = 'recording';
      recordingState.meetingId = 'meeting-1';
      recordingState.systemAudioWarning = REASON;
      render();
      act(() => toggleButton().click());

      expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
      // The panel underneath is empty *because* of this. Collapsing the
      // symptom must not collapse the explanation.
      expect(container?.querySelector('[data-testid="system-audio-notice"]')).not.toBeNull();
    });

    it('announces it to a reader who is not looking here', () => {
      recordingState.status = 'recording';
      recordingState.meetingId = 'meeting-1';
      recordingState.systemAudioWarning = REASON;
      render();
      expect(container?.querySelector('output')?.textContent).toContain(
        'Only your microphone is being recorded'
      );
    });

    it('routes dismissal to the recording store, which scopes it to this session', () => {
      recordingState.status = 'recording';
      recordingState.meetingId = 'meeting-1';
      recordingState.systemAudioWarning = REASON;
      render();
      (
        container?.querySelector(
          '[aria-label="Dismiss system audio notice"]'
        ) as HTMLButtonElement | null
      )?.click();
      expect(dismissSystemAudioWarning).toHaveBeenCalledTimes(1);
    });
  });

  it('still offers captions while paused', () => {
    recordingState.status = 'paused';
    recordingState.meetingId = 'meeting-1';
    render();
    expect(container?.querySelector('[data-testid="home-live-captions"]')).not.toBeNull();
    expect(toggleButton().getAttribute('aria-expanded')).toBe('true');
  });
});

it('pauses the caption presentation without remounting or losing the disclosure choice', () => {
  recordingState.status = 'recording';
  recordingState.meetingId = 'test-session';
  render();
  const transcript = container?.querySelector('[data-testid="live-transcript-stub"]');
  recordingState.status = 'paused';
  render();
  expect(toggleButton().textContent).toContain('Captions paused');
  expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBe(transcript);
  expect(transcript?.getAttribute('data-phase')).toBe('paused');
  act(() => toggleButton().click());
  recordingState.status = 'recording';
  render();
  expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
});

it('keeps the expanded transcript visible while saving', () => {
  recordingState.status = 'recording';
  recordingState.meetingId = 'test-session';
  render();
  const transcript = container?.querySelector('[data-testid="live-transcript-stub"]');
  recordingState.status = 'stopping';
  render();
  expect(toggleButton().textContent).toContain('Saving recording…');
  expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBe(transcript);
  expect(transcript?.getAttribute('data-phase')).toBe('finalizing');
});
