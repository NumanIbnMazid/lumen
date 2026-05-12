import { describe, expect, it, vi } from 'vitest';
import {
  LIVE_TAIL_SCROLL_SUPPRESS_MS,
  PLAYBACK_SCROLL_JUMP_THRESHOLD,
  SMOOTH_JUMP_SUPPRESS_MS,
  chooseSeekBehavior,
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
