import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import {
  appendSegmentsToSentences,
  groupIntoSentences,
  isAutoHealedSentence,
} from './transcript.js';
import { mergeTranscriptDelta, normalizeSegment } from './transcriptCursor.js';
import { projectTranscriptParagraphsWithWork } from './transcriptParagraphs.js';
import { resolveLiveTurnViewState, resolveTailViewState } from './transcriptTailView.js';

const turn = `turn-${'a'.repeat(32)}`;
function segment(
  index: number,
  owner: string | null = 'A',
  reason: string | null = null
): TranscriptSegment {
  return {
    id: `source-${index}`,
    meeting_id: 'synthetic',
    start_ms: index * 1000,
    end_ms: (index + 1) * 1000,
    text: `word${index}`,
    language: 'en',
    speaker_id: owner,
    turn_key: turn,
    speaker_updated_at: reason ? 20 : 10,
    speaker_update_reason: reason,
  };
}
const summary = (rows: ReturnType<typeof groupIntoSentences>) =>
  rows.map((row) => [row.text, row.speakerId]);

describe('source-specific attribution reaches caption rendering', () => {
  it.each([
    [null, 'acoustic_source_uncertain'],
    ['B', 'acoustic_source_corrected'],
  ] as const)(
    'preserves the exact source owner %s inside shared backend membership',
    (owner, reason) => {
      const input = [segment(0), segment(1, owner, reason), segment(2)];
      const rows = groupIntoSentences(input);
      expect(summary(rows)).toEqual([
        ['word0', 'A'],
        ['word1', owner],
        ['word2', 'A'],
      ]);
      expect(rows.map((row) => row.turnKey)).toEqual([turn, turn, turn]);
      expect(new Set(rows.map((row) => row.id)).size).toBe(3);
      const lines = projectTranscriptParagraphsWithWork(rows).paragraphs.flatMap((p) => p.lines);
      expect(new Set(lines.map((line) => line.key)).size).toBe(3);
      expect(new Set(lines.map((line) => line.domId)).size).toBe(3);
      expect(input.map((row) => row.turn_key)).toEqual([turn, turn, turn]);
    }
  );

  it('keeps ordinary initial null ownership in the existing keyed grouping contract', () => {
    expect(summary(groupIntoSentences([segment(0), segment(1, null), segment(2)]))).toEqual([
      ['word0 word1 word2', 'A'],
    ]);
  });

  it('does not let the legacy resolver fill an explicitly withdrawn source', () => {
    const input = [segment(0), segment(1, null, 'acoustic_source_uncertain'), segment(2)].map(
      (row) => ({ ...row, turn_key: null })
    );
    expect(summary(groupIntoSentences(input))).toEqual([
      ['word0', 'A'],
      ['word1', null],
      ['word2', 'A'],
    ]);
  });

  it('agrees after a delta withdrawal, recovery, and later incremental append', () => {
    const before = [segment(0), segment(1), segment(2)];
    let cache = regroupIncrementally(EMPTY_GROUPING_CACHE, before);
    const withdrawn = mergeTranscriptDelta(before, [segment(1, null, 'acoustic_source_uncertain')]);
    cache = regroupIncrementally(cache, withdrawn);
    expect(summary(cache.sentences)).toEqual([
      ['word0', 'A'],
      ['word1', null],
      ['word2', 'A'],
    ]);
    const next = [...withdrawn, segment(3)];
    cache = regroupIncrementally(cache, next);
    expect(cache.sentences).toEqual(groupIntoSentences(next));
    expect(new Set(cache.sentences.map((row) => row.id)).size).toBe(cache.sentences.length);
    const corrected = mergeTranscriptDelta(next, [
      { ...segment(1, 'B', 'acoustic_source_corrected'), speaker_updated_at: 30 },
    ]);
    cache = regroupIncrementally(cache, corrected);
    expect(cache.sentences).toEqual(groupIntoSentences(corrected));
    expect(summary(cache.sentences)).toEqual([
      ['word0', 'A'],
      ['word1', 'B'],
      ['word2 word3', 'A'],
    ]);
    expect(mergeTranscriptDelta(corrected, [segment(1)])).toBe(corrected);
  });

  it('keeps append grouping equivalent across a source-specific boundary', () => {
    const input = [segment(0), segment(1, null, 'acoustic_source_uncertain'), segment(2)];
    let rows: ReturnType<typeof groupIntoSentences> = [];
    for (const row of input) rows = appendSegmentsToSentences(rows, [row]);
    expect(rows).toEqual(groupIntoSentences(input));
    expect(summary(rows)).toEqual([
      ['word0', 'A'],
      ['word1', null],
      ['word2', 'A'],
    ]);
  });

  it.each([resolveTailViewState, resolveLiveTurnViewState])(
    'a same-key partial cannot rename a withdrawn final',
    (resolve) => {
      const finals = groupIntoSentences([
        segment(0),
        segment(1, null, 'acoustic_source_uncertain'),
      ]);
      const tail = resolve(finals, segment(2));
      expect(tail.kind).toBe('append');
      if (tail.kind !== 'append') return;
      expect(tail.hideTrailingFinal).not.toBe(true);
      expect(tail.sentence.text).toBe('word2');
      expect(tail.sentence.speakerId).toBe('A');
      expect(finals.map((row) => row.id)).not.toContain(tail.sentence.id);
      expect(summary(finals)).toEqual([
        ['word0', 'A'],
        ['word1', null],
      ]);
    }
  );
  it('keeps an explicit null withdrawal authoritative over a stale alias', () => {
    const withdrawn = normalizeSegment({
      ...segment(1, null, 'acoustic_source_uncertain'),
      speakerId: 'A',
    });
    expect(withdrawn.speaker_id).toBeNull();
    expect(summary(groupIntoSentences([segment(0), withdrawn, segment(2)]))).toEqual([
      ['word0', 'A'],
      ['word1', null],
      ['word2', 'A'],
    ]);
  });

  it.each([resolveTailViewState, resolveLiveTurnViewState])(
    'deduplicates a cumulative partial across a source barrier',
    (resolve) => {
      const finals = groupIntoSentences([
        segment(0),
        segment(1, null, 'acoustic_source_uncertain'),
      ]);
      const tail = resolve(finals, { ...segment(2), text: 'word0 word1 word2' });
      expect(tail.kind).toBe('append');
      if (tail.kind === 'append') {
        expect(tail.sentence.text).toBe('word2');
        expect(tail.hideTrailingFinal).not.toBe(true);
      }
    }
  );

  it.each([resolveTailViewState, resolveLiveTurnViewState])(
    'keeps a keyless withdrawn final neutral when a partial arrives',
    (resolve) => {
      const finals = groupIntoSentences([
        { ...segment(1, null, 'acoustic_source_uncertain'), turn_key: null },
      ]);
      const tail = resolve(finals, { ...segment(2), turn_key: null });
      expect(tail.kind).toBe('append');
      if (tail.kind === 'append') {
        expect(tail.sentence.text).toBe('word2');
        expect(tail.hideTrailingFinal).not.toBe(true);
      }
    }
  );
  it('does not seed keyless append or incremental gaps from a source correction', () => {
    const input = [segment(0), segment(1, 'B', 'acoustic_source_corrected')].map((row) => ({
      ...row,
      turn_key: null,
    }));
    const gap = { ...segment(2, null), turn_key: null };
    expect(summary(appendSegmentsToSentences(groupIntoSentences(input), [gap]))).toEqual(
      summary(groupIntoSentences([...input, gap]))
    );
    const prior = [...input, gap];
    const next = [...prior, { ...segment(3, null), turn_key: null }];
    const cache = regroupIncrementally(regroupIncrementally(EMPTY_GROUPING_CACHE, prior), next);
    expect(summary(cache.sentences)).toEqual(summary(groupIntoSentences(next)));
    expect(cache.sentences.at(-1)?.speakerId).toBeNull();
  });

  it('retains a source decision carried by the camel-case event shape', () => {
    const { speaker_update_reason: _snakeReason, ...middle } = segment(1, null);
    middle.speakerUpdateReason = 'acoustic_source_uncertain';
    middle.speakerUpdatedAt = 20;
    expect(summary(groupIntoSentences([segment(0), middle, segment(2)]))).toEqual([
      ['word0', 'A'],
      ['word1', null],
      ['word2', 'A'],
    ]);
  });

  it.each([resolveTailViewState, resolveLiveTurnViewState])(
    'deduplicates cumulative text after the split has already ended',
    (resolve) => {
      const finals = groupIntoSentences([
        segment(0),
        segment(1, null, 'acoustic_source_uncertain'),
        segment(2),
      ]);
      const tail = resolve(finals, { ...segment(3), text: 'word0 word1 word2 word3' });
      expect(tail.kind).toBe('append');
      if (tail.kind === 'append') {
        expect(tail.sentence.text).toBe('word2 word3');
        expect(tail.sentence.id).toBe(finals.at(-1)?.id);
      }
    }
  );
  it('marks a source-supported name change as an automatic correction', () => {
    expect(isAutoHealedSentence({ speakerUpdateReason: 'acoustic_source_corrected' })).toBe(true);
    expect(isAutoHealedSentence({ speakerUpdateReason: 'acoustic_source_uncertain' })).toBe(false);
  });
  it.each([resolveTailViewState, resolveLiveTurnViewState])(
    'preserves intentional repetition after a cumulative prefix',
    (resolve) => {
      const finals = groupIntoSentences([{ ...segment(0), text: 'hello' }]);
      const tail = resolve(finals, { ...segment(1), text: 'hello hello there' });
      expect(tail.kind).toBe('append');
      if (tail.kind === 'append') expect(tail.sentence.text).toBe('hello hello there');
      const split = groupIntoSentences([
        segment(0),
        segment(1, null, 'acoustic_source_uncertain'),
        segment(2),
      ]);
      const repeated = resolve(split, { ...segment(3), text: 'word0 word1 word2 word2 again' });
      expect(repeated.kind).toBe('append');
      if (repeated.kind === 'append') expect(repeated.sentence.text).toBe('word2 word2 again');
    }
  );
});
