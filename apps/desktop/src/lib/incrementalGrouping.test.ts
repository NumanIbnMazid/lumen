import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';
import { groupIntoSentences, groupIntoSentencesWithSpans } from './transcript.js';

/**
 * LUM-0191 — a heal must not rebuild the whole transcript, and must not change
 * what the transcript says.
 *
 * Two properties, and both are needed. Equivalence: the incremental result is
 * exactly what a full regroup produces, or the user sees one transcript live and
 * a different one after reloading. Identity: sentences before the change are the
 * same objects, or every caption on screen reconciles while they are reading it.
 */

function segment(
  id: string,
  startMs: number,
  speakerId: string | null,
  text: string
): TranscriptSegment {
  return {
    id,
    meeting_id: 'm',
    start_ms: startMs,
    end_ms: startMs + 1_000,
    text,
    language: 'en',
    speaker_id: speakerId,
  };
}

const BASE: TranscriptSegment[] = [
  segment('a', 0, 'sp1', 'First turn.'),
  segment('b', 3_000, 'sp2', 'Second turn.'),
  segment('c', 6_000, 'sp1', 'Third turn.'),
  segment('d', 9_000, 'sp3', 'Fourth turn.'),
  segment('e', 12_000, 'sp2', 'Fifth turn.'),
];

function primed(segments: TranscriptSegment[] = BASE) {
  return regroupIncrementally(EMPTY_GROUPING_CACHE, segments);
}

function shape(sentences: { id: string; speakerId: string | null; text: string }[]) {
  return sentences.map((s) => [s.id, s.speakerId, s.text]);
}

describe('incremental grouping (LUM-0191)', () => {
  it('matches a full regroup when a middle row heals to another speaker', () => {
    const healed = BASE.map((s) => (s.id === 'c' ? { ...s, speaker_id: 'sp3' } : s));
    const cache = regroupIncrementally(primed(), healed);
    // Against the same drawn breaks. Since LUM-0207 removed the pause clause,
    // sticky breaks are load-bearing rather than incidental: a plain regroup has
    // no memory of which rows were already on screen and merges what the
    // incremental path correctly keeps apart.
    expect(shape(cache.sentences)).toEqual(
      shape(groupIntoSentencesWithSpans(healed, new Set(cache.firstSegmentIndex)).sentences)
    );
  });

  /**
   * Contract change, LUM-0202. This test previously required the opposite: a
   * heal that made `c` match its neighbour had to *merge* the two rows, and the
   * row count had to drop. That merge is the defect the owner reported from a
   * live Speechmatics session — words appear under an unknown speaker, then jump
   * up into the previous line when attribution resolves.
   *
   * A row keeps its place and takes the new name. Relabelling in place is now
   * the required behaviour, not the thing a correct cache had to avoid.
   */
  it('relabels a healed row in place instead of merging it into its neighbour', () => {
    const healed = BASE.map((s) =>
      s.id === 'c' ? { ...s, speaker_id: 'sp2', start_ms: 4_100, end_ms: 5_100 } : s
    );
    const cache = regroupIncrementally(primed(), healed);

    expect(cache.sentences.length, 'a drawn row was dissolved').toBe(BASE.length);
    const relabelled = cache.sentences.find((sentence) => sentence.text === 'Third turn.');
    expect(relabelled?.speakerId, 'the row kept its place but not its new name').toBe('sp2');
    // Neighbours are untouched: nothing was absorbed in either direction.
    expect(cache.sentences.map((sentence) => sentence.text)).toEqual(
      BASE.map((segment) => segment.text)
    );
  });

  it('agrees with a full regroup that is given the same drawn breaks', () => {
    const healed = BASE.map((s) =>
      s.id === 'c' ? { ...s, speaker_id: 'sp2', start_ms: 4_100, end_ms: 5_100 } : s
    );
    const cache = regroupIncrementally(primed(), healed);
    const full = groupIntoSentencesWithSpans(healed, new Set(cache.firstSegmentIndex));
    expect(shape(cache.sentences)).toEqual(shape(full.sentences));
  });

  it('keeps the object identity of every sentence before the change', () => {
    const before = primed();
    const healed = BASE.map((s) => (s.id === 'd' ? { ...s, speaker_id: 'sp1' } : s));
    const after = regroupIncrementally(before, healed);

    expect(after.sentences[0]).toBe(before.sentences[0]);
    expect(after.sentences[1]).toBe(before.sentences[1]);
    expect(after.sentences[3]).not.toBe(before.sentences[3]);
  });

  it('matches a full regroup when finals simply append', () => {
    const grown = [...BASE, segment('f', 15_000, 'sp1', 'Sixth turn.')];
    const cache = regroupIncrementally(primed(), grown);
    expect(shape(cache.sentences)).toEqual(shape(groupIntoSentences(grown)));
  });

  it('matches a full regroup after an append and then a heal inside it', () => {
    const grown = [...BASE, segment('f', 15_000, 'sp1', 'Sixth turn.')];
    const appended = regroupIncrementally(primed(), grown);
    const healed = grown.map((s) => (s.id === 'e' ? { ...s, speaker_id: 'sp3' } : s));
    const cache = regroupIncrementally(appended, healed);
    expect(shape(cache.sentences)).toEqual(
      shape(groupIntoSentencesWithSpans(healed, new Set(cache.firstSegmentIndex)).sentences)
    );
  });

  it('matches a full regroup when the first row itself heals', () => {
    const healed = BASE.map((s) => (s.id === 'a' ? { ...s, speaker_id: 'sp9' } : s));
    const cache = regroupIncrementally(primed(), healed);
    expect(shape(cache.sentences)).toEqual(shape(groupIntoSentences(healed)));
  });
});
