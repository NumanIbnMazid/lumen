import { useMemo, useRef } from 'react';
import {
  EMPTY_GROUPING_CACHE,
  type GroupingCache,
  regroupIncrementally,
} from '../lib/incrementalGrouping.js';
import type { Sentence } from '../lib/transcript.js';
import type { TranscriptSegment } from './useTranscript.js';

/**
 * Incremental grouping — keeps sentence references stable so memoised
 * transcript rows do not reconcile when the transcript changes.
 *
 * Appending finals is the common live case. A `speaker-heal` changes a row in
 * the *middle*, and the previous cache only had a fast path when the unchanged
 * prefix covered everything — so one corrected speaker rebuilt every `Sentence`
 * in the meeting and re-rendered every caption the user was reading (LUM-0191).
 * The rule itself lives in {@link regroupIncrementally} so it can be tested
 * against a full regroup without a renderer.
 */
export function useIncrementalGroupedSentences(finalSegments: TranscriptSegment[]): Sentence[] {
  const cacheRef = useRef<GroupingCache>(EMPTY_GROUPING_CACHE);

  return useMemo(() => {
    cacheRef.current = regroupIncrementally(cacheRef.current, finalSegments);
    return cacheRef.current.sentences;
  }, [finalSegments]);
}
