// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  CAPTURE_BLOCKED_LABEL,
  CAPTURE_FIRST_CAPTION_HINT,
  CAPTURE_LISTENING_LABEL,
  CAPTURE_SLOW_CAPTION_MS,
  captureProgressState,
} from '../lib/captureProgress.js';
import { userMessageForQuotaReason } from '../lib/userFacingError.js';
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
    // <output> carries an implicit role="status" (biome useSemanticElements),
    // so this stays navigable — its label is the queryable answer to "what is
    // capture doing right now?".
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

describe('PulseCaptureProgress — refused capture (LUM-0174)', () => {
  const PLAN = userMessageForQuotaReason('subscription_inactive');

  it('reports the refusal and its remedy instead of promising captions', () => {
    render({ elapsedMs: 2_000, blockedMessage: PLAN });
    const region = container?.querySelector('output');
    expect(region?.getAttribute('data-kind')).toBe('blocked');
    const text = container?.textContent ?? '';
    expect(text).toContain(CAPTURE_BLOCKED_LABEL);
    expect(text).toContain('lumen.app');
    expect(text).not.toContain(CAPTURE_FIRST_CAPTION_HINT);
  });

  it('never announces on its own — CaptureAnnouncer owns the push channel', () => {
    // LUM-0164. This row cannot be the announcer: it returns `null` while
    // inactive, so at idle -> recording its region is inserted ALREADY holding
    // its first message, and a live region created in the same tick as its
    // content announces nothing. Leaving it live as well would also speak every
    // later transition twice in one realm — once here from the truncated visual
    // copy, once from the sentence written for speech.
    // `<output>`'s implicit role="status" implies aria-live="polite", so
    // silencing it needs the explicit attribute, not its absence.
    render({ elapsedMs: 2_000, blockedMessage: PLAN });
    expect(container?.querySelector('output')?.getAttribute('aria-live')).toBe('off');
    render({ elapsedMs: 2_000 });
    expect(container?.querySelector('output')?.getAttribute('aria-live')).toBe('off');
  });

  it('announces the same sentence it shows', () => {
    render({ elapsedMs: 2_000, blockedMessage: PLAN });
    const region = container?.querySelector('output');
    expect(region?.getAttribute('aria-label')).toBe(`${CAPTURE_BLOCKED_LABEL}. ${PLAN}`);
  });

  it('stops the marching dots, which would contradict the words', () => {
    render({ elapsedMs: 2_000, blockedMessage: PLAN });
    expect(container?.querySelector('.lumen-spinner-dot')).toBeNull();
  });

  it('still fits the fixed 28px row when the reason is long', () => {
    render({ elapsedMs: 2_000, blockedMessage: PLAN });
    const className = container?.querySelector('output')?.getAttribute('class') ?? '';
    expect(className.split(/\s+/)).toContain('h-7');
  });
});

describe('captions hint respects the pane state (LUM-0196)', () => {
  const base = { status: 'recording' as const, elapsedMs: 20_000, finalCount: 3, heardAudio: true };

  it('offers to open captions while the pane is closed', () => {
    const state = captureProgressState({ ...base, captionsVisible: false });
    expect(state.detail).toContain('open Captions');
  });

  it('stops telling the user to open captions they are already reading', () => {
    // The old copy issued this instruction for the whole meeting, including to
    // anyone watching their captions scroll past.
    const state = captureProgressState({ ...base, captionsVisible: true });
    expect(state.detail).toBe('Captions are coming through.');
    expect(state.detail).not.toContain('open Captions');
  });
});
