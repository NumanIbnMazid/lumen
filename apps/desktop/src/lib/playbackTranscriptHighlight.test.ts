import { describe, expect, it } from 'vitest';
import {
  computeFilePlaybackKaraokeIndex,
  needsSyntheticPlaybackTimeline,
} from './playbackTranscriptHighlight.js';
import type { Sentence } from './transcript.js';

function mkSentence(id: string, startMs: number, endMs: number = startMs + 1000): Sentence {
  return {
    id,
    speakerId: null,
    startMs,
    endMs,
    text: id,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: true,
  };
}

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

describe('needsSyntheticPlaybackTimeline', () => {
  it('returns false for < 2 sentences', () => {
    expect(needsSyntheticPlaybackTimeline([])).toBe(false);
    expect(needsSyntheticPlaybackTimeline([mkSentence('a', 0)])).toBe(false);
  });

  it('returns true when every sentence starts at 0', () => {
    const all = ['a', 'b', 'c', 'd', 'e'].map((id) => mkSentence(id, 0));
    expect(needsSyntheticPlaybackTimeline(all)).toBe(true);
  });

  it('returns true when only one distinct startMs is present', () => {
    const all = ['a', 'b', 'c', 'd'].map((id) => mkSentence(id, 1234));
    expect(needsSyntheticPlaybackTimeline(all)).toBe(true);
  });

  it('returns false when starts are well distributed', () => {
    const all = [
      mkSentence('a', 0),
      mkSentence('b', 4_000),
      mkSentence('c', 9_500),
      mkSentence('d', 18_200),
    ];
    expect(needsSyntheticPlaybackTimeline(all)).toBe(false);
  });

  it('returns true when ≤ 10% have non-zero starts (legacy ingest)', () => {
    const all = [
      ...Array.from({ length: 19 }, (_, i) => mkSentence(`z${i}`, 0)),
      mkSentence('one', 5_000),
    ];
    expect(needsSyntheticPlaybackTimeline(all)).toBe(true);
  });
});
