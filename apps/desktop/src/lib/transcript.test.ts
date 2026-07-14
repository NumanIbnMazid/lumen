import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import {
  SPEAKER_PALETTE_SIZE,
  type Sentence,
  appendSegmentsToSentences,
  groupIntoSentences,
  isAutoHealedSentence,
  mergePartialIntoSentences,
  sentenceIndexAtPlayhead,
  sentenceIndexAtRecapJump,
  speakerColor,
  speakerPaletteSlot,
} from './transcript.js';

function P(
  payload: Partial<TranscriptSegment> & Pick<TranscriptSegment, 'id' | 'text'>
): TranscriptSegment {
  return {
    meeting_id: 'm',
    start_ms: 0,
    end_ms: 0,
    language: null,
    speaker_id: null,
    ...payload,
  };
}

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

describe('mergePartialIntoSentences', () => {
  it('returns the input list when there is no partial', () => {
    const finals: Sentence[] = [S({ id: 'a', startMs: 0, endMs: 100, text: 'Hi.' })];
    expect(mergePartialIntoSentences(finals, null)).toBe(finals);
  });

  it('appends partial as a new row when finals is empty', () => {
    const out = mergePartialIntoSentences(
      [],
      P({ id: 'partial:m', text: 'hello', speaker_id: 'spk-1', start_ms: 0, end_ms: 200 })
    );
    expect(out).toHaveLength(1);
    expect(out[0]?.id).toBe('partial:m');
    expect(out[0]?.speakerId).toBe('spk-1');
    expect(out[0]?.text).toBe('hello');
  });

  it('appends partial as a new row when prior sentence is COMPLETE', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello world.',
        speakerId: 'spk-1',
        isComplete: true,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({
        id: 'partial:m',
        text: 'next thought',
        speaker_id: 'spk-1',
        start_ms: 1100,
        end_ms: 1400,
      })
    );
    expect(out).toHaveLength(2);
    expect(out[1]?.id).toBe('partial:m');
    expect(out[1]?.text).toBe('next thought');
  });

  it('keeps committed incomplete final when partial speaker changes', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello',
        speakerId: 'spk-1',
        isComplete: false,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({ id: 'partial:m', text: 'world', speaker_id: 'spk-2', start_ms: 1000, end_ms: 1500 })
    );
    expect(out).toHaveLength(2);
    expect(out[0]?.id).toBe('seg-1');
    expect(out[1]?.id).toBe('partial:m');
    expect(out[1]?.speakerId).toBe('spk-2');
    expect(out[1]?.text).toBe('world');
  });

  it('streams only the uncommitted continuation below the stable final', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello',
        speakerId: 'spk-1',
        isComplete: false,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({ id: 'partial:m', text: 'world', speaker_id: 'spk-1', start_ms: 1000, end_ms: 1500 })
    );
    expect(out).toHaveLength(2);
    expect(out[0]?.id).toBe('seg-1');
    expect(out[0]?.text).toBe('Hello');
    expect(out[1]?.id).toBe('partial:m');
    expect(out[1]?.text).toBe('world');
    expect(out[1]?.endMs).toBe(1500);
  });

  it('keeps a partial pending when the provider has not assigned its speaker', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello.',
        speakerId: 'spk-1',
        isComplete: true,
      }),
      S({
        id: 'seg-2',
        startMs: 1100,
        endMs: 2000,
        text: 'There.',
        speakerId: null,
        isComplete: true,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({ id: 'partial:m', text: 'continuing', speaker_id: null })
    );
    expect(out).toHaveLength(3);
    expect(out[2]?.speakerId).toBeNull();
  });

  it('marks tail sentence complete when partial text ends a sentence', () => {
    const finals: Sentence[] = [
      S({
        id: 'seg-1',
        startMs: 0,
        endMs: 1000,
        text: 'Hello',
        speakerId: 'spk-1',
        isComplete: false,
      }),
    ];
    const out = mergePartialIntoSentences(
      finals,
      P({ id: 'partial:m', text: 'world.', speaker_id: 'spk-1' })
    );
    expect(out).toHaveLength(2);
    expect(out[0]?.isComplete).toBe(false);
    expect(out[1]?.isComplete).toBe(true);
  });

  it('ignores empty / whitespace-only partials', () => {
    const finals: Sentence[] = [S({ id: 'a', startMs: 0, endMs: 100, text: 'Hi.' })];
    const out = mergePartialIntoSentences(finals, P({ id: 'partial:m', text: '   ' }));
    expect(out).toBe(finals);
  });
});

describe('appendSegmentsToSentences', () => {
  it('returns the previous reference when no new segments arrive', () => {
    const prev: Sentence[] = [S({ id: 'a', startMs: 0, endMs: 100, text: 'Hi.' })];
    expect(appendSegmentsToSentences(prev, [])).toBe(prev);
  });

  it('produces the same grouping as a full re-group when applied incrementally', () => {
    const segs: TranscriptSegment[] = [
      P({ id: 's1', text: 'Hello there', speaker_id: 'sp1', start_ms: 0, end_ms: 500 }),
      P({ id: 's2', text: 'how are you', speaker_id: 'sp1', start_ms: 500, end_ms: 1000 }),
      P({ id: 's3', text: 'doing today.', speaker_id: 'sp1', start_ms: 1000, end_ms: 1500 }),
      P({ id: 's4', text: 'I am fine.', speaker_id: 'sp2', start_ms: 1500, end_ms: 2000 }),
      P({ id: 's5', text: 'Thanks for asking.', speaker_id: 'sp2', start_ms: 2000, end_ms: 2500 }),
    ];
    let acc: Sentence[] = [];
    for (const seg of segs) acc = appendSegmentsToSentences(acc, [seg]);
    expect(acc).toEqual(groupIntoSentences(segs));
  });

  it('starts a new sentence when speaker changes mid-utterance', () => {
    const seed: Sentence[] = [
      S({
        id: 'a',
        startMs: 0,
        endMs: 500,
        text: 'Lets eat',
        speakerId: 'sp1',
        isComplete: false,
      }),
    ];
    const out = appendSegmentsToSentences(seed, [
      P({ id: 'b', text: 'Hi I am Bob.', speaker_id: 'sp2', start_ms: 500, end_ms: 1000 }),
    ]);
    expect(out).toHaveLength(2);
    expect(out[1]?.speakerId).toBe('sp2');
    expect(out[1]?.text).toBe('Hi I am Bob.');
  });

  it('does not mutate the previous tail sentence in place', () => {
    const tail: Sentence = S({
      id: 'a',
      startMs: 0,
      endMs: 500,
      text: 'Hello',
      speakerId: 'sp1',
      isComplete: false,
    });
    const seed: Sentence[] = [tail];
    const next = appendSegmentsToSentences(seed, [
      P({ id: 'b', text: 'world.', speaker_id: 'sp1', start_ms: 500, end_ms: 1000 }),
    ]);
    expect(tail.text).toBe('Hello');
    expect(next).toHaveLength(1);
    expect(next[0]?.text).toBe('Hello world.');
    expect(next[0]?.isComplete).toBe(true);
  });
});

describe('speakerPaletteSlot', () => {
  it('spreads the first meeting speakers across distant hue slots', () => {
    const firstEight = [0, 1, 2, 3, 4, 5, 6, 7].map(speakerPaletteSlot);
    expect(firstEight).toEqual([0, 11, 22, 3, 14, 25, 6, 17]);
    expect(new Set(firstEight).size).toBe(8);
  });

  it('visits every palette slot once before repeating', () => {
    const slots = Array.from({ length: SPEAKER_PALETTE_SIZE }, (_, i) => speakerPaletteSlot(i));
    expect(new Set(slots).size).toBe(SPEAKER_PALETTE_SIZE);
  });
});

describe('speakerColor', () => {
  it('maps adjacent speakers in order to distinct CSS palette vars', () => {
    const order = ['sp-a', 'sp-b', 'sp-c', 'sp-d'];
    const lineColors = order.map((id) => speakerColor(id, order).lineStyle.color);
    expect(lineColors).toEqual([
      'var(--lumen-speaker-line-0)',
      'var(--lumen-speaker-line-11)',
      'var(--lumen-speaker-line-22)',
      'var(--lumen-speaker-line-3)',
    ]);
    expect(new Set(lineColors).size).toBe(4);
  });
});

describe('isAutoHealedSentence (LUM-0101 G2)', () => {
  it('flags every automatic engine-heal reason', () => {
    for (const reason of [
      'acoustic_relabel_heal',
      'voice_library_wire_redirect',
      'voice_library_overlap_redirect',
      'print_overlap_consolidation',
    ]) {
      expect(
        isAutoHealedSentence(
          S({ id: 'a', startMs: 0, endMs: 1, text: 'x', speakerUpdateReason: reason })
        )
      ).toBe(true);
    }
  });

  it('does NOT flag manual user corrections (the user made those — no surprise to reveal)', () => {
    for (const reason of [
      'manual_merge',
      'manual_line_speaker',
      'manual_live',
      'manual_meeting_speaker_reassign',
      'assign_to_voice_profile',
    ]) {
      expect(
        isAutoHealedSentence(
          S({ id: 'a', startMs: 0, endMs: 1, text: 'x', speakerUpdateReason: reason })
        )
      ).toBe(false);
    }
  });

  it('does not flag a row that was never speaker-corrected', () => {
    expect(
      isAutoHealedSentence(
        S({ id: 'a', startMs: 0, endMs: 1, text: 'x', speakerUpdateReason: null })
      )
    ).toBe(false);
  });
});
