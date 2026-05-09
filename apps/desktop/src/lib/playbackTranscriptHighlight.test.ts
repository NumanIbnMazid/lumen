import { describe, expect, it } from 'vitest';
import { computeFilePlaybackKaraokeIndex } from './playbackTranscriptHighlight.js';

describe('computeFilePlaybackKaraokeIndex', () => {
  it('returns null for bad input', () => {
    expect(computeFilePlaybackKaraokeIndex(0, 1000, 5000, 0)).toBeNull();
    expect(computeFilePlaybackKaraokeIndex(3, Number.NaN, 9000, 0)).toBeNull();
  });

  it('uses media duration when provided', () => {
    expect(computeFilePlaybackKaraokeIndex(3, 0, 9000, 99_999)).toBe(0);
    expect(computeFilePlaybackKaraokeIndex(3, 2999, 9000, 99_999)).toBe(0);
    expect(computeFilePlaybackKaraokeIndex(3, 3000, 9000, 99_999)).toBe(1);
    expect(computeFilePlaybackKaraokeIndex(3, 6000, 9000, 99_999)).toBe(2);
    expect(computeFilePlaybackKaraokeIndex(3, 9000, 9000, 99_999)).toBe(2);
  });

  it('falls back to transcript span when media duration is unknown', () => {
    expect(computeFilePlaybackKaraokeIndex(3, 3000, 0, 9000)).toBe(1);
    expect(computeFilePlaybackKaraokeIndex(3, 9000, 0, 9000)).toBe(2);
  });

  it('clamps excessive playhead', () => {
    expect(computeFilePlaybackKaraokeIndex(3, 999_999, 9000, 0)).toBe(2);
  });

  it('single sentence is always index 0', () => {
    expect(computeFilePlaybackKaraokeIndex(1, 0, 0, 0)).toBe(0);
    expect(computeFilePlaybackKaraokeIndex(1, 123_456, 9000, 0)).toBe(0);
  });
});
