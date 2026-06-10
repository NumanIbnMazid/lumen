import { useMemo, useRef } from 'react';
import { type Sentence, appendSegmentsToSentences, groupIntoSentences } from '../lib/transcript.js';
import type { TranscriptSegment } from './useTranscript.js';

/**
 * Incremental `groupIntoSentences` — keeps prefix sentence references stable
 * when finals append so memoised transcript rows do not reconcile on every
 * new final during live capture.
 */
export function useIncrementalGroupedSentences(finalSegments: TranscriptSegment[]): Sentence[] {
  const cacheRef = useRef<{ segments: TranscriptSegment[]; sentences: Sentence[] }>({
    segments: [],
    sentences: [],
  });

  return useMemo(() => {
    const cache = cacheRef.current;
    if (cache.segments === finalSegments) return cache.sentences;

    const prev = cache.segments;
    let common = 0;
    const minLen = Math.min(prev.length, finalSegments.length);
    while (common < minLen && prev[common] === finalSegments[common]) common++;

    let sentences: Sentence[];
    if (common === prev.length && finalSegments.length >= prev.length) {
      const newTail = finalSegments.slice(common);
      sentences =
        newTail.length === 0
          ? cache.sentences
          : appendSegmentsToSentences(cache.sentences, newTail);
    } else {
      sentences = groupIntoSentences(finalSegments);
    }

    cacheRef.current = { segments: finalSegments, sentences };
    return sentences;
  }, [finalSegments]);
}
