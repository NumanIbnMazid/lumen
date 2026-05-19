import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, mergePartialIntoSentences } from './transcript.js';

export type TailViewState =
  | { kind: 'none' }
  | {
      kind: 'append';
      sentence: Sentence;
    }
  | {
      kind: 'merge';
      rowIndex: number;
      base: Sentence;
      mergedText: string;
    };

/**
 * Derive how the in-flight partial should render without rebuilding the full
 * merged sentence array on every partial tick.
 */
export function resolveTailViewState(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): TailViewState {
  if (!partial) return { kind: 'none' };
  const text = partial.text.trim();
  if (!text) return { kind: 'none' };

  const merged = mergePartialIntoSentences(finalSentences, partial);
  if (merged.length === finalSentences.length + 1) {
    const tail = merged[merged.length - 1];
    if (!tail) return { kind: 'none' };
    return { kind: 'append', sentence: tail };
  }
  if (merged.length === finalSentences.length && merged.length > 0) {
    const rowIndex = merged.length - 1;
    const base = finalSentences[rowIndex];
    const mergedRow = merged[rowIndex];
    if (!base || !mergedRow) return { kind: 'none' };
    return {
      kind: 'merge',
      rowIndex,
      base,
      mergedText: mergedRow.text,
    };
  }
  return { kind: 'none' };
}

/** Full merged list for scroll metrics / playback — cheap when partial is null. */
export function sentencesWithPartial(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): Sentence[] {
  if (!partial) return finalSentences;
  return mergePartialIntoSentences(finalSentences, partial);
}
