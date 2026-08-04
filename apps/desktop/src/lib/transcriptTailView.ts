import type { TranscriptSegment } from '../hooks/useTranscript.js';
import type { Sentence } from './transcript.js';
import { SENTENCE_END, opensNewTurn, splitOverlongTurnText } from './transcriptTurns.js';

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
      /**
       * Rows the in-flight turn has already outgrown, rendered above the tail.
       *
       * A vendor that commits rarely keeps one hypothesis alive for a whole
       * turn (ElevenLabs sent 20 partials and a single final over 20 s), so
       * without this the tail is a single unbounded row — one wall of text —
       * and the transcript would only break it up at commit time, moving every
       * word after the first break (LUM-0203).
       */
      precedingRows?: Sentence[];
    };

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

    if (previousIsNear && nextIsNear && previous?.speakerId === next?.speakerId && next) {
      // Whether to merge or relabel turns on one thing: did the row above
      // finish a sentence?
      //
      // If it did not, the unresolved words are the middle of an utterance that
      // got split, and the pieces do not stand alone — a row reading ". Uh" and
      // the next starting with a comma. Merging repairs that.
      //
      // If it did, the run is a readable line of its own, and merging *moves*
      // it: three rows became one, and the reader watched the words they were
      // part-way through jump up the moment the next turn landed. That is the
      // reported defect (LUM-0202), and it is the common case, because the row
      // above has usually just ended on punctuation.
      //
      // Either way the hole is resolved, so it never sits on screen as a
      // permanent unknown row (LUM-0134).
      const runText = run.reduce((text, row) => joinTurnText(text, row.text), '');
      if (!previous.isComplete) {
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
      output.push(...run.map((row) => ({ ...row, speakerId: previous.speakerId })));
      changed = true;
      index = runEnd;
      continue;
    }

    // One-sided or different-speaker adjacency is not identity evidence. The
    // unresolved words may be the opening of a new turn; guessing here is what
    // made a new speaker's transcript appear inside the previous person's row.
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
        ...withOutgrownRows({
          id: partial.id,
          speakerId: explicitSpeaker,
          startMs,
          endMs,
          text,
          speakerUpdatedAt: partial.speaker_updated_at ?? null,
          speakerUpdateReason: partial.speaker_update_reason ?? null,
          isComplete: SENTENCE_END.test(text),
        }),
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
    ...withOutgrownRows({
      id: partial.id,
      speakerId,
      startMs: continuesLastUtterance ? last.startMs : startMs,
      endMs: continuesLastUtterance ? Math.max(last.endMs, endMs) : endMs,
      text: displayText,
      speakerUpdatedAt: partial.speaker_updated_at ?? null,
      speakerUpdateReason: partial.speaker_update_reason ?? null,
      isComplete: SENTENCE_END.test(displayText),
    }),
  };
}

/**
 * Break an in-flight row that has outgrown a readable line, using the same rule
 * grouping uses so the two cannot place the break differently (LUM-0203).
 *
 * Piece ids are derived from the partial's id and the piece index. The split
 * scans greedily from the front, so a boundary already drawn keeps its index as
 * the hypothesis grows — the rows above the tail do not re-key while somebody
 * is reading them.
 */
function withOutgrownRows(sentence: Sentence): {
  precedingRows: Sentence[];
  sentence: Sentence;
} {
  const pieces = splitOverlongTurnText(sentence.text);
  if (pieces.length <= 1) return { precedingRows: [], sentence };

  // The first piece keeps the base id, later pieces are suffixed — the same
  // convention grouping uses. Assigning them in the other order made the texts
  // match while every id differed, so React re-keyed and remounted the whole
  // turn the moment it committed.
  const pieceId = (index: number) => (index === 0 ? sentence.id : `${sentence.id}#${index - 1}`);
  const last = pieces[pieces.length - 1] ?? sentence.text;
  const precedingRows = pieces.slice(0, -1).map((text, index) => ({
    ...sentence,
    id: pieceId(index),
    text,
    isComplete: SENTENCE_END.test(text),
  }));
  return {
    precedingRows,
    sentence: {
      ...sentence,
      id: pieceId(pieces.length - 1),
      text: last,
      isComplete: SENTENCE_END.test(last),
    },
  };
}

/** The active-turn row rendered unchanged — no in-flight text to add yet. */
function activeTurnOnly(last: Sentence): TailViewState {
  return {
    kind: 'append',
    hideTrailingFinal: true,
    committedPrefixText: last.text,
    sentence: last,
  };
}

/**
 * During recording, keep the newest committed speaker turn in the same tail
 * lane between partial and final events. Speechmatics finalizes word-by-word;
 * moving each suffix from a temporary row into a row above makes captions jump.
 *
 * **The lane decision is not made here (LUM-0191).** It is delegated to
 * `opensNewTurn`, the same predicate the final grouping uses in
 * `appendSegmentsToSentences`. That is the whole point: a phrase must land in
 * the same row while it is in flight as it will once the provider commits it,
 * or the user watches their words move between lines. The rules this function
 * used to carry — a forward-adjacent suffix keeping a *different* speaker in
 * the previous person's row, and no equivalent of the long-paragraph split —
 * were exactly where the two answers diverged.
 *
 * A partial with no resolved speaker is not evidence of a speaker change: it
 * inherits the active turn's speaker for the lane decision, so unattributed
 * in-flight words stay where they are instead of opening a row that the final
 * would then take away.
 */
export function resolveLiveTurnViewState(
  finalSentences: Sentence[],
  partial: TranscriptSegment | null
): TailViewState {
  const last = finalSentences[finalSentences.length - 1];
  if (!last) return resolveTailViewState(finalSentences, partial);

  if (!partial || !partial.text.trim()) {
    return activeTurnOnly(last);
  }

  const explicitSpeaker = partialExplicitSpeaker(partial);
  const startMsRaw = Number(partial.start_ms ?? partial.startMs ?? 0);
  const endMsRaw = Number(partial.end_ms ?? partial.endMs ?? startMsRaw);
  const startMs = Number.isFinite(startMsRaw) ? startMsRaw : 0;
  const endMs = Number.isFinite(endMsRaw) ? endMsRaw : startMs;

  // A vendor that keeps re-emitting an old speaker's hypothesis with no timing,
  // after other speakers have already finalized past them, would otherwise glue
  // a stale line to the bottom of the transcript forever.
  if (
    startMs <= 0 &&
    !!explicitSpeaker &&
    finalsAdvancedPastSpeaker(finalSentences, explicitSpeaker)
  ) {
    return activeTurnOnly(last);
  }

  // `startMs <= 0` means the vendor gave no timing for this hypothesis, not
  // that the speech began at the start of the meeting. Without a position there
  // is nothing to place a new row against, and Speechmatics is known to attach
  // a throwaway provisional cluster to such a hypothesis and then fold it into
  // the preceding speaker on finalization. An untimed hypothesis therefore
  // stays in the active turn.
  //
  // A *timed* hypothesis uses whatever speaker the backend resolved — including
  // none. Inheriting the active turn's speaker for an unattributed partial was
  // the single most common reflow left: the engine resolves no speaker for the
  // first seconds of a new voice (LUM-0192), so that person's opening words
  // painted inside the previous speaker's line and dropped to their own line the
  // moment the final landed. It is also wrong on its own terms — unattributed
  // words must not be shown as somebody's.
  //
  // "Stays in the active turn" is the whole justification, so it only holds
  // while there *is* an active turn. Once the previous row has finished on
  // terminal punctuation, joining it means painting the next person's opening
  // words inside a sentence that already ended — and the commit path, which
  // reads the segment's own speaker, then drops them to a row of their own.
  // A finished turn takes no more untimed guesses (LUM-0191).
  const hasTiming = startMs > 0;
  const inheritsActiveTurn = !hasTiming && !last.isComplete;
  const laneSpeakerId = inheritsActiveTurn ? last.speakerId : explicitSpeaker;
  const laneStartMs = hasTiming ? startMs : last.endMs;

  if (opensNewTurn(last, laneSpeakerId, laneStartMs)) {
    return appendedTailRow(finalSentences, partial, laneSpeakerId, startMs, endMs);
  }

  // Final and partial events can cross in transit. Once the committed turn
  // covers the partial's entire time range, rendering that old hypothesis
  // again would briefly duplicate the final word.
  if (endMs > 0 && last.endMs > 0 && endMs <= last.endMs) {
    return activeTurnOnly(last);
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

/**
 * The in-flight turn as its own row below the committed transcript.
 *
 * Reached only when {@link opensNewTurn} says these words will become their own
 * row, so nothing above moves and the final that follows lands in the same
 * place. The stale-echo guard stays: a hypothesis that only covers audio the
 * current speaker has already committed is a duplicate, not new speech.
 */
function appendedTailRow(
  finalSentences: Sentence[],
  partial: TranscriptSegment,
  speakerId: string | null,
  startMs: number,
  endMs: number
): TailViewState {
  const last = finalSentences[finalSentences.length - 1];
  const text = partial.text.trim();
  if (!text) return { kind: 'none' };
  // A hypothesis that starts inside audio a *finished* row already committed is
  // a re-emission, not new speech. Speechmatics does this: after the next
  // speaker's final lands it repeats the previous speaker's finalized
  // hypothesis with its original timing, and rendering it puts a second copy of
  // those words at the bottom of the screen.
  //
  // The completeness test is what separates that from a real interruption. If
  // the last row is still mid-utterance, someone talking over it is exactly
  // what an overlapping partial means, and it belongs on its own row.
  const overlapsCommittedAudio = startMs > 0 && !!last && last.endMs > 0 && startMs < last.endMs;
  if (overlapsCommittedAudio && (last.isComplete || speakerId === last.speakerId)) {
    return { kind: 'none' };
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
      ? `append:${tail.sentence.id}|${tail.hideTrailingFinal ? 'hide' : 'full'}|${tail.precedingRows?.length ?? 0}`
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
