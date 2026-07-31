import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, groupIntoSentencesWithSpans } from './transcript.js';

/**
 * What the grouper remembers between transcript updates.
 *
 * `firstSegmentIndex[i]` is where `sentences[i]` began in `segments`. That is
 * the whole trick: it lets a change in the middle of the transcript reuse every
 * sentence that ended before it, instead of rebuilding the meeting.
 */
export interface GroupingCache {
  segments: TranscriptSegment[];
  sentences: Sentence[];
  firstSegmentIndex: number[];
}

export const EMPTY_GROUPING_CACHE: GroupingCache = {
  segments: [],
  sentences: [],
  firstSegmentIndex: [],
};

/**
 * Regroup `next` reusing as much of `cache` as is provably identical.
 *
 * Kept as a pure function rather than living inside the hook so the incremental
 * path can be tested against a full regroup directly. A cache that quietly
 * disagrees with `groupIntoSentences` would show the user one transcript live
 * and a different one after a reload, so equivalence is the property that
 * matters and it needs to be checkable without a renderer.
 */
export function regroupIncrementally(
  cache: GroupingCache,
  next: TranscriptSegment[]
): GroupingCache {
  if (cache.segments === next) return cache;

  const prev = cache.segments;
  let common = 0;
  const minLen = Math.min(prev.length, next.length);
  while (common < minLen && prev[common] === next[common]) common++;

  // One path, deliberately. An earlier version special-cased appending and got
  // the bookkeeping wrong in a way that duplicated the prefix — appending is
  // just "the change is at the end", and treating it as such is both correct by
  // construction and nearly as cheap, because the only sentence rebuilt is the
  // one the new segments join.
  //
  // Keep every sentence that started strictly before the change, minus the last
  // one: that sentence may swallow the changed segment, and a heal can also
  // merge it into its predecessor, so it has to be rebuilt too.
  let keep = 0;
  while (keep < cache.firstSegmentIndex.length) {
    const startsAt = cache.firstSegmentIndex[keep];
    if (startsAt === undefined || startsAt >= common) break;
    keep++;
  }
  if (keep > 0) keep--;

  const resumeAt = keep > 0 ? (cache.firstSegmentIndex[keep] ?? 0) : 0;
  // Carry the breaks that are already on screen into the rebuild, translated
  // into the slice's coordinates. This is what makes a row survive attribution
  // arriving late enough to have merged it away (LUM-0202) — and it has to be
  // done here, at the resume point, because that is exactly the region being
  // rewritten while the reader is looking at it.
  const establishedBreaks = new Set<number>();
  for (const startsAt of cache.firstSegmentIndex) {
    if (startsAt >= resumeAt && startsAt < next.length) establishedBreaks.add(startsAt - resumeAt);
  }
  const regrouped = groupIntoSentencesWithSpans(next.slice(resumeAt), establishedBreaks);
  if (keep === 0) {
    return {
      segments: next,
      sentences: regrouped.sentences,
      firstSegmentIndex: regrouped.firstSegmentIndex,
    };
  }
  return {
    segments: next,
    sentences: [...cache.sentences.slice(0, keep), ...regrouped.sentences],
    firstSegmentIndex: [
      ...cache.firstSegmentIndex.slice(0, keep),
      ...regrouped.firstSegmentIndex.map((index) => index + resumeAt),
    ],
  };
}
