// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  LIVE_TAIL_LEFT_BOTTOM_PX,
  LIVE_TAIL_READER_LEFT_PX,
  type LiveTailScrollSignals,
  READER_SCROLL_INTENT_MS,
  judgeLiveTailScroll,
  useLiveTailScrollSignals,
} from './liveTailPin.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('judgeLiveTailScroll', () => {
  it('keeps following when the list, not the reader, moved the view (the measured failure)', () => {
    // Run 3 on the native lane: a committed caption shrank then regrew the
    // list and the clamp's scroll event was read 106 px above the bottom.
    expect(
      judgeLiveTailScroll(true, { distancePx: 106, readerActive: false, contentChanged: true })
    ).toEqual({ pinned: true, repin: true });
    expect(
      judgeLiveTailScroll(true, { distancePx: 82, readerActive: false, contentChanged: true })
    ).toEqual({ pinned: true, repin: true });
  });

  it('stops following when the reader scrolls far enough up', () => {
    expect(
      judgeLiveTailScroll(true, {
        distancePx: LIVE_TAIL_LEFT_BOTTOM_PX,
        readerActive: true,
        contentChanged: true,
      })
    ).toEqual({ pinned: false, repin: false });
  });

  it('honours a scroll with no visible input while the list is quiet (assistive technology)', () => {
    expect(
      judgeLiveTailScroll(true, { distancePx: 300, readerActive: false, contentChanged: false })
    ).toEqual({ pinned: false, repin: false });
  });

  it('stops following after a short reader scroll, and ignores a nudge', () => {
    // One arrow-key press or a short trackpad flick moves about 40 px.
    expect(
      judgeLiveTailScroll(true, { distancePx: 40, readerActive: true, contentChanged: true })
    ).toEqual({ pinned: false, repin: false });
    expect(
      judgeLiveTailScroll(true, {
        distancePx: LIVE_TAIL_READER_LEFT_PX,
        readerActive: true,
        contentChanged: false,
      })
    ).toEqual({ pinned: true, repin: false });
  });

  it('never pulls a reader who left back down on its own', () => {
    expect(
      judgeLiveTailScroll(false, { distancePx: 50, readerActive: false, contentChanged: true })
    ).toEqual({ pinned: false, repin: false });
  });

  it('follows again once the view is back at the bottom', () => {
    expect(
      judgeLiveTailScroll(false, { distancePx: 4, readerActive: true, contentChanged: false })
    ).toEqual({ pinned: true, repin: false });
  });
});

describe('useLiveTailScrollSignals', () => {
  let cleanup: (() => void) | null = null;
  afterEach(() => {
    cleanup?.();
    cleanup = null;
    vi.restoreAllMocks();
  });

  function mountSignals(): { element: HTMLDivElement; take: () => LiveTailScrollSignals } {
    const element = document.createElement('div');
    document.body.appendChild(element);
    const host = document.createElement('div');
    const root = createRoot(host);
    const scrollRef = { current: element };
    let take: (() => LiveTailScrollSignals) | null = null;
    function Probe() {
      take = useLiveTailScrollSignals(scrollRef);
      return null;
    }
    act(() => root.render(<Probe />));
    cleanup = () => {
      act(() => root.unmount());
      element.remove();
    };
    if (!take) throw new Error('hook did not render');
    return { element, take };
  }

  it('reports a list change once, to the next scroll only', async () => {
    const { element, take } = mountSignals();
    expect(take().contentChanged).toBe(false);
    element.appendChild(document.createElement('p'));
    // Mutation records are delivered asynchronously (a microtask in browsers,
    // a timer in happy-dom); either way before the next frame's scroll event.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(take().contentChanged).toBe(true);
    expect(take().contentChanged).toBe(false);
  });

  it('treats a scroll input as the reader for one second', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    expect(take().readerActive).toBe(false);
    element.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }));
    expect(take().readerActive).toBe(true);
    now += READER_SCROLL_INTENT_MS - 1;
    expect(take().readerActive).toBe(true);
    now += 2;
    expect(take().readerActive).toBe(false);
  });

  it('hears scroll keys aimed at the page or the list, and nothing else', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    const field = document.createElement('textarea');
    const button = document.createElement('button');
    document.body.append(field, button);
    try {
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
      document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true }));
      // Space on a button presses it; it does not scroll the captions.
      button.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
      const taken = new KeyboardEvent('keydown', {
        key: 'PageUp',
        bubbles: true,
        cancelable: true,
      });
      taken.preventDefault();
      document.body.dispatchEvent(taken);
      expect(take().readerActive).toBe(false);

      document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
      expect(take().readerActive).toBe(true);
      now += READER_SCROLL_INTENT_MS + 1;
      expect(take().readerActive).toBe(false);
      element.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }));
      expect(take().readerActive).toBe(true);
    } finally {
      field.remove();
      button.remove();
    }
  });

  it('lets go of a press the window never saw released', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    element.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    window.dispatchEvent(new Event('blur'));
    now += READER_SCROLL_INTENT_MS + 1;
    expect(take().readerActive).toBe(false);
  });

  it('holds the reader flag while the pointer is down on the list', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    element.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    now += 10 * READER_SCROLL_INTENT_MS;
    expect(take().readerActive).toBe(true);
    window.dispatchEvent(new Event('pointerup'));
    now += READER_SCROLL_INTENT_MS + 1;
    expect(take().readerActive).toBe(false);
  });
});
