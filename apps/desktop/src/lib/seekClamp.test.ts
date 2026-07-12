import { describe, expect, it } from 'vitest';
import { clampSeekSeconds } from './seekClamp.js';

describe('clampSeekSeconds', () => {
  it('clamps within [0, duration] when duration is known', () => {
    expect(clampSeekSeconds(50, 10, 100, 100)).toBe(60);
    expect(clampSeekSeconds(95, 10, 100, 100)).toBe(100); // past end → duration
    expect(clampSeekSeconds(3, -10, 100, 100)).toBe(0); // before start → 0
  });

  it('does NOT snap to 0 when duration is NaN (WebView2) — the bug', () => {
    // Old code: Math.min(NaN || 0, …) === 0 for every skip. New: use the fallback.
    expect(clampSeekSeconds(50, 10, Number.NaN, 100)).toBe(60);
    expect(clampSeekSeconds(95, 10, Number.NaN, 100)).toBe(100);
    expect(clampSeekSeconds(50, -10, Number.NaN, 100)).toBe(40);
  });

  it('still moves forward when neither duration is known (Infinity cap)', () => {
    expect(clampSeekSeconds(50, 10, Number.NaN, 0)).toBe(60);
    expect(clampSeekSeconds(2, -10, Number.NaN, 0)).toBe(0); // backward still floors at 0
  });

  it('handles a NaN currentTime defensively', () => {
    expect(clampSeekSeconds(Number.NaN, 10, 100, 100)).toBe(10);
  });
});
