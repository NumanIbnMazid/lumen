import { describe, expect, it, vi } from 'vitest';
import {
  LIVE_TAIL_SCROLL_SUPPRESS_MS,
  SMOOTH_JUMP_SUPPRESS_MS,
  distanceFromBottom,
  followLiveTail,
  liveTailContentFingerprint,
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

describe('liveTailContentFingerprint', () => {
  it('returns empty for no sentences', () => {
    expect(liveTailContentFingerprint([])).toBe('empty');
  });

  it('changes when a new sentence is appended', () => {
    const before = liveTailContentFingerprint([{ id: 'a', text: 'one.', isComplete: true }]);
    const after = liveTailContentFingerprint([
      { id: 'a', text: 'one.', isComplete: true },
      { id: 'b', text: 'two', isComplete: false },
    ]);
    expect(after).not.toBe(before);
  });

  it('changes when partial extends the same tail row (id stable, text grows)', () => {
    const before = liveTailContentFingerprint([{ id: 'a', text: 'hi', isComplete: false }]);
    const after = liveTailContentFingerprint([{ id: 'a', text: 'hi there', isComplete: false }]);
    expect(after).not.toBe(before);
  });

  it('changes when a partial commits (isComplete flips)', () => {
    const before = liveTailContentFingerprint([{ id: 'a', text: 'done.', isComplete: false }]);
    const after = liveTailContentFingerprint([{ id: 'a', text: 'done.', isComplete: true }]);
    expect(after).not.toBe(before);
  });
});

describe('followLiveTail', () => {
  it('no-ops when element null', () => {
    const suppress = { current: 0 };
    const scheduled = { current: false };
    followLiveTail(null, suppress, scheduled);
    expect(suppress.current).toBe(0);
    expect(scheduled.current).toBe(false);
  });

  it('coalesces bursts: second call while a rAF is pending is a no-op', () => {
    const el = document.createElement('div');
    document.body.appendChild(el);
    Object.defineProperties(el, {
      scrollHeight: { value: 800, configurable: true },
      clientHeight: { value: 200, configurable: true },
      scrollTop: { value: 0, writable: true, configurable: true },
    });
    const suppress = { current: 0 };
    const scheduled = { current: false };
    let rafCalls = 0;
    vi.stubGlobal('requestAnimationFrame', (_cb: FrameRequestCallback) => {
      rafCalls++;
      return rafCalls;
    });

    followLiveTail(el, suppress, scheduled);
    followLiveTail(el, suppress, scheduled);
    followLiveTail(el, suppress, scheduled);

    expect(scheduled.current).toBe(true);
    // First call queues exactly one outer rAF; coalesced calls don't queue more.
    expect(rafCalls).toBe(1);

    vi.unstubAllGlobals();
    el.remove();
  });

  it('skips scrollTop write when already pinned to the bottom', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1_700_000_000_000);
    const el = document.createElement('div');
    document.body.appendChild(el);
    Object.defineProperties(el, {
      scrollHeight: { value: 800, configurable: true },
      clientHeight: { value: 200, configurable: true },
      scrollTop: { value: 600, writable: true, configurable: true },
      isConnected: { value: true, configurable: true },
    });
    const suppress = { current: 0 };
    const scheduled = { current: false };
    const rafQueue: FrameRequestCallback[] = [];
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      rafQueue.push(cb);
      return rafQueue.length;
    });

    followLiveTail(el, suppress, scheduled);
    while (rafQueue.length > 0) {
      const cb = rafQueue.shift();
      cb?.(0);
    }

    expect(el.scrollTop).toBe(600);
    expect(suppress.current).toBe(0);

    vi.unstubAllGlobals();
    vi.useRealTimers();
    el.remove();
  });
});
