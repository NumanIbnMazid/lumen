import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import { needsReviewCount, speakersNeedingReview } from './speakerRepairQueue.js';

const spk = (over: Partial<Speaker> & { id: string }): Speaker => ({
  meeting_id: 'm1',
  label: 'S1',
  name: null,
  match_source: 'unknown',
  ...over,
});

describe('speakersNeedingReview', () => {
  it('is empty when there are no speakers', () => {
    expect(speakersNeedingReview([])).toEqual([]);
    expect(needsReviewCount([])).toBe(0);
  });

  it('keeps only unidentified voices (unnamed or name === label)', () => {
    const speakers = [
      spk({ id: 'a', label: 'S1', name: null }), // unidentified
      spk({ id: 'b', label: 'S2', name: 'S2' }), // still just the label → unidentified
      spk({ id: 'c', label: 'S3', name: 'Alice', match_source: 'manual' }), // confirmed
      spk({ id: 'd', label: 'S4', name: 'Bob', match_source: 'voice_library' }), // recognised
    ];
    expect(speakersNeedingReview(speakers).map((s) => s.id)).toEqual(['a', 'b']);
    expect(needsReviewCount(speakers)).toBe(2);
  });

  it('orders earliest-seen first (matches the Speaker N numbering)', () => {
    const speakers = [
      spk({ id: 'late', created_at: 3000 }),
      spk({ id: 'early', created_at: 1000 }),
      spk({ id: 'mid', created_at: 2000 }),
    ];
    expect(speakersNeedingReview(speakers).map((s) => s.id)).toEqual(['early', 'mid', 'late']);
  });

  it('does not mutate the input array', () => {
    const speakers = [spk({ id: 'b', created_at: 2 }), spk({ id: 'a', created_at: 1 })];
    const snapshot = speakers.map((s) => s.id);
    speakersNeedingReview(speakers);
    expect(speakers.map((s) => s.id)).toEqual(snapshot);
  });

  it('treats a whitespace-only name as unidentified', () => {
    expect(needsReviewCount([spk({ id: 'a', name: '   ' })])).toBe(1);
  });
});
