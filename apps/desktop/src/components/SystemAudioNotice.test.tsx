// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeWithFeedback = vi.fn(async () => ({ ok: true, data: false }));

vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: (...args: unknown[]) =>
    (invokeWithFeedback as unknown as (...a: unknown[]) => unknown)(...args),
}));

const { SYSTEM_AUDIO_LIVE_HEADLINE, SYSTEM_AUDIO_PREFLIGHT_HEADLINE, SystemAudioNotice } =
  await import('./SystemAudioNotice.js');

let container: HTMLDivElement | null = null;
let root: Root | null = null;

beforeEach(() => {
  invokeWithFeedback.mockClear();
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

function render(props: Partial<React.ComponentProps<typeof SystemAudioNotice>> = {}) {
  act(() => root?.render(<SystemAudioNotice onDismiss={() => {}} {...props} />));
}

function buttonWithText(text: string): HTMLButtonElement | null {
  for (const b of Array.from(container?.querySelectorAll('button') ?? [])) {
    if (b.textContent?.includes(text)) return b as HTMLButtonElement;
  }
  return null;
}

const BACKEND_REASON =
  'macOS Screen Recording permission not granted — open System Settings → Privacy & Security → Screen & System Audio Recording, enable Lumen, then restart the app.';

describe('SystemAudioNotice (LUM-0270)', () => {
  it('leads with the consequence, not the macOS noun', () => {
    render({ reason: BACKEND_REASON });
    // The reader learns what is wrong with their meeting before they learn
    // which permission caused it. That ordering is the fix.
    const text = container?.textContent ?? '';
    expect(text).toContain(SYSTEM_AUDIO_LIVE_HEADLINE);
    expect(text.indexOf(SYSTEM_AUDIO_LIVE_HEADLINE)).toBeLessThan(
      text.indexOf('Screen Recording permission')
    );
  });

  it("carries the backend's own sentence, which names the pane to open", () => {
    render({ reason: BACKEND_REASON });
    expect(container?.textContent).toContain(BACKEND_REASON);
  });

  it('renders without a reason, for the before-a-recording case', () => {
    render({ headline: SYSTEM_AUDIO_PREFLIGHT_HEADLINE });
    expect(container?.textContent).toContain(SYSTEM_AUDIO_PREFLIGHT_HEADLINE);
    expect(container?.textContent).not.toContain('Screen Recording permission');
  });

  it('opens the macOS permission pane on request', async () => {
    render({ reason: BACKEND_REASON });
    await act(async () => {
      buttonWithText('Open System Settings')?.click();
    });
    expect(invokeWithFeedback).toHaveBeenCalledWith('request_screen_recording_permission');
  });

  it('withholds the restart hint until the reader has actually asked', async () => {
    render({ reason: BACKEND_REASON });
    // Before the button: telling someone to relaunch for a permission they
    // have not granted yet is noise about a step they have not reached.
    expect(container?.querySelector('[data-testid="system-audio-notice-restart"]')).toBeNull();

    await act(async () => {
      buttonWithText('Open System Settings')?.click();
    });
    expect(container?.textContent).toContain('quit and reopen the app');
  });

  it('reports dismissal to its owner rather than hiding itself', () => {
    const onDismiss = vi.fn();
    render({ reason: BACKEND_REASON, onDismiss });
    (
      container?.querySelector('[aria-label="Dismiss system audio notice"]') as HTMLButtonElement
    )?.click();
    expect(onDismiss).toHaveBeenCalledTimes(1);
    // Still mounted: whether it disappears is the caller's decision, and the
    // caller scopes it to this session only.
    expect(container?.querySelector('[data-testid="system-audio-notice"]')).not.toBeNull();
  });
});
