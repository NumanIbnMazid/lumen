import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { snippetWindowForSpeaker } from './speakerSnippetWindow.js';

function seg(partial: Partial<TranscriptSegment>): TranscriptSegment {
  return {
    id: 'x',
    meeting_id: 'm',
    start_ms: 0,
    end_ms: 0,
    text: '',
    language: null,
    ...partial,
  };
}

describe('snippetWindowForSpeaker', () => {
  it('picks the speaker’s longest turn as the sample', () => {
    const segs = [
      seg({ speaker_id: 'S1', start_ms: 0, end_ms: 800 }),
      seg({ speaker_id: 'S1', start_ms: 2_000, end_ms: 5_000 }), // longest (3s)
      seg({ speaker_id: 'S2', start_ms: 6_000, end_ms: 20_000 }), // other speaker
      seg({ speaker_id: 'S1', start_ms: 21_000, end_ms: 22_000 }),
    ];
    expect(snippetWindowForSpeaker(segs, 'S1')).toEqual({ startMs: 2_000, endMs: 5_000 });
  });

  it('caps an over-long turn at 6s from its start', () => {
    const segs = [seg({ speaker_id: 'S1', start_ms: 10_000, end_ms: 40_000 })];
    expect(snippetWindowForSpeaker(segs, 'S1')).toEqual({ startMs: 10_000, endMs: 16_000 });
  });

  it('falls back to camelCase timing when snake fields are absent', () => {
    // Live segments can arrive camel-only; the required snake fields default to
    // 0 in the wire shape, so the helper reads camel when snake is a no-op zero.
    const camelOnly = {
      id: 'x',
      meeting_id: 'm',
      text: '',
      language: null,
      speakerId: 'S3',
      startMs: 1_000,
      endMs: 3_500,
    } as unknown as TranscriptSegment;
    expect(snippetWindowForSpeaker([camelOnly], 'S3')).toEqual({ startMs: 1_000, endMs: 3_500 });
  });

  it('keeps the first turn when two are equally long', () => {
    const segs = [
      seg({ speaker_id: 'S1', start_ms: 0, end_ms: 2_000 }),
      seg({ speaker_id: 'S1', start_ms: 9_000, end_ms: 11_000 }),
    ];
    expect(snippetWindowForSpeaker(segs, 'S1')).toEqual({ startMs: 0, endMs: 2_000 });
  });

  it('returns null when the speaker has no positive-length turn', () => {
    const segs = [
      seg({ speaker_id: 'S1', start_ms: 5_000, end_ms: 5_000 }), // zero-length
      seg({ speaker_id: 'S2', start_ms: 0, end_ms: 2_000 }),
    ];
    expect(snippetWindowForSpeaker(segs, 'S1')).toBeNull();
    expect(snippetWindowForSpeaker(segs, 'S-absent')).toBeNull();
  });
});
