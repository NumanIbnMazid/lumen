import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  LIVE_TAIL_SCROLL_SUPPRESS_MS,
  PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX,
  PLAYBACK_SCROLL_JUMP_THRESHOLD,
  SMOOTH_JUMP_SUPPRESS_MS,
  chooseSeekBehavior,
  computeCenteringScrollTop,
  distanceFromBottom,
  scheduleInstantScrollToBottom,
  settleActiveLineToCenter,
} from './liveTranscriptScroll.js';

describe('distanceFromBottom', () => {
  it('returns scrollHeight - scrollTop - clientHeight', () => {
    const el = document.createElement('div');
    Object.defineProperties(el, {
      scrollHeight: { value: 500, configurable: true },
      scrollTop: { value: 100, configurable: true },
      clientHeight: { value: 200, configurable: true },
    });
    expect(distanceFromBottom(el)).toBe(200);
  });
});

describe('scheduleInstantScrollToBottom', () => {
  it('no-ops when element null', () => {
    const ref = { current: 0 };
    scheduleInstantScrollToBottom(null, ref);
    expect(ref.current).toBe(0);
  });

  it('sets suppress timestamp before scheduling scroll', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1_700_000_000_000);
    const el = document.createElement('div');
    Object.defineProperties(el, {
      scrollHeight: { value: 400, configurable: true },
      clientHeight: { value: 100, configurable: true },
      scrollTop: { value: 0, writable: true, configurable: true },
    });
    const ref = { current: 0 };
    let rafCalls = 0;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      rafCalls++;
      queueMicrotask(() => cb(rafCalls));
      return rafCalls;
    });

    scheduleInstantScrollToBottom(el, ref);
    expect(ref.current).toBe(1_700_000_000_000 + LIVE_TAIL_SCROLL_SUPPRESS_MS);

    vi.unstubAllGlobals();
    vi.useRealTimers();
  });
});

describe('constants', () => {
  it('exposes expected suppress durations', () => {
    expect(LIVE_TAIL_SCROLL_SUPPRESS_MS).toBe(180);
    expect(SMOOTH_JUMP_SUPPRESS_MS).toBe(950);
  });
});

describe('chooseSeekBehavior', () => {
  it('uses instant on the very first re-center after mount (prevIdx < 0)', () => {
    expect(chooseSeekBehavior(-1, 0)).toBe('auto');
    expect(chooseSeekBehavior(-1, 42)).toBe('auto');
  });

  it('uses smooth for steady-state karaoke advances of 1 sentence', () => {
    expect(chooseSeekBehavior(5, 6)).toBe('smooth');
    expect(chooseSeekBehavior(99, 100)).toBe('smooth');
  });

  it('uses smooth for small jitter up to the jump threshold', () => {
    for (let delta = 1; delta <= PLAYBACK_SCROLL_JUMP_THRESHOLD; delta++) {
      expect(chooseSeekBehavior(10, 10 + delta)).toBe('smooth');
      expect(chooseSeekBehavior(10, 10 - delta)).toBe('smooth');
    }
  });

  it('uses instant when the jump exceeds the threshold (deep-link landings)', () => {
    expect(chooseSeekBehavior(0, PLAYBACK_SCROLL_JUMP_THRESHOLD + 1)).toBe('auto');
    expect(chooseSeekBehavior(2, 100)).toBe('auto');
    expect(chooseSeekBehavior(100, 2)).toBe('auto');
  });

  it('defends against non-finite indices by falling back to instant', () => {
    expect(chooseSeekBehavior(Number.NaN, 10)).toBe('auto');
    expect(chooseSeekBehavior(10, Number.NaN)).toBe('auto');
    expect(chooseSeekBehavior(Number.POSITIVE_INFINITY, 10)).toBe('auto');
  });

  it('treats no-change deltas as smooth (idempotent for the boundary case)', () => {
    expect(chooseSeekBehavior(7, 7)).toBe('smooth');
  });
});

describe('computeCenteringScrollTop', () => {
  it('centres a target sitting well below the current viewport', () => {
    // Initial state: container scrolled to top, target 14820 px down the
    // virtual list (a sentence ~88 % of the way through a 280-row
    // transcript at ~60 px / row — the exact scenario the user hit).
    const result = computeCenteringScrollTop({
      targetTop: 14820, // target's top in viewport coords
      targetHeight: 60,
      containerTop: 0,
      currentScrollTop: 0,
      containerHeight: 600,
      scrollHeight: 16800,
    });
    // Want target's centre (14820 + 30) at viewport's centre (300).
    // scrollTop = 14820 - (600 - 60) / 2 = 14820 - 270 = 14550.
    expect(result).toBe(14550);
  });

  it('centres a target above the current viewport when scrolled down', () => {
    // Already scrolled past the target; scroll back up to centre it.
    const result = computeCenteringScrollTop({
      targetTop: -200, // target is 200 px above the viewport top
      targetHeight: 50,
      containerTop: 0,
      currentScrollTop: 12000,
      containerHeight: 600,
      scrollHeight: 16800,
    });
    // Target's top in container coords: -200 - 0 + 12000 = 11800.
    // Ideal scrollTop: 11800 - (600 - 50) / 2 = 11800 - 275 = 11525.
    expect(result).toBe(11525);
  });

  it('clamps to zero when the ideal scrollTop would be negative', () => {
    // Tiny transcript: target near the top, container is taller than
    // the content above it.
    const result = computeCenteringScrollTop({
      targetTop: 50,
      targetHeight: 40,
      containerTop: 0,
      currentScrollTop: 0,
      containerHeight: 600,
      scrollHeight: 800,
    });
    // Ideal: 50 - (600 - 40) / 2 = 50 - 280 = -230 -> clamps to 0.
    expect(result).toBe(0);
  });

  it('clamps to maxScrollTop so we never request scroll past the end', () => {
    // Target is the very last sentence; trying to centre it would push
    // scrollTop past `scrollHeight - clientHeight`.
    const result = computeCenteringScrollTop({
      targetTop: 16700,
      targetHeight: 60,
      containerTop: 0,
      currentScrollTop: 0,
      containerHeight: 600,
      scrollHeight: 16800,
    });
    // Ideal: 16700 - (600 - 60) / 2 = 16430.
    // Max allowed: 16800 - 600 = 16200.
    // Clamps to 16200.
    expect(result).toBe(16200);
  });

  it('handles the container offset (container nested inside an offset parent)', () => {
    // E.g. the transcript section sits 120 px below the viewport top
    // (audio controls section above it).
    const result = computeCenteringScrollTop({
      targetTop: 480, // viewport coords
      targetHeight: 60,
      containerTop: 120,
      currentScrollTop: 0,
      containerHeight: 480,
      scrollHeight: 16800,
    });
    // Target top in container coords: 480 - 120 + 0 = 360.
    // Ideal: 360 - (480 - 60) / 2 = 360 - 210 = 150.
    expect(result).toBe(150);
  });

  it('returns zero when container has zero height (initial mount race)', () => {
    // If the container hasn't been laid out yet, `containerHeight` is
    // 0; the maths must still produce a sane non-negative scrollTop
    // rather than NaN or negative.
    const result = computeCenteringScrollTop({
      targetTop: 14820,
      targetHeight: 60,
      containerTop: 0,
      currentScrollTop: 0,
      containerHeight: 0,
      scrollHeight: 0,
    });
    expect(result).toBe(0);
  });

  it('applies optional scrollTopOffsetPx after centre math', () => {
    const result = computeCenteringScrollTop({
      targetTop: 14820,
      targetHeight: 60,
      containerTop: 0,
      currentScrollTop: 0,
      containerHeight: 600,
      scrollHeight: 16800,
      scrollTopOffsetPx: PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX,
    });
    expect(result).toBe(14550 + PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX);
  });
});

/**
 * Minimal `HTMLElement` stand-in for the settle-loop tests. Lets us
 * script the sequence of `getBoundingClientRect()` returns so we can
 * simulate a virtualised list that shifts its row positions between
 * animation frames (the exact pathology the settle loop exists to
 * neutralise).
 */
interface MockRect {
  top: number;
  height: number;
}

function makeMockElement(opts: {
  initialScrollTop?: number;
  scrollHeight: number;
  clientHeight: number;
  rects: MockRect[]; // one entry per call to getBoundingClientRect
}): HTMLElement & { __callIndex: number } {
  let callIndex = 0;
  const el = {
    scrollTop: opts.initialScrollTop ?? 0,
    scrollHeight: opts.scrollHeight,
    clientHeight: opts.clientHeight,
    getBoundingClientRect() {
      const idx = Math.min(callIndex, opts.rects.length - 1);
      const rect = opts.rects[idx] ?? { top: 0, height: 0 };
      callIndex++;
      return { top: rect.top, height: rect.height } as DOMRect;
    },
    get __callIndex() {
      return callIndex;
    },
  };
  return el as unknown as HTMLElement & { __callIndex: number };
}

describe('settleActiveLineToCenter', () => {
  let rafQueue: Array<() => void> = [];
  let rafIdCounter = 0;
  const rafIdMap = new Map<number, () => void>();

  beforeEach(() => {
    rafQueue = [];
    rafIdCounter = 0;
    rafIdMap.clear();
    vi.stubGlobal('requestAnimationFrame', (cb: () => void) => {
      const id = ++rafIdCounter;
      rafIdMap.set(id, cb);
      rafQueue.push(cb);
      return id;
    });
    vi.stubGlobal('cancelAnimationFrame', (id: number) => {
      const cb = rafIdMap.get(id);
      if (cb) {
        rafIdMap.delete(id);
        rafQueue = rafQueue.filter((q) => q !== cb);
      }
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  /** Drain the rAF queue exactly `frames` times (or until empty). */
  const tickFrames = (frames: number): void => {
    for (let i = 0; i < frames; i++) {
      const queue = rafQueue;
      rafQueue = [];
      for (const cb of queue) cb();
      if (rafQueue.length === 0) break;
    }
  };

  it('returns a handle even when both refs are null (no-op safe)', () => {
    const handle = settleActiveLineToCenter(
      () => null,
      () => null
    );
    expect(handle.cancel).toBeDefined();
    // Should not throw when cancelled before any frames run.
    handle.cancel();
  });

  it('scrolls once and stops when target is centred on the first frame', () => {
    // Container 600 tall, target 60 tall already at viewport centre
    // (target centre 300 == container centre 300).
    const container = makeMockElement({
      scrollHeight: 16800,
      clientHeight: 600,
      rects: [
        { top: 0, height: 600 }, // container rect, frame 1
        { top: 0, height: 600 }, // container rect, frame 2
      ],
    });
    const target = makeMockElement({
      scrollHeight: 60,
      clientHeight: 60,
      rects: [
        { top: 270, height: 60 }, // target rect, frame 1 — centre at 300
        { top: 270, height: 60 }, // target rect, frame 2 — centre at 300
      ],
    });

    settleActiveLineToCenter(
      () => container,
      () => target
    );
    // Synchronous step already ran and saw the target centred (one
    // stable frame). One more rAF tick should confirm and stop.
    tickFrames(3);
    expect(container.scrollTop).toBe(PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX);
  });

  it('keeps correcting when the post-scroll layout shifts the target out of centre', () => {
    // Initial: target is 5000 px below the viewport centre.
    // Frame 1: we scroll by +5000 → 5000.
    // Frame 2: virtualization shifts the target +400 px relative to
    //   the new scrollTop (the layout-shift bug the loop exists for).
    // Frame 3: we scroll by +400 → 5400.
    // Frame 4: target stable at centre.
    // Frame 5: confirm stable → exit.
    const containerRect: MockRect = { top: 0, height: 600 };
    const container = makeMockElement({
      scrollHeight: 16800,
      clientHeight: 600,
      // Container rect is identical every frame — only the target
      // moves (as it would inside a real virtualised list).
      rects: new Array(8).fill(containerRect),
    });
    const target = makeMockElement({
      scrollHeight: 60,
      clientHeight: 60,
      rects: [
        // Frame 1: target way below — top at viewport y=5270, centre 5300.
        { top: 5270, height: 60 },
        // Frame 2: after scroll by +5000, target should now be at y=270
        // (centre 300) ideally — but virtualization shifted it down by
        // 400 px. So bounding rect is y=670 (centre 700).
        { top: 670, height: 60 },
        // Frame 3: after second correction by +400, target now at y=270.
        { top: 270, height: 60 },
        // Frame 4: still at y=270 → one stable frame logged.
        { top: 270, height: 60 },
        // Frame 5: still at y=270 → second stable frame → exit.
        { top: 270, height: 60 },
      ],
    });

    settleActiveLineToCenter(
      () => container,
      () => target
    );
    // The constructor itself runs frame 1 synchronously.
    expect(container.scrollTop).toBe(5000);
    tickFrames(1); // frame 2: detect the 400 px drift and correct
    expect(container.scrollTop).toBe(5400);
    tickFrames(3); // frames 3-5: confirm stability, apply bias, exit
    expect(container.scrollTop).toBe(5400 + PLAYBACK_ACTIVE_LINE_VERTICAL_BIAS_PX);
  });

  it('clamps to maxScrollTop so we never request scrolling past the end', () => {
    const container = makeMockElement({
      scrollHeight: 16800,
      clientHeight: 600,
      rects: new Array(4).fill({ top: 0, height: 600 } satisfies MockRect),
    });
    const target = makeMockElement({
      scrollHeight: 60,
      clientHeight: 60,
      // Target reported 50,000 px below centre — needs to be clamped.
      rects: new Array(4).fill({ top: 50_300, height: 60 } satisfies MockRect),
    });

    settleActiveLineToCenter(
      () => container,
      () => target
    );
    // Max allowed = scrollHeight - clientHeight = 16800 - 600 = 16200.
    expect(container.scrollTop).toBe(16200);
  });

  it('cancel() prevents further scroll corrections from firing', () => {
    const container = makeMockElement({
      scrollHeight: 16800,
      clientHeight: 600,
      rects: new Array(20).fill({ top: 0, height: 600 } satisfies MockRect),
    });
    const target = makeMockElement({
      scrollHeight: 60,
      clientHeight: 60,
      // Stays off-centre every frame so the loop would keep correcting
      // indefinitely if not cancelled.
      rects: new Array(20).fill({ top: 1000, height: 60 } satisfies MockRect),
    });

    const handle = settleActiveLineToCenter(
      () => container,
      () => target
    );
    const scrollTopAfterFirstStep = container.scrollTop;
    handle.cancel();
    tickFrames(5);
    expect(container.scrollTop).toBe(scrollTopAfterFirstStep);
  });

  it('keeps retrying frame-by-frame while refs are unbound, up to the budget', () => {
    let attemptedReads = 0;
    const handle = settleActiveLineToCenter(
      () => {
        attemptedReads++;
        return null;
      },
      () => null
    );
    // Synchronous step (attempt 1).
    expect(attemptedReads).toBe(1);
    tickFrames(15);
    // 1 sync + up to 10 frames of retry = up to 11 reads on the
    // container getter. We just want to know we didn't loop forever.
    expect(attemptedReads).toBeLessThanOrEqual(11);
    handle.cancel();
  });
});
