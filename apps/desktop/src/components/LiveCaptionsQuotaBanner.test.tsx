// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MANAGED_SIGNIN_REQUIRED_MESSAGE } from '../lib/userFacingError.js';
import { LiveCaptionsQuotaBanner } from './LiveCaptionsQuotaBanner.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement | null = null;
let root: Root | null = null;

beforeEach(() => {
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

function render(props: Partial<React.ComponentProps<typeof LiveCaptionsQuotaBanner>> = {}) {
  act(() =>
    root?.render(
      <LiveCaptionsQuotaBanner message="Live captions need an active Lumen plan." {...props} />
    )
  );
}

function goToCloudSyncButton(): HTMLButtonElement | null {
  const buttons = container?.querySelectorAll('button') ?? [];
  for (const button of Array.from(buttons)) {
    if (button.textContent?.includes('Storage & backup')) return button as HTMLButtonElement;
  }
  return null;
}

describe('LiveCaptionsQuotaBanner', () => {
  it('reports the refusal and keeps the audio-safe reassurance', () => {
    render({ message: 'You have used all transcription minutes on your plan.' });
    expect(container?.textContent).toContain('Live captions paused');
    expect(container?.textContent).toContain('You have used all transcription minutes');
    expect(container?.textContent).toContain('Audio is still recording');
  });

  it('names recording-only setup without presenting a plan problem', () => {
    render({
      reason: 'no_live_transcription_key',
      message: 'Add your Soniox key in Settings → Transcription.',
      onGoToCloudSync: vi.fn(),
    });
    expect(container?.textContent).toContain('Live captions off');
    expect(container?.textContent).toContain('Audio is still recording');
    expect(container?.textContent).toContain('Soniox');
    expect(goToCloudSyncButton()).toBeNull();
  });

  it('does not offer a Storage & backup route when no callback is supplied, even for the sign-in sentence', () => {
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE });
    expect(goToCloudSyncButton()).toBeNull();
  });

  it('does not offer the route for a plan-limit reason, even when a callback is supplied', () => {
    render({
      message: 'You have used all transcription minutes on your plan.',
      onGoToCloudSync: vi.fn(),
    });
    expect(goToCloudSyncButton()).toBeNull();
  });

  /**
   * LUM-0236: the transcript panel's own empty-state banner (`PulsePlanBlockedPlaceholder`
   * in `PulseTranscriptPanel.tsx`) reuses this component, so the route belongs here too —
   * not only on Pulse's top-level `PulsePlanNotice` banner, which can be dismissed while
   * this one, substituting for the transcript itself, stays on screen.
   */
  it('offers the Storage & backup route for the sign-in precondition when a callback is supplied', () => {
    const onGoToCloudSync = vi.fn();
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, onGoToCloudSync });
    const button = goToCloudSyncButton();
    expect(button).not.toBeNull();
    act(() => button?.click());
    expect(onGoToCloudSync).toHaveBeenCalledTimes(1);
  });

  // LUM-0236 review finding 4: the route is keyed on the typed reason first,
  // not on comparing the message text, so a future path that carries a
  // reason but a differently-worded message still routes correctly.
  describe('typed reason (review finding 4)', () => {
    it('offers the route when reason is not_signed_in, regardless of the message text', () => {
      const onGoToCloudSync = vi.fn();
      render({
        message: 'a differently worded sentence',
        reason: 'not_signed_in',
        onGoToCloudSync,
      });
      expect(goToCloudSyncButton()).not.toBeNull();
    });

    it('never offers the route for a different reason, even if the message matches the sign-in sentence', () => {
      const onGoToCloudSync = vi.fn();
      render({
        message: MANAGED_SIGNIN_REQUIRED_MESSAGE,
        reason: 'subscription_inactive',
        onGoToCloudSync,
      });
      expect(goToCloudSyncButton()).toBeNull();
    });

    it('falls back to the message comparison when no reason is supplied', () => {
      const onGoToCloudSync = vi.fn();
      render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, reason: null, onGoToCloudSync });
      expect(goToCloudSyncButton()).not.toBeNull();
    });
  });

  it('keeps the reassurance line alongside the route affordance rather than replacing it', () => {
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, onGoToCloudSync: vi.fn() });
    expect(container?.textContent).toContain('Audio is still recording');
  });

  it('renders the same content in compact mode', () => {
    const onGoToCloudSync = vi.fn();
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, onGoToCloudSync, compact: true });
    expect(goToCloudSyncButton()).not.toBeNull();
    expect(container?.textContent).toContain('Live captions paused');
  });

  // Review finding 5: the button needs the repo's interactive shape
  // (rounded, bordered, `.lumen-interactive-hover`) rather than a hard-edged
  // hover fill over the warn-tinted background — mirrors HomeLiveCaptions's
  // equivalent affordance. This pins the classes; a real theme/hover-state
  // pass in the browser design-QA lane is still needed (see findings file).
  it('gives the route button the repo interactive shape, not a bare unstyled control', () => {
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, onGoToCloudSync: vi.fn() });
    const button = goToCloudSyncButton();
    expect(button?.className).toContain('lumen-interactive-hover');
    expect(button?.className).toMatch(/rounded-(md|lg|xl|full)/);
    expect(button?.getAttribute('style')).toContain('border');
  });
});
