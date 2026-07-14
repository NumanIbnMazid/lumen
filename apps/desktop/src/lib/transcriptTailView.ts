import type { TranscriptSegment } from '../hooks/useTranscript.js';
import type { Sentence } from './transcript.js';

export type TailViewState =
  | { kind: 'none' }
  | {
      kind: 'append';
      sentence: Sentence;
      /**
       * When the partial continues the last *incomplete* final, hide that final
       * from the prefix and show the live text only on the bottom tail row.
       * Completed lines above are never modified in place.
       */
      hideTrailingFinal?: boolean;
      /** Text of the hidden trailing final — used to merge suffix-only partials. */
      trailingFinalText?: string;
    };

const SENTENCE_END = /[.!?](?:["'”’])?\s*$/;

function partialExplicitSpeaker(partial: TranscriptSegment): string | null {
  const sid = partial.speaker_id ?? partial.speakerId ?? null;
  return sid?.trim() ? sid : null;
}

/**
 * True when a *different* speaker has finalized at least one sentence after
 * `speakerId`'s last sentence in this list. Used to drop stale partial echoes
 * (common when Speechmatics keeps streaming speaker A with `start_ms: 0` while
 * speaker B's finals have already landed).
 */
function finalsAdvancedPastSpeaker(finalSentences: Sentence[], speakerId: string): boolean {
  let lastIdx = -1;
  for (let i = finalSentences.length - 1; i >= 0; i--) {
    if (finalSentences[i]?.speakerId === speakerId) {
      lastIdx = i;
      break;
    }
  }
  if (lastIdx < 0) return false;
  for (let i = lastIdx + 1; i < finalSentences.length; i++) {
    const row = finalSentences[i];
    if (!row?.speakerId || row.speakerId === speakerId) continue;
    return true;
  }
  return false;
}

/**
 * Speechmatics partials are usually a full in-flight utterance snapshot; sometimes
 * only the newest suffix arrives. Never concatenate blindly — avoid "hello hello".
 */
export function livePartialDisplayText(
  trailingFinalText: string | null,
  partialText: string
): string {
  const next = partialText.trim();
  if (!trailingFinalText) return next;
  const prev = trailingFinalText.trim();
  if (!prev) return next;
  if (next.startsWith(prev)) return next;
  return `${prev} ${next}`;
}

/**
 * Derive how the in-flight partial should render **without** rebuilding the
 * full merged sentence array on every partial tick.
 *
 * Live captions always use `append`: the tail row stays at the bottom and
 * never rewrites completed finals. An incomplete trailing final is hidden
 * from the prefix while its partial streams on the tail row.
 */
export function resolveTailViewState(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): TailViewState {
  if (!partial) return { kind: 'none' };
  const text = partial.text.trim();
  if (!text) return { kind: 'none' };

  const explicitSpeaker = partialExplicitSpeaker(partial);
  let speakerId = explicitSpeaker;

  const startMsRaw = Number(partial.start_ms ?? partial.startMs ?? 0);
  const endMsRaw = Number(partial.end_ms ?? partial.endMs ?? startMsRaw);
  const startMs = Number.isFinite(startMsRaw) ? startMsRaw : 0;
  const endMs = Number.isFinite(endMsRaw) ? endMsRaw : startMs;

  const last = finalSentences[finalSentences.length - 1];

  if (last?.speakerId && explicitSpeaker && explicitSpeaker !== last.speakerId) {
    if (!last.isComplete) {
      // Speaker B started while speaker A's in-flight final is still open in the
      // prefix — hide A's abandoned incomplete row so B's tail is the true bottom.
      return {
        kind: 'append',
        hideTrailingFinal: true,
        sentence: {
          id: partial.id,
          speakerId: explicitSpeaker,
          startMs,
          endMs,
          text,
          speakerUpdatedAt: partial.speaker_updated_at ?? null,
          speakerUpdateReason: partial.speaker_update_reason ?? null,
          isComplete: SENTENCE_END.test(text),
        },
      };
    }

    const partialStart = startMs;
    const lastEnd = last.endMs;
    // Partial overlaps the current speaker's last final window — stale echo.
    if (partialStart > 0 && lastEnd > 0 && partialStart < lastEnd) {
      return { kind: 'none' };
    }
    // Partial starts after the latest final — speaker returning mid-meeting.
    if (partialStart > 0 && lastEnd > 0 && partialStart >= lastEnd) {
      speakerId = explicitSpeaker;
    } else if (finalsAdvancedPastSpeaker(finalSentences, explicitSpeaker)) {
      // `start_ms: 0` partial for speaker A while B (or others) already have
      // newer finals — keeps A's old line glued to the bottom forever.
      return { kind: 'none' };
    } else {
      // New speaker turn (e.g. B's first words with vendor `start_ms: 0`).
      speakerId = explicitSpeaker;
    }
  }

  const continuesLastUtterance =
    !!last && !last.isComplete && !!speakerId && last.speakerId === speakerId;

  const trailingFinalText = continuesLastUtterance ? last.text : undefined;
  const displayText = livePartialDisplayText(trailingFinalText ?? null, text);

  return {
    kind: 'append',
    hideTrailingFinal: continuesLastUtterance,
    ...(trailingFinalText !== undefined ? { trailingFinalText } : {}),
    sentence: {
      id: partial.id,
      speakerId,
      startMs: continuesLastUtterance ? last.startMs : startMs,
      endMs: continuesLastUtterance ? Math.max(last.endMs, endMs) : endMs,
      text: displayText,
      speakerUpdatedAt: partial.speaker_updated_at ?? null,
      speakerUpdateReason: partial.speaker_update_reason ?? null,
      isComplete: SENTENCE_END.test(displayText),
    },
  };
}

/** Prefix row count for live-caption rendering (stable finals above the tail). */
export function tailPrefixCount(finalSentences: Sentence[], tail: TailViewState): number {
  if (tail.kind === 'append' && tail.hideTrailingFinal) {
    return Math.max(0, finalSentences.length - 1);
  }
  return finalSentences.length;
}

/**
 * Identity for the one action that may move the transcript viewport. Speaker
 * attribution is deliberately excluded: assigning a name to the same
 * in-flight utterance must update its chrome in place, never snap the user
 * back to the bottom or make the line appear to jump.
 */
export function tailScrollFollowKey(
  finalCount: number,
  prefixCount: number,
  tail: TailViewState
): string {
  const tailKey =
    tail.kind === 'append'
      ? `append:${tail.sentence.id}|${tail.hideTrailingFinal ? 'hide' : 'full'}`
      : 'none';
  return `${prefixCount}|${finalCount}|${tailKey}`;
}

/** Full merged list for scroll metrics / playback — cheap when partial is null. */
export function sentencesWithPartial(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): Sentence[] {
  if (!partial) return finalSentences;
  const tail = resolveTailViewState(finalSentences, partial);
  if (tail.kind === 'none') return finalSentences;
  const prefix = finalSentences.slice(0, tailPrefixCount(finalSentences, tail));
  return [...prefix, tail.sentence];
}
