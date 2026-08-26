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
 * The first fix made row breaks sticky in `regroupIncrementally`, and it did not
 * reach the screen: `LiveTranscript` carried its *own* incremental cache, so
 * there were two grouping caches and only one was fixed. That is what this file
 * was written to pin, and it still is.
 *
 * The *contract* has since been reversed by LUM-0205: unattributed words now
 * join the turn already on screen instead of opening a row of their own, so the
 * question is no longer "does the row survive" but "was there ever a separate
 * row to survive". Under both contracts the defect is the same — the bespoke
 * cache and the shared grouper disagreeing — so the comparison is what matters
 * and it is kept.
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
    // Under LUM-0205 an unattributed chunk joins the turn on screen, so there is
    // one row here, not two.
    expect(afterArrival.length).toBe(1);

    // Heal patches the segment in place, so the array differs in the middle and
    // the bespoke cache falls back to a full regroup with no established breaks.
    const afterHeal = liveCacheGrouping([ESTABLISHED, chunk(null)], afterArrival, [
      ESTABLISHED,
      chunk('spk-1'),
    ]);

    // The bespoke cache full-regroups on a mid-array change, so it lands on
    // whatever the current rule says — one row. Recorded, not asserted as
    // desirable: the point is that it and the shared grouper agree now.
    expect(afterHeal.length).toBe(1);
  });

  it('does not jump through the shared incremental grouper', () => {
    let cache: GroupingCache = { segments: [], sentences: [], firstSegmentIndex: [] };
    cache = regroupIncrementally(cache, [ESTABLISHED]);
    cache = regroupIncrementally(cache, [ESTABLISHED, chunk(null)]);
    expect(cache.sentences.length).toBe(1);

    cache = regroupIncrementally(cache, [ESTABLISHED, chunk('spk-1')]);

    // Under LUM-0205 the chunk never had a row of its own to lose: it joined
    // the turn on screen when it arrived unattributed, and attribution only
    // renamed what was already there.
    expect(cache.sentences.length).toBe(1);
    expect(cache.sentences[0]?.text).toContain('And the migration.');
    expect(cache.sentences[0]?.speakerId).toBe('spk-1');
  });
});
