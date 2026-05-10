import { describe, expect, it, vi } from 'vitest';
import {
  LIVE_TAIL_SCROLL_SUPPRESS_MS,
  SMOOTH_JUMP_SUPPRESS_MS,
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
