// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  LIVE_TAIL_LEFT_BOTTOM_PX,
  LIVE_TAIL_READER_LEFT_PX,
  type LiveTailScrollSignalReader,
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

  function mountSignals(): {
    element: HTMLDivElement;
    take: () => LiveTailScrollSignals;
    forget: () => void;
  } {
    const element = document.createElement('div');
    document.body.appendChild(element);
    const host = document.createElement('div');
    const root = createRoot(host);
    const scrollRef = { current: element };
    let reader: LiveTailScrollSignalReader | null = null;
    function Probe() {
      reader = useLiveTailScrollSignals(scrollRef);
      return null;
    }
    act(() => root.render(<Probe />));
    cleanup = () => {
      act(() => root.unmount());
      element.remove();
    };
    const mounted = reader as LiveTailScrollSignalReader | null;
    if (!mounted) throw new Error('hook did not render');
    return { element, take: mounted.take, forget: mounted.forget };
  }

  /** A list 1,000 px tall in a 300 px pane, scrolled to `scrollTop`. */
  function placeView(element: HTMLDivElement, scrollTop: number): void {
    Object.defineProperties(element, {
      scrollHeight: { configurable: true, value: 1_000 },
      clientHeight: { configurable: true, value: 300 },
    });
    element.scrollTop = scrollTop;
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

  it('counts only input that can move the view up (LUM-0294 review)', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    // Scrolling down — and a trackpad's momentum after the view reaches the
    // bottom — cannot take the view away from the newest line.
    element.dispatchEvent(new WheelEvent('wheel', { deltaY: 40 }));
    for (const key of ['End', 'PageDown', 'ArrowDown', ' ']) {
      document.body.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
    }
    expect(take().readerActive).toBe(false);

    element.dispatchEvent(new WheelEvent('wheel', { deltaY: -40 }));
    expect(take().readerActive).toBe(true);
    for (const init of [{ key: 'Home' }, { key: ' ', shiftKey: true }]) {
      now += READER_SCROLL_INTENT_MS + 1;
      expect(take().readerActive).toBe(false);
      document.body.dispatchEvent(new KeyboardEvent('keydown', { ...init, bubbles: true }));
      expect(take().readerActive).toBe(true);
    }
  });

  it('counts a touch only when it drags the view up', () => {
    vi.spyOn(performance, 'now').mockImplementation(() => 5_000);
    const { element, take } = mountSignals();
    const touch = (type: string, clientY: number) =>
      element.dispatchEvent(Object.assign(new Event(type), { touches: [{ clientY }] }));
    // A swipe back down to the newest line moves the finger up.
    touch('touchstart', 300);
    touch('touchmove', 250);
    touch('touchmove', 200);
    expect(take().readerActive).toBe(false);
    // The finger moves down: the view goes up, away from the newest line.
    touch('touchmove', 260);
    expect(take().readerActive).toBe(true);
  });

  it('forgets earlier input when the reader asks for the newest line', () => {
    vi.spyOn(performance, 'now').mockImplementation(() => 5_000);
    const { element, take, forget } = mountSignals();
    element.dispatchEvent(new WheelEvent('wheel', { deltaY: -40 }));
    forget();
    expect(take().readerActive).toBe(false);
  });

  it('does not count a press released with the view on the newest line', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    // A click on the newest caption, or the scrollbar dragged back down.
    placeView(element, 700);
    element.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    window.dispatchEvent(new Event('pointerup'));
    expect(take().readerActive).toBe(false);

    // Let go 300 px up: the scroll that follows the release is the reader's.
    placeView(element, 400);
    element.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    window.dispatchEvent(new Event('pointerup'));
    now += READER_SCROLL_INTENT_MS - 1;
    expect(take().readerActive).toBe(true);
  });

  it('does not count a click on a caption, only a press on the scrollbar or a drag', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    const caption = document.createElement('p');
    element.appendChild(caption);
    const pointer = (target: EventTarget, type: string, clientX = 0, clientY = 0) =>
      target.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX, clientY }));
    // A click on a caption, even one that wobbles a pixel or two (native run 9:
    // a caption committed during such a click used to stop the follow).
    pointer(caption, 'pointerdown', 50, 50);
    pointer(window, 'pointermove', 51, 52);
    expect(take().readerActive).toBe(false);
    pointer(window, 'pointerup');
    expect(take().readerActive).toBe(false);

    // The same press dragging (a text selection carries the view along).
    pointer(caption, 'pointerdown', 50, 50);
    pointer(window, 'pointermove', 50, 70);
    expect(take().readerActive).toBe(true);
    pointer(window, 'pointerup');
    now += READER_SCROLL_INTENT_MS + 1;

    // A press on the list's scrollbar — right of its 280 px content box —
    // counts at once; a press on its empty padding does not.
    Object.defineProperty(element, 'clientWidth', { configurable: true, value: 280 });
    pointer(element, 'pointerdown', 100, 200);
    expect(take().readerActive).toBe(false);
    pointer(window, 'pointerup');
    pointer(element, 'pointerdown', 290, 200);
    expect(take().readerActive).toBe(true);
    pointer(window, 'pointerup');
  });

  it('forgets a click once it is released or the window loses it', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    const caption = document.createElement('p');
    element.appendChild(caption);
    const pointer = (target: EventTarget, type: string, clientX = 0, clientY = 0) =>
      target.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX, clientY }));
    // The mouse moving on after a released click is not a drag.
    pointer(caption, 'pointerdown', 50, 50);
    pointer(window, 'pointerup');
    pointer(window, 'pointermove', 50, 90);
    expect(take().readerActive).toBe(false);
    // Nor after the window lost the press.
    pointer(caption, 'pointerdown', 50, 50);
    window.dispatchEvent(new Event('blur'));
    pointer(window, 'pointermove', 50, 90);
    expect(take().readerActive).toBe(false);
    now += 1;
  });

  it('does not count focus a plain click moved into the list', () => {
    let now = 5_000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    const { element, take } = mountSignals();
    const caption = document.createElement('p');
    element.appendChild(caption);
    // A click on a caption in a list the focus rescue made focusable.
    caption.dispatchEvent(
      new MouseEvent('pointerdown', { bubbles: true, clientX: 50, clientY: 50 })
    );
    element.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
    expect(take().readerActive).toBe(false);
    window.dispatchEvent(new MouseEvent('pointerup', { bubbles: true }));
    // Focus arriving any other way (the keyboard) still counts.
    element.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
    expect(take().readerActive).toBe(true);
    now += 1;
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
