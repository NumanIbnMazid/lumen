import { describe, expect, it } from 'vitest';
import {
  CHAPTER_MARKER_MAX,
  CHAPTER_MARKER_TARGET,
  buildChapterMarkers,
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

describe('buildChapterMarkers', () => {
  it('returns [] for empty or invalid input', () => {
    expect(buildChapterMarkers([], 60_000)).toEqual([]);
    expect(buildChapterMarkers([mkSentence('a', 0)], 0)).toEqual([]);
    expect(buildChapterMarkers([mkSentence('a', 0)], Number.NaN)).toEqual([]);
  });

  it('spreads markers across the full bar for long sessions (regression: cluster-at-start)', () => {
    // 45-minute session, 300 sentences evenly spaced across the audio.
    const dur = 45 * 60 * 1000;
    const sentences = Array.from({ length: 300 }, (_, i) =>
      mkSentence(`s${i}`, Math.floor((i / 300) * dur))
    );
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.length).toBeGreaterThanOrEqual(8);
    expect(markers.length).toBeLessThanOrEqual(CHAPTER_MARKER_MAX);
    const firstMs = markers[0]?.ms ?? -1;
    const lastMs = markers[markers.length - 1]?.ms ?? -1;
    expect(firstMs).toBeLessThan(dur * 0.2);
    // Last marker must land near the end of the audio, not near the start.
    expect(lastMs).toBeGreaterThan(dur * 0.7);
  });

  it('falls back to evenly distributed timeline when timestamps cluster at the start', () => {
    const dur = 60 * 60 * 1000; // 1 hour
    // 200 sentences all timestamped within the first 5 minutes (broken pipeline).
    const sentences = Array.from({ length: 200 }, (_, i) =>
      mkSentence(`s${i}`, Math.floor((i / 200) * 5 * 60 * 1000))
    );
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.length).toBeGreaterThan(2);
    const lastMs = markers[markers.length - 1]?.ms ?? -1;
    expect(lastMs).toBeGreaterThan(dur * 0.7);
  });

  it('synthesises markers when every sentence shares startMs', () => {
    const dur = 10 * 60 * 1000;
    const sentences = Array.from({ length: 20 }, (_, i) => mkSentence(`s${i}`, 0));
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.length).toBeGreaterThan(2);
    const firstMs = markers[0]?.ms ?? -1;
    const lastMs = markers[markers.length - 1]?.ms ?? -1;
    expect(firstMs).toBeGreaterThan(0);
    expect(lastMs).toBeLessThan(dur);
    // Markers should be monotonically increasing.
    for (let i = 1; i < markers.length; i++) {
      expect(markers[i]?.ms ?? 0).toBeGreaterThan(markers[i - 1]?.ms ?? 0);
    }
  });

  it('uses real timestamps unchanged when there are fewer than the cap', () => {
    const dur = 10 * 60 * 1000;
    const sentences = [
      mkSentence('a', 0),
      mkSentence('b', 2 * 60 * 1000),
      mkSentence('c', 5 * 60 * 1000),
      mkSentence('d', 8 * 60 * 1000),
    ];
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.map((m) => m.ms)).toEqual([0, 120_000, 300_000, 480_000]);
  });

  it('caps the marker count to CHAPTER_MARKER_MAX', () => {
    const dur = 60 * 60 * 1000;
    const sentences = Array.from({ length: 500 }, (_, i) =>
      mkSentence(`s${i}`, Math.floor((i / 500) * dur))
    );
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.length).toBeLessThanOrEqual(CHAPTER_MARKER_MAX);
    expect(markers.length).toBeGreaterThanOrEqual(CHAPTER_MARKER_TARGET);
  });

  it('attaches a label preview from the corresponding sentence', () => {
    const dur = 5 * 60 * 1000;
    const sentences = [
      { ...mkSentence('a', 0), text: 'Welcome to the meeting everyone' },
      { ...mkSentence('b', 60_000), text: 'Today we cover the roadmap' },
      { ...mkSentence('c', 150_000), text: 'Then the sprint review' },
      { ...mkSentence('d', 240_000), text: 'Wrap-up and action items follow' },
    ];
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.every((m) => m.label.length > 0)).toBe(true);
    expect(markers[0]?.label).toContain('Welcome');
  });

  it('drops sentences whose startMs exceeds the audio duration', () => {
    const dur = 10_000;
    const sentences = [
      mkSentence('a', 0),
      mkSentence('b', 5_000),
      mkSentence('c', 999_999), // bogus, should be filtered
    ];
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.every((m) => m.ms <= dur)).toBe(true);
  });
});
