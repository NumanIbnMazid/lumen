// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  CAPTURE_FIRST_CAPTION_HINT,
  CAPTURE_LISTENING_LABEL,
  CAPTURE_SLOW_CAPTION_MS,
} from '../lib/captureProgress.js';
import { PulseCaptureProgress } from './PulseCaptureProgress.js';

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

function render(props: Partial<React.ComponentProps<typeof PulseCaptureProgress>> = {}) {
  act(() =>
    root?.render(
      <PulseCaptureProgress
        status="recording"
        elapsedMs={0}
        captionCount={0}
        heardAudio={false}
        {...props}
      />
    )
  );
}

describe('PulseCaptureProgress (LUM-0134)', () => {
  it('renders nothing when no session is live', () => {
    render({ status: 'idle' });
    expect(container?.querySelector('output')).toBeNull();
    expect(container?.textContent).toBe('');
  });

  it('tells a collapsed-header user that capture is running', () => {
    render({ elapsedMs: 2_000 });
    const text = container?.textContent ?? '';
    expect(text).toContain(CAPTURE_LISTENING_LABEL);
    expect(text).toContain(CAPTURE_FIRST_CAPTION_HINT);
  });

  it('is reachable by screen readers even though the level bar is aria-hidden', () => {
    render({ elapsedMs: 2_000 });
    const region = container?.querySelector('output');
    expect(region).not.toBeNull();
    // <output> carries an implicit role="status" (biome useSemanticElements).
    expect(region?.getAttribute('aria-live')).toBe('polite');
    expect(region?.getAttribute('aria-label')).toBe(`Listening. ${CAPTURE_FIRST_CAPTION_HINT}`);
    // Motion is decoration only; the sentence above carries the state.
    expect(
      container?.querySelector('.lumen-spinner-dot')?.closest('[aria-hidden="true"]')
    ).not.toBeNull();
  });

  it('keeps the essential 10px progress detail on an AA-readable text token', () => {
    render({ elapsedMs: 2_000 });
    const detail = container?.querySelector<HTMLElement>('.pulse-capture-detail');
    // `--lumen-text-muted` composites to only 2.98:1–3.74:1 against the four
    // theme base surfaces. At 10px this is essential normal text, not large
    // text or a decorative UI boundary, so it needs the >=4.5:1 secondary
    // token (4.87:1–9.96:1) rather than the 3:1 muted/UI floor.
    expect(detail?.style.color).toBe('var(--lumen-text-secondary)');
  });

  it('explains the wait when a stream finalizes late', () => {
    render({ elapsedMs: CAPTURE_SLOW_CAPTION_MS + 44_000, heardAudio: true });
    const region = container?.querySelector('output');
    expect(region?.getAttribute('data-kind')).toBe('waiting');
    expect(container?.textContent).toContain('Captions are still on the way.');
  });

  it('switches to the captions-flowing state once a final lands', () => {
    render({ elapsedMs: 14_000, heardAudio: true, captionCount: 1 });
    const region = container?.querySelector('output');
    expect(region?.getAttribute('data-kind')).toBe('captioning');
    expect(container?.textContent).toContain('open Captions');
  });

  it('marks the paused state so CSS can stop the motion cue', () => {
    render({ status: 'paused', elapsedMs: 30_000, heardAudio: true });
    const region = container?.querySelector('output');
    expect(region?.getAttribute('data-kind')).toBe('paused');
    expect(container?.textContent).toContain('Paused');
  });

  it('stays inside the 140px collapsed budget with a fixed 28px row', () => {
    // `Pulse.tsx` resizes the OS window to `Math.max(140, contentHeight)`, so a
    // row that grows with its copy would silently grow the window on every
    // recording start. 71px HUD + 28px (h-7) + 33px disclosure = 132px.
    render({ elapsedMs: 2_000 });
    const region = container?.querySelector('output');
    const className = region?.getAttribute('class') ?? '';
    expect(className.split(/\s+/)).toContain('h-7');
    expect(className).toContain('overflow-hidden');
    // Long copy truncates instead of wrapping to a second line.
    expect(className).not.toContain('h-auto');
    expect(container?.querySelector('.pulse-capture-detail')?.getAttribute('class')).toContain(
      'truncate'
    );
  });
});
