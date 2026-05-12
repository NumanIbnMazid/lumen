import { describe, expect, it } from 'vitest';
import { type Sentence, sentenceIndexAtPlayhead, sentenceIndexAtRecapJump } from './transcript.js';

function S(
  partial: Pick<Sentence, 'id' | 'startMs' | 'endMs' | 'text'> & Partial<Sentence>
): Sentence {
  return {
    speakerId: null,
    isComplete: true,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    ...partial,
  };
}

describe('sentenceIndexAtPlayhead', () => {
  it('returns null for empty or invalid time', () => {
    expect(sentenceIndexAtPlayhead([], 1000)).toBeNull();
    expect(
      sentenceIndexAtPlayhead([S({ id: 'a', startMs: 0, endMs: 100, text: 'Hi.' })], Number.NaN)
    ).toBeNull();
  });

  it('stays on the earlier overlapping utterance until its end passes', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 3000, text: 'First.', isComplete: true }),
      S({ id: 'b', startMs: 2500, endMs: 4000, text: 'Second.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 2600)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 3000)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 3001)).toBe(1);
  });

  it('latest-contained mode advances to the newer overlapping utterance (file playback karaoke)', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 3000, text: 'First.', isComplete: true }),
      S({ id: 'b', startMs: 2500, endMs: 4000, text: 'Second.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 2600, 'latest-contained')).toBe(1);
    expect(sentenceIndexAtPlayhead(sentences, 3000, 'latest-contained')).toBe(1);
    expect(sentenceIndexAtPlayhead(sentences, 3001, 'latest-contained')).toBe(1);
  });

  it('falls back to last started sentence in gaps', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1000, text: 'One.', isComplete: true }),
      S({ id: 'b', startMs: 4000, endMs: 5000, text: 'Two.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 2500)).toBe(0);
  });

  it('highlights the first line when playhead is before the first segment start (leading silence)', () => {
    const sentences = [
      S({ id: 'a', startMs: 8000, endMs: 12000, text: 'Hello.', isComplete: true }),
      S({ id: 'b', startMs: 12000, endMs: 15000, text: 'World.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 0)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 4000)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 8000)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 11000)).toBe(0);
  });

  it('does not pin the last sentence when fallback sees duplicate identical start_ms', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1, text: 'First.', isComplete: true }),
      S({ id: 'b', startMs: 0, endMs: 1, text: 'Second.', isComplete: true }),
      S({ id: 'c', startMs: 0, endMs: 1, text: 'Third.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 999)).toBe(0);
  });

  it('uses min span for point-like segments so ticks still match', () => {
    const sentences = [
      S({ id: 'a', startMs: 100, endMs: 100, text: 'Ping.', isComplete: true }),
      S({ id: 'b', startMs: 200, endMs: 500, text: 'Pong.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 120)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 199)).toBe(0);
    expect(sentenceIndexAtPlayhead(sentences, 201)).toBe(1);
  });
});

describe('sentenceIndexAtRecapJump', () => {
  it('advances to the next utterance in gaps where playhead pins the prior row', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1000, text: 'One.', isComplete: true }),
      S({ id: 'b', startMs: 4000, endMs: 5000, text: 'Two.', isComplete: true }),
    ];
    expect(sentenceIndexAtPlayhead(sentences, 2500, 'latest-contained')).toBe(0);
    expect(sentenceIndexAtRecapJump(sentences, 2500)).toBe(1);
  });

  it('uses the next row when t sits just before that row startMs', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1000, text: 'One.', isComplete: true }),
      S({ id: 'b', startMs: 4000, endMs: 5000, text: 'Two.', isComplete: true }),
    ];
    expect(sentenceIndexAtRecapJump(sentences, 3999)).toBe(1);
  });

  it('matches latest-contained when t is inside overlapping windows', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 3000, text: 'First.', isComplete: true }),
      S({ id: 'b', startMs: 2500, endMs: 4000, text: 'Second.', isComplete: true }),
    ];
    expect(sentenceIndexAtRecapJump(sentences, 2600)).toBe(1);
    expect(sentenceIndexAtPlayhead(sentences, 2600, 'latest-contained')).toBe(1);
  });

  it('returns the last row when t is past all starts', () => {
    const sentences = [
      S({ id: 'a', startMs: 0, endMs: 1000, text: 'One.', isComplete: true }),
      S({ id: 'b', startMs: 2000, endMs: 3000, text: 'Two.', isComplete: true }),
    ];
    expect(sentenceIndexAtRecapJump(sentences, 99_000)).toBe(1);
  });
});
