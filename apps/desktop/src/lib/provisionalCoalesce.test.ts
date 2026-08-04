import { describe, expect, it } from 'vitest';
import type { Sentence } from './transcript.js';
import { coalesceTrailingProvisionalTurn } from './transcriptTailView.js';

/**
 * LUM-0202, second mechanism.
 *
 * Sticky row breaks fixed the grouping path. This one runs *after* grouping, at
 * display time, and produces the same visible result by a different route: a
 * short unattributed run sitting between two confirmed turns of the same
 * speaker is folded into the row above it. The reader watches the words they
 * were part-way through move up a line the moment the next turn lands.
 *
 * It exists so an attribution hole does not sit on screen as a permanent
 * unknown row (LUM-0134). That intent is worth keeping. Moving the words is not.
 */

function sentence(payload: Partial<Sentence> & Pick<Sentence, 'id' | 'text'>): Sentence {
  return {
    speakerId: null,
    startMs: 0,
    endMs: 0,
    isComplete: true,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    ...payload,
  };
}

const isProvisional = (speakerId: string | null) => speakerId === null;

describe('a short unattributed run between two turns by the same speaker', () => {
  const rows = [
    sentence({
      id: 'a',
      text: 'That covers the release status.',
      speakerId: 'spk-1',
      startMs: 0,
      endMs: 4_000,
    }),
    sentence({
      id: 'b',
      text: 'And the migration.',
      speakerId: null,
      startMs: 4_100,
      endMs: 5_000,
    }),
    sentence({
      id: 'c',
      text: 'Anything else before we close?',
      speakerId: 'spk-1',
      startMs: 5_100,
      endMs: 8_000,
    }),
  ];

  it('keeps its own row instead of being folded into the one above', () => {
    const result = coalesceTrailingProvisionalTurn(rows, isProvisional);

    expect(result.length, 'the unattributed row was dissolved — its words moved up a line').toBe(3);
    expect(result[1]?.text).toContain('And the migration.');
    expect(result[0]?.text, 'the words were absorbed into the previous row').not.toContain(
      'And the migration.'
    );
  });

  it('still resolves the row rather than leaving it permanently unknown', () => {
    const result = coalesceTrailingProvisionalTurn(rows, isProvisional);
    expect(
      result[1]?.speakerId,
      'an attribution hole surrounded by one speaker should take that speaker'
    ).toBe('spk-1');
  });

  it('leaves a run alone when its neighbours disagree about who is speaking', () => {
    const disputed = [
      rows[0] as Sentence,
      rows[1] as Sentence,
      sentence({
        id: 'c',
        text: 'Different voice.',
        speakerId: 'spk-2',
        startMs: 5_100,
        endMs: 8_000,
      }),
    ];
    const result = coalesceTrailingProvisionalTurn(disputed, isProvisional);
    expect(result.length).toBe(3);
    expect(result[1]?.speakerId, 'a disputed hole must not be guessed').toBeNull();
  });
});

describe('a run that continues an unfinished sentence', () => {
  it('is merged, because its pieces do not stand alone as rows', () => {
    // The distinction the rule turns on. Here the row above has not finished a
    // sentence, so the unresolved words are the middle of a split utterance:
    // left apart they render as a row reading ". Uh" and another starting with
    // a comma. Merging repairs that rather than relocating anything.
    const rows = [
      sentence({
        id: 'a',
        text: 'Board. And we do not have many items',
        speakerId: 'spk-1',
        startMs: 0,
        endMs: 6_000,
        isComplete: false,
      }),
      sentence({ id: 'b', text: '. Uh', speakerId: null, startMs: 6_000, endMs: 7_000 }),
      sentence({
        id: 'c',
        text: ', and I might be able to do one.',
        speakerId: 'spk-1',
        startMs: 7_000,
        endMs: 12_000,
      }),
    ];

    const result = coalesceTrailingProvisionalTurn(rows, isProvisional);

    expect(result.length).toBe(1);
    expect(result[0]?.text).toBe(
      'Board. And we do not have many items . Uh , and I might be able to do one.'
    );
  });
});
