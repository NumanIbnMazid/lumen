import { describe, expect, it } from 'vitest';
import {
  CHAPTER_MARKER_HARD_CAP,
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

/** One speaker talking without interruption, punctuated the way a vendor sends it. */
function lectureText(sentenceCount: number): string {
  return Array.from(
    { length: sentenceCount },
    (_, i) => `Minute ${i} of the lecture covers the next part of the material.`
  ).join(' ');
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

  it('emits one marker per sentence and spans the full bar (regression: cluster-at-start)', () => {
    // 45-minute session, 300 sentences evenly spaced across the audio.
    const dur = 45 * 60 * 1000;
    const sentences = Array.from({ length: 300 }, (_, i) =>
      mkSentence(`s${i}`, Math.floor((i / 300) * dur))
    );
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.length).toBe(300);
    const firstMs = markers[0]?.ms ?? -1;
    const lastMs = markers[markers.length - 1]?.ms ?? -1;
    expect(firstMs).toBeLessThan(dur * 0.05);
    // Last marker must land near the end of the audio, not near the start.
    expect(lastMs).toBeGreaterThan(dur * 0.9);
  });

  it('falls back to evenly distributed timeline when timestamps cluster at the start', () => {
    const dur = 60 * 60 * 1000; // 1 hour
    // 200 sentences all timestamped within the first 5 minutes (broken pipeline).
    const sentences = Array.from({ length: 200 }, (_, i) =>
      mkSentence(`s${i}`, Math.floor((i / 200) * 5 * 60 * 1000))
    );
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.length).toBe(200);
    const lastMs = markers[markers.length - 1]?.ms ?? -1;
    expect(lastMs).toBeGreaterThan(dur * 0.9);
  });

  it('synthesises one marker per sentence when every sentence shares startMs', () => {
    const dur = 10 * 60 * 1000;
    const sentences = Array.from({ length: 20 }, (_, i) => mkSentence(`s${i}`, 0));
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.length).toBe(20);
    const firstMs = markers[0]?.ms ?? -1;
    const lastMs = markers[markers.length - 1]?.ms ?? -1;
    expect(firstMs).toBeGreaterThan(0);
    expect(lastMs).toBeLessThan(dur);
    for (let i = 1; i < markers.length; i++) {
      expect(markers[i]?.ms ?? 0).toBeGreaterThan(markers[i - 1]?.ms ?? 0);
    }
  });

  it('uses real timestamps unchanged for small sessions', () => {
    const dur = 10 * 60 * 1000;
    const sentences = [
      mkSentence('a', 0),
      mkSentence('b', 2 * 60 * 1000),
      mkSentence('c', 5 * 60 * 1000),
      mkSentence('d', 8 * 60 * 1000),
    ];
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.map((m) => m.ms)).toEqual([0, 120_000, 300_000, 480_000]);
    expect(markers.map((m) => m.sentenceIndex)).toEqual([0, 1, 2, 3]);
  });

  it('respects CHAPTER_MARKER_HARD_CAP for pathological transcripts', () => {
    const dur = 60 * 60 * 1000;
    const n = CHAPTER_MARKER_HARD_CAP * 3;
    const sentences = Array.from({ length: n }, (_, i) =>
      mkSentence(`s${i}`, Math.floor((i / n) * dur))
    );
    const markers = buildChapterMarkers(sentences, dur);
    expect(markers.length).toBeLessThanOrEqual(CHAPTER_MARKER_HARD_CAP);
    expect(markers.length).toBeGreaterThan(CHAPTER_MARKER_HARD_CAP / 2);
  });

  it('attaches the corresponding sentence text as the marker label', () => {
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
    expect(markers[1]?.label).toContain('roadmap');
    expect(markers[2]?.label).toContain('sprint review');
    expect(markers[3]?.label).toContain('action items');
  });

  it('clicking-on-marker semantics: markers preserve sentence index for accurate seek', () => {
    const dur = 5 * 60 * 1000;
    const sentences = [
      mkSentence('a', 0),
      mkSentence('b', 60_000),
      mkSentence('c', 120_000),
      mkSentence('d', 200_000),
    ];
    const markers = buildChapterMarkers(sentences, dur);
    // Every marker's ms must equal the corresponding sentence's startMs.
    for (const m of markers) {
      expect(m.ms).toBe(sentences[m.sentenceIndex]?.startMs);
    }
  });

  it('marks inside one long turn so a single-speaker recording is still navigable', () => {
    // A lecture, webinar or dictation is ONE row since LUM-0207: the turn ends
    // when somebody else starts talking, and nobody else ever does.
    const dur = 60 * 60 * 1000;
    const lecture = { ...mkSentence('one-turn', 0, dur - 5_000), text: lectureText(120) };
    const markers = buildChapterMarkers([lecture], dur);

    // SessionDetail hides the whole chapter strip below two markers.
    expect(markers.length).toBeGreaterThan(1);
    expect(markers.length).toBeLessThanOrEqual(CHAPTER_MARKER_HARD_CAP);
    expect(markers[0]?.ms).toBe(0);
    expect(markers[markers.length - 1]?.ms ?? 0).toBeGreaterThan(dur * 0.8);
    for (const m of markers) {
      expect(m.ms).toBeGreaterThanOrEqual(0);
      expect(m.ms).toBeLessThanOrEqual(dur);
      expect(m.sentenceIndex).toBe(0);
      expect(m.label.length).toBeGreaterThan(0);
    }
    for (let i = 1; i < markers.length; i++) {
      expect(markers[i]?.ms ?? 0).toBeGreaterThan(markers[i - 1]?.ms ?? 0);
    }
  });

  it('previews the words actually being spoken where a marker inside a turn lands', () => {
    const dur = 60 * 60 * 1000;
    const lecture = { ...mkSentence('one-turn', 0, dur), text: lectureText(120) };
    const markers = buildChapterMarkers([lecture], dur);

    const halfway = markers.reduce((best, m) =>
      Math.abs(m.ms - dur / 2) < Math.abs(best.ms - dur / 2) ? m : best
    );
    const spoken = Number(/Minute (\d+)/.exec(halfway.label)?.[1] ?? -1);
    expect(spoken).toBeGreaterThanOrEqual(55);
    expect(spoken).toBeLessThanOrEqual(65);
  });

  it('keeps real row positions for a mostly-monologue session of three rows', () => {
    const dur = 60 * 60 * 1000;
    const sentences = [
      { ...mkSentence('a', 0), text: 'Welcome everyone' },
      { ...mkSentence('b', 35 * 60 * 1000), text: 'A question from the floor' },
      { ...mkSentence('c', 50 * 60 * 1000), text: 'Back to the slides' },
    ];
    const markers = buildChapterMarkers(sentences, dur);
    // Not 1/6, 1/2, 5/6 of the bar: a pip labelled "Welcome everyone" seeks to
    // where those words are spoken.
    expect(markers.map((m) => m.ms)).toEqual([0, 2_100_000, 3_000_000]);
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

  /**
   * A lecture plus one audience question — the shape a single-speaker recording
   * takes the moment anybody else speaks once, and the one the proportion test
   * inside `needsSyntheticPlaybackTimeline` cannot judge. At two rows its rule
   * reduces to `1 <= 1`, so an ordinary transcript whose first row starts at
   * 0:00 was treated as having no usable timestamps at all.
   */
  it('trusts two good timestamps rather than spacing them evenly', () => {
    const hour = 3_600_000;
    const sentences = [
      mkSentence('lecture', 0, 2_400_000),
      mkSentence('question', 2_400_000, hour),
    ];

    const markers = buildChapterMarkers(sentences, hour);

    expect(
      markers.map((m) => m.ms),
      'the pips were spaced evenly instead of placed where the rows are'
    ).toEqual([0, 2_400_000]);
  });

  it('still spaces two rows evenly when their timestamps really are unusable', () => {
    const hour = 3_600_000;
    const sentences = [mkSentence('a', 0, 0), mkSentence('b', 0, 0)];

    const markers = buildChapterMarkers(sentences, hour);

    expect(markers.map((m) => m.ms)).not.toEqual([0, 0]);
  });
});
