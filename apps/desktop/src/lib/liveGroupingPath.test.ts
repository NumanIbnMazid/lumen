import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type GroupingCache, regroupIncrementally } from './incrementalGrouping.js';
import { appendSegmentsToSentences, groupIntoSentences } from './transcript.js';

/**
 * LUM-0202, reported again after the first fix:
 *
 * > live transcription still comes under unknown speaker first for live lines
 * > with small chunks of words and then jumps previous line where speaker name
 * > was identified
 *
 * The first fix made row breaks sticky in `regroupIncrementally`. It did not
 * reach the screen: `LiveTranscript` carried its *own* incremental cache that
 * called `appendSegmentsToSentences` for appends and a full `groupIntoSentences`
 * for anything else, and neither knows about established breaks. Two grouping
 * caches, one of them fixed.
 *
 * This models the exact live sequence — a final arrives unattributed, then a
 * speaker-heal patches it in place — through both, so the difference is visible
 * rather than argued.
 */

function segment(
  payload: Partial<TranscriptSegment> & Pick<TranscriptSegment, 'id'>
): TranscriptSegment {
  return {
    meeting_id: 'm',
    start_ms: 0,
    end_ms: 0,
    text: '',
    language: 'en',
    speaker_id: null,
    ...payload,
  };
}

const ESTABLISHED = segment({
  id: 'a1',
  text: 'That covers the release status.',
  start_ms: 0,
  end_ms: 4_000,
  speaker_id: 'spk-1',
});

/** The small chunk of words the reporter describes. */
const chunk = (speakerId: string | null) =>
  segment({
    id: 'b1',
    text: 'And the migration.',
    start_ms: 4_100,
    end_ms: 5_000,
    speaker_id: speakerId,
  });

/** What `LiveTranscript` did: append when it can, full regroup when it cannot. */
function liveCacheGrouping(
  prev: TranscriptSegment[],
  prevSentences: ReturnType<typeof groupIntoSentences>,
  next: TranscriptSegment[]
) {
  let common = 0;
  const minLen = Math.min(prev.length, next.length);
  while (common < minLen && prev[common] === next[common]) common++;
  if (common === prev.length && next.length >= prev.length) {
    const tail = next.slice(common);
    return tail.length === 0 ? prevSentences : appendSegmentsToSentences(prevSentences, tail);
  }
  return groupIntoSentences(next);
}

describe('the grouping path the live captions actually use', () => {
  /**
   * Kept as the record of what was wrong. `liveCacheGrouping` reproduces the
   * cache `LiveTranscript` used to carry; the component now calls
   * `regroupIncrementally` instead, so this documents the defect rather than
   * describing current behaviour.
   */
  it('jumped, in the bespoke cache the captions used to carry', () => {
    // Arrive unattributed: its own row.
    const afterArrival = liveCacheGrouping([ESTABLISHED], groupIntoSentences([ESTABLISHED]), [
      ESTABLISHED,
      chunk(null),
    ]);
    expect(afterArrival.length).toBe(2);

    // Heal patches the segment in place, so the array differs in the middle and
    // the bespoke cache falls back to a full regroup with no established breaks.
    const afterHeal = liveCacheGrouping([ESTABLISHED, chunk(null)], afterArrival, [
      ESTABLISHED,
      chunk('spk-1'),
    ]);

    expect(
      afterHeal.length,
      'this is the reported jump: the row was dissolved into the one above it'
    ).toBe(1);
  });

  it('does not jump through the shared incremental grouper', () => {
    let cache: GroupingCache = { segments: [], sentences: [], firstSegmentIndex: [] };
    cache = regroupIncrementally(cache, [ESTABLISHED]);
    cache = regroupIncrementally(cache, [ESTABLISHED, chunk(null)]);
    expect(cache.sentences.length).toBe(2);

    cache = regroupIncrementally(cache, [ESTABLISHED, chunk('spk-1')]);

    expect(cache.sentences.length, 'the healed row was dissolved').toBe(2);
    expect(cache.sentences[1]?.text).toContain('And the migration.');
    expect(cache.sentences[1]?.speakerId).toBe('spk-1');
  });
});
