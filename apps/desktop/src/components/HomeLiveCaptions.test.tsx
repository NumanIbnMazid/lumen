// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const recordingState = {
  status: 'idle' as 'idle' | 'recording' | 'paused' | 'stopping',
  meetingId: null as string | null,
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

  it('still offers captions while paused', () => {
    recordingState.status = 'paused';
    recordingState.meetingId = 'meeting-1';
    render();
    expect(container?.querySelector('[data-testid="home-live-captions"]')).not.toBeNull();
    expect(toggleButton().getAttribute('aria-expanded')).toBe('false');
  });
});
