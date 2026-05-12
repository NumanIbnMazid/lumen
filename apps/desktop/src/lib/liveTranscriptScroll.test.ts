import { describe, expect, it, vi } from 'vitest';
import {
  LIVE_TAIL_SCROLL_SUPPRESS_MS,
  PLAYBACK_SCROLL_JUMP_THRESHOLD,
  SMOOTH_JUMP_SUPPRESS_MS,
  chooseSeekBehavior,
  computeCenteringScrollTop,
  distanceFromBottom,
  scheduleInstantScrollToBottom,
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
});
