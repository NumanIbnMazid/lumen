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

const SENTENCE_END = /[.!?](?:["'”’])?\s*$/;

/**
 * Derive how the in-flight partial should render **without** rebuilding the
 * full merged sentence array on every partial tick.
 *
 * Previously this called `mergePartialIntoSentences`, which spreads the full
 * `finalSentences` array. At ~3-10 partials per second on a long meeting
 * (thousands of finals) that O(N) copy dominated the caption-rendering hot
 * path and was the single biggest source of "captions feel slower the longer
 * the meeting runs". The merge/append decision and the merged tail text can
 * both be computed in O(1) directly from the last final sentence + the
 * partial — there is no need to touch the prefix at all.
 *
 * Speaker inheritance still walks back through finals when the partial has no
 * explicit `speaker_id`, but that loop bails on the first labelled row and is
 * O(1) in steady state (live partials almost always inherit from the
 * just-landed final).
 */
export function resolveTailViewState(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): TailViewState {
  if (!partial) return { kind: 'none' };
  const text = partial.text.trim();
  if (!text) return { kind: 'none' };

  let speakerId = partial.speaker_id ?? partial.speakerId ?? null;
  if (!speakerId) {
    for (let i = finalSentences.length - 1; i >= 0; i--) {
      const sid = finalSentences[i]?.speakerId ?? null;
      if (sid) {
        speakerId = sid;
        break;
      }
    }
  }

  const startMsRaw = Number(partial.start_ms ?? partial.startMs ?? 0);
  const endMsRaw = Number(partial.end_ms ?? partial.endMs ?? startMsRaw);
  const startMs = Number.isFinite(startMsRaw) ? startMsRaw : 0;
  const endMs = Number.isFinite(endMsRaw) ? endMsRaw : startMs;

  const last = finalSentences[finalSentences.length - 1];
  if (last && last.speakerId === speakerId && !last.isComplete) {
    return {
      kind: 'merge',
      rowIndex: finalSentences.length - 1,
      base: last,
      mergedText: `${last.text} ${text}`,
    };
  }

  return {
    kind: 'append',
    sentence: {
      id: partial.id,
      speakerId,
      startMs,
      endMs,
      text,
      speakerUpdatedAt: partial.speaker_updated_at ?? null,
      speakerUpdateReason: partial.speaker_update_reason ?? null,
      isComplete: SENTENCE_END.test(text),
    },
  };
}

/** Full merged list for scroll metrics / playback — cheap when partial is null. */
export function sentencesWithPartial(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): Sentence[] {
  if (!partial) return finalSentences;
  return mergePartialIntoSentences(finalSentences, partial);
}
