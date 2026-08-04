// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const recordingState = {
  status: 'idle' as 'idle' | 'recording' | 'paused' | 'stopping',
  meetingId: null as string | null,
  liveCaptionsWarning: null as string | null,
};

vi.mock('../hooks/useRecording.js', () => ({
  useRecording: () => recordingState,
}));

/**
 * Stubbed so this file tests the disclosure, not the transcript stack — and so
 * "did it mount at all?" is answerable, which is the whole point of criterion 2
 * (collapsed must not pay for a stream nobody is reading).
 */
vi.mock('./LiveTranscript.js', () => ({
  LiveTranscript: ({ meetingId }: { meetingId: string | null }) => (
    <div data-testid="live-transcript-stub">{meetingId}</div>
  ),
}));

const { HomeLiveCaptions } = await import('./HomeLiveCaptions.js');

let container: HTMLDivElement | null = null;
let root: Root | null = null;

function render() {
  act(() => {
    root?.render(<HomeLiveCaptions />);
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

  it('offers live captions while recording, collapsed by default', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    expect(container?.querySelector('[data-testid="home-live-captions"]')).not.toBeNull();
    expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
    expect(toggleButton().textContent).toContain('Live captions');
    expect(toggleButton().textContent).toContain('Show');
    // Collapsed means the transcript is not mounted at all, not merely hidden.
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBeNull();
    expect(container?.querySelector('#home-live-captions-panel')).toBeNull();
  });

  it('renders the live transcript for the active meeting once expanded', () => {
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
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    act(() => toggleButton().click());
    act(() => toggleButton().click());

    expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
    expect(container?.querySelector('[data-testid="live-transcript-stub"]')).toBeNull();
  });

  it('remembers the expanded choice for the rest of the session', () => {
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
   * Observed in the running app, not imagined: with the backend returning
   * `subscription_inactive` at second zero, this pane sat on "Listening… first
   * words appear after ~2 s of speech" for a whole meeting, while Pulse — the
   * same app, two windows away — correctly said captions were off and how to
   * turn them on. A surface that reuses the transcript component inherits its
   * optimism unless it is told otherwise.
   */
  it('says captions are off, and why, when the backend refused the stream', () => {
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

  it('shows the transcript normally once the block clears', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    recordingState.liveCaptionsWarning = 'Live captions need an active Lumen plan.';
    render();
    act(() => toggleButton().click());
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
    expect(toggleButton().textContent).not.toContain('Live captionsShow');
    expect(toggleButton().textContent).toContain('Live captions, Show');
  });

  it('does not point aria-controls at a panel that is not rendered', () => {
    recordingState.status = 'recording';
    recordingState.meetingId = 'meeting-1';
    render();

    // Collapsed is the default, and the panel does not exist then.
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

  it('still offers captions while paused', () => {
    recordingState.status = 'paused';
    recordingState.meetingId = 'meeting-1';
    render();
    expect(container?.querySelector('[data-testid="home-live-captions"]')).not.toBeNull();
    expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
  });
});
