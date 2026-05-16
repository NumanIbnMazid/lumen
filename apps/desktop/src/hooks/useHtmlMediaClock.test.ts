import { describe, expect, it } from 'vitest';

import { readHtmlMediaClockMs } from './useHtmlMediaClock.js';

describe('readHtmlMediaClockMs', () => {
  it('uses duration fallback and clamps position when element duration is invalid', () => {
    const el = {
      currentTime: 45,
      duration: Number.POSITIVE_INFINITY,
    } as HTMLMediaElement;
    expect(readHtmlMediaClockMs(el, 120_000)).toEqual({
      positionMs: 45_000,
      durationMs: 120_000,
    });
  });

  it('prevents slider stuck at end when position exceeds unknown duration', () => {
    const el = {
      currentTime: 90,
      duration: Number.NaN,
    } as HTMLMediaElement;
    const withoutFallback = readHtmlMediaClockMs(el, null);
    expect(withoutFallback.positionMs).toBe(90_000);
    expect(withoutFallback.durationMs).toBe(0);

    const withFallback = readHtmlMediaClockMs(el, 60_000);
    expect(withFallback).toEqual({ positionMs: 60_000, durationMs: 60_000 });
  });
});
