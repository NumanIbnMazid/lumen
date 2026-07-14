import type { TranscriptSegment } from '../hooks/useTranscript.js';
import type { Sentence } from './transcript.js';

export type TailViewState =
  | { kind: 'none' }
  | {
      kind: 'append';
      sentence: Sentence;
      /**
       * Legacy compatibility flag. New tail states never hide committed finals;
       * a vendor final is append-only even when its punctuation is incomplete.
       */
      hideTrailingFinal?: boolean;
      /** Text of the trailing final — used to render only an uncommitted suffix. */
      trailingFinalText?: string;
      /** Committed text kept inside the stable active-turn row. */
      committedPrefixText?: string;
    };

const SENTENCE_END = /[.!?](?:["'”’])?\s*$/;
const MAX_PROVISIONAL_RUN_MS = 4_000;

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

/** Return only text that has not already been committed in the last final row. */
export function livePartialDisplayText(
  trailingFinalText: string | null,
  partialText: string
): string {
  const next = partialText.trim();
  if (!trailingFinalText) return next;
  const prev = trailingFinalText.trim();
  if (!prev) return next;
  if (next.localeCompare(prev, undefined, { sensitivity: 'base' }) === 0) return '';
  if (next.toLocaleLowerCase().startsWith(prev.toLocaleLowerCase())) {
    return next.slice(prev.length).trim();
  }
  // Some vendors send only the newest suffix rather than a cumulative snapshot.
  return next;
}

function joinTurnText(prefix: string, suffix: string): string {
  const left = prefix.trim();
  const right = suffix.trim();
  if (!left) return right;
  if (!right) return left;
  return `${left} ${right}`;
}

/**
 * Fold short speaker-unresolved runs into an adjacent confirmed turn. This
 * applies to the whole visible transcript, not only the current tail: an
 * unresolved word receives no later correction event when local acoustic
 * evidence never covered it, and otherwise remained `Identifying…` forever.
 *
 * When confirmed speakers differ on either side, punctuation is the safe turn
 * boundary: a complete unresolved fragment closes the prior turn; an
 * incomplete fragment opens the following turn. We never bridge a real pause.
 */
export function coalesceTrailingProvisionalTurn(
  sentences: Sentence[],
  isProvisionalSpeaker: (speakerId: string | null) => boolean
): Sentence[] {
  if (sentences.length < 2) return sentences;
  const output: Sentence[] = [];
  let changed = false;

  for (let index = 0; index < sentences.length; ) {
    const current = sentences[index];
    if (!current || !isProvisionalSpeaker(current.speakerId)) {
      if (current) output.push(current);
      index++;
      continue;
    }

    let runEnd = index + 1;
    while (
      runEnd < sentences.length &&
      isProvisionalSpeaker(sentences[runEnd]?.speakerId ?? null)
    ) {
      runEnd++;
    }
    const run = sentences.slice(index, runEnd);
    const first = run[0];
    const last = run[run.length - 1];
    const previous = output[output.length - 1];
    const next = sentences[runEnd];
    if (!first || !last) {
      index = runEnd;
      continue;
    }

    // A short attribution hole is safe to heal from its surrounding turn.
    // Longer unresolved speech may contain a real speaker change, so leave it
    // visible instead of inventing an assignment that the engine never made.
    if (Math.max(0, last.endMs - first.startMs) > MAX_PROVISIONAL_RUN_MS) {
      output.push(...run);
      index = runEnd;
      continue;
    }

    const previousIsNear =
      !!previous &&
      !isProvisionalSpeaker(previous.speakerId) &&
      (first.startMs <= 0 || first.startMs - previous.endMs <= 1_500);
    const nextIsNear =
      !!next &&
      !isProvisionalSpeaker(next.speakerId) &&
      (next.startMs <= 0 || next.startMs - last.endMs <= 1_500);

    if (!previousIsNear && !nextIsNear) {
      output.push(...run);
      index = runEnd;
      continue;
    }

    const runText = run.reduce((text, row) => joinTurnText(text, row.text), '');
    if (previousIsNear && nextIsNear && previous?.speakerId === next?.speakerId && next) {
      output[output.length - 1] = {
        ...previous,
        endMs: Math.max(previous.endMs, next.endMs),
        text: joinTurnText(joinTurnText(previous.text, runText), next.text),
        isComplete: next.isComplete,
      };
      changed = true;
      index = runEnd + 1;
      continue;
    }

    const attachToPrevious = previousIsNear && (!nextIsNear || last.isComplete);
    if (attachToPrevious && previous) {
      output[output.length - 1] = {
        ...previous,
        endMs: Math.max(previous.endMs, last.endMs),
        text: joinTurnText(previous.text, runText),
        isComplete: last.isComplete,
      };
      changed = true;
      index = runEnd;
      continue;
    }

    if (nextIsNear && next) {
      output.push({
        ...next,
        startMs: Math.min(first.startMs, next.startMs),
        text: joinTurnText(runText, next.text),
      });
      changed = true;
      index = runEnd + 1;
      continue;
    }

    output.push(...run);
    index = runEnd;
  }

  return changed ? output : sentences;
}

/** Full text for the one stable active row: committed prefix + mutable suffix. */
export function liveTurnDisplayText(committedPrefix: string, partialText: string): string {
  return joinTurnText(committedPrefix, livePartialDisplayText(committedPrefix, partialText));
}

/**
 * Derive how the in-flight partial should render **without** rebuilding the
 * full merged sentence array on every partial tick.
 *
 * Live captions always use `append`: the tail row stays at the bottom and
 * never rewrites or hides committed finals. A continuation renders only its
 * uncommitted suffix in that mutable tail.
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
      // Speaker B started while speaker A's final lacks punctuation. A is still
      // committed history; append B without removing or moving A's row.
      return {
        kind: 'append',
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
  if (!displayText) return { kind: 'none' };

  return {
    kind: 'append',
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

/**
 * During recording, keep the newest committed speaker turn in the same tail
 * lane between partial and final events. Speechmatics finalizes word-by-word;
 * moving each suffix from a temporary row into a row above makes captions jump.
 */
export function resolveLiveTurnViewState(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): TailViewState {
  const last = finalSentences[finalSentences.length - 1];
  if (!last) return resolveTailViewState(finalSentences, partial);

  if (!partial || !partial.text.trim()) {
    return {
      kind: 'append',
      hideTrailingFinal: true,
      committedPrefixText: last.text,
      sentence: last,
    };
  }

  const explicitSpeaker = partialExplicitSpeaker(partial);
  const startMsRaw = Number(partial.start_ms ?? partial.startMs ?? 0);
  const endMsRaw = Number(partial.end_ms ?? partial.endMs ?? startMsRaw);
  const startMs = Number.isFinite(startMsRaw) ? startMsRaw : 0;
  const endMs = Number.isFinite(endMsRaw) ? endMsRaw : startMs;
  const closeEnough = startMs <= 0 || startMs - last.endMs <= 1_500;
  // Speechmatics may attach a provisional acoustic cluster to a short
  // hypothesis, then fold it into the preceding speaker when the word becomes
  // final. A forward, adjacent suffix stays in the current visual lane even
  // when that provisional id differs; only finalized turns create rows.
  const forwardAdjacentSuffix = startMs > 0 && last.endMs > 0 && startMs >= last.endMs - 1_500;
  const untimedNewHypothesis =
    startMs <= 0 &&
    !!explicitSpeaker &&
    !finalsAdvancedPastSpeaker(finalSentences, explicitSpeaker);
  const untimedStaleEcho =
    startMs <= 0 && !!explicitSpeaker && finalsAdvancedPastSpeaker(finalSentences, explicitSpeaker);
  const staysInActiveLane =
    !explicitSpeaker ||
    explicitSpeaker === last.speakerId ||
    forwardAdjacentSuffix ||
    untimedNewHypothesis;

  if (untimedStaleEcho) {
    return {
      kind: 'append',
      hideTrailingFinal: true,
      committedPrefixText: last.text,
      sentence: last,
    };
  }

  if (!staysInActiveLane || !closeEnough) {
    return resolveTailViewState(finalSentences, partial);
  }

  // Final and partial events can cross in transit. Once the committed turn
  // covers the partial's entire time range, rendering that old hypothesis
  // again would briefly duplicate the final word.
  if (endMs > 0 && last.endMs > 0 && endMs <= last.endMs) {
    return {
      kind: 'append',
      hideTrailingFinal: true,
      committedPrefixText: last.text,
      sentence: last,
    };
  }

  return {
    kind: 'append',
    hideTrailingFinal: true,
    committedPrefixText: last.text,
    sentence: {
      ...last,
      id: last.id,
      endMs: Math.max(last.endMs, endMs),
      text: liveTurnDisplayText(last.text, partial.text),
      isComplete: false,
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
